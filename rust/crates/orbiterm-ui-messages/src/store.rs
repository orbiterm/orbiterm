//! What the friends and messages screens know: the friends, the requests, every conversation, the drafts, and how the live
//! line changes them. One of it for the whole app; the screens read it and listen to its events.

mod convs;
mod live;
mod nudging;
mod people;
mod sending;

pub use nudging::Nudge;
use convs::*;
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
    /// Own lines the server answered while the page was on its way: that page may be older than them.
    settled: Vec<String>,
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
    /// A word for the chat window's own toast (main's `.mb-toast`).
    Say(String),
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
    /// A person's page, opened from a page whose Back button names it ("friends").
    ProfileFrom(String, &'static str),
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
    /// What failed for want of the line and goes again, oldest first: one at a time, so the server gets them in that order.
    resend: std::collections::VecDeque<(String, String)>,
    /// The uuid of the one of those that is on its way.
    inflight: Option<String>,
    /// The chat window is really on the screen.
    pub(crate) seen: bool,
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
                resend: Default::default(),
                inflight: None,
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

    fn heard(name: &'static str, cx: &App) {
        if !Online::beside(cx) {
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

    /// Their chat was opened before the friends are here: neither a friend nor gone yet.
    pub fn waits_for(&self, id: &str) -> bool {
        !self.loaded && self.friend(id).is_none()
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

    // ----- conversations -----

    // ----- sending -----

    // ----- the nudge -----

    // ----- people -----

    // ----- recent emoji -----
}
