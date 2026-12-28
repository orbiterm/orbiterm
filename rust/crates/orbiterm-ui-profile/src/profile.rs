//! The profile page: yours and anybody's (profile.js, profile.css, web-privacy.js). The identity card on the left, the hours,
//! the GitHub calendar, the badges, the tokens and the signatures on the right; "Edit profile" opens a panel beside it.

use crate::common::{self, b, int, opt, s, sans, u};
use crate::edit::{self, Edit, EditEvent, Who};
use crate::stats;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, now_ms, t, tp};
use orbiterm_cloud::account::{self, AccountInfo};
use orbiterm_cloud::{profile as api, social, xp};
use orbiterm_ui::controls::{Look, button, off};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, ca, fmt, hair, icon, icons, layer, line, menu, mono};
use orbiterm_ui_community::moderation::{Console, Mode, is_admin, mode_switch};
use serde_json::Value;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How the profile was opened: where Back goes and the list to step through (the leaderboard's rows).
#[derive(Clone, Default)]
pub struct Opts {
    /// "board", "friends", "dash"…: the label of the Back button (`profile.back.<from>`).
    pub from: Option<String>,
    /// The people of the list it came from, in order: `{ id, name, anon… }`.
    pub list: Vec<Value>,
    /// What the row it was opened from knew: shown until the answer comes.
    pub seed: Option<Value>,
    /// Open "Edit profile" at once (yours).
    pub edit: bool,
}

/// A person's page in a tab (`"me"` for yours).
pub fn open(id: &str, window: &mut Window, cx: &mut App) {
    open_with(id, Opts::default(), window, cx);
}

pub fn open_with(id: &str, opts: Opts, window: &mut Window, cx: &mut App) {
    let id = normalize_id(id, cx);
    let key = format!("profile:{id}");
    let (edit, id2) = (opts.edit, id.clone());
    pages::show(key, window, cx, move |window, cx| cx.new(|cx| ProfilePage::new(id2, opts, window, cx)));
    if edit && id == "me" {
        // The tab may have been open already.
        pages::frame(cx).map(|f| f.front_page(cx));
    }
}

fn normalize_id(id: &str, cx: &App) -> String {
    let own = Online::global(cx).and_then(|o| o.read(cx).state.xp.as_ref().map(|_| ()));
    let _ = own;
    if id.is_empty() { "me".into() } else { id.to_owned() }
}

type MessageFn = Rc<dyn Fn(&str, &mut Window, &mut App)>;
struct MessageHandler(MessageFn);
impl Global for MessageHandler {}

/// What "Message" does: the app opens the conversation with this person (by id).
pub fn on_message(handler: impl Fn(&str, &mut Window, &mut App) + 'static, cx: &mut App) {
    cx.set_global(MessageHandler(Rc::new(handler)));
}

struct OwnMascot(Option<i64>);
impl Global for OwnMascot {}

/// Viktoria on this computer: `Some(-1)` off, `Some(0..=3)` her mischief level, `None` not known (the server's copy shows).
pub fn set_own_mascot(level: Option<i64>, cx: &mut App) {
    cx.set_global(OwnMascot(level));
}

type CallFn = Rc<dyn Fn(&str, &mut Window, &mut App)>;
struct AttackHandler(CallFn);
impl Global for AttackHandler {}

/// What "Attack" does on a friend's page: the app starts the attack (the button is hidden while none is registered).
pub fn on_attack(handler: impl Fn(&str, &mut Window, &mut App) + 'static, cx: &mut App) {
    cx.set_global(AttackHandler(Rc::new(handler)));
}

struct Loaded {
    /// The social answer for an admin looking at somebody (holds `adminView`).
    admin: Option<Value>,
    profile: Result<Value, String>,
    account: Option<AccountInfo>,
    web: Option<Value>,
    tools: Option<bool>,
}

pub struct ProfilePage {
    id: String,
    opts: Opts,
    data: Option<Value>,
    failed: bool,
    loading: bool,
    loaded_at: Option<Instant>,
    account: Option<AccountInfo>,
    /// `GET v1/settings`: `web` (what is public) and the AI-tools switch.
    web: Option<Value>,
    tools_on: bool,
    /// An action in flight (add friend, accept).
    busy: bool,
    how_open: bool,
    zoom: bool,
    narrow: bool,
    width: Pixels,
    edit: Option<(Entity<Edit>, Subscription)>,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    children: Children,
    /// An admin's view of somebody: the answer waits here until `render` has a window to make the console with.
    admin_prof: Option<Value>,
    /// Your own signatures box already asks with your real id (the page opens as "me").
    own_comments_id: bool,
    admin_mode: Option<Entity<Mode>>,
    console: Option<Entity<Console>>,
    _subs: Vec<Subscription>,
}

impl ProfilePage {
    pub fn new(id: String, opts: Opts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subs = Vec::new();
        if let Some(o) = Online::global(cx) {
            subs.push(cx.subscribe(&o, |_, _, ev: &OnlineEvent, cx| {
                if matches!(ev, OnlineEvent::State) {
                    cx.notify();
                }
            }));
        }
        let children = Children::new(&id, window, cx);
        let mut this = ProfilePage {
            id,
            opts,
            data: None,
            failed: false,
            loading: false,
            loaded_at: None,
            account: None,
            web: None,
            tools_on: true,
            busy: false,
            how_open: false,
            zoom: false,
            narrow: false,
            width: px(1200.0),
            edit: None,
            menu: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            children,
            admin_prof: None,
            own_comments_id: false,
            admin_mode: None,
            console: None,
            _subs: subs,
        };
        this.load(cx);
        if this.opts.edit && this.is_self() {
            this.start_edit(window, cx);
        }
        this
    }

    /// For a picture of the page without a server: the answer a profile call would give.
    pub fn with_data(id: &str, data: Value, account: Option<AccountInfo>, web: Option<Value>, opts: Opts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let children = Children::new(id, window, cx);
        let mut this = ProfilePage {
            id: id.to_owned(),
            opts,
            data: None,
            failed: false,
            loading: false,
            loaded_at: Some(Instant::now()),
            account,
            web,
            tools_on: true,
            busy: false,
            how_open: false,
            zoom: false,
            narrow: false,
            width: px(1200.0),
            edit: None,
            menu: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            children,
            admin_prof: None,
            own_comments_id: false,
            admin_mode: None,
            console: None,
            _subs: Vec::new(),
        };
        this.set_data(data, cx);
        this
    }

    /// What a picture of the page does: opens one of its states. `what`: edit, crop, discard, how, zoom, menu, nick.
    pub fn demo(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "edit" => self.start_edit(window, cx),
            "crop" | "discard" | "small" => {
                self.start_edit(window, cx);
                if let Some((e, _)) = &self.edit {
                    e.update(cx, |e, cx| e.demo(what, window, cx));
                }
            }
            "how" => self.how_open = true,
            "loading" => {
                self.data = None;
                self.failed = false;
            }
            "failed" => {
                self.data = None;
                self.failed = true;
            }
            "zoom" => self.zoom = true,
            "menu" => self.more_menu(point(px(900.0), px(120.0)), window, cx),
            "nick" => self.ask_nick(self.id.clone(), None, window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn is_self(&self) -> bool {
        self.id == "me"
    }

    fn key(&self) -> String {
        format!("profile:{}", self.id)
    }

    // ---------- loading ----------

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        let id = self.id.clone();
        let is_self = self.is_self();
        let ask = online::ask(cx, move |client| {
            let profile = api::screen(client, &id).map_err(|e| e.code);
            let (account, web) = if is_self {
                (account::get(client).ok(), client.get::<Value>("v1/settings").ok())
            } else {
                (None, None)
            };
            let tools = web.as_ref().and_then(|w| w.get("settings")).and_then(|s| s.get("social.tokensDetail")).and_then(Value::as_bool);
            let admin = if is_self {
                None
            } else {
                orbiterm_cloud::social::snapshot(client).ok().filter(is_admin).and_then(|_| api::of(client, &id).ok())
            };
            Ok(Loaded { admin, profile, account, web: web.and_then(|w| w.get("web").cloned()), tools })
        });
        cx.spawn(async move |this, cx| {
            let loaded = ask.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.loaded_at = Some(Instant::now());
                match loaded {
                    Ok(l) => {
                        if l.account.is_some() {
                            this.account = l.account.clone();
                            if let Some((edit, _)) = &this.edit {
                                edit.update(cx, |e, cx| e.set_account(l.account, cx));
                            }
                        }
                        if l.web.is_some() {
                            this.web = l.web;
                        }
                        this.tools_on = l.tools.unwrap_or(this.tools_on);
                        if l.admin.is_some() {
                            this.admin_prof = l.admin;
                        }
                        match l.profile {
                            Ok(v) => {
                                this.failed = false;
                                this.set_data(v, cx);
                            }
                            Err(_) => {
                                this.failed = true;
                                cx.notify();
                            }
                        }
                    }
                    Err(_) => {
                        this.failed = true;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn set_data(&mut self, v: Value, cx: &mut Context<Self>) {
        self.children.ingest(&self.id, &v, self.is_self(), cx);
        self.data = Some(v);
        cx.notify();
    }

    fn refresh_if_old(&mut self, cx: &mut Context<Self>) {
        if self.loaded_at.is_some_and(|at| at.elapsed() > Duration::from_secs(300)) {
            self.load(cx);
        }
    }

    // ---------- what the page knows about the person ----------

    fn prof(&self) -> Option<&Value> {
        self.data.as_ref()
    }

    fn seed(&self) -> Option<&Value> {
        self.opts.seed.as_ref()
    }

    fn own_xp(&self, cx: &App) -> Option<xp::Xp> {
        Online::global(cx).and_then(|o| o.read(cx).state.xp.clone())
    }

    fn relation(&self) -> String {
        if self.is_self() {
            return "self".into();
        }
        self.prof().and_then(|p| opt(p, "relation")).unwrap_or_else(|| if self.seed().is_some_and(|s| b(s, "friend")) { "friend".into() } else { "none".into() })
    }

    fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() || !self.is_self() {
            return;
        }
        let who = self.who(cx);
        let account = self.account.clone();
        let edit = cx.new(|cx| Edit::new(who, account, window, cx));
        let sub = cx.subscribe_in(&edit, window, |this, _, ev: &EditEvent, window, cx| match ev {
            EditEvent::Closed => {
                this.edit = None;
                window.focus(&this.focus, cx);
                cx.notify();
            }
            EditEvent::Draft => cx.notify(),
            EditEvent::Saved => {
                this.load(cx);
            }
        });
        let f = edit.focus_handle(cx);
        window.focus(&f, cx);
        self.edit = Some((edit, sub));
        cx.notify();
    }

    fn who(&self, cx: &App) -> Who {
        let level = self.level(cx);
        let name = self.name(cx);
        let tag = self.tag(cx);
        Who { name, tag: if tag != 0 { common::tag(tag) } else { String::new() }, rc: common::rank_color(level) }
    }

    fn name(&self, cx: &App) -> String {
        let own = Online::global(cx).and_then(|o| o.read(cx).state.hacker_name.clone());
        let found = if self.is_self() { self.prof().and_then(|p| opt(p, "name")).or(own).or_else(|| self.account.as_ref().and_then(|a| a.name.clone())) } else { self.prof().and_then(|p| opt(p, "name")).or_else(|| self.seed().and_then(|s| opt(s, "name"))) };
        found.unwrap_or_else(|| t("profile.defaultName"))
    }

    fn tag(&self, cx: &App) -> i64 {
        let own = Online::global(cx).and_then(|o| o.read(cx).state.tag);
        let found = self.prof().map(|p| int(p, "tag")).filter(|t| *t != 0).or_else(|| self.seed().map(|s| int(s, "tag")).filter(|t| *t != 0));
        found.or(if self.is_self() { own } else { None }).unwrap_or(0)
    }

    fn level(&self, cx: &App) -> i64 {
        if self.is_self()
            && let Some(x) = self.own_xp(cx)
        {
            return x.level.max(1);
        }
        self.prof().map(|p| int(p, "level")).filter(|l| *l > 0).or_else(|| self.seed().map(|s| int(s, "level")).filter(|l| *l > 0)).unwrap_or(1)
    }

    fn visible_hours(&self) -> bool {
        self.is_self() || self.prof().is_some_and(|p| !b(p, "hidden")) || (self.prof().is_none() && self.relation() == "friend")
    }

    fn hidden(&self) -> bool {
        !self.is_self() && self.prof().map(|p| b(p, "hidden")).unwrap_or(self.relation() != "friend")
    }

    // ---------- actions ----------

    fn act_friend(&mut self, accept: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let id = self.id.clone();
        let handle = {
            let (name, tag) = (self.name(cx), self.tag(cx));
            xp::handle(&name, tag)
        };
        let ask = online::ask(cx, move |client| if accept { social::accept(client, &id) } else { social::request_friend(client, &handle) });
        let shown = {
            let (name, tag) = (self.name(cx), self.tag(cx));
            xp::handle(&name, tag)
        };
        cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match r {
                    Ok(v) => {
                        let friend = b(&v, "friend");
                        if let Some(Value::Object(m)) = this.data.as_mut() {
                            m.insert("relation".into(), Value::String(if friend { "friend" } else { "requested" }.into()));
                        }
                        layer::toast(tp(if friend { "profile.toast.friends" } else { "profile.toast.requested" }, &[("name", &shown)]), cx);
                        this.load(cx);
                    }
                    Err(e) if matches!(e.code.as_str(), "already_requested" | "already_friends") => this.load(cx),
                    Err(e) => layer::toast_error(common::error_text(&e.code), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn more_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let id = self.id.clone();
        let friend = self.relation() == "friend";
        let name = self.name(cx);
        let nick = self.prof().and_then(|p| opt(p, "nick"));
        let mut items = Vec::new();
        if friend {
            let (th, idn, nk) = (this.clone(), id.clone(), nick.clone());
            items.push(menu::Item::new(t(if nick.is_some() { "profile.menu.changeNick" } else { "profile.menu.setNick" }), move |window, cx| {
                let (th, idn, nk) = (th.clone(), idn.clone(), nk.clone());
                let _ = th.update(cx, |p, cx| p.ask_nick(idn, nk, window, cx));
            }));
            let (th, idn) = (this.clone(), id.clone());
            items.push(menu::Item::danger(t("profile.menu.remove"), move |_, cx| {
                let ask = online::ask(cx, {
                    let idn = idn.clone();
                    move |c| social::remove_friend(c, &idn)
                });
                let th = th.clone();
                cx.spawn(async move |cx| {
                    let r = ask.await;
                    let _ = th.update(cx, |p, cx| match r {
                        Ok(_) => {
                            if let Some(Value::Object(m)) = p.data.as_mut() {
                                m.insert("relation".into(), Value::String("none".into()));
                            }
                            p.load(cx);
                            cx.notify();
                        }
                        Err(_) => layer::toast(t("profile.toast.removeFailed"), cx),
                    });
                })
                .detach();
            }));
        }
        let (th, idn) = (this, id);
        items.push(menu::Item::danger(tp("comments.block", &[("name", &name)]), move |_, cx| {
            let ask = online::ask(cx, {
                let idn = idn.clone();
                move |c| social::block(c, &idn)
            });
            let th = th.clone();
            cx.spawn(async move |cx| {
                let r = ask.await;
                let _ = th.update(cx, |_, cx| if let Err(e) = r { layer::toast_error(common::error_text(&e.code), cx) });
            })
            .detach();
        }));
        let m = menu::Menu::open(items, at, window, cx);
        let gone = cx.subscribe(&m, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((m, gone));
        cx.notify();
    }

    /// A nickname asked for in a question over the page (a field in a menu has no place here).
    fn ask_nick(&mut self, id: String, current: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name(cx);
        let field = cx.new(|cx| gpui_base::input::InputState::new(window, cx).default_value(current.unwrap_or_default()).placeholder(tp("profile.nick.placeholder", &[("name", &name)])));
        let sheet = cx.new(|cx| NickSheet { field, id, name, focus: cx.focus_handle() });
        cx.subscribe_in(&sheet, window, |_, _, ev: &NickDone, window, cx| {
            layer::close_sheet(window, cx);
            if let NickDone::Set(id, nick) = ev {
                let (id, nick) = (id.clone(), nick.clone());
                let ask = online::ask(cx, move |c| social::set_nickname(c, &id, &nick));
                cx.spawn(async move |this, cx| {
                    let _ = ask.await;
                    let _ = this.update(cx, |this, cx| this.load(cx));
                })
                .detach();
            }
        })
        .detach();
        self.menu = None;
        layer::sheet(sheet, window, cx);
    }

    fn message(&self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id.clone();
        if let Some(h) = cx.try_global::<MessageHandler>().map(|h| h.0.clone()) {
            h(&id, window, cx);
        }
    }

    fn step(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let seed = self.opts.list.iter().find(|x| s(x, "id") == id).cloned();
        self.opts.seed = seed;
        self.id = id;
        self.data = None;
        self.failed = false;
        self.loading = false;
        self.children = Children::new(&self.id, window, cx);
        self.load(cx);
        cx.notify();
    }

    // ---------- the public page's switches (web-privacy.js) ----------

    fn pub_on(&self) -> bool {
        self.web.as_ref().map(|w| w.get("profile").and_then(Value::as_bool) != Some(false)).unwrap_or(true)
    }

    fn badges_public(&self) -> bool {
        self.web.as_ref().map(|w| w.get("badges").and_then(Value::as_bool) != Some(false)).unwrap_or(true)
    }

    fn hours_on(&self, cx: &App) -> bool {
        self.own_xp(cx).map(|x| x.show).unwrap_or(true)
    }

    fn put_setting(&mut self, key: &'static str, on: bool, ok: String, cx: &mut Context<Self>) {
        let prev = self.web.clone();
        if let Some(Value::Object(m)) = self.web.as_mut() {
            m.insert(key.into(), Value::Bool(on));
        }
        cx.notify();
        let ask = online::ask(cx, move |c| c.put::<Value>("v1/settings", &serde_json::json!({ "set": { format!("public.{key}"): on } })));
        cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |this, cx| match r {
                Ok(v) => {
                    if let Some(w) = v.get("web") {
                        this.web = Some(w.clone());
                    }
                    layer::toast(ok, cx);
                    cx.notify();
                }
                Err(e) => {
                    this.web = prev;
                    layer::toast(t(if e.is_offline() { "settings.wp.failOffline" } else { "settings.wp.failRetry" }), cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn toggle_part(&mut self, part: &str, cx: &mut Context<Self>) {
        match part {
            "badges" => {
                let on = !self.badges_public();
                self.put_setting("badges", on, t(if on { "settings.wp.badgesOn" } else { "settings.wp.badgesOff" }), cx);
            }
            "hours" => {
                let on = !self.hours_on(cx);
                let ask = online::ask(cx, move |c| orbiterm_cloud::leaderboard::set_activity_shown(c, on));
                cx.spawn(async move |this, cx| {
                    let r = ask.await;
                    let _ = this.update(cx, |_, cx| match r {
                        Ok(_) => layer::toast(t(if on { "settings.wp.hoursOn" } else { "settings.wp.hoursOff" }), cx),
                        Err(_) => layer::toast(t("settings.wp.failRetry"), cx),
                    });
                })
                .detach();
            }
            _ => {
                let on = !self.tools_on;
                self.tools_on = on;
                cx.notify();
                let ask = online::ask(cx, move |c| c.put::<Value>("v1/settings", &serde_json::json!({ "set": { "social.tokensDetail": on } })));
                cx.spawn(async move |this, cx| {
                    let r = ask.await;
                    let _ = this.update(cx, |this, cx| match r {
                        Ok(_) => layer::toast(t(if on { "settings.wp.toolsOn" } else { "settings.wp.toolsOff" }), cx),
                        Err(_) => {
                            this.tools_on = !on;
                            layer::toast(t("settings.wp.failRetry"), cx);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
    }

    fn page_url(&self) -> Option<String> {
        self.web.as_ref().and_then(|w| opt(w, "path")).map(|p| format!("https://orbiterm.dev{p}"))
    }
}

// ---------- the nickname question ----------

enum NickDone {
    Set(String, String),
    Cancel,
}

struct NickSheet {
    field: Entity<gpui_base::input::InputState>,
    id: String,
    name: String,
    focus: FocusHandle,
}

impl EventEmitter<NickDone> for NickSheet {}

impl Focusable for NickSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for NickSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.field.read(cx).value().to_string();
        let (id, f) = (self.id.clone(), self.field.clone());
        let _ = &self.name;
        layer::frame(t("profile.menu.setNick"), 24.0)
            .child(orbiterm_ui::field(gpui_base::input::Input::new(&self.field)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(u(8.0))
                    .when(!current.is_empty(), |d| {
                        let (id, _f) = (id.clone(), f.clone());
                        d.child(button("nick-clear", t("profile.nick.clear"), Look::Plain).on_click(cx.listener(move |_, _, _, cx| cx.emit(NickDone::Set(id.clone(), String::new())))))
                    })
                    .child(button("nick-cancel", t("common.cancel"), Look::Plain).on_click(cx.listener(|_, _, _, cx| cx.emit(NickDone::Cancel))))
                    .child(button("nick-save", t("common.save"), Look::Main).on_click(cx.listener(move |this, _, _, cx| {
                        let v = this.field.read(cx).value().trim().chars().take(social::NICKNAME_MAX).collect::<String>();
                        cx.emit(NickDone::Set(this.id.clone(), v));
                    }))),
            )
            .on_action(|_: &menu_noop::Noop, _, _| {})
            .when(window.is_window_active(), |d| d)
    }
}

mod menu_noop {
    use gpui::actions;
    actions!(profile_noop, [Noop]);
}

// ---------- the parts other forks draw ----------

/// The parts of the page that are entities of their own: the badges, GitHub's calendar and the signatures.
struct Children {
    showcase: Entity<crate::badges::Showcase>,
    inventory: Entity<crate::badges::Inventory>,
    ghcal: Option<Entity<crate::ghcal::GhCal>>,
    comments: Entity<crate::comments::Comments>,
}

impl Children {
    fn new(id: &str, window: &mut Window, cx: &mut Context<ProfilePage>) -> Self {
        let own = id == "me";
        Children {
            showcase: cx.new(|cx| crate::badges::Showcase::new(id, own, cx)),
            inventory: cx.new(|cx| crate::badges::Inventory::new(id, own, cx)),
            ghcal: None,
            comments: cx.new(|cx| crate::comments::Comments::new(id, own, false, "", window, cx)),
        }
    }

    fn ingest(&mut self, id: &str, v: &Value, own: bool, cx: &mut Context<ProfilePage>) {
        if let Some(bd) = v.get("badges").filter(|b| !b.is_null()) {
            let bd = bd.clone();
            self.showcase.update(cx, |s, cx| s.ingest(bd.clone(), cx));
            self.inventory.update(cx, |s, cx| s.ingest(bd, cx));
        }
        match v.get("github").filter(|g| !g.is_null()) {
            Some(g) => {
                let g = g.clone();
                match &self.ghcal {
                    Some(e) => e.update(cx, |e, cx| e.ingest(g, cx)),
                    None => self.ghcal = Some(cx.new(|cx| crate::ghcal::GhCal::new(id, Some(g), own, cx))),
                }
            }
            None => self.ghcal = None,
        }
    }
}

// ---------- drawing ----------

fn glass() -> Hsla {
    black().opacity(0.28)
}

fn glassbtn(id: &'static str, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(u(6.0))
        .h(u(36.0))
        .px(u(14.0))
        .rounded_full()
        .cursor_pointer()
        .bg(ca("accent", 0.12))
        .border_1()
        .border_color(ca("accent", 0.22))
        .text_color(c("txt2"))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(13.0))
        .whitespace_nowrap()
        .aria_label(label.clone())
        .hover(|s| s.bg(ca("accent", 0.22)).text_color(c("hi")))
        .child(label)
}

fn presence_color(p: &str) -> Hsla {
    match p {
        "online" => c("green"),
        "idle" => c("amber"),
        "dnd" => c("red"),
        _ => c("dim"),
    }
}

fn presence_label(p: &str, afk: bool) -> String {
    if afk && p == "idle" { t("social.presence.afk") } else { t(&format!("social.presence.{p}")) }
}

fn tile(label: String, value: Option<(i64, i64, String)>, scored: impl Fn(i64) -> String) -> Div {
    let gold = value.as_ref().is_some_and(|(pos, _, _)| *pos <= 3);
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(u(2.0))
        .px(u(12.0))
        .py(u(10.0))
        .rounded(u(12.0))
        .border_1()
        .border_color(if gold { c("amber").opacity(0.45) } else { ca("accent", 0.14) })
        .bg(if gold { c("amber").opacity(0.08) } else { glass() })
        .child(stats::label(label))
        .child(match value {
            Some((pos, total, score)) => div()
                .flex()
                .flex_col()
                .child(div().flex().items_baseline().gap(u(4.0)).text_color(if gold { c("amber") } else { c("hi") }).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(20.0)).child(format!("#{pos}")).child(div().text_color(c("txt3")).font_family(sans()).font_weight(FontWeight::MEDIUM).text_size(u(12.0)).child(tp("profile.stand.of", &[("total", &total.to_string())]))))
                .child(div().text_color(c("txt2")).text_size(u(12.0)).child(score)),
            None => div().flex().flex_col().child(div().text_color(c("hi")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(20.0)).child("—")).child(div().text_color(c("txt2")).text_size(u(12.0)).child(t("profile.stand.notRanked"))),
        })
        .when(false, |d| d.child(scored(0)))
}

fn pv_cell(label: String, value: Div, same: Option<String>) -> Div {
    div().flex().flex_col().flex_1().min_w_0().gap(u(3.0)).child(stats::label(label)).child(value).children(same.map(|s| div().text_color(c("txt3")).text_size(u(12.0)).child(s)))
}

impl ProfilePage {
    fn avatar_look(&self, cx: &App) -> (Option<std::sync::Arc<RenderImage>>, Option<String>) {
        if let Some((e, _)) = &self.edit {
            let l = e.read(cx).look();
            return (l.picture, l.avatar_url);
        }
        let url = if self.is_self() {
            self.account.as_ref().filter(|a| a.signed_in).and_then(|a| a.avatar.clone()).or_else(|| self.prof().and_then(|p| opt(p, "avatar")))
        } else {
            self.prof().and_then(|p| opt(p, "avatar")).or_else(|| self.seed().and_then(|s| opt(s, "avatar")))
        };
        (None, url)
    }

    fn links_row(&self, cx: &App) -> Option<Div> {
        let links: Vec<(&'static str, String)> = if let Some((e, _)) = &self.edit {
            e.read(cx).look().links
        } else if self.is_self() {
            let a = self.account.as_ref().filter(|a| a.signed_in);
            edit::SITES.iter().filter_map(|st| a.and_then(|a| a.links.get(st.id)).and_then(Value::as_str).and_then(|u| edit::safe(st.id, u)).map(|u| (st.id, u))).collect()
        } else {
            let l = self.prof().and_then(|p| p.get("links")).or_else(|| self.seed().and_then(|s| s.get("links")));
            edit::SITES.iter().filter_map(|st| l.and_then(|l| l.get(st.id)).and_then(Value::as_str).and_then(|u| edit::safe(st.id, u)).map(|u| (st.id, u))).collect()
        };
        if links.is_empty() {
            return None;
        }
        Some(div().flex().flex_wrap().gap(u(8.0)).children(links.into_iter().map(|(id, url)| {
            let st = edit::site(id).unwrap();
            let text = edit::short_text(id, &url);
            let open = url.clone();
            div()
                .id(SharedString::from(format!("pf-link-{id}")))
                .flex()
                .items_center()
                .gap(u(8.0))
                .h(u(32.0))
                .pl(u(11.0))
                .pr(u(14.0))
                .rounded(u(16.0))
                .border_1()
                .border_color(ca("accent", 0.3))
                .cursor_pointer()
                .text_color(c("txt"))
                .font_weight(FontWeight::MEDIUM)
                .text_size(u(13.0))
                .hover(|d| d.border_color(c("accent")).text_color(c("hi")))
                .aria_label(format!("{}: {text}", st.label))
                .tooltip(orbiterm_ui::tip(url))
                .on_click(move |_, _, cx| cx.open_url(&open))
                .child(icon(st.glyph, 1.2, c("accent-soft")))
                .child(div().max_w(u(200.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(text))
        })))
    }

    fn hero(&mut self, rc: Hsla, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let is_self = self.is_self();
        let relation = self.relation();
        let friend = relation == "friend";
        let hidden = self.hidden();
        let name = self.name(cx);
        let tag = self.tag(cx);
        let level = self.level(cx);
        let rank = xp::rank(level);
        let fire = if !is_self && hidden { 0 } else { self.prof().map(|p| int(p, "fire")).or_else(|| self.seed().map(|s| int(s, "fire"))).unwrap_or(0) };
        let (picture, url) = self.avatar_look(cx);
        let size = if self.narrow { 128.0 } else { 112.0 };
        let pic = {
            let letter = name.trim().chars().next().map(|l| l.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
            let shown = picture.or_else(|| url.as_deref().and_then(|u| orbiterm_ui::pictures::picture(u, 480, cx)));
            let ring = vec![
                BoxShadow { color: c("panel"), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false },
                BoxShadow { color: rc, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(5.0), inset: false },
                BoxShadow { color: rc.opacity(0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(24.0), spread_radius: px(4.0), inset: false },
            ];
            let presence = if is_self { Online::global(cx).map(|_| "online".to_owned()) } else if friend { self.prof().and_then(|p| opt(p, "presence")) } else { None };
            let presence = presence.map(|p| if p == "invisible" && !is_self { "offline".to_owned() } else { p });
            div()
                .id("pp-pic")
                .relative()
                .flex_none()
                .size(u(size))
                .m(u(5.0))
                .rounded(u(2.0))
                .shadow(ring)
                .when(shown.is_some(), |d| d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    this.zoom = true;
                    cx.notify();
                })))
                .aria_label(t("profile.picture"))
                .child(div().size_full().rounded(u(2.0)).overflow_hidden().bg(linear_gradient(135.0, linear_color_stop(rc.opacity(0.6), 0.0), linear_color_stop(rc.opacity(0.2), 1.0))).child(div().absolute().inset_0().flex().items_center().justify_center().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(size * 0.45)).child(letter)).when_some(shown, |d, p| d.child(img(p).absolute().inset_0().size_full().object_fit(ObjectFit::Cover))))
                .when_some(presence, |d, p| d.child(div().id("pp-dot").absolute().right(u(-8.0)).bottom(u(-8.0)).size(u(16.0)).rounded_full().bg(presence_color(&p)).border_2().border_color(c("panel")).tooltip(orbiterm_ui::tip(presence_label(&p, self.prof().is_some_and(|x| b(x, "afk")))))))
        };
        let xp_obj = self.prof().and_then(|p| p.get("xp")).filter(|x| x.is_object()).and_then(|x| serde_json::from_value::<xp::Xp>(x.clone()).ok());
        let own_xp = if is_self { self.own_xp(cx) } else { None };
        let xp_state = own_xp.clone().or(xp_obj);
        let pct = xp_state.as_ref().map(xp::pct).unwrap_or(0.0);
        let total_xp = self.prof().map(|p| int(p, "totalXp")).filter(|x| *x > 0).or_else(|| xp_state.as_ref().map(|x| x.xp)).unwrap_or(0);
        let xp_line = match (&xp_state, is_self) {
            (Some(x), true) => match x.to {
                Some(to) => (format!("{} / {} XP", xp::num(x.xp - x.from), xp::num(to - x.from)), tp("profile.xp.toLevel", &[("xp", &xp::num(to - x.xp)), ("level", &(level + 1).to_string())])),
                None => (format!("{} XP", xp::num(x.xp)), t("profile.xp.top")),
            },
            _ => (tp("profile.xp.pctOfLevel", &[("pct", &pct.round().to_string()), ("level", &level.to_string())]), tp("profile.xp.inAll", &[("xp", &xp::num(total_xp))])),
        };
        let admin = self.prof().map(|p| b(p, "admin")).unwrap_or(false);
        let nick = friend.then(|| self.prof().and_then(|p| opt(p, "nick"))).flatten();

        // The buttons at the top right of the card.
        let acts = if is_self {
            let editing = self.edit.is_some();
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(u(8.0))
                .child(
                    div()
                        .id("pp-edit")
                        .flex()
                        .items_center()
                        .gap(u(8.0))
                        .h(u(32.0))
                        .px(u(14.0))
                        .rounded(u(6.0))
                        .border_1()
                        .cursor_pointer()
                        .whitespace_nowrap()
                        .text_color(c("accent-pale"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(u(13.0))
                        .map(|d| if editing { d.border_color(c("accent")).bg(ca("accent", 0.2)).text_color(c("hi")) } else { d.border_color(ca("accent", 0.5)).bg(ca("accent", 0.1)).hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.2)).text_color(c("hi"))) })
                        .aria_label(t("profile.edit"))
                        .on_click(cx.listener(|this, _, window, cx| this.start_edit(window, cx)))
                        .child(icon(PEN, 1.1, c("accent-pale")))
                        .child(t("profile.edit")),
                )
                .child(
                    div()
                        .id("pp-share")
                        .flex()
                        .items_center()
                        .gap(u(8.0))
                        .h(u(32.0))
                        .px(u(14.0))
                        .rounded(u(6.0))
                        .border_1()
                        .border_color(ca("accent", 0.3))
                        .cursor_pointer()
                        .text_color(c("txt2"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(u(13.0))
                        .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                        .aria_label(t("profile.share"))
                        .on_click(|_, window, cx| crate::sharecard::open(window, cx))
                        .child(t("profile.share")),
                )
        } else {
            let mut col = div().flex().flex_col().items_stretch().gap(u(8.0)).min_w(u(120.0));
            if friend {
                col = col.child(button("pv-msg", t("profile.message"), Look::Main).on_click(cx.listener(|this, _, window, cx| this.message(window, cx))));
                if cx.has_global::<AttackHandler>() {
                    col = col.child(button("pv-attack", format!("🚀 {}", t("attack.fire")), Look::Plain).aria_label(tp("attack.fire.aria", &[("name", &name)])).on_click(cx.listener(|this, _, window, cx| {
                        let id = this.id.clone();
                        if let Some(h) = cx.try_global::<AttackHandler>().map(|h| h.0.clone()) {
                            h(&id, window, cx);
                        }
                    })));
                }
            } else {
                col = col.child(match relation.as_str() {
                    "requested" => div().flex().items_center().justify_center().h(u(36.0)).px(u(14.0)).rounded_full().border_1().border_color(ca("accent", 0.22)).text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD).text_size(u(13.0)).child(t("profile.requestSent")).into_any_element(),
                    "asked" => {
                        let btn = button("pv-accept", t("profile.accept"), Look::Main);
                        if self.busy { off(btn).into_any_element() } else { btn.on_click(cx.listener(|this, _, _, cx| this.act_friend(true, cx))).into_any_element() }
                    }
                    _ => {
                        let btn = button("pv-add", t("profile.addFriend"), Look::Main);
                        if self.busy { off(btn).into_any_element() } else { btn.on_click(cx.listener(|this, _, _, cx| this.act_friend(false, cx))).into_any_element() }
                    }
                });
            }
            col.child(div().flex().justify_end().child(icon_chip("pv-more", t(if friend { "profile.more.label" } else { "profile.more" })).on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                let at = ev.position();
                this.more_menu(at, window, cx)
            }))))
        };

        let who = div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .min_w_0()
            .mt(u(24.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(u(8.0))
                    .min_w_0()
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c("hi")).font_family(sans()).font_weight(FontWeight::BOLD).text_size(u(30.0)).line_height(u(36.0)).child(name.clone()))
                    .child(div().flex_none().text_color(c("txt3")).text_size(u(15.0)).child(common::tag(tag).replace("#0000", ""))),
            )
            .when(admin, |d| d.child(div().flex().items_center().gap(u(8.0)).text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).text_size(u(12.0)).child(div().px(u(6.0)).rounded(u(3.0)).bg(c("accent")).text_color(c("ink")).font_family(mono()).font_weight(FontWeight::BOLD).child("root#")).child(t("social.team"))))
            .children(nick.map(|n| div().text_color(c("txt3")).font_weight(FontWeight::MEDIUM).text_size(u(13.0)).child(stats::rich(&tp("profile.nick.callThem", &[("nick", &n)]), 13.0))))
            .child(div().flex().flex_wrap().gap_x(u(24.0)).text_color(rc).font_family(sans()).font_weight(FontWeight::BOLD).text_size(u(16.0)).line_height(u(20.0)).child(div().whitespace_nowrap().child(rank.name().to_uppercase())).child(div().whitespace_nowrap().child(format!("· {}", tp("profile.levelCaps", &[("level", &level.to_string())])))))
            .child(div().id("pp-xp").mt(u(8.0)).h(u(8.0)).w_full().rounded(u(4.0)).bg(white().opacity(0.07)).child(div().h_full().w(relative((pct / 100.0) as f32)).rounded(u(4.0)).bg(rc)).aria_label(t("profile.xp.bar")))
            .child(div().flex().justify_between().gap(u(16.0)).text_color(c("txt3")).font_family(sans()).text_size(u(13.0)).child(div().child(xp_line.0)).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(xp_line.1)))
            .when(fire > 0, |d| {
                let hot = fire >= 2;
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .self_start()
                        .gap(u(6.0))
                        .mt(u(4.0))
                        .px(u(10.0))
                        .py(u(3.0))
                        .rounded_full()
                        .border_1()
                        .border_color(if hot { rgb(0x78b4ff).into() } else { rgb(0xff8c1e).into_hsla_opacity(0.45) })
                        .bg(if hot { rgb(0x5aa0ff).into_hsla_opacity(0.14) } else { rgb(0xff780a).into_hsla_opacity(0.14) })
                        .text_color(if hot { rgb(0xb9dcff) } else { rgb(0xffb057) })
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(u(12.0))
                        .child(crate::flame::flame(fire, 0.95))
                        .child(t(if hot { "profile.fire.hottest" } else { "profile.fire.today" })),
                )
            });

        // Their place on the board.
        let stand = (!is_self).then(|| {
            let board = self.prof().and_then(|p| p.get("board")).cloned();
            let get = |k: &str| board.as_ref().and_then(|bd| bd.get(k)).filter(|x| x.is_object()).map(|x| (int(x, "pos"), int(x, "total"), int(x, "score")));
            let w = get("week");
            let a = get("all");
            div()
                .flex()
                .gap(u(8.0))
                .mt(u(20.0))
                .child(tile(t("profile.thisWeek"), w.map(|(p, tl, sc)| (p, tl, format!("+{} XP", xp::num(sc)))), |_| String::new()))
                .child(tile(t("profile.allTime"), a.map(|(p, tl, sc)| (p, tl, format!("{} XP", xp::num(sc)))), |_| String::new()))
        });

        let theme = self.prof().and_then(|p| opt(p, "theme")).or_else(|| self.seed().and_then(|s| opt(s, "theme")));
        let theme_cell = theme.and_then(|id| orbiterm_base::themes::all().iter().find(|th| th.spec.id == id).cloned()).map(|th| {
            let same = (!is_self && th.spec.id == orbiterm_base::themes::chosen().spec.id).then(|| t("profile.theme.same"));
            pv_cell(t("profile.theme"), div().text_color(c("hi")).font_family(sans()).font_weight(FontWeight::SEMIBOLD).text_size(u(15.0)).child(th.spec.name.clone()), same)
        });
        // Yours is what the app says (Viktoria off or her level), else the server's copy; theirs is the server's.
        let own_level = cx.try_global::<OwnMascot>().map(|m| m.0);
        let from_server = self.prof().and_then(|p| p.get("mascot")).and_then(Value::as_i64);
        let mascot = if is_self { own_level.flatten().or(from_server) } else { from_server }.filter(|l| (-1..=3).contains(l));
        let same_mascot = !is_self && mascot.is_some() && mascot == own_level.flatten();
        let mascot_cell = mascot.map(|lv| {
            let value = if lv < 0 {
                div().text_color(c("txt2")).font_family(sans()).text_size(u(15.0)).child(t("common.off"))
            } else {
                let name = t(&format!("profile.mischief.{lv}"));
                div().flex().items_center().gap(u(8.0)).child(div().text_color(c("hi")).font_family(sans()).font_weight(FontWeight::SEMIBOLD).text_size(u(15.0)).child(name)).child(div().flex().gap(u(4.0)).children((0..4).map(|i| div().size(u(8.0)).rounded_full().border_1().border_color(ca("accent", 0.42)).bg(if i <= lv { c("accent-soft") } else { ca("accent", 0.14) }))))
            };
            let tip = if lv < 0 { t("profile.viktoria.off") } else { tp("profile.viktoria.mischief", &[("name", &t(&format!("profile.mischief.{lv}"))), ("n", &(lv + 1).to_string())]) };
            pv_cell("VIKTORIA".into(), div().child(div().id("pv-viktoria").tooltip(orbiterm_ui::tip(tip.clone())).aria_label(tip).child(value)), same_mascot.then(|| t("profile.sameAsYou")))
        });
        let theme_row = (theme_cell.is_some() || mascot_cell.is_some()).then(|| div().flex().gap(u(20.0)).mt(u(20.0)).pt(u(20.0)).border_t_1().border_color(hair()).children(theme_cell).children(mascot_cell));

        let joined = self.prof().and_then(|p| opt(p, "joined")).map(|j| common::date_of(&j)).filter(|d| !d.is_empty());
        let since = self.prof().and_then(|p| opt(p, "friendsSince")).map(|j| common::date_of(&j)).filter(|d| !d.is_empty());
        let status = if is_self {
            let signed = self.account.as_ref().filter(|a| a.signed_in);
            Some(div().flex().flex_wrap().gap_x(u(8.0)).gap_y(u(4.0)).mt(u(20.0)).text_color(c("txt3")).font_family(sans()).text_size(u(13.0)).child(div().text_color(c("txt2")).child(presence_label("online", false))).children(joined.map(|j| div().child(format!("· {}", tp("profile.joined", &[("date", &j)]))))).child(div().w_full().text_color(c("accent-soft")).child(match signed {
                Some(a) => format!("{}{}", t("profile.signedIn"), a.github.as_ref().map(|g| format!(" · GitHub {g}")).unwrap_or_default()),
                None => t("profile.notSignedIn"),
            })))
        } else if friend {
            let p = self.prof().and_then(|p| opt(p, "presence")).unwrap_or_else(|| "offline".into());
            let p = if p == "invisible" { "offline".into() } else { p };
            let afk = self.prof().is_some_and(|x| b(x, "afk"));
            Some(div().flex().flex_wrap().gap_x(u(8.0)).gap_y(u(4.0)).mt(u(20.0)).text_color(c("txt3")).font_family(sans()).text_size(u(13.0)).child(div().flex().items_center().gap(u(6.0)).text_color(c("txt2")).child(div().size(u(8.0)).rounded_full().bg(presence_color(&p))).child(presence_label(&p, afk))).children(joined.map(|j| div().child(format!("· {}", tp("profile.joined", &[("date", &j)]))))).children(since.map(|j| div().w_full().text_color(c("accent-soft")).child(tp("profile.friendsSince", &[("date", &j)])))))
        } else {
            None
        };

        let ai = (!hidden).then(|| {
            let part = self.part_head("ai", stats::ai_block(self.prof(), self.failed, is_self), cx);
            div().mt(u(20.0)).pt(u(20.0)).border_t_1().border_color(hair()).child(part)
        });

        let flame = (fire > 0).then(|| div().absolute().left_0().right_0().bottom_0().h(u(64.0)).opacity(0.85).child(crate::flame::tongues(fire, 5.0, 3, 0.9)));
        let _ = window;
        div()
            .relative()
            .flex()
            .flex_col()
            .p(u(24.0))
            .overflow_hidden()
            .rounded(u(4.0))
            .border_1()
            .border_color(rc.opacity(0.3))
            .bg(black().opacity(0.28))
            .child(div().absolute().inset_0().bg(linear_gradient(150.0, linear_color_stop(rc.opacity(0.16), 0.0), linear_color_stop(rc.opacity(0.0), 0.62))))
            .children(flame)
            .child(div().relative().flex().justify_between().gap(u(16.0)).child(pic).child(acts))
            .child(div().relative().child(who))
            .children(stand.map(|s| div().relative().child(s)))
            .child(div().relative().mt(u(24.0)).child(self.children.showcase.clone()))
            .children(ai.map(|a| div().relative().child(a)))
            .children(self.links_row(cx).map(|l| div().relative().mt(u(20.0)).pt(u(20.0)).border_t_1().border_color(hair()).child(l)))
            .children(theme_row.map(|t| div().relative().child(t)))
            .children(status.map(|s| div().relative().child(s)))
    }

    /// A part's "who sees this" pill (yours only): where its heading is.
    fn part_head(&self, part: &'static str, body: Div, cx: &mut Context<Self>) -> Div {
        if !self.is_self() || self.web.is_none() {
            return body;
        }
        let on = match part {
            "hours" => self.hours_on(cx),
            "badges" => self.badges_public(),
            _ => self.tools_on && self.hours_on(cx),
        };
        let friends = !self.pub_on();
        let words = if !on { t("settings.wp.who.you") } else if friends { t("settings.wp.who.friends") } else { t("settings.wp.who.everyone") };
        let short_w = if !on { t("settings.wp.who.youShort") } else if friends { t("settings.wp.who.friendsShort") } else { t("settings.wp.who.everyoneShort") };
        let what = if part == "hours" { "hours" } else if part == "badges" { "badges" } else { "tools" };
        let verb = t(if on { "settings.wp.hide" } else { "settings.wp.show" });
        let label = tp("settings.wp.who.label", &[("name", &t(&format!("settings.wp.part.{what}.name"))), ("words", &words.to_lowercase()), ("action", &t(&format!("settings.wp.part.{what}.{}", if on { "hide" } else { "show" })))]);
        let pill = div()
            .id(SharedString::from(format!("who-{part}")))
            .flex()
            .items_center()
            .gap(u(7.0))
            .h(u(26.0))
            .pl(u(10.0))
            .pr(u(5.0))
            .rounded_full()
            .cursor_pointer()
            .font_family(sans())
            .text_size(u(12.0))
            .whitespace_nowrap()
            .aria_label(label)
            .tooltip(orbiterm_ui::tip(t(&format!("settings.wp.part.{what}.title.{}", if on { "hide" } else { "show" }))))
            .map(|d| if on { d.border_1().border_color(ca("accent", 0.2)).bg(ca("accent", 0.07)).text_color(c("txt3")).hover(|s| s.border_color(ca("accent", 0.5)).text_color(c("txt2"))) } else { d.border_1().border_color(c("amber").opacity(0.5)).bg(c("amber").opacity(0.08)).text_color(c("amber")) })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_part(part, cx)))
            .child(div().child(if part == "ai" || part == "tok" { short_w } else { words }))
            .child(div().h(u(18.0)).px(u(8.0)).flex().items_center().rounded_full().bg(if on { ca("accent", 0.16) } else { c("amber") }).text_color(if on { c("accent-pale") } else { c("ink") }).font_weight(FontWeight::BOLD).child(verb));
        div().flex().flex_col().gap(u(8.0)).child(div().flex().justify_end().child(pill)).child(div().when(!on, |d| d.opacity(0.42)).child(body))
    }

    fn top_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let from = self.opts.from.clone().unwrap_or_else(|| "board".into());
        let back = {
            let key = self.key();
            let label = if t(&format!("profile.back.{from}")) == format!("profile.back.{from}") { t("profile.back.board") } else { t(&format!("profile.back.{from}")) };
            glassbtn("pv-back", format!("‹ {label}")).tooltip(orbiterm_ui::tip(t("profile.backEsc"))).on_click(move |_, window, cx| pages::close(&key, window, cx))
        };
        // The stepper through the list it came from.
        let stepper = (!self.opts.list.is_empty()).then(|| {
            let list = &self.opts.list;
            let idx = list.iter().position(|x| s(x, "id") == self.id || self.prof().is_some_and(|p| s(p, "id") == s(x, "id")));
            let ok = |x: &Value| !b(x, "anon") && !s(x, "id").is_empty();
            let prev = idx.and_then(|i| (0..i).rev().find(|j| ok(&list[*j]))).map(|j| s(&list[j], "id"));
            let next = idx.and_then(|i| (i + 1..list.len()).find(|j| ok(&list[*j]))).map(|j| s(&list[j], "id"));
            let total = list.len();
            let arrow = |id: &'static str, glyph: &'static str, to: Option<String>, label: String, cx: &mut Context<Self>| {
                let el = div().id(id).flex().items_center().justify_center().size(u(30.0)).rounded_full().aria_label(label).text_color(c("txt2")).child(glyph);
                match to {
                    Some(to) => el.cursor_pointer().hover(|s| s.bg(ca("accent", 0.18)).text_color(c("hi"))).on_click(cx.listener(move |this, _, window, cx| this.step(to.clone(), window, cx))),
                    None => el.opacity(0.35),
                }
            };
            div()
                .flex()
                .items_center()
                .gap(u(2.0))
                .h(u(36.0))
                .pl(u(14.0))
                .pr(u(4.0))
                .rounded_full()
                .border_1()
                .border_color(ca("accent", 0.22))
                .bg(ca("accent", 0.12))
                .text_color(c("txt2"))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(u(13.0))
                .children(idx.map(|i| div().flex().gap(u(4.0)).child(div().text_color(c("hi")).font_family(mono()).child(format!("#{}", i + 1))).child(tp("profile.step.of", &[("total", &total.to_string())]))))
                .child(arrow("pv-prev", "▲", prev, t("profile.step.prev"), cx))
                .child(arrow("pv-next", "▼", next, t("profile.step.next"), cx))
        });
        div().flex().flex_wrap().flex_none().items_center().justify_between().gap(u(12.0)).px(u(32.0)).pt(u(16.0)).pb(u(8.0)).font_family(sans()).child(back).child(div().flex().items_center().gap(u(8.0)).children(stepper).children(self.admin_mode.as_ref().filter(|_| self.console.is_some()).map(|m| mode_switch(m, cx))).children(if self.is_self() { self.visibility_bar(cx) } else { None }))
    }

    /// Yours: whether the page is on the web, its address, copy, hide.
    fn visibility_bar(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        self.web.as_ref()?;
        let public = self.pub_on();
        let url = self.page_url();
        let shown = url.as_ref().map(|u| u.trim_start_matches("https://").to_owned()).unwrap_or_default();
        let status = div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .h(u(36.0))
            .pl(u(14.0))
            .pr(if public { u(6.0) } else { u(14.0) })
            .rounded_full()
            .border_1()
            .border_color(if public { ca("accent", 0.16) } else { c("amber").opacity(0.45) })
            .bg(black().opacity(0.28))
            .text_color(c("txt2"))
            .font_weight(FontWeight::MEDIUM)
            .text_size(u(13.0))
            .whitespace_nowrap()
            .child(div().text_color(if public { c("accent-soft") } else { c("amber") }).child(if public { "◍" } else { "🔒" }))
            .child(stats::rich(&t(if public { "settings.wp.bar.public" } else { "settings.wp.bar.hidden" }), 13.0).flex_nowrap().whitespace_nowrap())
            .when(public && url.is_some(), |d| {
                let open = url.clone().unwrap_or_default();
                let copy = url.clone().unwrap_or_default();
                d.child(div().id("vis-url").cursor_pointer().text_color(c("accent-soft")).font_family(mono()).text_size(u(12.0)).hover(|s| s.text_color(c("hi"))).tooltip(orbiterm_ui::tip(t("settings.wp.bar.viewWeb"))).on_click(move |_, _, cx| cx.open_url(&open)).child(shown.clone())).child(
                    div().id("vis-copy").flex().items_center().h(u(26.0)).px(u(10.0)).rounded_full().cursor_pointer().bg(ca("accent", 0.14)).text_color(c("accent-pale")).font_weight(FontWeight::SEMIBOLD).text_size(u(12.0)).hover(|s| s.bg(ca("accent", 0.26)).text_color(c("hi"))).tooltip(orbiterm_ui::tip(t("settings.wp.bar.copyTip"))).aria_label(t("settings.wp.bar.copyTip")).on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        layer::toast(t("settings.wp.copied"), cx);
                    }).child(t("settings.page.copy")),
                )
            });
        let toggle = if public {
            glassbtn("vis-hide", t("settings.wp.bar.hideMine")).on_click(cx.listener(|this, _, _, cx| this.put_setting("profile", false, t("settings.wp.hidden"), cx)))
        } else {
            glassbtn("vis-show", t("settings.wp.bar.showMine")).bg(c("accent")).text_color(c("ink")).on_click(cx.listener(|this, _, _, cx| this.put_setting("profile", true, t("settings.wp.shown"), cx)))
        };
        Some(div().flex().items_center().gap(u(8.0)).child(status).child(toggle))
    }

    fn lock(&self, rc: Hsla, name: &str) -> Div {
        let friend = self.relation() == "friend";
        let (title, body) = if friend { (tp("profile.lock.friendTitle", &[("name", name)]), t("profile.lock.friendBody")) } else { (t("profile.lock.title"), tp("profile.lock.body", &[("name", name)])) };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(u(6.0))
            .px(u(24.0))
            .pt(u(36.0))
            .pb(u(40.0))
            .rounded(u(4.0))
            .border_1()
            .border_color(rc.opacity(0.2))
            .bg(linear_gradient(180.0, linear_color_stop(rc.opacity(0.1), 0.0), linear_color_stop(black().opacity(0.28), 0.7)))
            .child(div().flex().items_end().gap(u(5.0)).h(u(60.0)).mb(u(10.0)).children([40.0, 70.0, 55.0, 90.0, 30.0, 62.0, 48.0].map(|h| div().w(u(12.0)).h(relative(h / 100.0)).rounded_tl(u(3.0)).rounded_tr(u(3.0)).bg(rc.opacity(0.22)))))
            .child(div().text_color(c("hi")).font_family(sans()).font_weight(FontWeight::BOLD).text_size(u(18.0)).child(title))
            .child(div().max_w(u(448.0)).text_center().text_color(c("txt2")).font_family(sans()).text_size(u(14.0)).child(body))
    }
}

fn icon_chip(id: &'static str, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(u(36.0))
        .h(u(36.0))
        .rounded_full()
        .cursor_pointer()
        .border_1()
        .border_color(ca("accent", 0.22))
        .bg(ca("accent", 0.12))
        .text_color(c("txt2"))
        .hover(|s| s.bg(ca("accent", 0.22)).text_color(c("hi")))
        .aria_label(label.clone())
        .tooltip(orbiterm_ui::tip(label))
        .child(icon(MORE, 1.2, c("txt2")))
}

const PEN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M10.9 2.6a1.6 1.6 0 0 1 2.3 0l.2.2a1.6 1.6 0 0 1 0 2.3L6 12.5l-3.2.7.7-3.2z"/><path d="M9.6 3.9l2.5 2.5"/></svg>"##;
const MORE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="3.5" cy="8" r="1.2" fill="#000"/><circle cx="8" cy="8" r="1.2" fill="#000"/><circle cx="12.5" cy="8" r="1.2" fill="#000"/></svg>"##;

trait HslaOpacity {
    fn into_hsla_opacity(self, a: f32) -> Hsla;
}

impl HslaOpacity for Rgba {
    fn into_hsla_opacity(self, a: f32) -> Hsla {
        let h: Hsla = self.into();
        h.opacity(a)
    }
}

impl Page for ProfilePage {
    fn title(&self, cx: &App) -> SharedString {
        if self.is_self() { t("profile.meta.you").into() } else { self.name(cx).into() }
    }

    fn icon(&self) -> &'static str {
        icons::PEOPLE
    }

    fn dirty(&self, cx: &App) -> bool {
        self.edit.as_ref().is_some_and(|(e, _)| e.read(cx).dirty())
    }
}

impl Focusable for ProfilePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ProfilePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_if_old(cx);
        let level = self.level(cx);
        let rc = common::rank_color(level);
        let is_self = self.is_self();
        let hidden = self.hidden();
        let name = self.name(cx);
        // The page's own width decides one column or two (the card lies down as a banner when it is narrow).
        let me = cx.weak_entity();
        let measure = canvas(
            move |b, _, cx| {
                let _ = me.update(cx, |p, cx| {
                    let narrow = f32::from(b.size.width) < 880.0 * orbiterm_ui::TEXT / 12.5 * (window_scale(cx));
                    if narrow != p.narrow || (p.width - b.size.width).abs() > px(40.0) {
                        p.narrow = narrow;
                        p.width = b.size.width;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        if is_self && !self.own_comments_id {
            let own = self.prof().map(|p| s(p, "id")).filter(|i| !i.is_empty());
            if let Some(real) = own {
                self.own_comments_id = true;
                self.children.comments = cx.new(|cx| crate::comments::Comments::new(&real, true, false, "", window, cx));
            }
        }
        if let Some(prof) = self.admin_prof.take() {
            match &self.console {
                Some(con) => con.update(cx, |c, cx| c.set_profile(Some(prof), cx)),
                None => {
                    let (id, name, tag) = (self.id.clone(), s(&prof, "name"), int(&prof, "tag"));
                    let con = cx.new(|cx| Console::new(&id, &name, tag, Some(prof), window, cx));
                    self.admin_mode = Some(Mode::global(cx));
                    self.console = Some(con);
                }
            }
        }
        // Somebody else's theme paints their card: the theme is swapped while the card is built.
        let theirs = (!is_self).then(|| self.prof().and_then(|p| opt(p, "theme")).or_else(|| self.seed().and_then(|s| opt(s, "theme")))).flatten();
        let kept = orbiterm_base::themes::current();
        let swapped = theirs.as_ref().is_some_and(|id| *id != kept.spec.id && orbiterm_base::themes::preview(id));
        let hero = self.hero(rc, window, cx);
        if swapped {
            orbiterm_base::themes::preview(&kept.spec.id);
        }
        let loading_main = self.prof().is_none() && !self.failed;

        // The right side.
        let mut main = div().flex().flex_col().gap(u(20.0)).min_w_0().flex_1();
        let seed_missing = self.prof().is_none() && self.seed().is_none() && self.failed && !is_self;
        if seed_missing {
            main = main.child(div().flex().items_center().justify_center().min_h(u(256.0)).p(u(32.0)).text_color(c("txt2")).font_family(sans()).text_size(u(15.0)).child(t("profile.unavailable")));
        } else {
            if let (Some(con), Some(mode)) = (&self.console, &self.admin_mode)
                && mode.read(cx).on
            {
                main = main.child(con.clone());
            }
            if self.visible_hours() {
                let strip: Option<Value> = if is_self { self.own_xp(cx).and_then(|x| serde_json::to_value(x).ok()) } else { self.prof().and_then(|p| p.get("strip").cloned()) };
                let strip = strip.or_else(|| self.prof().and_then(|p| p.get("strip").cloned()));
                let hours = stats::hours_box(strip.as_ref(), self.prof(), self.failed && self.prof().is_none(), is_self, rc, self.narrow);
                main = main.child(self.part_head("hours", hours, cx));
            } else if !loading_main {
                main = main.child(self.lock(rc, &name));
            }
            if let Some(g) = &self.children.ghcal {
                main = main.child(g.clone());
            }
            if !hidden {
                let mine = if is_self { self.prof().and_then(|p| p.get("badges")).cloned() } else { None };
                let up = if is_self { stats::up_next(mine.as_ref(), rc, self.narrow, cx) } else { None };
                let inv = div().children(up).child(self.children.inventory.clone());
                main = main.child(self.part_head("badges", inv, cx));
                let tok = self.prof().and_then(|p| p.get("tokens"));
                if let Some(t) = stats::tokens_box(tok, loading_main, rc) {
                    main = main.child(self.part_head("tok", t, cx));
                }
            }
            main = main.child(self.children.comments.clone());
            if is_self {
                let goal = self.own_xp(cx).map(|x| x.goal).filter(|g| *g > 0).unwrap_or(3);
                let open = self.how_open;
                let this = cx.weak_entity();
                main = main.child(stats::how_xp(level, goal, open, move |_, cx| {
                    let _ = this.update(cx, |p, cx| {
                        p.how_open = !p.how_open;
                        cx.notify();
                    });
                }));
            }
        }
        let cols = if self.narrow { div().flex().flex_col().gap(u(20.0)).w_full().child(hero).child(main) } else { div().flex().gap(u(20.0)).w_full().items_start().child(div().w(u(320.0)).flex_none().child(hero)).child(main) };
        let body = div()
            .id("pv-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(div().flex().justify_center().px(u(32.0)).pt(u(8.0)).pb(u(32.0)).child(div().w_full().max_w(u(1374.0)).font_family(sans()).text_size(u(13.0)).child(cols)));
        let zoom = self.zoom.then(|| {
            let (picture, url) = self.avatar_look(cx);
            let shown = picture.or_else(|| url.as_deref().and_then(|u| orbiterm_ui::pictures::picture(u, 960, cx)));
            deferred(
                div()
                    .id("pic-zoom")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(u(40.0))
                    .bg(black().opacity(0.8))
                    .cursor_pointer()
                    .role(Role::Dialog)
                    .aria_label(t("profile.picture"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.zoom = false;
                        cx.notify();
                    }))
                    .children(shown.map(|p| img(p).max_w_full().max_h_full().size(u(480.0)).rounded(u(2.0)).object_fit(ObjectFit::Contain))),
            )
            .with_priority(5)
        });
        let editor = self.edit.as_ref().map(|(e, _)| div().flex_none().h_full().py(u(16.0)).pr(u(16.0)).child(e.clone()));
        div()
            .id("profile")
            .track_focus(&self.focus)
            .key_context("Profile")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" && this.edit.is_none() {
                    if this.zoom {
                        this.zoom = false;
                        cx.notify();
                    } else {
                        let key = this.key();
                        pages::close(&key, window, cx);
                    }
                }
            }))
            .relative()
            .flex()
            .size_full()
            .bg(c("bg"))
            .text_color(c("txt"))
            .child(measure)
            .child(div().flex().flex_col().flex_1().min_w_0().h_full().child(self.top_bar(cx)).child(body))
            .children(editor)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
            .children(zoom)
            .when(false, |d| d.child(now_ms().to_string()).child(fmt::clip("", 1)).child(line().h.to_string()).child(i18n::lang()))
    }
}

fn window_scale(_: &App) -> f32 {
    1.0
}
