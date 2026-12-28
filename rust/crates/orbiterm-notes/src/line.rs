//! The live line of one shared note: the y-websocket wire format over a ticketed socket (mac/notesync/provider.js, the API's
//! noteroom.ts). The document is reached through a `DocPort` and only for a moment at a time. Edits made offline need no queue:
//! they are in the document, and the sync request and its answer bring both sides level when the line is back.
//!
//! Close codes: 4001 the ticket was refused (ask for a new one), 4003 no longer a member, 4004 the owner stopped sharing, 4008 too
//! big or too busy (again slowly), 4009 the server restarts or the note moved (at once). Anything else: 1 s up to 30 s.

use crate::document::{origin, NoteDoc};
use anyhow::Result;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yrs::sync::awareness::{AwarenessUpdate, AwarenessUpdateEntry};
use yrs::sync::{Message, SyncMessage};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::StateVector;

const MIN_WAIT: u64 = 1000;
const MAX_WAIT: u64 = 30_000;
/// At most ten cursor updates a second, and twenty of what is typed (the server takes sixty messages a second).
const CURSOR_EVERY: Duration = Duration::from_millis(100);
const EDITS_EVERY: Duration = Duration::from_millis(50);
/// A state nobody renewed for 30 s is let go of by everyone, the server too: ours is told again in half that time.
const PRESENT_EVERY: Duration = Duration::from_secs(15);
const PRESENT_FOR: Duration = Duration::from_secs(30);
/// A note too big for the server is tried again when it was changed, not more often than this.
const BIG_EVERY: Duration = Duration::from_secs(30);

/// What the server answers when a note's line is asked for.
#[derive(Debug, Clone)]
pub enum Ticket {
    /// The address of the socket (one use, 30 s).
    Url(String),
    /// This account is no longer in the note.
    Gone,
    /// Asked and failed (offline).
    Error,
}

/// What a socket tells.
#[derive(Debug)]
pub enum SocketEvent {
    Open,
    Binary(Vec<u8>),
    Text(String),
    /// The line closed, with the close code the server gave (0 when there was none).
    Closed(u16),
}

/// Where a socket puts what comes in; dropped, the line takes the socket for closed.
pub struct LineEvents {
    tx: Sender<Msg>,
    serial: u64,
}

impl LineEvents {
    /// False once the line is over: the socket can close.
    pub fn send(&self, e: SocketEvent) -> bool {
        self.tx.send(Msg::Socket(self.serial, e)).is_ok()
    }
}

impl Drop for LineEvents {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Socket(self.serial, SocketEvent::Closed(0)));
    }
}

/// One open socket (the app's: its WebSocket).
pub trait Socket: Send {
    fn send(&self, bytes: Vec<u8>);
    fn close(&self);
}

/// What the app gives the notes to reach the server.
pub trait NotesServer: Send + Sync {
    /// A call to the API: method, path (`v1/notes`…), body. Err when it couldn't be made (offline); an answer with an `error` field
    /// is the server's own.
    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value>;
    /// A ticket for the live line of shared note `shared_id`.
    fn ticket(&self, shared_id: &str) -> Ticket;
    /// Opens the socket at `url`; what comes in goes to `events`.
    fn connect(&self, url: &str, events: LineEvents) -> Result<Box<dyn Socket>>;
}

/// The document a line keeps level: whoever has it lends it for a moment, one thread at a time.
pub trait DocPort: Send + Sync {
    /// Runs `f` with the document; false when it is gone.
    fn with(&self, f: &mut dyn FnMut(&mut NoteDoc)) -> bool;
}

impl DocPort for Mutex<NoteDoc> {
    fn with(&self, f: &mut dyn FnMut(&mut NoteDoc)) -> bool {
        f(&mut self.lock());
        true
    }
}

fn ask<R>(port: &dyn DocPort, f: impl FnOnce(&mut NoteDoc) -> R) -> Option<R> {
    let (mut f, mut out) = (Some(f), None);
    port.with(&mut |d| out = f.take().map(|f| f(d)));
    out
}

/// What a line tells the note that holds it.
#[derive(Debug, Clone)]
pub enum ProviderEvent {
    /// "connecting", "live", "offline", "busy" or "big".
    Status(String),
    Hello(Value),
    Members(Value),
    Meta(Value),
    /// The line is closed for good: "removed" or "unshared".
    Gone(String),
    Error(String),
    /// Somebody came, left or moved the cursor.
    Cursors,
}

enum Msg {
    Socket(u64, SocketEvent),
    Local(Vec<u8>),
    Show(bool),
    Cursor(Option<Value>),
    Ai(Option<Value>),
    NetBack,
    Close,
}

/// Another writer in the note.
struct Peer {
    clock: u32,
    state: Arc<str>,
    at: Instant,
}

type Peers = Arc<Mutex<HashMap<u64, Peer>>>;

/// One shared note's line, on a thread of its own until it is dropped.
pub struct Provider {
    tx: Sender<Msg>,
    peers: Peers,
    dead: Arc<AtomicBool>,
}

impl Provider {
    /// The live line of the document behind `port`. Nobody sees this side in the note until `show(true)` (a visit stays unseen).
    /// `on` is called from the line's thread, never with the document lent.
    pub fn start(port: Arc<dyn DocPort>, server: Arc<dyn NotesServer>, shared_id: String, on: Arc<dyn Fn(ProviderEvent) + Send + Sync>) -> Result<Self> {
        let (tx, rx) = channel::<Msg>();
        let local = tx.clone();
        let (sub, me) = ask(&*port, |d| {
            let sub = d.observe_updates(move |u| {
                let _ = local.send(Msg::Local(u));
            });
            (sub, d.client_id())
        })
        .ok_or_else(|| anyhow::anyhow!("no document"))?;
        let sub = sub?;
        let (peers, dead) = (Peers::default(), Arc::new(AtomicBool::new(false)));
        let line = Line {
            port, server, shared_id, on, rx, me,
            tx: tx.clone(),
            dead: Arc::clone(&dead),
            peers: Arc::clone(&peers),
            _sub: sub,
            ws: None,
            serial: 0,
            answered: false,
            synced: false,
            edits: vec![],
            edits_at: None,
            wait: MIN_WAIT,
            ticket_fails: 0,
            big: false,
            status: String::new(),
            state: None,
            clock: 0,
            state_new: false,
            state_at: None,
        };
        std::thread::Builder::new().name("note-line".into()).spawn(move || line.run())?;
        Ok(Self { tx, peers, dead })
    }

    /// Whether the others see this side in the note.
    pub fn show(&self, on: bool) {
        let _ = self.tx.send(Msg::Show(on));
    }

    /// My cursor: `{ b: blockId, a: relPos, h: relPos }` or None. At most ten a second.
    pub fn set_cursor(&self, c: Option<Value>) {
        let _ = self.tx.send(Msg::Cursor(c));
    }

    /// My AI while it works in the note: `{ by, s: "working" | "waiting" }` or None.
    pub fn set_ai(&self, a: Option<Value>) {
        let _ = self.tx.send(Msg::Ai(a));
    }

    /// The network is back (or the computer woke up): try now, whatever the wait was.
    pub fn net_back(&self) {
        let _ = self.tx.send(Msg::NetBack);
    }

    /// The others in the note: (client id, state JSON: `{ u: { id, name, color }, c, a? }`).
    pub fn others(&self) -> Vec<(u64, String)> {
        self.peers.lock().iter().filter(|(_, p)| &*p.state != "null").map(|(id, p)| (*id, p.state.to_string())).collect()
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.dead.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Msg::Close);
    }
}

struct Line {
    port: Arc<dyn DocPort>,
    server: Arc<dyn NotesServer>,
    shared_id: String,
    on: Arc<dyn Fn(ProviderEvent) + Send + Sync>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    dead: Arc<AtomicBool>,
    peers: Peers,
    _sub: yrs::Subscription,
    me: u64,
    ws: Option<Box<dyn Socket>>,
    serial: u64,
    /// The server's request was answered: what it lacked until then is sent.
    answered: bool,
    /// Its own answer came: the two sides are level.
    synced: bool,
    /// Written since `answered` and not sent yet.
    edits: Vec<Vec<u8>>,
    edits_at: Option<Instant>,
    wait: u64,
    ticket_fails: u32,
    big: bool,
    status: String,
    /// What the others see of this side (`{ c, a? }`), its clock, whether it is news, and when it was last told.
    state: Option<Value>,
    clock: u32,
    state_new: bool,
    state_at: Option<Instant>,
}

enum After {
    Stop,
    Gone(&'static str),
    Retry(u64),
    Big,
}

impl Line {
    fn dead(&self) -> bool {
        self.dead.load(Ordering::SeqCst)
    }

    fn tell(&self, e: ProviderEvent) {
        if !self.dead() {
            (self.on)(e);
        }
    }

    fn set(&mut self, s: &str) {
        if self.status != s {
            self.status = s.to_owned();
            self.tell(ProviderEvent::Status(s.to_owned()));
        }
    }

    fn send(&self, m: Message) {
        if let Some(ws) = &self.ws {
            ws.send(m.encode_v1());
        }
    }

    /// The next message, or None when `until` has come.
    fn next(&self, until: Option<Instant>) -> Option<Msg> {
        match until {
            None => Some(self.rx.recv().unwrap_or(Msg::Close)),
            Some(at) => match self.rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => Some(Msg::Close),
            },
        }
    }

    fn cursor(&mut self, m: Msg) {
        let next = match m {
            Msg::Show(false) => None,
            Msg::Show(true) => Some(self.state.take().unwrap_or_else(|| json!({ "c": null }))),
            Msg::Cursor(c) => Some(self.with("c", c)),
            Msg::Ai(a) => Some(self.with("a", a)),
            _ => return,
        };
        self.state = next;
        self.state_new = true;
    }

    /// `state` with one field told anew.
    fn with(&mut self, key: &str, v: Option<Value>) -> Value {
        let mut state = self.state.take().unwrap_or_else(|| json!({ "c": null }));
        match v {
            None if key != "c" => {
                state.as_object_mut().map(|s| s.remove(key));
            }
            v => state[key] = v.into(),
        }
        state
    }

    /// Without a line: waits until `until` (None: until something is changed or told), for the next try. False when it is over.
    fn rest(&mut self, until: Instant, wake_on_edit: bool) -> bool {
        let mut until = Some(until).filter(|_| !wake_on_edit);
        let from = Instant::now();
        loop {
            match self.next(until) {
                None => return true,
                Some(Msg::Close) => return false,
                Some(Msg::NetBack) => {
                    self.wait = MIN_WAIT;
                    self.big = false;
                    return true;
                }
                // (What is typed is in the document.)
                Some(Msg::Local(_)) if wake_on_edit => until = Some(from + BIG_EVERY),
                Some(m) => self.cursor(m),
            }
        }
    }

    fn back_off(&mut self) -> u64 {
        let mut r = [0u8; 1];
        let _ = getrandom::fill(&mut r);
        let w = (self.wait as f64 * (0.75 + f64::from(r[0]) / 255.0 * 0.5)) as u64;
        self.wait = (self.wait * 2).min(MAX_WAIT);
        w
    }

    fn run(mut self) {
        while !self.dead() {
            self.set("connecting");
            let url = match self.server.ticket(&self.shared_id) {
                Ticket::Gone => return self.tell(ProviderEvent::Gone("removed".into())),
                Ticket::Url(u) => Some(u),
                Ticket::Error => None,
            };
            if self.dead() {
                return;
            }
            self.serial += 1;
            let ws = url.and_then(|u| self.server.connect(&u, LineEvents { tx: self.tx.clone(), serial: self.serial }).inspect_err(|e| tracing::debug!("note line not opened: {e:#}")).ok());
            let after = match ws {
                Some(ws) => {
                    self.ws = Some(ws);
                    let after = self.serve();
                    if let Some(ws) = self.ws.take() {
                        ws.close();
                    }
                    (self.answered, self.synced) = (false, false);
                    self.edits.clear();
                    // The others went with the line.
                    let had = !std::mem::take(&mut *self.peers.lock()).is_empty();
                    if had {
                        self.tell(ProviderEvent::Cursors);
                    }
                    after
                }
                None => {
                    self.set("offline");
                    After::Retry(self.back_off())
                }
            };
            let on = match after {
                After::Stop => return,
                After::Gone(why) => return self.tell(ProviderEvent::Gone(why.into())),
                After::Retry(ms) => self.rest(Instant::now() + Duration::from_millis(ms), false),
                After::Big => self.rest(Instant::now(), true),
            };
            if !on {
                return;
            }
        }
    }

    /// Serves this line until it closes.
    fn serve(&mut self) -> After {
        loop {
            let until = if self.synced { self.due() } else { None };
            let Some(msg) = self.next(until) else { continue };
            match msg {
                Msg::Close => return After::Stop,
                Msg::NetBack => {
                    self.wait = MIN_WAIT;
                    // A line opened before may be dead without a word.
                    return After::Retry(0);
                }
                // Before the server's answer it takes only a little: kept until then.
                Msg::Local(u) if self.answered => self.edits.push(u),
                Msg::Local(_) => {}
                Msg::Socket(serial, ev) if serial == self.serial => match ev {
                    SocketEvent::Open => {
                        let Some(sv) = ask(&*self.port, |d| d.state_vector()).and_then(|sv| StateVector::decode_v1(&sv).ok()) else { return After::Stop };
                        self.send(Message::Sync(SyncMessage::SyncStep1(sv)));
                    }
                    SocketEvent::Text(t) => self.json(&t),
                    SocketEvent::Binary(b) => {
                        if !self.binary(&b) {
                            return After::Stop;
                        }
                    }
                    SocketEvent::Closed(code) => return self.closed(code),
                },
                Msg::Socket(..) => {}
                m => self.cursor(m),
            }
        }
    }

    /// Sends what is due and says when something is next (None: nothing until a message comes).
    fn due(&mut self) -> Option<Instant> {
        let now = Instant::now();
        let mut next: Vec<Instant> = vec![];
        if !self.edits.is_empty() {
            match self.edits_at.map(|t| t + EDITS_EVERY).filter(|t| *t > now) {
                Some(t) => next.push(t),
                None => {
                    self.edits_at = Some(now);
                    let edits = std::mem::take(&mut self.edits);
                    match yrs::merge_updates_v1(&edits) {
                        Ok(u) => self.send(Message::Sync(SyncMessage::Update(u))),
                        Err(_) => edits.into_iter().for_each(|u| self.send(Message::Sync(SyncMessage::Update(u)))),
                    }
                }
            }
        }
        if self.state_new || self.state.is_some() {
            let every = if self.state_new { CURSOR_EVERY } else { PRESENT_EVERY };
            match self.state_at.map(|t| t + every).filter(|t| *t > now) {
                Some(t) => next.push(t),
                None => {
                    self.present(now);
                    next.extend(self.state.as_ref().map(|_| now + PRESENT_EVERY));
                }
            }
        }
        let mut peers = self.peers.lock();
        let n = peers.len();
        peers.retain(|_, p| p.at + PRESENT_FOR > now);
        next.extend(peers.values().map(|p| p.at + PRESENT_FOR));
        let left = peers.len() != n;
        drop(peers);
        if left {
            self.tell(ProviderEvent::Cursors);
        }
        next.into_iter().min()
    }

    fn present(&mut self, now: Instant) {
        (self.state_new, self.state_at) = (false, Some(now));
        self.clock += 1;
        let json = self.state.as_ref().map_or_else(|| "null".to_owned(), Value::to_string);
        let clients = HashMap::from([(self.me, AwarenessUpdateEntry { clock: self.clock, json: json.into() })]);
        self.send(Message::Awareness(AwarenessUpdate { clients }));
    }

    fn json(&mut self, text: &str) {
        let Ok(m) = serde_json::from_str::<Value>(text) else { return };
        match m.get("t").and_then(Value::as_str) {
            Some("hello") => self.tell(ProviderEvent::Hello(m)),
            Some("members") => self.tell(ProviderEvent::Members(m.get("members").cloned().unwrap_or_else(|| json!([])))),
            Some("meta") => self.tell(ProviderEvent::Meta(m)),
            Some("error") => {
                let code = m.get("code").and_then(Value::as_str).unwrap_or("").to_owned();
                self.big |= code == "too_big";
                self.tell(ProviderEvent::Error(code));
            }
            _ => {}
        }
    }

    /// False when the document is gone.
    fn binary(&mut self, buf: &[u8]) -> bool {
        let msg = match Message::decode_v1(buf) {
            Ok(m) => m,
            Err(e) => {
                tracing::debug!("a message of the note line can't be read: {e}");
                return true;
            }
        };
        match msg {
            Message::Sync(SyncMessage::SyncStep1(sv)) => {
                let Some(update) = ask(&*self.port, |d| d.encode_diff(&sv.encode_v1())) else { return false };
                match update {
                    Ok(u) => {
                        self.edits.clear();
                        self.answered = true;
                        self.send(Message::Sync(SyncMessage::SyncStep2(u)));
                    }
                    Err(e) => tracing::warn!("a shared note's changes couldn't be sent: {e:#}"),
                }
                true
            }
            Message::Sync(SyncMessage::SyncStep2(u)) => {
                let there = self.apply(&u);
                if !self.synced {
                    self.synced = true;
                    self.big = false;
                    self.wait = MIN_WAIT;
                    self.ticket_fails = 0;
                    // This side is told anew: the server knows nothing of it on this line yet.
                    self.state_new = self.state.is_some();
                    self.state_at = None;
                    self.set("live");
                }
                there
            }
            Message::Sync(SyncMessage::Update(u)) => self.apply(&u),
            Message::Awareness(u) => {
                self.heard(u);
                true
            }
            _ => true,
        }
    }

    fn heard(&mut self, u: AwarenessUpdate) {
        let now = Instant::now();
        let mut peers = self.peers.lock();
        for (id, e) in u.clients.into_iter().filter(|(id, _)| *id != self.me) {
            match peers.get_mut(&id) {
                Some(p) if e.clock > p.clock || e.clock == p.clock && &*e.json == "null" => *p = Peer { clock: e.clock, state: e.json, at: now },
                Some(_) => {}
                None => {
                    peers.insert(id, Peer { clock: e.clock, state: e.json, at: now });
                }
            }
        }
        drop(peers);
        self.tell(ProviderEvent::Cursors);
    }

    fn apply(&self, update: &[u8]) -> bool {
        match ask(&*self.port, |d| d.apply_state(update, origin::REMOTE)) {
            None => false,
            Some(Ok(())) => true,
            Some(Err(e)) => {
                tracing::warn!("a change from the note line wasn't applied: {e:#}");
                true
            }
        }
    }

    fn closed(&mut self, code: u16) -> After {
        match code {
            4003 => After::Gone("removed"),
            4004 => After::Gone("unshared"),
            // The server said the note is too big: trying again would only be refused again until it is shortened.
            4008 if self.big => {
                self.set("big");
                After::Big
            }
            _ => {
                self.set(if code == 4008 { "busy" } else { "offline" });
                if code == 4009 {
                    self.wait = MIN_WAIT;
                    return After::Retry(300);
                }
                if code == 4001 {
                    self.ticket_fails += 1;
                    if self.ticket_fails <= 3 {
                        return After::Retry(300);
                    }
                }
                if code == 4008 {
                    self.wait = self.wait.max(15_000);
                }
                After::Retry(self.back_off())
            }
        }
    }
}
