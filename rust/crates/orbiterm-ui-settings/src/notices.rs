//! The two notices kept with the account (Settings > General): the announcements, and the card that says who fired at you. One of it
//! for the program: read when Settings first shows them, then kept current by the live line.

// The server's error type is big; the calls that return it run on a background thread, seldom.
#![allow(clippy::result_large_err)]

use crate::Changed;
use gpui::*;
use orbiterm_base::t;
use orbiterm_cloud::client::{ApiError, ApiResult, Client};
use orbiterm_cloud::cloud::Link;
use orbiterm_ui::layer;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub const FEED: &str = "social.feed";
pub const HIT: &str = "social.hitCard";

/// The account and whether the server answers: another account has its own switches.
type Seen = (Option<bool>, Option<i64>, bool);

#[derive(Default)]
pub struct Notices {
    /// What the account keeps, on until turned off. None until the server said it (offline, no account yet).
    on: Option<HashMap<&'static str, bool>>,
    /// Being saved, with what was chosen meanwhile: that goes after it, so two clicks can't arrive the wrong way round.
    saving: HashMap<&'static str, Option<bool>>,
    /// Settings showed them: only then the server is asked.
    asked: bool,
    loading: bool,
    /// What is being read is old already: read once more.
    again: bool,
    /// Raised with the account: an answer to the one before it is dropped.
    account: u32,
    seen: Seen,
    _online: Option<Subscription>,
}

struct Handle(Entity<Notices>);
impl Global for Handle {}

/// The one of the program.
pub fn notices(cx: &mut App) -> Entity<Notices> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let e = cx.new(|cx| {
        let online = Online::global(cx);
        let seen = online.as_ref().map(|o| look(o, cx)).unwrap_or_default();
        let line = online.map(|o| {
            cx.subscribe(&o, |me: &mut Notices, o, event: &OnlineEvent, cx| match event {
                OnlineEvent::State => me.moved(look(&o, cx), cx),
                OnlineEvent::Live(v) => me.live(v, cx),
                _ => {}
            })
        });
        Notices { seen, _online: line, ..Default::default() }
    });
    cx.set_global(Handle(e.clone()));
    e
}

fn look(online: &Entity<Online>, cx: &App) -> Seen {
    let s = &online.read(cx).state;
    (s.registered, s.tag, s.link == Link::Online)
}

fn failed(key: &str, e: &ApiError) -> String {
    match (key, e.is_offline()) {
        (FEED, true) => t("common.error.offline"),
        (FEED, false) => e.message(),
        (_, true) => t("settings.toast.offline"),
        _ => t("settings.toast.failed"),
    }
}

fn done(key: &str, on: bool) -> String {
    t(match (key, on) {
        (FEED, true) => "community.feed.on",
        (FEED, false) => "community.feed.off",
        (_, true) => "settings.toast.hitOn",
        _ => "settings.toast.hitOff",
    })
}

impl Notices {
    /// The server said what they are: only then they can be changed.
    pub fn known(&self) -> bool {
        self.on.is_some()
    }

    pub fn on(&self, key: &str) -> bool {
        self.on.as_ref().and_then(|on| on.get(key)).copied().unwrap_or(true)
    }

    fn take(&mut self, set: &Map<String, Value>) {
        let Some(on) = self.on.as_mut() else { return };
        for key in [FEED, HIT] {
            if let Some(v) = set.get(key) {
                on.insert(key, *v != Value::Bool(false));
            }
        }
    }

    /// Reads them from the account, once; `force` again.
    pub fn load(&mut self, force: bool, cx: &mut Context<Self>) {
        self.asked = true;
        if self.loading {
            self.again |= force;
            return;
        }
        if !force && self.on.is_some() {
            return;
        }
        self.loading = true;
        let account = self.account;
        let task = online::ask(cx, |c| c.get::<Value>("v1/settings"));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                me.loading = false;
                if let Ok(v) = r
                    && account == me.account
                    && !me.again
                {
                    // One on its way to the server is newer than what was read.
                    let newer = me.saving.keys().map(|k| (*k, me.on(k))).collect::<Vec<_>>();
                    me.on = Some(HashMap::new());
                    me.take(v.get("settings").and_then(Value::as_object).unwrap_or(&Map::new()));
                    me.on.get_or_insert_default().extend(newer);
                    cx.notify();
                }
                if std::mem::take(&mut me.again) {
                    me.load(true, cx);
                }
            });
        })
        .detach();
    }

    /// Another account, or the server answers again.
    fn moved(&mut self, now: Seen, cx: &mut Context<Self>) {
        let was = std::mem::replace(&mut self.seen, now);
        if (was.0, was.1) != (now.0, now.1) {
            self.account += 1;
            self.on = None;
            self.saving.clear();
            cx.notify();
        } else if !now.2 || was.2 || self.on.is_some() {
            return;
        }
        if self.asked {
            self.load(true, cx);
        }
    }

    fn live(&mut self, v: &Value, cx: &mut Context<Self>) {
        match v.get("type").and_then(Value::as_str) {
            Some("settings") => {
                if let Some(set) = v.get("set").and_then(Value::as_object) {
                    self.again |= self.loading;
                    self.take(set);
                    cx.notify();
                }
            }
            // The line is back, or the account joined another: something may have changed meanwhile.
            Some("hello" | "account") if self.asked => self.load(true, cx),
            _ => {}
        }
    }

    /// Turns one on or off: shown at once, and back when the server refuses.
    pub fn choose(&mut self, key: &'static str, on: bool, cx: &mut Context<Self>) {
        let Some(all) = self.on.as_mut() else { return };
        if all.insert(key, on).unwrap_or(true) == on {
            return;
        }
        cx.notify();
        match self.saving.get_mut(key) {
            Some(next) => *next = Some(on),
            None => self.save(key, on, cx),
        }
    }

    fn save(&mut self, key: &'static str, on: bool, cx: &mut Context<Self>) {
        self.saving.insert(key, None);
        let account = self.account;
        let body = json!({ "set": { key: on } });
        let task = online::ask(cx, move |c: &Client| c.put::<Value>("v1/settings", &body));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                if account == me.account {
                    me.saved(key, on, r, cx);
                }
            });
        })
        .detach();
    }

    fn saved(&mut self, key: &'static str, on: bool, r: ApiResult<Value>, cx: &mut Context<Self>) {
        let next = self.saving.remove(key).flatten().filter(|next| *next != on);
        self.again |= self.loading;
        match r {
            Ok(_) => {
                crate::changed(Changed::Pref(key), cx);
                if let Some(next) = next {
                    return self.save(key, next, cx);
                }
                layer::toast(done(key, on), cx);
                // Another computer changed it at the same moment: the server knows whose came last.
                if self.on(key) != on {
                    self.load(true, cx);
                }
            }
            Err(e) => {
                if let Some(all) = self.on.as_mut() {
                    all.insert(key, !on);
                }
                // Turned back meanwhile: it is as the user wants it.
                if next.is_none() {
                    layer::toast_error(failed(key, &e), cx);
                }
                cx.notify();
            }
        }
    }
}
