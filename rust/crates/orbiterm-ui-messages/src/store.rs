//! What the friends and messages screens know: the friends, the requests, every conversation, the drafts, and how the live
//! line changes them. One of it for the whole app; the screens read it and listen to its events.

use crate::data::{self, Friend, Me, Request, count, flag, millis, text};
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::client::ApiError;
use orbiterm_cloud::messages::{self, Chat, Message, Quote};
use orbiterm_cloud::social::{self, Friends};
use orbiterm_ui::layer;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use serde_json::{Value, json};
use std::collections::HashMap;

/// A notice stays this long (PEEK_MS), a thin strip this long (STRIP_MS).
pub const PEEK_SECS: u64 = 12;
pub const STRIP_SECS: u64 = 6;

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

#[derive(Clone, Debug)]
pub enum Entry {
    Msg(Msg),
    /// A rocket, kept in the history.
    Attack { id: String, mine: bool, at: i64 },
    Nudge { id: String, mine: bool, at: i64 },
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
            Entry::Nudge { id, .. } => format!("ndg:{id}"),
        }
    }

    fn is_msg(&self) -> bool {
        matches!(self, Entry::Msg(_))
    }
}

/// How a line sits with the one before it (messages.js: a block starts on a new speaker, a gap, a new day).
#[derive(Clone, Copy, Debug, Default)]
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
    pub older: bool,
    pub failed: bool,
    /// Where the unread lines start: the key of the first one.
    pub new_from: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub text: String,
    pub code: bool,
    pub lang: String,
}

/// How a conversation changed, for the list that draws it.
#[derive(Clone, Copy, Debug)]
pub enum Change {
    /// Everything: opened, reloaded.
    Reset,
    /// Lines at the end.
    Tail,
    /// This many older lines at the start.
    Head(usize),
    /// A line changed where it is.
    Edit,
}

#[derive(Clone, Debug)]
pub enum NoticeKind {
    Message { friend: String, body: String, sealed: bool },
    Request { id: String, who: data::Person },
    Friend { friend: String },
    Nudge { friend: String, said: Option<(String, i64)> },
    Online { friend: String },
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub n: u64,
    pub kind: NoticeKind,
}

pub enum MessagesEvent {
    /// The friends, the requests or the unread counts.
    Friends,
    Conv(String, Change),
    Notice(Notice),
    /// A nudge came in: the window of that chat shakes.
    Shake(String),
    /// Somebody asked for this chat to be shown (a notice's "open").
    Open(String),
    /// Somebody asked for this person's profile.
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
    pub blocked: Vec<String>,
    pub convs: HashMap<String, Conv>,
    pub drafts: HashMap<String, Draft>,
    /// The chats open as tabs, in order, and the one in front.
    pub tabs: Vec<String>,
    pub front: Option<String>,
    /// Whether the chat window is the one the person looks at (a chat open in a hidden window isn't read).
    pub window_active: bool,
    /// The API's clock minus this computer's, in milliseconds.
    skew: i64,
    notice_n: u64,
    /// Nudges on their way, one at a time.
    nudging: bool,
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
                blocked: Vec::new(),
                convs: HashMap::new(),
                drafts: HashMap::new(),
                tabs: Vec::new(),
                front: None,
                window_active: true,
                skew: 0,
                notice_n: 0,
                nudging: false,
                online: None,
            };
            if let Some(o) = Online::global(cx) {
                store.online = Some(cx.subscribe(&o, |this: &mut Messages, _, ev: &OnlineEvent, cx| match ev {
                    OnlineEvent::Live(v) => this.live(v, cx),
                    OnlineEvent::State => this.state_changed(cx),
                    _ => {}
                }));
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
        let signed = o.read(cx).state.registered == Some(true);
        if signed && !self.loaded && !self.loading {
            self.load(cx);
        }
        if !signed && self.loaded {
            self.friends.clear();
            self.convs.clear();
            self.apply(Value::Null);
            self.loaded = false;
            cx.emit(MessagesEvent::Friends);
            cx.notify();
        }
    }

    // ----- the snapshot -----

    /// Fills the store from a snapshot, as the API answers `GET v1/social`.
    pub fn apply(&mut self, snap: Value) {
        if let Some(now) = snap.get("now").and_then(Value::as_f64) {
            self.skew = now as i64 - data::now();
        }
        if !snap.is_null() {
            self.friends.set(snap);
        }
        let s = self.friends.get().cloned().unwrap_or(Value::Null);
        self.me = Me::from(&s["me"]);
        self.list = s["friends"].as_array().into_iter().flatten().map(Friend::from).collect();
        self.incoming = s["incoming"].as_array().into_iter().flatten().map(|r| Request::from(r, "from")).collect();
        self.outgoing = s["outgoing"].as_array().into_iter().flatten().map(|r| Request::from(r, "to")).collect();
    }

    /// Loads the snapshot again from the server.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let task = online::ask(cx, social::snapshot);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                m.loading = false;
                match r {
                    Ok(v) => {
                        m.loaded = true;
                        m.offline = false;
                        m.apply(v);
                        m.after_snapshot(cx);
                    }
                    Err(e) => {
                        m.offline = e.is_offline() || m.list.is_empty();
                        tracing::debug!("friends: {}", e.code);
                    }
                }
                cx.emit(MessagesEvent::Friends);
                cx.notify();
            });
        })
        .detach();
    }

    fn after_snapshot(&mut self, cx: &mut Context<Self>) {
        // Chats of people who are not friends any more stay (their tab says so); the rest keep what they have.
        let ids: Vec<String> = self.tabs.clone();
        for id in ids {
            let has = self.convs.get(&id).is_some_and(|c| c.loaded);
            if !has {
                self.load_chat(&id, cx);
            }
        }
        self.announce_open(cx);
    }

    /// Tells the server which chats are open, so a nudge works only for those.
    pub fn announce_open(&self, cx: &App) {
        let ids = self.tabs.clone();
        online::ask(cx, move |c| social::open_chats(c, &ids)).detach();
    }

    pub fn friend(&self, id: &str) -> Option<&Friend> {
        self.list.iter().find(|f| f.id == id)
    }

    /// Who a line is by: the name you call them, or yours.
    pub fn name_of(&self, id: &str) -> String {
        self.friend(id).map(Friend::short).unwrap_or_else(|| t("messages.chat.them"))
    }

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

    fn notice(&mut self, kind: NoticeKind, cx: &mut Context<Self>) {
        if self.dnd() {
            return;
        }
        self.notice_n += 1;
        cx.emit(MessagesEvent::Notice(Notice { n: self.notice_n, kind }));
    }

    /// Whether somebody is looking at this chat right now.
    pub fn reading(&self, id: &str) -> bool {
        self.window_active && self.front.as_deref() == Some(id)
    }

    /// One thing the live line said.
    pub fn live(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let kind = text(ev, "type").to_owned();
        let before: HashMap<String, String> = self.list.iter().map(|f| (f.id.clone(), f.presence.clone())).collect();
        let after = self.friends.event(ev);
        if after.reload {
            if kind == "hello" || kind == "unsealed" {
                self.convs.values_mut().for_each(|c| c.loaded = false);
            }
            self.apply(Value::Null);
            self.load(cx);
            if kind == "hello" {
                self.retry_offline(cx);
            }
            if kind == "unsealed" {
                for id in self.tabs.clone() {
                    self.load_chat(&id, cx);
                }
            }
            return;
        }
        self.apply(Value::Null);
        match kind.as_str() {
            "message" => self.live_message(ev, cx),
            "attack_landed" => {
                let a = &ev["attack"];
                let who = text(a, "with").to_owned();
                self.push_entry(&who, Entry::Attack { id: text(a, "id").into(), mine: flag(a, "mine"), at: millis(a.get("at")) }, cx);
            }
            "nudge" => self.live_nudge(ev, after.floored, cx),
            "request" => {
                if let Some(r) = ev.get("request") {
                    let req = Request::from(r, "from");
                    self.notice(NoticeKind::Request { id: req.id.clone(), who: req.who.clone() }, cx);
                }
            }
            "friend" => {
                let id = text(&ev["friend"], "id").to_owned();
                self.notice(NoticeKind::Friend { friend: id }, cx);
            }
            "presence" => {
                let id = text(ev, "id");
                let was = before.get(id).map(String::as_str).unwrap_or("offline");
                if was == "offline" && text(ev, "presence") == "online" && self.friend(id).is_some() {
                    self.notice(NoticeKind::Online { friend: id.to_owned() }, cx);
                }
            }
            "nickname" | "unfriended" | "read" => {}
            _ => {}
        }
        cx.emit(MessagesEvent::Friends);
        cx.notify();
    }

    fn live_message(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let who = text(ev, "with").to_owned();
        let Ok(m) = serde_json::from_value::<Message>(ev["message"].clone()) else { return };
        let mine = m.mine;
        let (body, sealed) = (m.body.clone(), m.sealed == Some(true));
        self.push_entry(&who, Entry::Msg(msg_from(&m)), cx);
        if mine {
            return;
        }
        if self.reading(&who) {
            self.read(&who, cx);
        } else {
            self.notice(NoticeKind::Message { friend: who, body, sealed }, cx);
        }
    }

    fn live_nudge(&mut self, ev: &Value, floored: bool, cx: &mut Context<Self>) {
        let n = &ev["nudge"];
        let who = text(n, "with").to_owned();
        let mine = flag(n, "mine");
        let id = n.get("id").map(|i| i.to_string().trim_matches('"').to_owned()).unwrap_or_default();
        // The echo of one sent here is the line that is there already.
        let at = millis(n.get("at"));
        self.push_entry(&who, Entry::Nudge { id, mine, at }, cx);
        if mine || floored {
            return;
        }
        let said = self.friend(&who).and_then(|f| f.last.clone()).filter(|l| !l.mine && !l.sealed).map(|l| (l.body, l.at));
        if self.reading(&who) {
            cx.emit(MessagesEvent::Shake(who.clone()));
            self.read(&who, cx);
        } else {
            cx.emit(MessagesEvent::Shake(who.clone()));
            self.notice(NoticeKind::Nudge { friend: who, said }, cx);
        }
    }

    // ----- conversations -----

    fn conv(&mut self, id: &str) -> &mut Conv {
        self.convs.entry(id.to_owned()).or_default()
    }

    /// Puts a line in its place by time, unless it is there (the live echo of a message sent here).
    fn push_entry(&mut self, who: &str, e: Entry, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(who).filter(|c| c.loaded) else { return };
        let key = e.key();
        if let Entry::Msg(new) = &e
            && let Some(Entry::Msg(old)) = c.entries.iter_mut().rev().find(|x| matches!(x, Entry::Msg(m) if m.uuid == new.uuid || (m.id == new.id && new.id > 0)))
        {
            *old = new.clone();
            Self::rebuild(c);
            cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Edit));
            return;
        }
        if c.entries.iter().any(|x| x.key() == key) {
            return;
        }
        let at = e.at();
        let i = c.entries.iter().rposition(|x| x.at() <= at).map_or(0, |p| p + 1);
        c.entries.insert(i, e);
        Self::rebuild(c);
        cx.emit(MessagesEvent::Conv(who.to_owned(), if i + 1 == c.entries.len() { Change::Tail } else { Change::Reset }));
    }

    /// Works out how each line sits with the one before it.
    pub fn rebuild(c: &mut Conv) {
        let mut meta = Vec::with_capacity(c.entries.len());
        let mut prev: Option<&Entry> = None;
        for e in &c.entries {
            let mut m = Meta::default();
            match prev {
                None => {
                    m.day = true;
                    m.head = true;
                }
                Some(p) => {
                    m.day = data::day_of(p.at()) != data::day_of(e.at());
                    m.gap = !m.day && messages::needs_time_line(p.at(), e.at());
                    m.head = m.day || m.gap || !p.is_msg() || !e.is_msg() || !messages::groups_with(p.mine(), p.at(), e.mine(), e.at());
                }
            }
            meta.push(m);
            prev = Some(e);
        }
        if let Some(key) = &c.new_from
            && let Some(i) = c.entries.iter().position(|e| &e.key() == key)
        {
            meta[i].new_marker = true;
            meta[i].head = true;
        }
        c.meta = meta;
    }

    /// Opens a chat as a tab and brings it to the front; loads it when it isn't.
    pub fn open(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|t| t == id) {
            self.tabs.push(id.to_owned());
            self.announce_open(cx);
        }
        self.front = Some(id.to_owned());
        if !self.convs.get(id).is_some_and(|c| c.loaded || c.loading) {
            self.load_chat(id, cx);
        } else if self.friend(id).is_some_and(|f| f.unread_all() > 0) {
            self.read(id, cx);
        }
        cx.emit(MessagesEvent::Friends);
        cx.notify();
    }

    pub fn close(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(at) = self.tabs.iter().position(|t| t == id) else { return };
        self.tabs.remove(at);
        if self.front.as_deref() == Some(id) {
            self.front = self.tabs.get(at.min(self.tabs.len().saturating_sub(1))).cloned();
            if let Some(f) = self.front.clone() {
                if self.friend(&f).is_some_and(|f| f.unread_all() > 0) {
                    self.read(&f, cx);
                }
            }
        }
        self.announce_open(cx);
        cx.emit(MessagesEvent::Friends);
        cx.notify();
    }

    pub fn show(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.front.as_deref() == Some(id) {
            return;
        }
        self.front = Some(id.to_owned());
        if self.friend(id).is_some_and(|f| f.unread_all() > 0) {
            self.read(id, cx);
        }
        cx.emit(MessagesEvent::Friends);
        cx.notify();
    }

    /// The first page of a conversation.
    pub fn load_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        let unread = self.friend(id).map_or(0, |f| f.unread);
        let c = self.conv(id);
        c.loading = true;
        c.failed = false;
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| messages::chat(cl, &who, None))
        };
        cx.emit(MessagesEvent::Conv(id.to_owned(), Change::Reset));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                match r {
                    Ok(chat) => m.fill(&who, chat, unread, cx),
                    Err(e) => {
                        let c = m.conv(&who);
                        c.loading = false;
                        c.failed = true;
                        tracing::debug!("chat: {}", e.code);
                        cx.emit(MessagesEvent::Conv(who.clone(), Change::Reset));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A first page, from the server or made up: the lines in time order, the marker above the first unread.
    pub fn fill(&mut self, who: &str, chat: Chat, unread: i64, cx: &mut Context<Self>) {
        let keep: Vec<Entry> = self.convs.get(who).map(|c| c.entries.iter().filter(|e| matches!(e, Entry::Msg(m) if m.state != Sent::Sent)).cloned().collect()).unwrap_or_default();
        let mut entries = entries_of(&chat);
        for k in keep {
            if !entries.iter().any(|e| e.key() == k.key()) {
                entries.push(k);
            }
        }
        entries.sort_by_key(Entry::at);
        // The n-th last message that isn't yours is the first unread one.
        let new_from = (unread > 0)
            .then(|| entries.iter().rev().filter(|e| e.is_msg() && !e.mine()).nth(unread as usize - 1).map(Entry::key))
            .flatten();
        let c = self.conv(who);
        c.entries = entries;
        c.more = chat.more;
        c.loaded = true;
        c.loading = false;
        c.failed = false;
        c.new_from = new_from;
        Self::rebuild(c);
        cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Reset));
        if self.reading(who) && self.friend(who).is_some_and(|f| f.unread_all() > 0) {
            self.read(who, cx);
        }
    }

    /// An older page, above what is there.
    pub fn load_older(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(id) else { return };
        if !c.more || c.loading || c.older {
            return;
        }
        let Some(first) = c.entries.iter().find_map(|e| if let Entry::Msg(m) = e { (m.id > 0).then_some(m.id) } else { None }) else { return };
        c.older = true;
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| messages::chat(cl, &who, Some(first)))
        };
        cx.emit(MessagesEvent::Conv(who.clone(), Change::Edit));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| m.older_page(&who, r.map_err(|e| e.code), cx));
        })
        .detach();
    }

    pub fn older_page(&mut self, who: &str, r: Result<Chat, String>, cx: &mut Context<Self>) {
        let c = self.conv(who);
        c.older = false;
        match r {
            Ok(chat) => {
                let mut fresh = entries_of(&chat);
                fresh.retain(|e| !c.entries.iter().any(|x| x.key() == e.key()));
                let added = fresh.len();
                fresh.sort_by_key(Entry::at);
                fresh.append(&mut c.entries);
                c.entries = fresh;
                c.more = chat.more;
                Self::rebuild(c);
                cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Head(added)));
            }
            Err(_) => cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Edit)),
        }
        cx.notify();
    }

    /// Marks a chat read, here and on the server.
    pub fn read(&mut self, id: &str, cx: &mut Context<Self>) {
        let ev = json!({ "type": "read", "with": id });
        self.friends.event(&ev);
        self.apply(Value::Null);
        if let Some(c) = self.convs.get_mut(id) {
            c.new_from = c.new_from.clone();
        }
        let who = id.to_owned();
        online::ask(cx, move |cl| messages::mark_read(cl, &who)).detach();
        cx.emit(MessagesEvent::Friends);
        cx.notify();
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
    pub fn send(&mut self, id: &str, body: String, reply: Option<(Quote, bool)>, cx: &mut Context<Self>) {
        let uuid = uuid::Uuid::new_v4().to_string();
        let quote = reply.as_ref().map(|(q, _)| q.clone());
        let m = Msg { id: 0, uuid: uuid.clone(), mine: true, at: data::now(), body: body.clone(), sealed: false, reply: quote, state: Sent::Sending };
        let c = self.conv(id);
        c.entries.push(Entry::Msg(m));
        Self::rebuild(c);
        cx.emit(MessagesEvent::Conv(id.to_owned(), Change::Tail));
        self.transmit(id, &uuid, cx);
    }

    fn transmit(&mut self, id: &str, uuid: &str, cx: &mut Context<Self>) {
        let Some(Entry::Msg(m)) = self.convs.get(id).and_then(|c| c.entries.iter().find(|e| matches!(e, Entry::Msg(m) if m.uuid == uuid))).cloned() else { return };
        let (who, uuid) = (id.to_owned(), uuid.to_owned());
        let task = {
            let (who, uuid, body, reply) = (who.clone(), uuid.clone(), m.body.clone(), m.reply.clone());
            online::ask(cx, move |cl| {
                let r = reply.as_ref().map(|q| messages::Reply { uuid: q.uuid.as_deref().unwrap_or(""), mine: q.who == "me", text: &q.text });
                messages::send(cl, &who, &uuid, &body, r.as_ref())
            })
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| s.sent(&who, &uuid, r.map_err(|e: ApiError| e.code), cx));
        })
        .detach();
    }

    pub fn sent(&mut self, who: &str, uuid: &str, r: Result<Message, String>, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(who) else { return };
        match r {
            Ok(m) => {
                let new = msg_from(&m);
                // The live echo may have put it there already.
                if c.entries.iter().filter(|e| matches!(e, Entry::Msg(x) if x.uuid == new.uuid)).count() > 1 {
                    if let Some(at) = c.entries.iter().position(|e| matches!(e, Entry::Msg(x) if x.uuid == new.uuid && x.state != Sent::Sent)) {
                        c.entries.remove(at);
                    }
                } else if let Some(Entry::Msg(old)) = c.entries.iter_mut().find(|e| matches!(e, Entry::Msg(x) if x.uuid == uuid)) {
                    *old = new;
                }
            }
            Err(code) => {
                if let Some(Entry::Msg(old)) = c.entries.iter_mut().find(|e| matches!(e, Entry::Msg(x) if x.uuid == uuid)) {
                    old.state = Sent::Failed(code);
                }
            }
        }
        Self::rebuild(c);
        cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Edit));
        cx.notify();
    }

    /// Sends a failed message again (with the same uuid, so it can't arrive twice).
    pub fn retry(&mut self, id: &str, uuid: &str, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(id) else { return };
        let Some(Entry::Msg(m)) = c.entries.iter_mut().find(|e| matches!(e, Entry::Msg(x) if x.uuid == uuid)) else { return };
        if !matches!(&m.state, Sent::Failed(code) if code != "not_friends" && code != "too_long") {
            return;
        }
        m.state = Sent::Sending;
        cx.emit(MessagesEvent::Conv(id.to_owned(), Change::Edit));
        self.transmit(id, uuid, cx);
    }

    /// The line is back: what failed for want of it goes again.
    fn retry_offline(&mut self, cx: &mut Context<Self>) {
        let mut again: Vec<(String, String)> = Vec::new();
        for (id, c) in &self.convs {
            for e in &c.entries {
                if let Entry::Msg(m) = e
                    && m.state == Sent::Failed("offline".into())
                {
                    again.push((id.clone(), m.uuid.clone()));
                }
            }
        }
        for (id, uuid) in again {
            self.retry(&id, &uuid, cx);
        }
    }

    // ----- the nudge -----

    /// What the nudge button can do now.
    pub fn nudge_state(&self, f: &Friend) -> Nudge {
        if !self.loaded && self.list.is_empty() {
            return Nudge::Down;
        }
        if !self.me.nudges {
            return Nudge::MineOff;
        }
        if f.presence == "offline" || f.presence.is_empty() {
            return Nudge::Offline;
        }
        if f.presence == "dnd" {
            return Nudge::Dnd;
        }
        if f.nudge.off {
            return Nudge::Off;
        }
        if f.nudge.outdated {
            return Nudge::Outdated;
        }
        let left = ((f.nudge.ready_at - self.now()) as f64 / 1000.0).ceil() as i64;
        if f.nudge.ready_at > 0 && left > 0 {
            return if f.nudge.why == "unanswered" { Nudge::Streak(left) } else { Nudge::Wait(left) };
        }
        if f.nudge.away {
            return Nudge::Away;
        }
        if let (Some(price), Some(balance)) = (self.me.nudge_price, self.me.balance)
            && balance < price
        {
            return Nudge::Orb;
        }
        Nudge::Ready
    }

    /// Sends a nudge: the line at once, then the server. Says why when it doesn't go.
    pub fn nudge(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(f) = self.friend(id).cloned() else { return };
        let state = self.nudge_state(&f);
        if state != Nudge::Ready {
            layer::toast(state.text(&self.name_of(id), self), cx);
            return;
        }
        if self.nudging {
            return;
        }
        self.nudging = true;
        let temp = format!("tmp{}", data::now());
        if let Some(c) = self.convs.get_mut(id) {
            c.entries.push(Entry::Nudge { id: temp.clone(), mine: true, at: data::now() });
            Self::rebuild(c);
            cx.emit(MessagesEvent::Conv(id.to_owned(), Change::Tail));
        }
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| social::nudge(cl, &who))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| m.nudged(&who, &temp, r.map_err(|e| e.code), cx));
        })
        .detach();
    }

    pub fn nudged(&mut self, who: &str, temp: &str, r: Result<Value, String>, cx: &mut Context<Self>) {
        self.nudging = false;
        let undo = |m: &mut Messages, cx: &mut Context<Self>| {
            if let Some(c) = m.convs.get_mut(who) {
                c.entries.retain(|e| e.key() != format!("ndg:{temp}"));
                Self::rebuild(c);
                cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Reset));
            }
        };
        let why = match &r {
            Err(code) => Some(if code == "not_friends" { "not_friends".to_owned() } else { "down".to_owned() }),
            Ok(v) if v.get("sent") == Some(&Value::Bool(false)) => Some(text(v, "why").to_owned()),
            Ok(_) => None,
        };
        if let Some(why) = why {
            undo(self, cx);
            let name = self.name_of(who);
            let n = match why.as_str() {
                "not_friends" => Nudge::NotFriends,
                "off" => Nudge::Off,
                "outdated" => Nudge::Outdated,
                "away" => Nudge::Away,
                "mine_off" => Nudge::MineOff,
                "orb" => Nudge::Orb,
                "cooldown" => Nudge::Wait(60),
                "unanswered" => Nudge::Streak(600),
                _ => Nudge::Down,
            };
            let said = n.text(&name, self);
            layer::toast(if said.is_empty() { t("messages.ndg.fail") } else { said }, cx);
            return;
        }
        if let Ok(v) = r {
            let ready = millis(v.get("readyAt"));
            let mut ev = json!({ "type": "nudge", "nudge": { "with": who, "mine": true, "at": v["nudge"]["at"], "id": v["nudge"]["id"], "readyAt": v["readyAt"], "why": v["why"] } });
            if ready == 0 {
                ev["nudge"]["readyAt"] = Value::Null;
            }
            // The line the server made replaces the one made here.
            undo(self, cx);
            self.friends.event(&ev);
            self.apply(Value::Null);
            let id = v["nudge"]["id"].to_string().trim_matches('"').to_owned();
            self.push_entry(who, Entry::Nudge { id, mine: true, at: millis(v["nudge"].get("at")).max(1) }, cx);
        }
        cx.emit(MessagesEvent::Friends);
        cx.notify();
    }

    // ----- people -----

    fn fail(e: &ApiError, cx: &mut App) {
        layer::toast_error(e.message(), cx);
    }

    /// An answer to a call that changes the friends: the snapshot after it, and a word when it failed.
    fn changed(&mut self, r: Result<Value, ApiError>, done: Option<String>, cx: &mut Context<Self>) {
        match r {
            Ok(_) => {
                if let Some(d) = done {
                    layer::toast(d, cx);
                }
                self.load(cx);
            }
            Err(e) => Self::fail(&e, cx),
        }
    }

    pub fn accept(&mut self, id: &str, cx: &mut Context<Self>) {
        let (task, req) = {
            let who = self.incoming.iter().find(|r| r.id == id).map(|r| r.who.name.clone());
            let id = id.to_owned();
            (online::ask(cx, move |c| social::accept(c, &id)), who)
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| m.changed(r, req.map(|n| tp("leaderboard.nowFriends", &[("name", &n)])), cx));
        })
        .detach();
    }

    pub fn decline(&mut self, id: &str, cx: &mut Context<Self>) {
        let task = {
            let id = id.to_owned();
            online::ask(cx, move |c| social::decline_request(c, &id))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| m.changed(r, None, cx));
        })
        .detach();
    }

    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        let name = self.name_of(id);
        let task = {
            let id = id.to_owned();
            online::ask(cx, move |c| social::remove_friend(c, &id))
        };
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                if r.is_ok() {
                    m.list.retain(|f| f.id != id);
                }
                m.changed(r, Some(tp("messages.remove.done", &[("name", &name)])), cx);
            });
        })
        .detach();
    }

    pub fn nickname(&mut self, id: &str, nick: &str, cx: &mut Context<Self>) {
        let task = {
            let (id, nick) = (id.to_owned(), nick.to_owned());
            online::ask(cx, move |c| social::set_nickname(c, &id, &nick))
        };
        let (id, set) = (id.to_owned(), !nick.trim().is_empty());
        let (who_name, nick_text) = (self.friend(&id).map(|f| f.name.clone()).unwrap_or_default(), nick.trim().to_owned());
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| match r {
                Ok(n) => {
                    m.friends.event(&json!({ "type": "nickname", "id": id, "nick": n }));
                    m.apply(Value::Null);
                    if set {
                        layer::toast(tp("messages.nick.set", &[("name", &who_name), ("nick", &nick_text)]), cx);
                    }
                    cx.emit(MessagesEvent::Friends);
                    cx.notify();
                }
                Err(e) => Self::fail(&e, cx),
            });
        })
        .detach();
    }

    /// Asks someone to be friends: the handle as name#0427. The answer comes back to `done`.
    pub fn request(&mut self, handle: &str, done: impl FnOnce(&mut Self, Result<(), ApiError>, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        let task = {
            let h = handle.to_owned();
            online::ask(cx, move |c| social::request_friend(c, &h))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                let out = r.map(|_| ());
                if out.is_ok() {
                    m.load(cx);
                }
                done(m, out, cx);
            });
        })
        .detach();
    }

    pub fn block(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        let task = {
            let id = id.to_owned();
            online::ask(cx, move |c| if on { social::block(c, &id) } else { social::unblock(c, &id) })
        };
        let id = id.to_owned();
        let name = self.name_of(&id);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| match r {
                Ok(_) => {
                    if on {
                        m.blocked.push(id);
                    } else {
                        m.blocked.retain(|b| b != &id);
                    }
                    layer::toast(tp(if on { "comments.toast.blocked" } else { "comments.toast.unblocked" }, &[("name", &name)]), cx);
                    m.load(cx);
                }
                Err(e) => Self::fail(&e, cx),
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

/// A page's lines: its messages, the rockets and the nudges, all by time.
pub fn entries_of(chat: &Chat) -> Vec<Entry> {
    let mut v: Vec<Entry> = chat.messages.iter().map(|m| Entry::Msg(msg_from(m))).collect();
    for a in &chat.attacks {
        v.push(Entry::Attack { id: id_text(a), mine: flag(a, "mine"), at: millis(a.get("at")) });
    }
    for n in &chat.nudges {
        v.push(Entry::Nudge { id: id_text(n), mine: flag(n, "mine"), at: millis(n.get("at")) });
    }
    v.sort_by_key(Entry::at);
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
                (Some(p), Some(b)) => tp("messages.ndg.orb", &[("price", &data::orb_text(p)), ("balance", &data::orb_text(b))]),
                _ => t("messages.ndg.orb.plain"),
            },
        }
    }
}

/// Whether a friend's counts need a mention: how many things wait.
pub fn waiting(f: &Friend) -> i64 {
    f.unread + f.atk_unseen + count_i(f.nudge.unread)
}

fn count_i(n: i64) -> i64 {
    n.max(0)
}

/// The text of the unread tally for a tab: "9+" past nine.
pub fn tally(n: i64) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

/// The friend's `count` read off a snapshot, for a view that has only the JSON.
pub fn unread_in(v: &Value) -> i64 {
    count(v, "unread")
}
