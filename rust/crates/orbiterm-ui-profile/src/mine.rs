//! What your account says of you on the server: your web page and what it shows, the friends' and the board's switches, the
//! comments' rules and the people you blocked. One of it for every screen (web-privacy.js and comments.js kept two); it
//! follows the live line, so a switch changed on another computer changes here.

use crate::common;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::client::Client;
use orbiterm_cloud::account::{self, AccountInfo};
use orbiterm_cloud::{leaderboard, social};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::layer;
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};

pub const SITE: &str = "https://orbiterm.dev";

/// Your public page on the web, as `GET v1/settings` says it. `path` is empty when you have none (a guest).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Web {
    pub profile: bool,
    pub badges: bool,
    pub when: bool,
    /// The one-time "your profile is public" note was answered.
    pub notice_seen: bool,
    pub path: String,
}

impl Web {
    fn from(v: &Value) -> Web {
        let on = |k: &str| v.get(k) != Some(&Value::Bool(false));
        Web { profile: on("profile"), badges: on("badges"), when: on("when"), notice_seen: on("noticeSeen"), path: common::s(v, "path") }
    }

    pub fn url(&self) -> String {
        format!("{SITE}{}", self.path)
    }

    /// The address without "https://".
    pub fn short_url(&self) -> String {
        self.url().trim_start_matches("https://").to_owned()
    }
}

pub struct Mine {
    /// The synced settings that were ever chosen, by key. The switches read here are on until then.
    set: Map<String, Value>,
    pub web: Option<Web>,
    pub loaded: bool,
    pub blocks: Option<Vec<Value>>,
    pub blocks_failed: bool,
    /// Raised when who may write or see your comments was saved: your own page's answer follows it.
    pub rules: u64,
    /// Who you are signed in as; None until it is asked for, and `account_failed` when that didn't work.
    pub account: Option<AccountInfo>,
    pub account_failed: Option<String>,
    account_loading: bool,
    loading: bool,
    again: bool,
    failed_at: Option<Instant>,
    _live: Option<Subscription>,
}

struct Handle(Entity<Mine>);
impl Global for Handle {}

/// The one of the program.
pub fn mine(cx: &mut App) -> Entity<Mine> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let e = cx.new(|cx| {
        let live = Online::global(cx).map(|o| {
            cx.subscribe(&o, |me: &mut Mine, _, ev: &OnlineEvent, cx| {
                if let OnlineEvent::Live(v) = ev {
                    me.live(v, cx);
                }
            })
        });
        Mine { set: Map::new(), web: None, loaded: false, blocks: None, blocks_failed: false, rules: 0, account: None, account_failed: None, account_loading: false, loading: false, again: false, failed_at: None, _live: live }
    });
    cx.set_global(Handle(e.clone()));
    e
}

impl Mine {
    fn live(&mut self, v: &Value, cx: &mut Context<Self>) {
        match common::s(v, "type").as_str() {
            "settings" => {
                if let Some(set) = v.get("set").and_then(Value::as_object) {
                    self.take(set);
                    cx.notify();
                }
            }
            // Nothing of this is asked for before a screen needs it.
            "hello" if self.loaded => {
                self.load(true, cx);
                if self.blocks.is_some() {
                    self.load_blocks(cx);
                }
                if self.account.is_some() || self.account_failed.is_some() {
                    self.load_account(true, cx);
                }
            }
            "account" => {
                if common::s(v, "event") != "devices" && (self.loaded || self.failed_at.is_some()) {
                    self.load(true, cx);
                }
                if self.account.is_some() || self.account_failed.is_some() {
                    self.load_account(true, cx);
                }
            }
            _ => {}
        }
    }

    fn take(&mut self, set: &Map<String, Value>) {
        for (k, v) in set {
            self.set.insert(k.clone(), v.clone());
            let on = v != &Value::Bool(false);
            if let Some(w) = self.web.as_mut() {
                match k.as_str() {
                    "public.profile" => w.profile = on,
                    "public.badges" => w.badges = on,
                    "public.when" => w.when = on,
                    "public.noticeSeen" => w.notice_seen = on,
                    _ => {}
                }
            }
        }
    }

    /// Reads the settings, once; `force` again. One that failed is asked again after half a minute, not on every draw.
    pub fn load(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.loading {
            self.again |= force;
            return;
        }
        if !force && (self.loaded || self.failed_at.is_some_and(|a| a.elapsed() < Duration::from_secs(30))) {
            return;
        }
        self.loading = true;
        let task = online::ask(cx, |c| c.get::<Value>("v1/settings"));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                me.loading = false;
                match r {
                    Ok(v) => me.settings(&v, cx),
                    Err(_) => me.failed_at = Some(Instant::now()),
                }
                if std::mem::take(&mut me.again) {
                    me.load(true, cx);
                }
            });
        })
        .detach();
    }

    /// An answer of `GET v1/settings`.
    pub fn settings(&mut self, v: &Value, cx: &mut Context<Self>) {
        self.set.clear();
        self.web = v.get("web").filter(|w| w.is_object()).map(Web::from);
        if let Some(set) = v.get("settings").and_then(Value::as_object) {
            // `web` says what holds for the page.
            let rest: Map<String, Value> = set.iter().filter(|(k, _)| !k.starts_with("public.")).map(|(k, v)| (k.clone(), v.clone())).collect();
            self.take(&rest);
        }
        self.loaded = true;
        self.failed_at = None;
        cx.notify();
    }

    /// Reads who you are signed in as, once; `force` again.
    pub fn load_account(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.account_loading || !force && (self.account.is_some() || self.account_failed.is_some()) {
            return;
        }
        self.account_loading = true;
        let task = online::ask(cx, account::get);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                me.account_loading = false;
                match r {
                    Ok(a) => me.set_account(a, cx),
                    Err(e) => {
                        me.account_failed = Some(e.code);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn set_account(&mut self, account: AccountInfo, cx: &mut Context<Self>) {
        let signed = |a: Option<&AccountInfo>| a.map(|a| a.signed_in);
        // The page's address comes or goes with a sign-in; no event is sent for one made here.
        if self.loaded && signed(self.account.as_ref()) != signed(Some(&account)) && self.has_page() != account.signed_in {
            self.load(true, cx);
        }
        self.account = Some(account);
        self.account_failed = None;
        cx.notify();
    }

    /// This computer is somebody else now (it signed out): all of it is read again.
    pub fn renew(&mut self, cx: &mut Context<Self>) {
        self.forget(cx);
        self.load(true, cx);
        self.load_account(true, cx);
    }

    /// There is no account any more.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.set.clear();
        (self.web, self.blocks, self.account, self.account_failed) = (None, None, None, None);
        (self.loaded, self.failed_at) = (false, None);
        cx.notify();
    }

    /// Your picture while you are signed in.
    pub fn picture(&self) -> Option<String> {
        self.account.as_ref().filter(|a| a.signed_in).and_then(|a| a.avatar.clone())
    }

    pub fn load_blocks(&mut self, cx: &mut Context<Self>) {
        self.blocks_failed = false;
        let task = online::ask(cx, social::blocks);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                match r {
                    Ok(v) => me.blocks = Some(common::list(&v, "blocks").to_vec()),
                    Err(_) => me.blocks_failed = true,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ---------- what is on ----------

    fn on(&self, key: &str) -> bool {
        self.set.get(key) != Some(&Value::Bool(false))
    }

    /// Who may write on your profile: everyone, friends or off.
    pub fn who(&self) -> &str {
        self.set.get("profile.comments").and_then(Value::as_str).filter(|w| orbiterm_cloud::comments::WHO_VALUES.contains(w)).unwrap_or("everyone")
    }

    pub fn comments_visible(&self) -> bool {
        self.set.get("profile.commentsVisible").and_then(Value::as_str) != Some("nobody")
    }

    pub fn comments_notify(&self) -> bool {
        self.on("notify.profileComments")
    }

    pub fn filter(&self) -> bool {
        self.on("content.filterProfanity")
    }

    pub fn tokens_detail(&self) -> bool {
        self.on("social.tokensDetail")
    }

    pub fn tokens_name(&self) -> bool {
        self.on("social.tokensName")
    }

    pub fn attacks(&self) -> bool {
        self.on("social.attacks")
    }

    pub fn nudges(&self) -> bool {
        self.on("social.nudges")
    }

    /// You have a page on the web.
    pub fn has_page(&self) -> bool {
        self.web.as_ref().is_some_and(|w| !w.path.is_empty())
    }

    pub fn public(&self) -> bool {
        self.web.as_ref().is_none_or(|w| w.profile)
    }

    pub fn badges_shown(&self) -> bool {
        self.web.as_ref().is_none_or(|w| w.badges)
    }

    pub fn when_shown(&self) -> bool {
        self.web.as_ref().is_none_or(|w| w.when)
    }

    pub fn is_blocked(&self, id: &str) -> bool {
        self.blocks.iter().flatten().any(|b| common::s(b, "id") == id)
    }

    // ---------- changing them ----------

    fn value(&self, key: &str) -> Value {
        match (key, &self.web) {
            ("public.profile", Some(w)) => json!(w.profile),
            ("public.badges", Some(w)) => json!(w.badges),
            ("public.when", Some(w)) => json!(w.when),
            ("public.noticeSeen", Some(w)) => json!(w.notice_seen),
            _ => self.set.get(key).cloned().unwrap_or(Value::Null),
        }
    }

    /// Saves some of them: shown at once, and only these go back when the server refuses (one made since keeps its own
    /// value). `done` says it, `failed` is the text for a refusal.
    fn save(&mut self, set: Vec<(&'static str, Value)>, done: Option<String>, failed: impl Fn(&str) -> String + 'static, cx: &mut Context<Self>) {
        let before: Vec<(&str, Value, Value)> = set.iter().map(|(k, v)| (*k, self.value(k), v.clone())).collect();
        let set: Map<String, Value> = set.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        self.take(&set);
        cx.notify();
        let body = json!({ "set": set });
        let task = online::ask(cx, move |c: &Client| c.put::<Value>("v1/settings", &body));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                match r {
                    Ok(v) => {
                        if let Some(w) = v.get("web").filter(|w| w.is_object()) {
                            me.web = Some(Web::from(w));
                        }
                        if before.iter().any(|(k, ..)| matches!(*k, "profile.comments" | "profile.commentsVisible")) {
                            me.rules += 1;
                        }
                        // What the board shows of you, and names as its models.
                        if before.iter().any(|(k, ..)| matches!(*k, "social.tokensDetail" | "social.tokensName")) {
                            crate::leaderboard::forget(cx);
                        }
                        // The notifications' words come masked, or not, by this switch.
                        if before.iter().any(|(k, ..)| *k == "content.filterProfanity")
                            && let Some(m) = orbiterm_ui_community::inbox::Model::existing(cx)
                        {
                            m.update(cx, |m, cx| m.load_notes(cx));
                        }
                        if let Some(text) = done {
                            layer::toast(text, cx);
                        }
                    }
                    Err(e) => {
                        let back = before.into_iter().filter(|(k, _, sent)| me.value(k) == *sent).map(|(k, was, _)| (k.to_owned(), was)).collect();
                        me.take(&back);
                        layer::toast_error(failed(&e.code), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn web_failed(code: &str) -> String {
        t(if code == "offline" { "settings.wp.failOffline" } else { "settings.wp.failRetry" })
    }

    /// Your whole page: public, or for friends only. `answered`: from the one-time note, which goes with it.
    pub fn set_public(&mut self, on: bool, answered: bool, cx: &mut Context<Self>) {
        let mut set = vec![("public.profile", json!(on))];
        if answered {
            set.push(("public.noticeSeen", json!(true)));
        }
        self.save_web(set, Some(t(if on { "settings.wp.shown" } else { "settings.wp.hidden" })), cx);
    }

    pub fn notice_answered(&mut self, cx: &mut Context<Self>) {
        self.save_web(vec![("public.noticeSeen", json!(true))], None, cx);
    }

    pub fn set_badges_shown(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_web(vec![("public.badges", json!(on))], Some(t(if on { "settings.wp.badgesOn" } else { "settings.wp.badgesOff" })), cx);
    }

    pub fn set_when_shown(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_web(vec![("public.when", json!(on))], Some(t(if on { "settings.wp.whenOn" } else { "settings.wp.whenOff" })), cx);
    }

    fn save_web(&mut self, set: Vec<(&'static str, Value)>, done: Option<String>, cx: &mut Context<Self>) {
        if self.web.is_some() {
            self.save(set, done, Self::web_failed, cx);
        }
    }

    /// Which AI and model your tokens went to, for others. `page`: from the button on your profile, which has words of its own.
    pub fn set_tokens_detail(&mut self, on: bool, page: bool, cx: &mut Context<Self>) {
        let (yes, no) = if page { ("settings.wp.toolsOn", "settings.wp.toolsOff") } else { ("cloud.tokens.detailOn", "cloud.tokens.detailOff") };
        self.save(vec![("social.tokensDetail", json!(on))], Some(t(if on { yes } else { no })), if page { Self::web_failed } else { common::error_text }, cx);
    }

    pub fn set_tokens_name(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save(vec![("social.tokensName", json!(on))], Some(t(if on { "cloud.tokens.nameOn" } else { "cloud.tokens.nameOff" })), common::error_text, cx);
    }

    pub fn set_attacks(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save(vec![("social.attacks", json!(on))], Some(t(if on { "attack.setting.on" } else { "attack.setting.off" })), |code| t(if code == "offline" { "common.error.offline" } else { "attack.setting.failed" }), cx);
    }

    pub fn set_nudges(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save(
            vec![("social.nudges", json!(on))],
            Some(t(if on { "settings.toast.ndgOn" } else { "settings.toast.ndgOff" })),
            |code| t(if code == "offline" { "settings.toast.offline" } else { "settings.toast.failed" }),
            cx,
        );
    }

    /// One of the comments' settings: `profile.comments` (a word), or the three switches.
    pub fn set_comments(&mut self, key: &'static str, value: Value, cx: &mut Context<Self>) {
        let value = if key == "profile.commentsVisible" { json!(if value == Value::Bool(false) { "nobody" } else { "everyone" }) } else { value };
        self.save(vec![(key, value)], None, |_| t("settings.toast.cmtFailed"), cx);
    }

    /// Blocks a person or takes the block off.
    pub fn set_blocked(&mut self, person: &Value, on: bool, cx: &mut Context<Self>) {
        let (id, name, person) = (common::s(person, "id"), common::s(person, "name"), person.clone());
        let task = {
            let id = id.clone();
            online::ask(cx, move |c| if on { social::block(c, &id) } else { social::unblock(c, &id) })
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                if r.is_err() {
                    layer::toast_error(t("comments.toast.blockFailed"), cx);
                    return;
                }
                let list = me.blocks.get_or_insert_default();
                list.retain(|b| common::s(b, "id") != id);
                if on {
                    list.insert(0, person);
                }
                layer::toast(tp(if on { "comments.toast.blocked" } else { "comments.toast.unblocked" }, &[("name", &name)]), cx);
                cx.notify();
            });
        })
        .detach();
    }
}

/// Whether others see your hours (`xp.show`) and whether you stand on the board under your name (`xp.board`).
pub fn hours_shown(cx: &App) -> bool {
    Online::global(cx).and_then(|o| o.read(cx).state.xp.as_ref().map(|x| x.show)).unwrap_or(true)
}

pub fn listed(cx: &App) -> bool {
    Online::global(cx).and_then(|o| o.read(cx).state.xp.as_ref().and_then(|x| x.board)).unwrap_or(true)
}

pub fn set_hours_shown(on: bool, cx: &mut App) {
    let task = online::ask(cx, move |c| leaderboard::set_activity_shown(c, on));
    xp_switch(task, t(if on { "cloud.activity.on" } else { "cloud.activity.off" }), move |x| x.show = on, cx);
}

pub fn set_listed(on: bool, cx: &mut App) {
    let task = online::ask(cx, move |c| leaderboard::set_listed(c, on));
    let change = move |x: &mut orbiterm_cloud::xp::Xp| x.board = Some(on);
    xp_switch(task, t(if on { "leaderboard.nameOn" } else { "leaderboard.nameOff" }), change, cx);
}

fn xp_switch(task: Task<orbiterm_cloud::client::ApiResult<Value>>, done: String, change: impl FnOnce(&mut orbiterm_cloud::xp::Xp) + 'static, cx: &mut App) {
    cx.spawn(async move |cx| {
        let r = task.await;
        cx.update(|cx| match r {
            Ok(_) => {
                if let Some(o) = Online::global(cx) {
                    o.read(cx).cloud.change_xp(change);
                }
                crate::leaderboard::forget(cx);
                layer::toast(done, cx);
            }
            Err(e) => layer::toast_error(common::error_text(&e.code), cx),
        });
    })
    .detach();
}
