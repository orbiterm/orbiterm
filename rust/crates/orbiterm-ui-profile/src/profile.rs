//! The profile page: yours and anybody's (profile.js, profile.css). The identity card on the left (`hero`), the hours, the head
//! to head, GitHub's calendar, the badges, the tokens and the comments on the right; "Edit profile" opens a panel beside it.
//! What is shown of somebody is what the server's answer holds: each part's own switch decides that, nothing here does.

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

/// The pages that are open, by their tab's key, and the last answers, by the person's id ("me" for yours).
#[derive(Default)]
struct Open {
    pages: HashMap<SharedString, WeakEntity<ProfilePage>>,
    kept: HashMap<String, (Instant, Value)>,
}
impl Global for Open {}

/// A person's page in a tab (`"me"` for yours).
pub fn open(id: &str, window: &mut Window, cx: &mut App) {
    open_with(id, Opts::default(), window, cx);
}

pub fn open_with(id: &str, opts: Opts, window: &mut Window, cx: &mut App) {
    show(id, opts, false, window, cx);
}

/// Your own profile at its comments (their notification, the notice of a new one). Their notifications are read with that.
pub fn open_comments(window: &mut Window, cx: &mut App) {
    show("me", Opts::default(), true, window, cx);
    let Some(inbox) = orbiterm_ui_community::inbox::Model::existing(cx) else { return };
    let notes = |m: &orbiterm_ui_community::inbox::Model| m.notes.iter().flat_map(|n| &n.notifications).filter(|n| !n.read && n.kind.as_deref() == Some("profile_comment")).map(|n| n.id).take(200).collect::<Vec<i64>>();
    let ids = notes(inbox.read(cx));
    if ids.is_empty() {
        return;
    }
    let task = online::ask(cx, move |c| orbiterm_cloud::feed::mark_read(c, Some(&ids)));
    cx.spawn(async move |cx| {
        if task.await.is_ok() {
            inbox.update(cx, |m, cx| m.load_notes(cx));
        }
    })
    .detach();
}

fn show(id: &str, opts: Opts, comments: bool, window: &mut Window, cx: &mut App) {
    let own = Messages::global(cx).is_some_and(|m| m.read(cx).me.id == id);
    let id = if id.is_empty() || own { "me" } else { id }.to_owned();
    let key = SharedString::from(format!("profile:{id}"));
    let was = cx.default_global::<Open>().pages.get(&key).and_then(WeakEntity::upgrade);
    let first = opts.clone();
    pages::show(key.clone(), window, cx, move |window, cx| cx.new(|cx| ProfilePage::new(id, first, window, cx)));
    let now = cx.default_global::<Open>().pages.get(&key).and_then(WeakEntity::upgrade);
    if let Some(page) = now {
        page.update(cx, |p, cx| {
            if was.is_some_and(|w| w.entity_id() == cx.entity_id()) {
                p.again(opts, window, cx);
            }
            if comments {
                p.reveal = Some(Instant::now());
                cx.notify();
            }
        });
    }
}

type CallFn = Rc<dyn Fn(&str, &mut Window, &mut App)>;
struct MessageHandler(CallFn);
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

pub(crate) fn own_mascot(cx: &App) -> Option<i64> {
    cx.try_global::<OwnMascot>().and_then(|m| m.0)
}

struct AttackHandler(CallFn);
impl Global for AttackHandler {}

/// What "Fire" does on a friend's page, where it isn't `orbiterm_ui_moments::attack::press`.
pub fn on_attack(handler: impl Fn(&str, &mut Window, &mut App) + 'static, cx: &mut App) {
    cx.set_global(AttackHandler(Rc::new(handler)));
}

pub(crate) fn fire_at(id: &str, window: &mut Window, cx: &mut App) {
    match cx.try_global::<AttackHandler>().map(|h| h.0.clone()) {
        Some(h) => h(id, window, cx),
        None => orbiterm_ui_moments::attack::press(id, cx),
    }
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
    how_open: bool,
    pub(crate) zoom: bool,
    /// To be scrolled to the comments once they are here (for some seconds).
    reveal: Option<Instant>,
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
            how_open: false,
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

    pub(crate) fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.me() {
            return;
        }
        if let Some((edit, _)) = &self.edit {
            edit.update(cx, |e, cx| e.close(false, window, cx));
            return;
        }
        let person = self.person(cx);
        let who = Who { tag: common::tag(person.tag), name: person.name, rc: person.rc };
        let account = mine::mine(cx).read(cx).account.clone();
        let edit = cx.new(|cx| Edit::new(who, account, window, cx));
        let sub = cx.subscribe_in(&edit, window, |this, _, ev: &EditEvent, window, cx| match ev {
            EditEvent::Closed => {
                this.edit = None;
                window.focus(&this.edit_button, cx);
                if std::mem::take(&mut this.leaving) {
                    pages::close(&this.key, window, cx);
                }
                cx.notify();
            }
            EditEvent::Kept => this.leaving = false,
            EditEvent::Draft => cx.notify(),
            EditEvent::Saved => {
                this.load(cx);
            }
        });
        edit.update(cx, |e, cx| e.begin(window, cx));
        self.edit = Some((edit, sub));
        cx.notify();
    }

    /// Back: closes the tab, after the panel's question when something in it isn't saved.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(window, cx) {
            pages::close(&self.key.clone(), window, cx);
        }
    }

    /// Asks them to be friends, or says yes to their request.
    pub(crate) fn befriend(&mut self, accept: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let person = self.person(cx);
        let handle = xp::handle(&person.name, person.tag);
        let request = Messages::global(cx).filter(|_| accept).and_then(|m| m.read(cx).incoming.iter().find(|r| r.who.id == self.id).map(|r| r.id.clone()));
        self.busy = true;
        cx.notify();
        let ask = handle.clone();
        let task = online::ask(cx, move |c| match request {
            Some(id) => social::accept(c, &id),
            None => social::request_friend(c, &ask),
        });
        let id = self.id.clone();
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                cx.notify();
                let friends = match &r {
                    Ok(v) => b(v, "friend") || accept,
                    Err(e) if e.code == "already_friends" => true,
                    Err(e) if e.code == "already_requested" => false,
                    Err(e) => return layer::toast_error(error_text(&e.code), cx),
                };
                orbiterm_ui::sound::play("accept");
                layer::toast(tp(if friends { "profile.toast.friends" } else { "profile.toast.requested" }, &[("name", &handle)]), cx);
                if let Some(m) = Messages::global(cx) {
                    m.update(cx, |m, cx| m.load(cx));
                }
                // The page may have gone on to somebody else meanwhile.
                if this.id == id {
                    if let Some(Value::Object(m)) = this.data.as_mut() {
                        m.insert("relation".into(), json!(if friends { "friend" } else { "requested" }));
                    }
                    if friends {
                        this.load(cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn message(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = cx.try_global::<MessageHandler>().map(|h| h.0.clone()) {
            h(&self.id, window, cx);
        }
    }

    pub(crate) fn more_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let person = self.person(cx);
        let mine = mine::mine(cx);
        if mine.read(cx).blocks.is_none() {
            // The menu says "Unblock" once the list is here, the next time it opens.
            mine.update(cx, |m, cx| m.load_blocks(cx));
        }
        let mut items = Vec::new();
        if person.relation == "friend" {
            let (this, nick) = (cx.weak_entity(), person.nick.clone());
            items.push(Item::new(t(if nick.is_some() { "profile.menu.changeNick" } else { "profile.menu.setNick" }), move |window, cx| {
                let _ = this.update(cx, |this, cx| this.ask_nick(at, window, cx));
            }));
            let id = self.id.clone();
            // No question first, as the page's menu has none.
            items.push(Item::danger(t("profile.menu.remove"), move |_, cx| {
                if let Some(m) = Messages::global(cx) {
                    m.update(cx, |m, cx| m.remove(&id, Place::Profile, cx));
                }
            }));
        }
        let blocked = mine.read(cx).is_blocked(&self.id);
        let them = json!({ "id": self.id, "name": person.name, "tag": person.tag, "avatar": person.avatar });
        items.push(Item::danger(tp(if blocked { "comments.unblock" } else { "comments.block" }, &[("name", &person.name)]), move |_, cx| mine.update(cx, |m, cx| m.set_blocked(&them, !blocked, cx))));
        let menu = Menu::open(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    /// The nickname's field, where the menu was.
    fn ask_nick(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let person = self.person(cx);
        let pop = cx.new(|cx| NickPop::new(at, &person.name, person.nick, window, cx));
        let sub = cx.subscribe_in(&pop, window, |this, _, ev: &NickEvent, window, cx| {
            this.nick = None;
            window.focus(&this.focus, cx);
            cx.notify();
            if let (NickEvent::Set(nick), Some(m)) = (ev, Messages::global(cx)) {
                let id = this.id.clone();
                m.update(cx, |m, cx| m.nickname(&id, nick, Place::Friends, cx));
            }
        });
        self.nick = Some((pop, sub));
        cx.notify();
    }

    /// The next or the previous one of the list it was opened from, in the same tab.
    fn step(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let own = Messages::global(cx).is_some_and(|m| m.read(cx).me.id == id);
        self.opts.seed = self.opts.list.iter().find(|x| s(x, "id") == id).cloned();
        self.id = if own { "me".into() } else { id };
        (self.data, self.failed, self.loading, self.asked) = (None, false, false, None);
        (self.busy, self.zoom, self.menu, self.nick, self.edit) = (false, false, None, None, None);
        (self.calendar, self.comments, self.rivalry) = (None, None, None);
        (self.admin_view, self.console, self.shield) = (None, None, None);
        (self.showcase, self.inventory) = Self::badge_parts(&self.id, window, cx);
        self.scroll.set_offset(Point::default());
        self.begin(cx);
        cx.notify();
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.zoom {
            self.zoom = false;
        } else if let Some(edit) = self.edit.as_ref().map(|e| e.0.clone()) {
            edit.update(cx, |e, cx| e.close(false, window, cx));
        } else if self.console.as_ref().is_some_and(|con| Mode::global(cx).read(cx).on && con.update(cx, |con, cx| con.escape(window, cx))) {
        } else {
            return self.leave(window, cx);
        }
        cx.notify();
    }

    // ---------- drawing ----------

    /// What the page's frame says at its right: whose page it is to you.
    fn meta(&self, person: &Person) -> String {
        let pos = self.data.as_ref().and_then(|p| p.pointer("/board/week")).map(|w| int(w, "pos")).filter(|p| *p > 0);
        if person.me {
            t("profile.meta.you")
        } else {
            let what = t(if person.relation == "friend" { "profile.meta.friend" } else { "profile.meta.notFriend" });
            pos.map_or(what.clone(), |p| format!("{what} · {}", tp("profile.meta.pos", &[("pos", &p.to_string())])))
        }
    }

    fn top_bar(&mut self, person: &Person, room: Room, cx: &mut Context<Self>) -> Div {
        let from = self.opts.from.as_deref().filter(|f| ["board", "friends", "dash", "themes", "notifications", "roadmap", "notes"].contains(f)).unwrap_or(if self.opts.list.is_empty() { "dash" } else { "board" });
        let back = round_button("pv-back", Some(PREV), t(&format!("profile.back.{from}")), false).tooltip(tip(t("profile.backEsc"))).on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)));
        let unavailable = self.unavailable();
        let mode = (!person.me && self.admin(cx)).then(|| Mode::global(cx));
        let tag = mode.as_ref().filter(|m| m.read(cx).on).map(|_| moderation_tag());
        let left = div().flex().flex_none().items_center().gap(u(12.0)).child(back).when(!unavailable && room != Room::Small, |d| d.children(tag));
        let right = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(u(8.0))
            .when(!unavailable, |d| d.children(self.stepper(room, cx)).children(mode.map(|m| mode_switch(&m, cx))).children(if person.me { privacy::bar(cx) } else { None }));
        div().flex().flex_wrap().items_center().justify_between().gap(u(12.0)).mb(u(12.0)).child(left).child(right)
    }

    /// The list it came from, one by one.
    fn stepper(&self, room: Room, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let list = &self.opts.list;
        if list.is_empty() {
            return None;
        }
        let real = self.data.as_ref().and_then(|p| opt(p, "id")).unwrap_or_else(|| self.id.clone());
        let at = list.iter().position(|x| s(x, "id") == real);
        let can = |x: &&Value| !b(x, "anon") && !s(x, "id").is_empty();
        let to = |x: &Value| s(x, "id");
        let previous = at.and_then(|i| list[..i].iter().rev().find(can)).map(to);
        let next = list[at.map_or(0, |i| i + 1)..].iter().find(can).map(to);
        let arrow = |id: &'static str, glyph: &'static str, to: Option<String>, label: String| {
            let b = div().id(id).flex().items_center().justify_center().size(u(30.0)).rounded_full().role(Role::Button).aria_label(label.clone()).tooltip(tip(label)).child(icon(glyph, 1.0, c("txt2")));
            match to {
                Some(to) => b.cursor(pointer()).tab_index(0).hover(|s| s.bg(ca("accent", 0.18))).focus_visible(|s| s.bg(ca("accent", 0.3))).on_click(cx.listener(move |this, _, window, cx| this.step(to.clone(), window, cx))),
                None => b.opacity(0.35),
            }
        };
        let place = at.map(|i| div().flex().items_baseline().gap(u(5.0)).mr(u(4.0)).child(div().text_color(c("hi")).font_family(mono()).child(format!("#{}", i + 1))).when(room != Room::Small, |d| d.child(tp("profile.step.of", &[("total", &xp::num(list.len() as i64))]))));
        Some(
            div()
                .id("pv-stepper")
                .aria_label(t("profile.step.label"))
                .flex()
                .flex_none()
                .items_center()
                .gap(u(2.0))
                .h(u(36.0))
                .pl(u(14.0))
                .pr(u(4.0))
                .rounded_full()
                .border_1()
                .border_color(ca("accent", 0.16))
                .bg(ca("glass-top", 0.55))
                .text_color(c("txt2"))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                
                .children(place)
                .child(arrow("pv-prev", icons::CHEVRON_UP, previous, t("profile.step.prev")))
                .child(arrow("pv-next", icons::CHEVRON_DOWN, next, t("profile.step.next"))),
        )
    }

    /// Nothing to show of them at all: gone, or out of reach with nothing known. Your own page draws what is on this computer.
    fn unavailable(&self) -> bool {
        self.failed && self.data.is_none() && self.opts.seed.is_none() && !self.me()
    }

    /// Where the hours would be when they aren't yours to see.
    fn lock(&self, person: &Person) -> Div {
        let name = [("name", person.name.as_str())];
        let (title, body) = if person.relation == "friend" { (tp("profile.lock.friendTitle", &name), t("profile.lock.friendBody")) } else { (t("profile.lock.title"), tp("profile.lock.body", &name)) };
        let rc = person.rc;
        let bars = [40.0, 70.0, 55.0, 90.0, 30.0, 62.0, 48.0].map(|h| div().w(u(12.0)).h(relative(h / 100.0)).rounded_t(u(3.0)).bg(rc.opacity(0.18)));
        let lock = div().absolute().inset_0().flex().items_center().justify_center().child(div().flex().items_center().justify_center().size(u(32.0)).rounded_full().bg(c("panel")).border_1().border_color(rc.opacity(0.45)).child(icon(LOCK, 1.6, c("accent-soft"))));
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
            .bg(linear_gradient(180.0, linear_color_stop(rc.opacity(0.1).blend(black().opacity(0.28)), 0.0), linear_color_stop(black().opacity(0.28), 0.7)))
            .text_center()
            .child(div().relative().flex().items_end().gap(u(5.0)).h(u(60.0)).mb(u(10.0)).children(bars).child(lock))
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(18.0)).line_height(relative(1.3)).child(title))
            .child(div().max_w(u(448.0)).text_color(c("txt2")).text_size(u(14.0)).line_height(relative(1.5)).child(body))
    }

    /// The right side: hours, head to head, GitHub's calendar, badges, tokens, comments, how XP works.
    fn main(&mut self, person: &Person, room: Room, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let me = person.me;
        let mut main = div().flex().flex_col().gap(u(20.0)).min_w_0().flex_1();
        if let Some(console) = &self.console
            && Mode::global(cx).read(cx).on
        {
            main = main.child(console.clone());
        }
        let loading = self.data.is_none() && !self.failed;
        // A stranger's hours, before the answer: their place, until it says who sees them.
        let hours = me || !person.hidden || loading;
        main = main.child(if hours {
            let own = Online::global(cx).filter(|_| me).and_then(|o| o.read(cx).state.xp.clone()).and_then(|x| serde_json::to_value(x).ok());
            let strip = own.as_ref().or_else(|| self.data.as_ref().and_then(|p| p.get("strip")).filter(|x| x.is_object()));
            let (who, dim) = if me { (privacy::who(Part::Hours, cx), Part::Hours.off(cx)) } else { (None, false) };
            stats::Hours { x: strip, data: self.data.as_ref(), failed: self.failed && self.data.is_none(), is_self: me, rc: person.rc, width: &self.hours_width, who, dim }.draw()
        } else {
            self.lock(person)
        });
        if person.relation == "friend"
            && let Some(rivalry) = &self.rivalry
        {
            rivalry.update(cx, |r, _| r.narrow = room == Room::Small);
            main = main.child(rivalry.clone());
        }
        main = main.children(self.calendar.clone().filter(|g| g.read(cx).shown()));
        let dim = me && Part::Badges.off(cx);
        self.inventory.update(cx, |i, _| i.dim = dim);
        main = main.child(stats::boxed(person.rc).px(u(20.0)).pt(u(12.0)).pb(u(16.0)).child(self.inventory.clone()));
        if !person.hidden {
            let (who, dim) = if me { (privacy::who(Part::Tokens, cx), Part::Tokens.off(cx)) } else { (None, false) };
            main = main.children(stats::tokens_box(self.data.as_ref().and_then(|p| p.get("tokens")), loading, person.rc, room == Room::Small, who, dim));
        }
        main = main.children(self.comments_box(person, window, cx));
        if me {
            let goal = self.data.as_ref().and_then(|p| p.pointer("/strip/goal")).and_then(Value::as_i64).or_else(|| Online::global(cx)?.read(cx).state.xp.as_ref().map(|x| x.goal)).filter(|g| *g > 0).unwrap_or(3);
            let this = cx.weak_entity();
            main = main.child(stats::how_xp(person.level, goal, self.how_open, room == Room::Small, move |_, cx| {
                let _ = this.update(cx, |p, cx| {
                    p.how_open = !p.how_open;
                    cx.notify();
                });
            }));
        }
        main
    }

    /// The comments, once the person's real id is known, and the scroll to them.
    fn comments_box(&mut self, person: &Person, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.comments.is_none() {
            // Yours has an id too, known from the page's answer or from Messages; "me" is refused here.
            let id = if self.me() || person.me { self.data.as_ref().and_then(|p| opt(p, "id")).or_else(|| Messages::global(cx).map(|m| m.read(cx).me.id.clone())) } else { Some(self.id.clone()) }.filter(|id| !id.is_empty() && id != "me")?;
            let comments = cx.new(|cx| Comments::new(&id, person.me, &person.name, window, cx));
            let open = cx.subscribe_in(&comments, window, |this, _, ev: &CommentsEvent, window, cx| {
                if let CommentsEvent::OpenProfile(id) = ev {
                    open_with(id, Opts { from: this.opts.from.clone(), ..Default::default() }, window, cx);
                }
            });
            let drawn = cx.observe(&comments, |this, _, cx| {
                if this.reveal.is_some() {
                    cx.notify();
                }
            });
            self.comments = Some((comments, [open, drawn]));
        }
        let (comments, _) = self.comments.as_ref()?;
        comments.update(cx, |c, cx| c.set_color(person.rc, cx));
        let shown = comments.read(cx).shown();
        let mut jump = false;
        if let Some(at) = self.reveal
            && (at.elapsed() > Duration::from_secs(6) || shown && self.data.is_some())
        {
            self.reveal = None;
            jump = shown;
        }
        let scroll = self.scroll.clone();
        let there = canvas(
            move |bounds, window, cx| {
                window.defer(cx, move |window, _| {
                    let at = scroll.offset();
                    scroll.set_offset(point(at.x, at.y + scroll.bounds().top() - bounds.top() + px(12.0)));
                    window.refresh();
                })
            },
            |_, _, _, _| (),
        );
        Some(div().relative().when(!shown, |d| d.hidden()).when(jump, |d| d.child(there.absolute().size_full())).child(comments.clone()).into_any_element())
    }

    /// The console over somebody and your own shield, for an admin.
    fn admin_parts(&mut self, person: &Person, window: &mut Window, cx: &mut Context<Self>) {
        if !self.admin(cx) {
            (self.console, self.shield) = (None, None);
            return;
        }
        if person.me {
            if self.shield.is_none() {
                let on = Messages::global(cx).is_some_and(|m| b(&m.read(cx).raw()["me"], "adminShield"));
                self.shield = Some(cx.new(|_| OwnShield::new(on)));
            }
            return;
        }
        match (&self.console, self.admin_view.take()) {
            (Some(console), Some(view)) => console.update(cx, |con, cx| con.set_profile(Some(view), cx)),
            (None, view) => {
                let view = view.or_else(|| self.data.clone());
                let console = cx.new(|cx| Console::new(&self.id, &person.name, person.tag, view, window, cx));
                let mode = Mode::global(cx);
                cx.observe(&mode, |_, _, cx| cx.notify()).detach();
                self.console = Some(console);
            }
            _ => {}
        }
    }

    fn zoomed(&self, person: &Person, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.zoom {
            return None;
        }
        let (drawn, url) = self.picture_now(person, cx);
        let shown = drawn.or_else(|| orbiterm_ui::pictures::picture(&bigger(&url?), 480, cx))?;
        let veil = div()
            .id("pic-zoom")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p(u(40.0))
            .bg(black().opacity(0.8))
            .cursor(CursorStyle::PointingHand)
            .role(Role::Dialog)
            .aria_label(t("profile.picture"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.zoom = false;
                cx.notify();
            }))
            .child(div().size(u(480.0)).max_w_full().max_h_full().shadow(vec![BoxShadow { color: black().opacity(0.7), offset: point(px(0.0), px(24.0)), blur_radius: px(60.0), spread_radius: px(0.0), inset: false }, BoxShadow { color: person.rc.opacity(0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(36.0), spread_radius: px(0.0), inset: false }]).child(img(shown).size_full().rounded(u(4.0)).object_fit(ObjectFit::Contain)));
        Some(deferred(veil).with_priority(5).into_any_element())
    }

    fn page(&mut self, person: &Person, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let room = Room::of(self.width.get());
        let bar = self.top_bar(person, room, cx);
        let content = if self.unavailable() {
            div().flex().items_center().justify_center().min_h(u(256.0)).p(u(32.0)).text_color(c("txt2")).text_size(u(15.0)).text_center().child(t("profile.unavailable"))
        } else {
            let notice = if person.me { privacy::notice(room == Room::Small, cx) } else { None };
            let hero = self.hero(person, room, window, cx);
            let main = self.main(person, room, window, cx);
            let columns = if room == Room::Wide { div().flex().gap(u(20.0)).child(Sticky { width: u(320.0).into(), child: hero.into_any_element() }).child(main) } else { div().flex().flex_col().gap(u(20.0)).child(hero).child(main) };
            div().flex().flex_col().children(notice).child(columns)
        };
        let body = div().id("pv-scroll").flex_1().min_w_0().h_full().overflow_y_scroll().track_scroll(&self.scroll).child(
            div().flex().justify_center().px(u(32.0)).pt(u(20.0)).pb(u(32.0)).child(div().relative().w_full().max_w(u(1374.0)).child(common::measure(&self.width)).child(bar).child(content)),
        );
        let editor = self.edit.as_ref().map(|(e, _)| div().flex_none().h_full().child(e.clone()));
        // The page in its frame (tag at the left, whose page at the right) and the edit panel beside it in its own, 8 apart.
        let framed = orbiterm_ui::panel(t("cloud.view.profile"), self.meta(person)).flex_1().min_w_0().h_full().child(body);
        div()
            .relative()
            .flex()
            .gap(u(8.0))
            .size_full()
            .bg(c("bg"))
            .text_color(c("txt"))
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(u(18.0))
            .child(framed)
            .children(editor)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
            .children(self.nick.as_ref().map(|(n, _)| n.clone()))
            .children(self.zoomed(person, cx))
            .into_any_element()
    }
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

// ---------- the nickname's field ----------

enum NickEvent {
    Set(String),
    Cancel,
}

struct NickPop {
    at: Point<Pixels>,
    field: Entity<InputState>,
    /// They have one already: it can be taken off.
    had: bool,
    _sub: Subscription,
}

impl EventEmitter<NickEvent> for NickPop {}

impl NickPop {
    fn new(at: Point<Pixels>, name: &str, nick: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let had = nick.is_some();
        let field = cx.new(|cx| InputState::new(window, cx).default_value(nick.unwrap_or_default()).placeholder(tp("profile.nick.placeholder", &[("name", name)])));
        let sub = cx.subscribe_in(&field, window, |this, field, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.save(cx),
            InputEvent::Change => {
                let v = field.read(cx).value();
                if v.chars().count() > social::NICKNAME_MAX {
                    let cut: String = v.chars().take(social::NICKNAME_MAX).collect();
                    field.update(cx, |f, cx| {
                        f.set_value(cut.clone(), window, cx);
                        f.set_selected_range(cut.len()..cut.len(), cx);
                    });
                }
            }
            _ => {}
        });
        field.update(cx, |f, cx| {
            f.focus(window, cx);
            f.select_all(window, cx);
        });
        NickPop { at, field, had, _sub: sub }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        cx.emit(NickEvent::Set(self.field.read(cx).value().trim().to_owned()));
    }
}

impl Render for NickPop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::common::act;
        use orbiterm_ui::controls::Look;
        let row = div()
            .flex()
            .justify_end()
            .gap(u(6.0))
            .when(self.had, |d| d.child(act("nick-clear", t("profile.nick.clear"), Look::Plain).on_click(cx.listener(|_, _, _, cx| cx.emit(NickEvent::Set(String::new()))))))
            .child(act("nick-save", t("common.save"), Look::Main).on_click(cx.listener(|this, _, _, cx| this.save(cx))));
        let pop = div()
            .id("nick-pop")
            .occlude()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .w(u(260.0))
            .p(u(10.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(orbiterm_ui::line())
            .bg(c("panel"))
            .shadow_lg()
            .font_family(sans())
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(NickEvent::Cancel);
                }
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(NickEvent::Cancel)))
            .child(orbiterm_ui::field(Input::new(&self.field)))
            .child(row);
        deferred(anchored().position(self.at).snap_to_window_with_margin(px(8.0)).child(pop)).with_priority(2)
    }
}

/// The second sign that the moderation mode is on (moderation.css `.md-tag`): a plate on terminal black slanted at both ends, an
/// orange cell with the `#`, then the word.
fn moderation_tag() -> Div {
    let (ground, cream) = (rgb(0x0f0907), rgb(0xfff1de));
    let slant = u(5.0);
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(5.0))
        .h(u(26.0))
        .ml(u(-4.0))
        .pl(u(10.0))
        .pr(u(12.0))
        .text_color(cream)
        .font_weight(FontWeight::BOLD)
        .child(
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let slant = slant.to_pixels(window.rem_size());
                    let mut plate = PathBuilder::fill();
                    plate.move_to(point(b.left() + slant, b.top()));
                    plate.line_to(point(b.right(), b.top()));
                    plate.line_to(point(b.right() - slant, b.bottom()));
                    plate.line_to(point(b.left(), b.bottom()));
                    plate.close();
                    if let Ok(plate) = plate.build() {
                        window.paint_path(plate, ground);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(div().relative().flex().items_center().justify_center().w(u(10.0)).h(u(13.0)).bg(rgb(0xff8a1a)).text_color(rgb(0x1a0d00)).text_size(u(10.0)).font_weight(FontWeight::EXTRA_BOLD).line_height(relative(1.0)).child("#"))
        .child(div().relative().child(t("profile.admin.tag")))
}
