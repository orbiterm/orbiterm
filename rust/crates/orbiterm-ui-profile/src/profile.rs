//! The profile page: yours and anybody's (profile.js, profile.css). The identity card on the left (`hero`), the hours, the head
//! to head, GitHub's calendar, the badges, the tokens and the comments on the right; "Edit profile" opens a panel beside it.
//! What is shown of somebody is what the server's answer holds: each part's own switch decides that, nothing here does.

mod actions;
mod globals;
mod layout;
mod nick;

pub use globals::{open, open_with, open_comments, on_message, set_own_mascot, on_attack};
pub(crate) use globals::{fire_at};
use globals::*;
use nick::*;
use crate::badges::{Inventory, InventoryEvent, Showcase};
use crate::comments::{Comments, CommentsEvent};
use crate::common::{self, b, int, opt, round_button, s, sans, u};
use crate::edit::{Edit, EditEvent, Who};
use crate::ghcal::GhCal;
use crate::hero::{Room, bigger};
use crate::privacy::{self, LOCK, Part};
use crate::wrap::{Sticky, Themed, in_theme};
use crate::{mine, stats};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::{profile as api, social, xp};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, icon, icons, layer, mono, tip};
use orbiterm_ui_community::feed::{Person as Rival, Rivalry, rivalry};
use orbiterm_ui_community::moderation::{Console, Mode, OwnShield, mode_switch};
use orbiterm_ui_messages::data::Friend;
use orbiterm_ui_messages::store::{Messages, Place};
use orbiterm_ui_moments::Moments;
use orbiterm_ui_moments::words::Shelf;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const PREV: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3.5 5.5 8 10 12.5"/></svg>"##;


/// An answer is shown again without asking for this long; an open page asks again after `OLD`, and `RETRY` after a failure.
const FRESH: Duration = api::CACHE_FOR;
const OLD: Duration = api::STATS_EVERY;
const RETRY: Duration = Duration::from_secs(60);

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

pub(crate) fn own_mascot(cx: &App) -> Option<i64> {
    cx.try_global::<OwnMascot>().and_then(|m| m.0)
}

/// The words for a refusal of the picture, the links or a request (profile.js `errText`).
pub(crate) fn error_text(code: &str) -> String {
    let own = match code {
        "bad_link" => "badLink",
        "too_large" => "tooLarge",
        "FST_ERR_CTP_BODY_TOO_LARGE" | "http_413" => "upload",
        "bad_type" => "badType",
        "bad_image" => "badImage",
        "rate_limited" => "rateLimited",
        "sign_in" => "signIn",
        "signed_out" => "signedOut",
        "offline" => "offline",
        _ => return common::error_text(code),
    };
    t(&format!("profile.err.{own}"))
}

/// Whose page it is, as the card shows them.
pub struct Person {
    pub id: String,
    pub me: bool,
    pub name: String,
    pub tag: i64,
    pub level: i64,
    /// Their rank's colour.
    pub rc: Hsla,
    /// self, friend, requested (you asked), asked (they did) or none.
    pub relation: String,
    /// Their hours, AIs and tokens aren't for you.
    pub hidden: bool,
    pub avatar: Option<String>,
    pub nick: Option<String>,
    /// None for a stranger: nobody tells you.
    pub presence: Option<String>,
    pub afk: bool,
    pub admin: bool,
    pub fire: i64,
    pub pct: f64,
    pub xp_line: (String, String),
}

pub struct ProfilePage {
    key: SharedString,
    pub(crate) id: String,
    pub(crate) opts: Opts,
    /// The last good answer.
    pub(crate) data: Option<Value>,
    pub(crate) failed: bool,
    /// When the last answer came, good or not.
    asked: Option<Instant>,
    loading: bool,
    /// An action in flight (add friend, accept).
    pub(crate) busy: bool,
    /// Whether "How XP and ranks work" is folded out, once somebody has pressed it.
    how_open: Option<bool>,
    pub(crate) zoom: bool,
    /// On the way to the comments, once they are here.
    reveal: Option<Rc<Reveal>>,
    /// The tab closes once the panel's question is answered with Discard.
    leaving: bool,
    width: Rc<Cell<f32>>,
    hours_width: Rc<Cell<f32>>,
    pub(crate) edit: Option<(Entity<Edit>, Subscription)>,
    pub(crate) edit_button: FocusHandle,
    menu: Option<(Entity<Menu>, Subscription)>,
    nick: Option<(Entity<NickPop>, Subscription)>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    pub(crate) showcase: Entity<Showcase>,
    inventory: Entity<Inventory>,
    calendar: Option<Entity<GhCal>>,
    comments: Option<(Entity<Comments>, [Subscription; 2])>,
    rivalry: Option<Entity<Rivalry>>,
    /// Your picture as the rivalry shows it.
    my_picture: Option<String>,
    /// The big letter that stands for a picture.
    pub(crate) letter: Shelf,
    /// An admin's view of somebody: the answer with `adminView`, and what it is drawn by.
    admin_view: Option<Value>,
    console: Option<Entity<Console>>,
    pub(crate) shield: Option<Entity<OwnShield>>,
    /// What the page shows of the friends' list, your XP and the ships, to redraw only when that changed.
    seen: String,
    _subs: Vec<Subscription>,
}

impl ProfilePage {
    pub fn new(id: String, opts: Opts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = SharedString::from(format!("profile:{id}"));
        let own = id == "me";
        let me = cx.entity().downgrade();
        cx.default_global::<Open>().pages.insert(key.clone(), me);
        let mine = mine::mine(cx);
        mine.update(cx, |m, cx| {
            if own {
                m.load(false, cx);
            }
            m.load_account(false, cx);
        });
        let mut subs = vec![cx.observe(&mine, |this: &mut Self, mine, cx| {
            if this.me() {
                let account = mine.read(cx).account.clone();
                if let Some((edit, _)) = &this.edit {
                    edit.update(cx, |e, cx| e.set_account(account, cx));
                }
                cx.notify();
            } else if this.rivalry.is_some() && this.my_picture != mine.read(cx).picture() {
                this.my_picture = mine.read(cx).picture();
                this.versus(cx);
                cx.notify();
            }
        })];
        subs.extend(Messages::global(cx).map(|m| cx.observe(&m, |this: &mut Self, _, cx| this.look(cx))));
        subs.extend(Moments::global(cx).map(|m| cx.observe(&m, |this: &mut Self, _, cx| this.look(cx))));
        subs.extend(Online::global(cx).map(|o| {
            cx.subscribe(&o, |this: &mut Self, _, ev: &OnlineEvent, cx| {
                if matches!(ev, OnlineEvent::State) {
                    this.look(cx);
                }
            })
        }));
        subs.extend(common::on_live(cx, |this: &mut Self, kind, ev, cx| match kind {
            "friend" | "unfriended" | "request_gone" if !this.me() => this.load(cx),
            "account" if this.me() && s(ev, "event") != "devices" => this.load(cx),
            // The line is back: what failed, or is old by now, is asked for again.
            "hello" if this.failed || this.asked.is_some_and(|a| a.elapsed() > FRESH) => this.load(cx),
            _ => {}
        }));
        let scroll = ScrollHandle::new();
        let (showcase, inventory) = Self::badge_parts(&id, window, cx);
        let mut this = ProfilePage {
            key,
            id,
            opts,
            data: None,
            failed: false,
            asked: None,
            loading: false,
            busy: false,
            how_open: None,
            zoom: false,
            reveal: None,
            leaving: false,
            width: Rc::default(),
            hours_width: Rc::default(),
            edit: None,
            edit_button: cx.focus_handle(),
            menu: None,
            nick: None,
            scroll,
            focus: cx.focus_handle(),
            showcase,
            inventory,
            calendar: None,
            comments: None,
            rivalry: None,
            my_picture: None,
            letter: Shelf::default(),
            admin_view: None,
            console: None,
            shield: None,
            seen: String::new(),
            _subs: subs,
        };
        this.begin(cx);
        if this.opts.edit {
            this.start_edit(window, cx);
        }
        this
    }

    fn badge_parts(id: &str, window: &mut Window, cx: &mut Context<Self>) -> (Entity<Showcase>, Entity<Inventory>) {
        let own = id == "me";
        let showcase = cx.new(|cx| Showcase::new(id, own, cx));
        let inventory = cx.new(|cx| {
            let mut inv = Inventory::new(id, own, cx);
            inv.head = own.then(|| privacy::head(Part::Badges));
            inv
        });
        cx.subscribe_in(&inventory, window, |_, _, ev: &InventoryEvent, window, cx| match ev {
            InventoryEvent::SignIn => orbiterm_ui_settings::open_settings(Some("account"), window, cx),
        })
        .detach();
        (showcase, inventory)
    }

    /// The first look at a person: what was asked a moment ago, else the server.
    fn begin(&mut self, cx: &mut Context<Self>) {
        self.seen = self.look_now(cx);
        let kept = cx.default_global::<Open>().kept.get(&self.id).cloned();
        if let Some((at, v)) = kept {
            self.take(v, cx);
            self.asked = Some(at);
        }
        if self.asked.is_none_or(|a| a.elapsed() > FRESH) {
            self.load(cx);
        }
    }

    /// Opened again while its tab is there.
    fn again(&mut self, opts: Opts, window: &mut Window, cx: &mut Context<Self>) {
        let edit = opts.edit;
        self.opts = Opts { edit: false, seed: opts.seed.or(self.opts.seed.take()), ..opts };
        if self.failed || self.asked.is_none_or(|a| a.elapsed() > FRESH) {
            self.load(cx);
        }
        if let Some((comments, _)) = &self.comments {
            comments.update(cx, |c, cx| c.look(cx));
        }
        if edit {
            self.start_edit(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn me(&self) -> bool {
        self.id == "me"
    }

    // ---------- loading ----------

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        let id = self.id.clone();
        let admin = !self.me() && self.admin(cx);
        let task = online::ask(cx, move |client| {
            let page = api::screen(client, &id)?;
            // The page's own answer leaves out what only an admin sees of them.
            let view = if admin { api::of(client, &id).ok() } else { None };
            Ok((page, view))
        });
        let id = self.id.clone();
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.id != id {
                    return;
                }
                this.loading = false;
                this.asked = Some(Instant::now());
                match answer {
                    Ok((v, view)) => {
                        cx.default_global::<Open>().kept.insert(id, (Instant::now(), v.clone()));
                        this.failed = false;
                        this.admin_view = view;
                        this.take(v, cx);
                    }
                    Err(e) => {
                        this.failed = true;
                        // Gone, not only out of reach.
                        if matches!(e.code.as_str(), "not_found" | "gone") {
                            this.data = None;
                            cx.default_global::<Open>().kept.remove(&id);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn take(&mut self, v: Value, cx: &mut Context<Self>) {
        // Yours come from their own list, with what you haven't earned.
        if !self.me()
            && let Some(badges) = v.get("badges").filter(|b| !b.is_null())
        {
            self.showcase.update(cx, |s, cx| s.ingest(badges.clone(), cx));
            self.inventory.update(cx, |s, cx| s.ingest(badges.clone(), cx));
        }
        let own = self.me();
        self.calendar = match (v.get("github").filter(|g| !g.is_null()).cloned(), self.calendar.take()) {
            (Some(g), Some(e)) => {
                e.update(cx, |e, cx| e.ingest(g, cx));
                Some(e)
            }
            (Some(g), None) => Some(cx.new(|cx| GhCal::new(&self.id, g, own, cx))),
            (None, _) => None,
        };
        let friend = opt(&v, "relation").as_deref() == Some("friend");
        if friend || v.get("rivalry").is_some() {
            rivalry::ingest(&self.id, v.get("rivalry").filter(|r| !r.is_null()).cloned(), cx);
        }
        if self.data.is_none() && let Some(name) = opt(&v, "name") {
            orbiterm_ui::announce::announce(tp("profile.live", &[("name", &name)]), orbiterm_ui::announce::Weight::Soon, cx);
        }
        self.data = Some(v);
        self.rivalry = None;
        if friend {
            self.versus(cx);
        }
        cx.notify();
    }

    /// You against a friend, week by week.
    fn versus(&mut self, cx: &mut Context<Self>) {
        let them = self.person(cx);
        let store = Messages::global(cx);
        let own = Online::global(cx).and_then(|o| o.read(cx).state.xp.as_ref().map(|x| x.level)).unwrap_or(1);
        let me = Rival { id: String::new(), name: store.map(|m| m.read(cx).me.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| t("profile.you")), level: own, avatar: mine::mine(cx).read(cx).picture() };
        let them = Rival { id: self.id.clone(), name: them.nick.unwrap_or(them.name), level: them.level, avatar: them.avatar };
        self.my_picture = me.avatar.clone();
        self.rivalry = Some(if crate::staging::h2h_demo() { cx.new(|_| Rivalry::with_data(them, me, crate::staging::h2h_data())) } else { cx.new(|cx| Rivalry::new(them, me, cx)) });
    }

    /// An open page asks again by itself: every five minutes, a minute after a failure. Only while it is drawn.
    fn refresh_if_old(&mut self, cx: &mut Context<Self>) {
        let old = if self.failed { RETRY } else { OLD };
        if !self.loading && self.asked.is_some_and(|a| a.elapsed() > old) {
            self.load(cx);
        }
    }

    // ---------- what is known elsewhere ----------

    pub(crate) fn friend(&self, cx: &App) -> Option<Friend> {
        if self.me() {
            return None;
        }
        Messages::global(cx)?.read(cx).friend(&self.id).cloned()
    }

    fn admin(&self, cx: &App) -> bool {
        Messages::global(cx).is_some_and(|m| m.read(cx).me.admin)
    }

    pub(crate) fn relation(&self, cx: &App) -> String {
        if let Some(r) = self.data.as_ref().and_then(|p| opt(p, "relation")) {
            return r;
        }
        let Some(m) = Messages::global(cx) else { return "none".into() };
        let m = m.read(cx);
        if m.friend(&self.id).is_some() {
            "friend"
        } else if m.outgoing.iter().any(|r| r.who.id == self.id) {
            "requested"
        } else if m.incoming.iter().any(|r| r.who.id == self.id) {
            "asked"
        } else {
            "none"
        }
        .into()
    }

    fn look_now(&self, cx: &App) -> String {
        if self.me() {
            let me = Messages::global(cx).map(|m| {
                let m = m.read(cx);
                (m.me.status.clone(), m.me.admin, b(&m.raw()["me"], "adminShield"))
            });
            let own = Online::global(cx).map(|o| {
                let st = &o.read(cx).state;
                format!("{:?}{:?}{:?}", st.hacker_name, st.tag, st.xp)
            });
            let shield = Moments::global(cx).is_some_and(|m| m.read(cx).shield_left() > 0);
            return format!("{me:?}{own:?}{shield}");
        }
        let friend = self.friend(cx).map(|f| (f.name, f.tag, f.nick, f.presence, f.afk, f.avatar, f.level, f.admin));
        let ship = Moments::global(cx).map(|m| {
            let m = m.read(cx);
            (m.button(&self.id), m.block_of(&self.id).map(|b| b.label), m.world.orb.attack_price, m.flown(&self.id))
        });
        format!("{friend:?}{ship:?}{}", self.relation(cx))
    }

    /// Something the page shows from elsewhere may have changed.
    fn look(&mut self, cx: &mut Context<Self>) {
        let now = self.look_now(cx);
        if now == self.seen {
            return;
        }
        self.seen = now;
        if let Some(shield) = &self.shield
            && let Some(m) = Messages::global(cx)
        {
            let on = b(&m.read(cx).raw()["me"], "adminShield");
            shield.update(cx, |s, cx| {
                s.on = on;
                cx.notify();
            });
        }
        // Friends since or no more, here or on another computer: the answer says otherwise by now.
        let loaded = Messages::global(cx).is_some_and(|m| m.read(cx).loaded);
        if !self.me() && loaded && self.data.is_some() && (self.relation(cx) == "friend") != self.friend(cx).is_some() {
            self.load(cx);
        }
        cx.notify();
    }

    // ---------- actions ----------

    // ---------- drawing ----------
}

impl Page for ProfilePage {
    fn title(&self, cx: &App) -> SharedString {
        if self.me() {
            return t("profile.meta.you").into();
        }
        let name = |v: Option<&Value>| v.and_then(|p| opt(p, "name"));
        name(self.data.as_ref()).or_else(|| name(self.opts.seed.as_ref())).or_else(|| self.friend(cx).map(|f| f.name)).unwrap_or_else(|| t("profile.defaultName")).into()
    }

    fn icon(&self) -> &'static str {
        icons::PERSON
    }

    fn dirty(&self, cx: &App) -> bool {
        self.edit.as_ref().is_some_and(|(e, _)| e.read(cx).dirty(cx))
    }

    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(edit) = self.edit.as_ref().map(|e| e.0.clone()).filter(|e| e.read(cx).dirty(cx)) else { return true };
        self.leaving = true;
        edit.update(cx, |e, cx| e.close(false, window, cx));
        false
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
        let person = self.person(cx);
        self.admin_parts(&person, window, cx);
        // Somebody else's theme is their whole page's.
        let theme = self.owner_theme().filter(|_| !self.unavailable());
        let page = in_theme(theme.as_deref(), || self.page(&person, window, cx));
        div()
            .id("profile")
            .size_full()
            .track_focus(&self.focus)
            .key_context("Profile")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let (key, mods) = (ev.keystroke.key.as_str(), ev.keystroke.modifiers);
                match key {
                    "escape" => this.escape(window, cx),
                    // Not while typing: there they move the cursor.
                    "[" if mods.secondary(cx) && this.focus.is_focused(window) => this.leave(window, cx),
                    "left" if mods.alt && this.focus.is_focused(window) => this.leave(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|this, _, window, cx| this.leave(window, cx)))
            .child(Themed { theme, child: page })
    }
}
