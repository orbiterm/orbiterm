//! What the friends and messages screens know: the friends, the requests, every conversation, the drafts, and how the live
//! line changes them. One of it for the whole app; the screens read it and listen to its events.

use crate::data::{self, Friend, Me, Request, Who, WhoXp, flag, millis, text};
use crate::sfx;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::client::ApiError;
use orbiterm_cloud::messages::{self, Chat, Message, Quote};
use orbiterm_cloud::social::{self, Friends};
use orbiterm_cloud::{account, orbs};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::{layer, sound};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::time::{Duration, Instant};

/// A friend back after less than this offline isn't news: a dropped connection, a short sleep, the app restarting (BACK_MS).
const BACK_MS: i64 = 10 * 60_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    Sent,
    Sending,
    /// The error's code.
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Msg {
    pub id: i64,
    pub uuid: String,
    pub mine: bool,
    pub at: i64,
    pub body: String,
    pub sealed: bool,
    pub reply: Option<Quote>,
    pub state: Sent,
}

impl Msg {
    /// Whether a click sends it again.
    pub fn can_retry(&self) -> bool {
        matches!(&self.state, Sent::Failed(code) if code != "not_friends" && code != "too_long")
    }

    pub fn can_reply(&self) -> bool {
        self.state == Sent::Sent && !self.sealed
    }
}

#[derive(Clone, Debug)]
pub enum Entry {
    Msg(Msg),
    /// A rocket, kept in the history.
    Attack { id: String, mine: bool, at: i64 },
    /// `key` is its row's: the one just sent keeps it when the API gives its id (None: not yet).
    Nudge { id: Option<String>, key: String, mine: bool, at: i64 },
}

impl Entry {
    pub fn at(&self) -> i64 {
        match self {
            Entry::Msg(m) => m.at,
            Entry::Attack { at, .. } | Entry::Nudge { at, .. } => *at,
        }
    }

    pub fn mine(&self) -> bool {
        match self {
            Entry::Msg(m) => m.mine,
            Entry::Attack { mine, .. } | Entry::Nudge { mine, .. } => *mine,
        }
    }

    pub fn key(&self) -> String {
        match self {
            Entry::Msg(m) => m.uuid.clone(),
            Entry::Attack { id, .. } => format!("atk:{id}"),
            Entry::Nudge { key, .. } => format!("ndg:{key}"),
        }
    }

    pub fn msg(&self) -> Option<&Msg> {
        match self {
            Entry::Msg(m) => Some(m),
            _ => None,
        }
    }

    fn is_msg(&self) -> bool {
        self.msg().is_some()
    }
}

/// How a line sits with the one before it (messages.js: a block starts on a new speaker, a gap, a new day).
#[derive(Clone, Copy, Debug, Default, Hash)]
pub struct Meta {
    pub day: bool,
    pub gap: bool,
    pub head: bool,
    pub new_marker: bool,
}

#[derive(Default)]
pub struct Conv {
    pub entries: Vec<Entry>,
    pub meta: Vec<Meta>,
    pub more: bool,
    pub loaded: bool,
    pub loading: bool,
    /// An older page is on its way.
    pub older: bool,
    pub failed: bool,
    /// Where the unread lines start: the key of the first one.
    pub new_from: Option<String>,
    /// How many were unread when it was opened, until its lines are here to mark them.
    unread: i64,
    /// What each line looks like, to tell which ones changed.
    looks: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub text: String,
    pub code: bool,
    pub lang: String,
}

/// How a conversation changed, for the list that draws it.
#[derive(Clone, Debug)]
pub enum Change {
    /// Opened or loaded: the newest line in view.
    Reset,
    /// The lines `at` are `now` lines now. `fresh`: the one that just came, which slides in.
    Lines { at: Range<usize>, now: usize, fresh: Option<String> },
    /// Older lines came in above (this many), or none did.
    Older(usize),
}

#[derive(Clone, Debug)]
pub enum NoticeKind {
    Message { friend: String, who: Who, body: String },
    Request(Request),
    Friend { friend: String, who: Who },
    Online { friend: String },
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: NoticeKind,
    /// When it happened (a message's own time), in milliseconds.
    pub at: i64,
}

/// Where a request was answered, or a friend renamed: each place has its own words for how it went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Friends,
    /// A person's profile page: removing a friend fails with its own words.
    Profile,
    Banner,
    Notice,
    Chat,
}

pub enum MessagesEvent {
    /// The friends, the requests, the tabs or the unread counts.
    Friends,
    Conv(String, Change),
    Notice(Box<Notice>),
    /// A request was answered or taken back: its notice goes.
    RequestGone(String),
    /// A request was answered here, or that failed.
    Answered { request: String, ok: bool },
    /// A friend nudged you with their chat open: the chat window shakes, or their tab does.
    Shake(String),
    /// Yours went out.
    Nudged(String),
    /// A chat was opened, this friend's: the chat window comes to the front (`chat_window` does it once it has started).
    Open(String),
    /// Somebody asked for this person's page ("me": yours). The app shows it.
    Profile(String),
}

pub struct Messages {
    friends: Friends,
    pub me: Me,
    pub list: Vec<Friend>,
    pub incoming: Vec<Request>,
    pub outgoing: Vec<Request>,
    pub loaded: bool,
    pub loading: bool,
    pub offline: bool,
    pub convs: HashMap<String, Conv>,
    pub drafts: HashMap<String, Draft>,
    /// The chats open as tabs, in order, and the one in front. None open: the chat window is closed.
    pub tabs: Vec<String>,
    pub front: Option<String>,
    /// Tabs whose friend nudged while another one was in front.
    pub nudged: HashSet<String>,
    /// Requests that came while the app was open, until the friends page showed them.
    pub fresh: HashSet<String>,
    /// Requests whose answer is on its way.
    pub answering: HashSet<String>,
    /// Friends made just now, for the tint their card comes in with.
    pub joined: HashMap<String, Instant>,
    /// Something of the app holds the whole screen (a level-up, a ship attack): no nudge sounds or shakes then.
    pub held: bool,
    /// Your picture and what the server says of your level, for your own lines.
    avatar: Option<String>,
    /// What an open chat called its friend, for when they aren't one any more.
    names: HashMap<String, String>,
    offline_at: HashMap<String, i64>,
    /// The chat window is really on the screen.
    seen: bool,
    /// The API's clock minus this computer's, in milliseconds.
    skew: i64,
    /// Nudges on their way, one at a time.
    nudging: bool,
    /// The open chats the API was told of.
    told: Option<Vec<String>>,
    telling: bool,
    tell: Option<Task<()>>,
    /// What came before the friends did.
    late: Vec<Value>,
    hello: bool,
    online: Option<Subscription>,
}

impl EventEmitter<MessagesEvent> for Messages {}

struct Current(Entity<Messages>);
impl Global for Current {}

impl Messages {
    /// Makes the store and ties it to the live line when there is one. Once, before the first screen.
    pub fn init(cx: &mut App) -> Entity<Messages> {
        if let Some(c) = cx.try_global::<Current>() {
            return c.0.clone();
        }
        let me = cx.new(|cx| {
            let mut store = Messages {
                friends: Friends::default(),
                me: Me::default(),
                list: Vec::new(),
                incoming: Vec::new(),
                outgoing: Vec::new(),
                loaded: false,
                loading: false,
                offline: false,
                convs: HashMap::new(),
                drafts: HashMap::new(),
                tabs: Vec::new(),
                front: None,
                nudged: HashSet::new(),
                fresh: HashSet::new(),
                answering: HashSet::new(),
                joined: HashMap::new(),
                held: false,
                avatar: None,
                names: HashMap::new(),
                offline_at: HashMap::new(),
                seen: false,
                skew: 0,
                nudging: false,
                told: None,
                telling: false,
                tell: None,
                late: Vec::new(),
                hello: false,
                online: None,
            };
            if let Some(o) = Online::global(cx) {
                store.online = Some(cx.subscribe(&o, |this: &mut Messages, _, ev: &OnlineEvent, cx| match ev {
                    OnlineEvent::Live(v) => this.live(v, cx),
                    OnlineEvent::State => this.state_changed(cx),
                    _ => {}
                }));
                store.state_changed(cx);
            }
            store
        });
        cx.set_global(Current(me.clone()));
        me
    }

    pub fn global(cx: &App) -> Option<Entity<Messages>> {
        Some(cx.try_global::<Current>()?.0.clone())
    }

    fn state_changed(&mut self, cx: &mut Context<Self>) {
        let Some(o) = Online::global(cx) else { return };
        match o.read(cx).state.registered {
            Some(true) if !self.loaded && !self.loading && !self.offline => self.load(cx),
            Some(false) if self.loaded => {
                self.forget();
                self.friends.clear();
                self.apply(Value::Null);
                self.loaded = false;
                self.changed(cx);
            }
            _ => {}
        }
    }

    /// Signed out, or into another account: nothing kept belongs to who is here now.
    fn forget(&mut self) {
        self.convs.clear();
        self.drafts.clear();
        self.tabs.clear();
        self.front = None;
        self.nudged.clear();
        self.names.clear();
        self.fresh.clear();
        self.avatar = None;
    }

    fn changed(&self, cx: &mut Context<Self>) {
        cx.emit(MessagesEvent::Friends);
        cx.notify();
    }

    /// The app this one replaces runs beside it: what others do sounds and shows there.
    fn beside(cx: &App) -> bool {
        Online::global(cx).is_some_and(|o| o.read(cx).state.beside)
    }

    fn heard(name: &'static str, cx: &App) {
        if !Self::beside(cx) {
            sfx(name);
        }
    }

    // ----- the snapshot -----

    /// Fills the store from a snapshot, as the API answers `GET v1/social`. Null: from what the live line changed in it.
    pub fn apply(&mut self, snap: Value) {
        if let Some(now) = snap.get("now").and_then(Value::as_f64) {
            self.skew = now as i64 - data::now();
        }
        if !snap.is_null() {
            self.friends.set(snap);
        }
        let s = self.friends.get().unwrap_or(&Value::Null);
        self.me = Me::from(&s["me"]);
        self.list = s["friends"].as_array().into_iter().flatten().map(Friend::from).collect();
        self.incoming = s["incoming"].as_array().into_iter().flatten().map(|r| Request::from(r, "from")).collect();
        self.outgoing = s["outgoing"].as_array().into_iter().flatten().map(|r| Request::from(r, "to")).collect();
        for id in &self.tabs {
            if let Some(f) = self.list.iter().find(|f| f.id == *id) {
                self.names.insert(id.clone(), f.short());
            }
        }
        sound::set_quiet(self.dnd());
    }

    /// The snapshot as the API gave it, with what the live line changed since. Null before the first and when signed out.
    /// `MessagesEvent::Friends` comes after each change of it.
    pub fn raw(&self) -> &Value {
        self.friends.get().unwrap_or(&Value::Null)
    }

    /// Loads the snapshot again from the server.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        let task = online::ask(cx, social::snapshot);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                m.loading = false;
                match r {
                    Ok(v) => m.snapshot(v, cx),
                    Err(e) => {
                        m.offline = true;
                        tracing::debug!("friends: {}", e.code);
                    }
                }
                for ev in std::mem::take(&mut m.late) {
                    m.happened(&ev, false, true, cx);
                }
                m.changed(cx);
            });
        })
        .detach();
        self.changed(cx);
    }

    /// A snapshot came.
    pub fn snapshot(&mut self, snap: Value, cx: &mut Context<Self>) {
        let was = std::mem::take(&mut self.me.id);
        let now = text(&snap["me"], "id");
        if !was.is_empty() && was != now {
            self.forget();
        }
        self.loaded = true;
        self.offline = false;
        self.apply(snap);
        // A chat asked for before the friends were here, of somebody who isn't one.
        let list = &self.list;
        let kept = &self.convs;
        self.tabs.retain(|t| list.iter().any(|f| f.id == *t) || kept.get(t).is_some_and(|c| c.loaded || !c.entries.is_empty()));
        if self.front.as_ref().is_some_and(|f| !self.tabs.contains(f)) {
            self.front = self.tabs.first().cloned();
        }
        if std::mem::take(&mut self.hello) {
            self.retry_offline(cx);
            // Anything missed is in a fresh copy of each conversation: the one in front now, the others when they are opened.
            self.convs.values_mut().for_each(|c| c.loaded = false);
            self.announce(true, cx);
        }
        if let Some(id) = self.front.clone().filter(|id| self.friend(id).is_some()) {
            self.load_chat(&id, cx);
        }
    }

    /// Your picture, for your own lines (asked for when a chat window opens).
    pub fn load_me(&self, cx: &mut Context<Self>) {
        let task = online::ask(cx, account::get);
        cx.spawn(async move |this, cx| {
            if let Ok(a) = task.await {
                let _ = this.update(cx, |m, cx| {
                    if m.avatar != a.avatar {
                        m.avatar = a.avatar;
                        m.changed(cx);
                    }
                });
            }
        })
        .detach();
    }

    // ----- which chats are open -----

    /// The chat window came on the screen, or went (covered, minimized, the app hidden).
    pub fn set_seen(&mut self, seen: bool, cx: &mut Context<Self>) {
        if self.seen != seen {
            self.seen = seen;
            self.announce(false, cx);
        }
    }

    /// Tells the API which chats are open on the screen, so a friend's nudge only works while you are in their chat: a little
    /// after the last change, only when it changed, and again on every connect (the API forgets it with the connection).
    fn announce(&mut self, force: bool, cx: &mut Context<Self>) {
        if force {
            self.told = None;
        }
        // The one on its way looks again when it is done.
        if self.telling {
            return;
        }
        self.tell = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            loop {
                let ask = this.update(cx, |m, cx| {
                    let mut ids = if m.seen { m.tabs.clone() } else { Vec::new() };
                    ids.sort();
                    ids.truncate(32);
                    if m.told.as_ref() == Some(&ids) {
                        return None;
                    }
                    m.told = Some(ids.clone());
                    m.telling = true;
                    Some(online::ask(cx, move |c| social::open_chats(c, &ids)))
                });
                let Ok(Some(ask)) = ask else { return };
                let ok = ask.await.is_ok();
                let again = this.update(cx, |m, _| {
                    m.telling = false;
                    // Sent again with the next change.
                    if !ok {
                        m.told = None;
                    }
                    ok
                });
                if !matches!(again, Ok(true)) {
                    return;
                }
            }
        }));
    }

    pub fn friend(&self, id: &str) -> Option<&Friend> {
        self.list.iter().find(|f| f.id == id)
    }

    /// Who a line, a tab or a card is about: a friend, you ("me"), or someone who isn't a friend any more.
    pub fn who(&self, id: &str, cx: &App) -> Who {
        if id == "me" {
            let xp = Online::global(cx).and_then(|o| o.read(cx).state.xp.clone());
            return Who {
                id: "me".into(),
                me: true,
                short: self.me.name.clone(),
                handle: format!("{}{}", self.me.name, data::tag4(self.me.tag)),
                tag: self.me.tag,
                presence: self.me.status.clone(),
                avatar: self.avatar.clone(),
                admin: self.me.admin,
                xp: xp.map(|x| WhoXp { level: x.level, today: x.today, total: Some(x.total), ..Default::default() }),
                ..Default::default()
            };
        }
        match self.friend(id) {
            Some(f) => Who::from(f),
            None => Who { id: id.into(), gone: true, short: self.name_of(id), presence: "offline".into(), ..Default::default() },
        }
    }

    /// What you call them: the nickname, else their name without its tag.
    pub fn name_of(&self, id: &str) -> String {
        self.friend(id).map(Friend::short).or_else(|| self.names.get(id).cloned()).unwrap_or_else(|| t("messages.chat.them"))
    }

    /// Whose chats are open, as tabs of the chat window: what they do is seen there, and shows no card (messages.js
    /// `showing`). `MessagesEvent::Friends` comes when it changes.
    pub fn showing(&self) -> Vec<String> {
        self.tabs.clone()
    }

    fn unread_of(&self, id: &str) -> i64 {
        self.friend(id).map_or(0, Friend::unread_all)
    }

    /// Unread messages, unseen rockets and unread nudges of all friends (the Friends badge; requests are `incoming`).
    pub fn unread(&self) -> i64 {
        self.friends.unread()
    }

    pub fn dnd(&self) -> bool {
        self.me.status == "dnd"
    }

    /// The API's clock, in milliseconds.
    pub fn now(&self) -> i64 {
        data::now() + self.skew
    }

    // ----- the live line -----

    /// A notice in the corner; none on do not disturb.
    fn notice(&mut self, kind: NoticeKind, at: i64, cx: &mut Context<Self>) {
        if !self.dnd() && !Self::beside(cx) {
            cx.emit(MessagesEvent::Notice(Box::new(Notice { kind, at })));
        }
    }

    /// One thing the live line said.
    pub fn live(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let kind = text(ev, "type");
        let was_offline = kind == "presence" && self.friend(text(ev, "id")).is_some_and(|f| f.presence == "offline");
        let after = self.friends.event(ev);
        if after.reload {
            match kind {
                "hello" => self.hello = true,
                "unsealed" => {
                    if let Some(c) = self.convs.get_mut(text(ev, "with")) {
                        c.loaded = false;
                    }
                }
                "orb_settings" | "attack_seen" => {}
                // Before the friends are here: heard once they are.
                _ => self.late.push(ev.clone()),
            }
            return self.load(cx);
        }
        self.happened(ev, after.floored, was_offline, cx);
    }

    fn happened(&mut self, ev: &Value, floored: bool, was_offline: bool, cx: &mut Context<Self>) {
        const SHOWN: [&str; 20] = [
            "request", "outgoing", "request_gone", "friend", "unfriended", "presence", "status", "attack_state", "attack_curbs", "attack_landed",
            "attack_seen", "nudge", "nudge_reset", "caps", "nudge_chat", "nudge_state", "message", "read", "nickname", "friend_xp",
        ];
        let kind = text(ev, "type");
        // The rest of the line (the feed, notes, XP) isn't on these screens: nothing is drawn again for it.
        if !SHOWN.contains(&kind) && !matches!(kind, "settings" | "orb") {
            return;
        }
        self.apply(Value::Null);
        match kind {
            "message" => self.message(ev, cx),
            "nudge" => self.nudge_came(&ev["nudge"], floored, cx),
            "attack_landed" => {
                let a = &ev["attack"];
                let (who, mine) = (text(a, "with"), flag(a, "mine"));
                self.put(who, Entry::Attack { id: id_text(a), mine, at: millis(a.get("at")) }, cx);
                if !mine && self.front.as_deref() == Some(who) {
                    self.read(who, cx);
                }
            }
            "request" => {
                let r = Request::from(&ev["request"], "from");
                self.fresh.insert(r.id.clone());
                Self::heard("request", cx);
                let at = r.at;
                self.notice(NoticeKind::Request(r), at, cx);
            }
            "request_gone" => cx.emit(MessagesEvent::RequestGone(text(ev, "id").into())),
            "friend" => {
                if let Some(id) = ev.get("requestId").and_then(Value::as_str) {
                    cx.emit(MessagesEvent::RequestGone(id.into()));
                }
                if flag(ev, "accepted") {
                    Self::heard("friend", cx);
                    let f = Friend::from(&ev["friend"]);
                    self.notice(NoticeKind::Friend { friend: f.id.clone(), who: Who::from(&f) }, self.now(), cx);
                }
            }
            "presence" => {
                let id = text(ev, "id");
                if text(ev, "presence") == "offline" {
                    self.offline_at.insert(id.into(), data::now());
                } else if was_offline
                    && self.friend(id).is_some_and(Friend::on)
                    && data::now() - self.offline_at.get(id).copied().unwrap_or(0) >= BACK_MS
                    && !self.tabs.iter().any(|t| t == id)
                {
                    self.notice(NoticeKind::Online { friend: id.into() }, self.now(), cx);
                }
            }
            _ => {}
        }
        self.changed(cx);
    }

    fn message(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let who = text(ev, "with");
        let Ok(m) = serde_json::from_value::<Message>(ev["message"].clone()) else { return };
        let m = msg_from(&m);
        let (mine, at, body) = (m.mine, m.at, data::preview(&m.body, m.sealed));
        self.put(who, Entry::Msg(m), cx);
        if mine {
            return;
        }
        // In front it is read; another tab lights up. No notice for either.
        Self::heard("message", cx);
        if self.front.as_deref() == Some(who) {
            self.read(who, cx);
        } else if !self.tabs.iter().any(|t| t == who) {
            let from = match self.friend(who) {
                Some(f) => Who::from(f),
                None => Who::from(&Friend::from(&ev["from"])),
            };
            self.notice(NoticeKind::Message { friend: who.into(), who: from, body }, at, cx);
        }
    }

    /// A friend's nudge shows only in their open chat: its line, a buzz and a shake. `floored`: a second one within a minute has
    /// only its line. With the chat closed nothing is said of it (their app was told that it is closed).
    fn nudge_came(&mut self, n: &Value, floored: bool, cx: &mut Context<Self>) {
        let (who, mine) = (text(n, "with"), flag(n, "mine"));
        let id = id_text(n);
        self.put(who, Entry::Nudge { key: id.clone(), id: Some(id), mine, at: millis(n.get("at")) }, cx);
        if mine || !self.tabs.iter().any(|t| t == who) {
            return;
        }
        if self.front.as_deref() == Some(who) {
            self.read(who, cx);
        } else {
            self.nudged.insert(who.into());
        }
        if !floored {
            if self.seen && !self.held && !self.dnd() {
                Self::heard("nudge", cx);
            }
            cx.emit(MessagesEvent::Shake(who.into()));
        }
    }

    // ----- conversations -----

    fn conv(&mut self, id: &str) -> &mut Conv {
        self.convs.entry(id.to_owned()).or_default()
    }

    /// Puts a line that came live in its place, unless it is there (the echo of one sent here).
    fn put(&mut self, who: &str, e: Entry, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(who).filter(|c| c.loaded) else { return };
        let had = match &e {
            Entry::Msg(new) => c.entries.iter_mut().rev().find(|x| x.msg().is_some_and(|m| m.uuid == new.uuid || (m.id == new.id && new.id > 0))),
            Entry::Attack { id: new, .. } => c.entries.iter_mut().find(|x| matches!(x, Entry::Attack { id, .. } if id == new)),
            Entry::Nudge { id: new, mine, .. } => {
                let there = c.entries.iter().any(|x| matches!(x, Entry::Nudge { id, .. } if id == new));
                // Yours on its way takes the id its echo brings.
                c.entries.iter_mut().find(|x| matches!(x, Entry::Nudge { id, .. } if if there { id == new } else { *mine && id.is_none() }))
            }
        };
        let mut fresh = None;
        match (had, e) {
            (Some(Entry::Nudge { id, at, .. }), Entry::Nudge { id: new, at: when, .. }) => (*id, *at) = (new, when),
            (Some(old), e) => *old = e,
            (None, e) => {
                fresh = Some(e.key());
                c.entries.push(e);
            }
        }
        self.settle(who, fresh, cx);
    }

    /// After any change of the lines: their order, how each sits with the one before it, and what the list has to draw again.
    fn settle(&mut self, who: &str, fresh: Option<String>, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(who) else { return };
        let (old, now) = c.arrange();
        if old.is_empty() && now == 0 {
            return;
        }
        cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Lines { at: old, now, fresh }));
        cx.notify();
    }

    /// Opens a chat as a tab and brings it to the front. Without an id: the one that was, else the first friend with something
    /// unread, else the first friend. False when that is nobody's.
    pub fn open(&mut self, id: Option<&str>, cx: &mut Context<Self>) -> bool {
        let pick = || self.list.iter().find(|f| f.unread_all() > 0).or(self.list.first()).map(|f| f.id.clone());
        let Some(id) = id.map(str::to_owned).or_else(|| self.front.clone()).or_else(pick) else { return false };
        if self.loaded && self.friend(&id).is_none() && !self.tabs.contains(&id) {
            return false;
        }
        self.show(&id, cx);
        cx.emit(MessagesEvent::Open(id));
        true
    }

    /// A chat to the front, as a tab: its unread lines get the "new messages" line above them, and count as read once they are
    /// here.
    pub fn show(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|t| t == id) {
            self.tabs.push(id.to_owned());
        }
        if self.front.as_deref() != Some(id) {
            self.unmark(cx);
            self.front = Some(id.to_owned());
        }
        self.nudged.remove(id);
        let unread = self.unread_of(id);
        if unread > 0 {
            self.conv(id).unread = unread;
        }
        if self.convs.get(id).is_some_and(|c| c.loaded) {
            self.look_at(id, cx);
        } else {
            self.load_chat(id, cx);
        }
        self.apply(Value::Null);
        self.announce(false, cx);
        self.changed(cx);
    }

    /// The lines of the chat in front are here.
    fn look_at(&mut self, id: &str, cx: &mut Context<Self>) {
        let c = self.conv(id);
        let n = std::mem::take(&mut c.unread);
        if n > 0 {
            c.new_from = c.entries.iter().rev().filter(|e| !e.mine()).nth(n as usize - 1).map(Entry::key);
            self.settle(id, None, cx);
        }
        if self.unread_of(id) > 0 {
            self.read(id, cx);
        }
    }

    /// The "new messages" line of the chat in front has done its job.
    fn unmark(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.front.clone()
            && self.convs.get_mut(&id).is_some_and(|c| c.new_from.take().is_some())
        {
            self.settle(&id, None, cx);
        }
    }

    /// Closes a tab; the last one closes the window.
    pub fn close(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(at) = self.tabs.iter().position(|t| t == id) else { return };
        if self.tabs.len() == 1 {
            return self.close_all(cx);
        }
        if self.front.as_deref() == Some(id) {
            self.unmark(cx);
            self.front = None;
        }
        self.tabs.remove(at);
        self.nudged.remove(id);
        if self.front.is_none() {
            let next = self.tabs[at.min(self.tabs.len() - 1)].clone();
            return self.show(&next, cx);
        }
        self.announce(false, cx);
        self.changed(cx);
    }

    /// Closes the chat window with all its tabs. What was being written stays for next time.
    pub fn close_all(&mut self, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        self.unmark(cx);
        self.tabs.clear();
        self.nudged.clear();
        self.front = None;
        self.announce(false, cx);
        self.changed(cx);
    }

    /// The first page of a conversation, unless it is here or on its way.
    pub fn load_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        let c = self.conv(id);
        if c.loaded || c.loading {
            return;
        }
        (c.loading, c.failed) = (true, false);
        // The grey shapes of a conversation that isn't here; one kept from before stays on the screen meanwhile.
        if c.entries.is_empty() {
            cx.emit(MessagesEvent::Conv(id.to_owned(), Change::Reset));
        }
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| messages::chat(cl, &who, None))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| match r {
                Ok(chat) => m.fill(&who, chat, cx),
                Err(e) => {
                    let Some(c) = m.convs.get_mut(&who) else { return };
                    (c.loading, c.failed) = (false, true);
                    tracing::debug!("chat: {}", e.code);
                    cx.emit(MessagesEvent::Conv(who.clone(), Change::Older(0)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A first page, from the server or made up: what is being sent, or failed, stays after it.
    pub fn fill(&mut self, who: &str, chat: Chat, cx: &mut Context<Self>) {
        let c = self.conv(who);
        let first = c.entries.is_empty();
        let mut entries = entries_of(&chat);
        for k in c.entries.drain(..) {
            let keep = match &k {
                Entry::Msg(m) => m.state != Sent::Sent && !entries.iter().any(|e| e.key() == m.uuid),
                Entry::Nudge { id, .. } => id.is_none(),
                Entry::Attack { .. } => false,
            };
            if keep {
                entries.push(k);
            }
        }
        c.entries = entries;
        c.more = chat.more;
        (c.loaded, c.loading, c.failed) = (true, false, false);
        let front = self.front.as_deref() == Some(who);
        if first {
            self.conv(who).arrange();
            cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Reset));
        } else {
            self.settle(who, None, cx);
        }
        if front {
            self.look_at(who, cx);
        }
        cx.notify();
    }

    /// An older page, above what is there.
    pub fn load_older(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(id) else { return };
        if !c.more || c.loading || c.older {
            return;
        }
        let Some(first) = c.entries.iter().find_map(|e| e.msg().filter(|m| m.id > 0).map(|m| m.id)) else { return };
        c.older = true;
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| messages::chat(cl, &who, Some(first)))
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                let Some(c) = m.convs.get_mut(&who) else { return };
                c.older = false;
                let had = c.entries.len();
                if let Ok(chat) = r {
                    let mut all = entries_of(&chat);
                    all.retain(|e| !c.entries.iter().any(|x| x.key() == e.key()));
                    all.append(&mut c.entries);
                    c.entries = all;
                    c.more = chat.more;
                    c.arrange();
                }
                let came = c.entries.len() - had;
                cx.emit(MessagesEvent::Conv(who.clone(), Change::Older(came)));
                cx.notify();
            });
        })
        .detach();
    }

    /// Marks a chat read, here and on the server.
    pub fn read(&mut self, id: &str, cx: &mut Context<Self>) {
        self.friends.event(&json!({ "type": "read", "with": id }));
        self.apply(Value::Null);
        let who = id.to_owned();
        online::ask(cx, move |cl| messages::mark_read(cl, &who)).detach();
        self.changed(cx);
    }

    // ----- sending -----

    pub fn draft(&self, id: &str) -> Draft {
        self.drafts.get(id).cloned().unwrap_or_default()
    }

    pub fn set_draft(&mut self, id: &str, d: Draft) {
        if d.text.is_empty() && !d.code {
            self.drafts.remove(id);
        } else {
            self.drafts.insert(id.to_owned(), d);
        }
    }

    /// Sends a text: a line at once, then the server.
    pub fn send(&mut self, id: &str, body: String, reply: Option<Quote>, cx: &mut Context<Self>) {
        let uuid = uuid::Uuid::new_v4().to_string();
        let m = Msg { id: 0, uuid: uuid.clone(), mine: true, at: self.now(), body, sealed: false, reply, state: Sent::Sending };
        let c = self.conv(id);
        // Answered: the "new messages" line has done its job.
        c.new_from = None;
        c.entries.push(Entry::Msg(m));
        sfx("send");
        self.settle(id, Some(uuid.clone()), cx);
        self.transmit(id, &uuid, cx);
    }

    fn transmit(&mut self, id: &str, uuid: &str, cx: &mut Context<Self>) {
        let Some(m) = self.line(id, uuid).cloned() else { return };
        let (who, uuid) = (id.to_owned(), uuid.to_owned());
        let task = {
            let (who, uuid) = (who.clone(), uuid.clone());
            online::ask(cx, move |cl| {
                let r = m.reply.as_ref().map(|q| messages::Reply { uuid: q.uuid.as_deref().unwrap_or(""), mine: q.who == "me", text: &q.text });
                messages::send(cl, &who, &uuid, &m.body, r.as_ref())
            })
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| s.sent(&who, &uuid, r.map_err(|e: ApiError| e.code), cx));
        })
        .detach();
    }

    fn line(&mut self, id: &str, uuid: &str) -> Option<&mut Msg> {
        self.convs.get_mut(id)?.entries.iter_mut().find_map(|e| match e {
            Entry::Msg(m) if m.uuid == uuid => Some(m),
            _ => None,
        })
    }

    fn sent(&mut self, who: &str, uuid: &str, r: Result<Message, String>, cx: &mut Context<Self>) {
        let Some(m) = self.line(who, uuid) else { return };
        match r {
            Ok(new) => *m = msg_from(&new),
            // Its live echo may have come although the answer didn't: then it is there.
            Err(code) if m.state == Sent::Sending => m.state = Sent::Failed(code),
            Err(_) => return,
        }
        self.settle(who, None, cx);
    }

    /// Sends a failed message again (with the same uuid, so it can't arrive twice).
    pub fn retry(&mut self, id: &str, uuid: &str, cx: &mut Context<Self>) {
        let Some(m) = self.line(id, uuid).filter(|m| m.can_retry()) else { return };
        m.state = Sent::Sending;
        self.settle(id, None, cx);
        self.transmit(id, uuid, cx);
    }

    /// The line is back: what failed for want of it goes again.
    fn retry_offline(&mut self, cx: &mut Context<Self>) {
        let failed = |e: &Entry| e.msg().filter(|m| m.state == Sent::Failed("offline".into())).map(|m| m.uuid.clone());
        let again: Vec<(String, String)> = self.convs.iter().flat_map(|(id, c)| c.entries.iter().filter_map(failed).map(|u| (id.clone(), u))).collect();
        for (id, uuid) in again {
            self.retry(&id, &uuid, cx);
        }
    }

    /// A reply written in a notice: it goes out without its chat being opened. When it can't, a word says so.
    pub fn reply(&mut self, id: &str, body: String, cx: &mut Context<Self>) {
        sfx("send");
        // Answering it means it was read.
        if self.unread_of(id) > 0 {
            self.read(id, cx);
        }
        let who = id.to_owned();
        let uuid = uuid::Uuid::new_v4().to_string();
        let task = online::ask(cx, move |cl| messages::send(cl, &who, &uuid, &body, None));
        cx.spawn(async move |this, cx| {
            if let Err(e) = task.await {
                let _ = this.update(cx, |_, cx| layer::toast_error(t(if e.is_offline() { "messages.notSent.offline" } else { "messages.notSent.notFriends" }), cx));
            }
        })
        .detach();
    }

    // ----- the nudge -----

    /// What the nudge button can do now.
    pub fn nudge_state(&self, f: &Friend) -> Nudge {
        if !self.loaded {
            return Nudge::Down;
        }
        if !self.me.nudges {
            return Nudge::MineOff;
        }
        match f.presence.as_str() {
            "offline" | "" => return Nudge::Offline,
            "dnd" => return Nudge::Dnd,
            _ => {}
        }
        if f.nudge.off {
            return Nudge::Off;
        }
        if f.nudge.outdated {
            return Nudge::Outdated;
        }
        let left = (f.nudge.ready_at - self.now() + 999).div_euclid(1000);
        if left > 0 {
            return if f.nudge.why == "unanswered" { Nudge::Streak(left) } else { Nudge::Wait(left) };
        }
        if f.nudge.away {
            return Nudge::Away;
        }
        match (self.me.nudge_price, self.me.balance) {
            (Some(price), Some(balance)) if balance < price => Nudge::Orb,
            _ => Nudge::Ready,
        }
    }

    /// Sends a nudge: the line at once, then the server. Says why when it doesn't go; `Nudged` when it does.
    pub fn nudge(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(f) = self.friend(id) else { return };
        let state = self.nudge_state(f);
        if state != Nudge::Ready {
            return layer::toast(state.text(&self.name_of(id), self), cx);
        }
        // One at a time: a double click sends one and sounds once.
        if std::mem::replace(&mut self.nudging, true) {
            return;
        }
        let key = format!("tmp{}", uuid::Uuid::new_v4());
        let at = self.now();
        self.conv(id).entries.push(Entry::Nudge { id: None, key: key.clone(), mine: true, at });
        self.settle(id, Some(format!("ndg:{key}")), cx);
        sfx("nudgeOut");
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| social::nudge(cl, &who))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| m.nudge_answered(&who, &key, r.map_err(|e| e.code), cx));
        })
        .detach();
    }

    fn nudge_answered(&mut self, who: &str, key: &str, r: Result<Value, String>, cx: &mut Context<Self>) {
        self.nudging = false;
        let why = match &r {
            Err(code) if code == "not_friends" => "not_friends",
            Err(_) => "down",
            Ok(v) if v.get("sent") == Some(&Value::Bool(false)) => text(v, "why"),
            Ok(_) => "",
        };
        if let Ok(v) = &r {
            if let Some(now) = v.get("now").and_then(Value::as_i64) {
                self.skew = now - data::now();
            }
            self.friends.nudge_answer(who, v);
            self.apply(Value::Null);
        }
        let went = r.is_ok() && why.is_empty();
        if let Some(c) = self.convs.get_mut(who) {
            let ours = |e: &Entry| matches!(e, Entry::Nudge { key: k, .. } if k == key);
            let id = r.as_ref().map(|v| id_text(&v["nudge"])).unwrap_or_default();
            // The live echo may have come first, as a line of its own: that one stays.
            let twice = c.entries.iter().any(|e| !ours(e) && matches!(e, Entry::Nudge { id: Some(i), .. } if *i == id));
            if !went || twice {
                c.entries.retain(|e| !ours(e));
            } else if let (Some(Entry::Nudge { id: old, at, .. }), Ok(v)) = (c.entries.iter_mut().find(|e| ours(e)), &r) {
                *old = Some(id);
                *at = millis(v["nudge"].get("at"));
            }
            self.settle(who, None, cx);
        }
        if went {
            cx.emit(MessagesEvent::Nudged(who.to_owned()));
        } else if self.front.as_deref() == Some(who) {
            let now = self.friend(who).map(|f| self.nudge_state(f)).filter(|n| *n != Nudge::Ready).unwrap_or(match why {
                "not_friends" => Nudge::NotFriends,
                "off" => Nudge::Off,
                "outdated" => Nudge::Outdated,
                "away" => Nudge::Away,
                "mine_off" => Nudge::MineOff,
                "orb" => Nudge::Orb,
                "offline" => Nudge::Offline,
                "dnd" => Nudge::Dnd,
                "down" => Nudge::Down,
                _ => Nudge::Ready,
            });
            let said = now.text(&self.name_of(who), self);
            layer::toast(if said.is_empty() { t("messages.ndg.fail") } else { said }, cx);
        }
        self.changed(cx);
    }

    // ----- people -----

    /// Accepts or declines a request (or takes back one you sent).
    pub fn answer(&mut self, request: &str, yes: bool, place: Place, cx: &mut Context<Self>) {
        if !self.answering.insert(request.to_owned()) {
            return;
        }
        let id = request.to_owned();
        let task = {
            let id = id.clone();
            online::ask(cx, move |c| if yes { social::accept(c, &id) } else { social::decline_request(c, &id) })
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                m.answering.remove(&id);
                let ok = r.is_ok();
                match r {
                    Ok(v) => {
                        sfx(if yes { "accept" } else { "decline" });
                        let friend = v.get("friend").filter(|f| yes && f.is_object());
                        match friend {
                            Some(f) => {
                                let who = Friend::from(f);
                                m.live(&json!({ "type": "friend", "requestId": id, "friend": f, "accepted": false }), cx);
                                match place {
                                    Place::Friends => m.join(&who.id, cx),
                                    Place::Banner => layer::toast(tp("leaderboard.nowFriends", &[("handle", &who.handle())]), cx),
                                    _ => _ = m.open(Some(&who.id), cx),
                                }
                                // Their picture and level come with the list.
                                m.load(cx);
                            }
                            None => m.live(&json!({ "type": "request_gone", "id": id }), cx),
                        }
                    }
                    Err(e) if place != Place::Notice => layer::toast_error(e.message(), cx),
                    Err(_) => {}
                }
                cx.emit(MessagesEvent::Answered { request: id, ok });
                m.changed(cx);
            });
        })
        .detach();
        self.changed(cx);
    }

    /// The tint a new friend's card comes in with goes after a moment.
    fn join(&mut self, id: &str, cx: &mut Context<Self>) {
        self.joined.insert(id.to_owned(), Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600)).await;
            let _ = this.update(cx, |m, cx| {
                m.joined.retain(|_, at| at.elapsed() < Duration::from_millis(1500));
                m.changed(cx);
            });
        })
        .detach();
    }

    pub fn remove(&mut self, id: &str, place: Place, cx: &mut Context<Self>) {
        let Some(name) = self.friend(id).map(Friend::handle) else { return };
        let id = id.to_owned();
        let task = {
            let id = id.clone();
            online::ask(cx, move |c| social::remove_friend(c, &id))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| match r {
                Ok(_) => {
                    m.live(&json!({ "type": "unfriended", "id": id }), cx);
                    // The profile's menu removes quietly, as the page's does: no sound, no note.
                    if place == Place::Profile {
                        return;
                    }
                    sfx("decline");
                    layer::toast(if place == Place::Chat { tp("messages.remove.done", &[("name", &name)]) } else { tp("cloud.remove.done", &[("handle", &name)]) }, cx);
                }
                Err(e) => Self::refused(&e, place, "messages.remove.fail", cx),
            });
        })
        .detach();
    }

    fn refused(e: &ApiError, place: Place, chat: &str, cx: &mut App) {
        let text = match place {
            Place::Chat if e.is_offline() => t("messages.remove.offline"),
            Place::Chat => t(chat),
            Place::Profile => t("profile.toast.removeFailed"),
            _ => e.message(),
        };
        layer::toast_error(text, cx);
    }

    /// What you call a friend, on your screens only; empty takes it off.
    pub fn nickname(&mut self, id: &str, nick: &str, place: Place, cx: &mut Context<Self>) {
        let nick = nick.trim().to_owned();
        let Some(f) = self.friend(id).filter(|f| f.nick.as_deref().unwrap_or("") != nick) else { return };
        let (id, name) = (f.id.clone(), f.handle());
        let task = {
            let (id, nick) = (id.clone(), nick.clone());
            online::ask(cx, move |c| social::set_nickname(c, &id, &nick))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| match r {
                Ok(n) => {
                    m.live(&json!({ "type": "nickname", "id": id, "nick": n }), cx);
                    let (group, who) = if place == Place::Chat { ("messages", "name") } else { ("cloud", "handle") };
                    layer::toast(
                        if nick.is_empty() { tp(&format!("{group}.nick.removed"), &[(who, &name)]) } else { tp(&format!("{group}.nick.set"), &[(who, &name), ("nick", &nick)]) },
                        cx,
                    );
                }
                Err(e) => Self::refused(&e, place, if nick.is_empty() { "messages.nick.removeFail" } else { "messages.nick.fail" }, cx),
            });
        })
        .detach();
    }

    /// Asks someone to be friends: the handle as name#0427. `done` gets the friend's name#tag when they had asked you already.
    pub fn request(&mut self, handle: &str, done: impl FnOnce(&mut Self, Result<Option<String>, ApiError>, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        let task = {
            let h = handle.to_owned();
            online::ask(cx, move |c| social::request_friend(c, &h))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                let out = r.map(|v| {
                    if let Some(r) = v.get("request").filter(|r| r.is_object()) {
                        m.fresh.insert(id_text(r));
                        m.live(&json!({ "type": "outgoing", "request": r }), cx);
                    }
                    v.get("friend").filter(|f| f.is_object()).map(|f| {
                        m.live(&json!({ "type": "friend", "requestId": null, "friend": f, "accepted": false }), cx);
                        Friend::from(f).handle()
                    })
                });
                done(m, out, cx);
            });
        })
        .detach();
    }

    // ----- recent emoji -----

    pub fn recent_emoji() -> Vec<String> {
        prefs::string("messages.recentEmoji").unwrap_or_default().split_whitespace().map(str::to_owned).collect()
    }

    pub fn used_emoji(e: &str) {
        let mut all = Self::recent_emoji();
        all.retain(|x| x != e);
        all.insert(0, e.to_owned());
        all.truncate(24);
        prefs::set("messages.recentEmoji", all.join(" "));
    }
}

impl Conv {
    /// Puts the lines in their order and says how each sits with the one before it: the messages as the server ordered them, a
    /// rocket or a nudge before the first message later than it. Gives the lines that look different, and how many they are now.
    fn arrange(&mut self) -> (Range<usize>, usize) {
        let (msgs, mut lines): (Vec<Entry>, Vec<Entry>) = self.entries.drain(..).partition(Entry::is_msg);
        lines.sort_by_key(Entry::at);
        let mut lines = lines.into_iter().peekable();
        for m in msgs {
            while let Some(l) = lines.next_if(|l| l.at() <= m.at()) {
                self.entries.push(l);
            }
            self.entries.push(m);
        }
        self.entries.extend(lines);

        self.meta.clear();
        let mut prev: Option<&Entry> = None;
        for e in &self.entries {
            let mut m = Meta { day: prev.is_none_or(|p| data::day_of(p.at()) != data::day_of(e.at())), ..Default::default() };
            m.new_marker = self.new_from.as_ref().is_some_and(|k| *k == e.key());
            if e.is_msg() {
                let before = prev.filter(|p| p.is_msg());
                m.gap = !m.day && before.is_some_and(|p| messages::needs_time_line(p.at(), e.at()));
                m.head = m.day || m.new_marker || before.is_none_or(|p| !messages::groups_with(p.mine(), p.at(), e.mine(), e.at()));
            }
            self.meta.push(m);
            prev = Some(e);
        }

        let looks: Vec<u64> = self.entries.iter().zip(&self.meta).map(|(e, m)| look(e, m)).collect();
        let old = std::mem::replace(&mut self.looks, looks);
        let new = &self.looks;
        let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
        (head..old.len() - tail, new.len() - tail - head)
    }
}

fn look(e: &Entry, m: &Meta) -> u64 {
    let mut h = DefaultHasher::new();
    m.hash(&mut h);
    e.key().hash(&mut h);
    e.at().hash(&mut h);
    if let Entry::Msg(m) = e {
        (&m.body, m.sealed, m.reply.as_ref().map(|q| &q.text)).hash(&mut h);
        match &m.state {
            Sent::Sent => 0.hash(&mut h),
            Sent::Sending => 1.hash(&mut h),
            Sent::Failed(why) => why.hash(&mut h),
        }
    }
    h.finish()
}

fn msg_from(m: &Message) -> Msg {
    Msg {
        id: m.id,
        uuid: m.uuid.clone().unwrap_or_else(|| format!("id{}", m.id)),
        mine: m.mine,
        at: data::millis(Some(&Value::String(m.at.clone()))),
        body: m.body.clone(),
        sealed: m.sealed == Some(true) || m.unreadable == Some(true),
        reply: m.reply.clone(),
        state: Sent::Sent,
    }
}

/// A page's lines: its messages, the rockets and the nudges.
fn entries_of(chat: &Chat) -> Vec<Entry> {
    let mut v: Vec<Entry> = chat.messages.iter().map(|m| Entry::Msg(msg_from(m))).collect();
    for a in &chat.attacks {
        v.push(Entry::Attack { id: id_text(a), mine: flag(a, "mine"), at: millis(a.get("at")) });
    }
    for n in &chat.nudges {
        v.push(Entry::Nudge { id: Some(id_text(n)), key: id_text(n), mine: flag(n, "mine"), at: millis(n.get("at")) });
    }
    v
}

fn id_text(v: &Value) -> String {
    match v.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(o) => o.to_string(),
        None => String::new(),
    }
}

/// What the nudge button can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nudge {
    Ready,
    /// Seconds left of the minute after a nudge.
    Wait(i64),
    /// Seconds left after three with no answer.
    Streak(i64),
    Offline,
    Dnd,
    Off,
    Outdated,
    Away,
    MineOff,
    Down,
    NotFriends,
    Orb,
}

impl Nudge {
    pub fn mmss(secs: i64) -> String {
        format!("{}:{:02}", secs / 60, secs % 60)
    }

    /// Why it can't, in words; empty when it can.
    pub fn text(&self, name: &str, store: &Messages) -> String {
        let n = [("name", name)];
        match self {
            Nudge::Ready => String::new(),
            Nudge::Wait(s) => tp("messages.ndg.wait", &[("name", name), ("time", &Self::mmss(*s))]),
            Nudge::Streak(s) => tp("messages.ndg.streak", &[("name", name), ("time", &Self::mmss(*s))]),
            Nudge::Offline => tp("messages.ndg.offline", &n),
            Nudge::Dnd => tp("messages.ndg.dnd", &n),
            Nudge::Off => tp("messages.ndg.off", &n),
            Nudge::Outdated => tp("messages.ndg.outdated", &n),
            Nudge::Away => tp("messages.ndg.away", &n),
            Nudge::MineOff => t("messages.ndg.mine_off"),
            Nudge::Down => t("messages.ndg.down"),
            Nudge::NotFriends => t("messages.ndg.not_friends"),
            Nudge::Orb => match (store.me.nudge_price, store.me.balance) {
                (Some(p), Some(b)) => tp("messages.ndg.orb", &[("price", &orbs::orb_text(p, false)), ("balance", &orbs::orb_text(b, false))]),
                _ => t("messages.ndg.orb.plain"),
            },
        }
    }
}
