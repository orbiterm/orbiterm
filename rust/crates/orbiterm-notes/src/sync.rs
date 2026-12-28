//! Shared notes: the live line of one note (the y-websocket wire format over a ticketed socket) and the rules for sharing, inviting,
//! leaving and being removed (web/notes.js, mac/notesync/provider.js). The server is a small trait the app implements: a JSON
//! request (method, path, body), a ticket for the line, and a socket whose messages come in as events. Nothing here knows of a
//! token, an address or an HTTP library.

use crate::document::{origin, NoteDoc};
use crate::library::Library;
use crate::note::{self, id_of, shared_keep};
use crate::util::is_uuid;
use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yrs::sync::{Awareness, Message, SyncMessage};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, ReadTxn, Transact, Update};

const MIN_WAIT: u64 = 1000;
const MAX_WAIT: u64 = 30_000;
const CURSOR_EVERY: Duration = Duration::from_millis(100);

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
    /// Opens the socket at `url`; its events go to `events`.
    fn connect(&self, url: &str, events: Sender<SocketEvent>) -> Result<Box<dyn Socket>>;
}

/// What a provider tells the note that holds it.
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
    /// Somebody's cursor moved.
    Cursors,
}

enum Msg {
    Socket(u64, SocketEvent),
    Local(Vec<u8>),
    Aware(Vec<u8>),
    Cursor(Option<Value>),
    NetBack,
    Close,
}

pub struct Provider {
    tx: Sender<Msg>,
    awareness: Arc<Awareness>,
    dead: Arc<AtomicBool>,
}

impl Provider {
    /// The live line of `doc`. `quiet`: no cursor of ours (a visit). `on` is called from the provider's thread.
    pub fn start(doc: Doc, server: Arc<dyn NotesServer>, shared_id: String, quiet: bool, on: Arc<dyn Fn(ProviderEvent) + Send + Sync>) -> Self {
        let (tx, rx) = channel::<Msg>();
        let awareness = Arc::new(Awareness::new(doc.clone()));
        if !quiet {
            awareness.set_local_state_raw(r#"{"c":null}"#);
        }
        let dead = Arc::new(AtomicBool::new(false));
        let t2 = tx.clone();
        let sub_doc = doc
            .observe_update_v1(move |txn, e| {
                if txn.origin().is_none_or(|o| o.as_ref() != origin::REMOTE.as_bytes()) {
                    let _ = t2.send(Msg::Local(e.update.clone()));
                }
            })
            .ok();
        let t3 = tx.clone();
        let me = awareness.client_id();
        let aw2 = Arc::clone(&awareness);
        let sub_aw = awareness.on_update(move |_, e, o| {
            if o.is_some_and(|o| o.as_ref() == origin::REMOTE.as_bytes()) {
                return;
            }
            let ids: Vec<_> = e.summary().all_changes().into_iter().filter(|c| *c == me).collect();
            if ids.is_empty() {
                return;
            }
            if let Ok(u) = aw2.update_with_clients(ids) {
                let _ = t3.send(Msg::Aware(Message::Awareness(u).encode_v1()));
            }
        });
        let (aw, dd) = (Arc::clone(&awareness), Arc::clone(&dead));
        let t4 = tx.clone();
        std::thread::Builder::new()
            .name("note-line".into())
            .spawn(move || {
                let _keep = (sub_doc, sub_aw);
                Line { doc, awareness: aw, server, shared_id, on, tx: t4, rx, dead: dd, ws: None, serial: 0, synced: false, held: vec![], wait: MIN_WAIT, ticket_fails: 0, big: false, status: String::new(), cursor_at: None, cursor_pending: None }.run();
            })
            .ok();
        Provider { tx, awareness, dead }
    }

    /// My cursor: `{ b: blockId, a: relPos, h: relPos }` or None. At most ten a second.
    pub fn set_cursor(&self, c: Option<Value>) {
        let _ = self.tx.send(Msg::Cursor(c));
    }

    /// The network is back (or the computer woke up): try now, whatever the wait was.
    pub fn net_back(&self) {
        let _ = self.tx.send(Msg::NetBack);
    }

    pub fn close(&self) {
        self.dead.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Msg::Close);
    }

    /// The others' cursors: (client id, state JSON).
    pub fn others(&self) -> Vec<(u64, String)> {
        let me = self.awareness.client_id();
        self.awareness.iter().filter(|(id, _)| *id != me).filter_map(|(id, st)| st.data.map(|d| (id, d.to_string()))).collect()
    }
}

struct Line {
    doc: Doc,
    awareness: Arc<Awareness>,
    server: Arc<dyn NotesServer>,
    shared_id: String,
    on: Arc<dyn Fn(ProviderEvent) + Send + Sync>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    dead: Arc<AtomicBool>,
    ws: Option<Box<dyn Socket>>,
    serial: u64,
    synced: bool,
    held: Vec<Vec<u8>>,
    wait: u64,
    ticket_fails: u32,
    big: bool,
    status: String,
    cursor_at: Option<Instant>,
    cursor_pending: Option<Option<Value>>,
}

impl Line {
    fn set(&mut self, s: &str) {
        if self.status != s {
            self.status = s.to_owned();
            (self.on)(ProviderEvent::Status(s.to_owned()));
        }
    }

    fn send(&self, bytes: Vec<u8>) {
        if let Some(ws) = &self.ws {
            ws.send(bytes);
        }
    }

    /// Waits `ms`, answering what comes meanwhile; true when the wait ran out (false: closed or told to try now).
    fn sleep(&mut self, ms: u64) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Err(RecvTimeoutError::Timeout) => return true,
                Err(RecvTimeoutError::Disconnected) => return false,
                Ok(Msg::Close) => return false,
                Ok(Msg::NetBack) => {
                    self.wait = MIN_WAIT;
                    self.big = false;
                    return false;
                }
                Ok(Msg::Local(u)) => self.held.push(u),
                Ok(Msg::Cursor(c)) => {
                    self.cursor_pending = Some(c);
                    self.flush_cursor();
                }
                Ok(_) => {}
            }
        }
    }

    fn jitter(&self, ms: u64) -> u64 {
        let mut r = [0u8; 1];
        let _ = getrandom::fill(&mut r);
        (ms as f64 * (0.75 + f64::from(r[0]) / 255.0 * 0.5)) as u64
    }

    fn run(mut self) {
        while !self.dead.load(Ordering::SeqCst) {
            self.set("connecting");
            match self.server.ticket(&self.shared_id) {
                Ticket::Gone => return self.gone("removed"),
                Ticket::Error => {
                    self.set("offline");
                    let w = self.jitter(self.wait);
                    self.wait = (self.wait * 2).min(MAX_WAIT);
                    if !self.sleep(w) && self.dead.load(Ordering::SeqCst) {
                        break;
                    }
                    continue;
                }
                Ticket::Url(url) => {
                    self.serial += 1;
                    let (stx, srx) = channel::<SocketEvent>();
                    let serial = self.serial;
                    let fwd = self.tx.clone();
                    std::thread::spawn(move || {
                        for e in srx {
                            if fwd.send(Msg::Socket(serial, e)).is_err() {
                                break;
                            }
                        }
                    });
                    match self.server.connect(&url, stx) {
                        Ok(ws) => self.ws = Some(ws),
                        Err(e) => {
                            tracing::debug!("note line not opened: {e:#}");
                            self.set("offline");
                            let w = self.jitter(self.wait);
                            self.wait = (self.wait * 2).min(MAX_WAIT);
                            if !self.sleep(w) && self.dead.load(Ordering::SeqCst) {
                                break;
                            }
                            continue;
                        }
                    }
                }
            }
            self.synced = false;
            // Serve this line until it closes.
            let after = self.serve();
            if let Some(ws) = self.ws.take() {
                ws.close();
            }
            self.synced = false;
            // The others' cursors went with the line.
            let me = self.awareness.client_id();
            for (id, _) in self.awareness.iter().filter(|(id, _)| *id != me).collect::<Vec<_>>() {
                self.awareness.remove_state(id);
            }
            (self.on)(ProviderEvent::Cursors);
            match after {
                After::Stop => break,
                After::Gone(why) => return self.gone(why),
                After::Retry(ms) => {
                    if !self.sleep(ms) && self.dead.load(Ordering::SeqCst) {
                        break;
                    }
                }
            }
        }
        if let Some(ws) = self.ws.take() {
            ws.close();
        }
        self.set("offline");
    }

    fn gone(&mut self, why: &str) {
        self.dead.store(true, Ordering::SeqCst);
        if let Some(ws) = self.ws.take() {
            ws.close();
        }
        (self.on)(ProviderEvent::Gone(why.to_owned()));
    }

    fn flush_cursor(&mut self) {
        let Some(c) = self.cursor_pending.take() else { return };
        let now = Instant::now();
        if self.cursor_at.is_some_and(|t| now.duration_since(t) < CURSOR_EVERY) {
            self.cursor_pending = Some(c);
            return;
        }
        self.cursor_at = Some(now);
        let mut state: serde_json::Map<String, Value> = self.awareness.local_state_raw().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
        state.insert("c".into(), c.unwrap_or(Value::Null));
        self.awareness.set_local_state_raw(Value::Object(state).to_string());
    }

    fn serve(&mut self) -> After {
        loop {
            // A cursor held back for the ten-a-second limit goes when its time is up.
            let timeout = self.cursor_pending.as_ref().and(self.cursor_at).map(|t| (t + CURSOR_EVERY).saturating_duration_since(Instant::now()));
            let msg = match timeout {
                Some(t) => match self.rx.recv_timeout(t) {
                    Ok(m) => m,
                    Err(RecvTimeoutError::Timeout) => {
                        self.flush_cursor();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return After::Stop,
                },
                None => match self.rx.recv() {
                    Ok(m) => m,
                    Err(_) => return After::Stop,
                },
            };
            match msg {
                Msg::Close => return After::Stop,
                Msg::NetBack => {
                    self.wait = MIN_WAIT;
                    self.big = false;
                    // A line opened before may be dead without a word.
                    return After::Retry(0);
                }
                Msg::Cursor(c) => {
                    self.cursor_pending = Some(c);
                    self.flush_cursor();
                }
                Msg::Local(u) => {
                    if self.synced {
                        self.send(Message::Sync(SyncMessage::Update(u)).encode_v1());
                    } else {
                        // Until the first step2 of this line: the server takes only a little before it.
                        self.held.push(u);
                    }
                }
                Msg::Aware(b) => self.send(b),
                Msg::Socket(serial, ev) if serial == self.serial => match ev {
                    SocketEvent::Open => {
                        let sv = self.doc.transact().state_vector();
                        self.send(Message::Sync(SyncMessage::SyncStep1(sv)).encode_v1());
                    }
                    SocketEvent::Text(t) => self.json(&t),
                    SocketEvent::Binary(b) => self.binary(&b),
                    SocketEvent::Closed(code) => return self.closed(code),
                },
                Msg::Socket(..) => {}
            }
        }
    }

    fn json(&mut self, text: &str) {
        let Ok(m) = serde_json::from_str::<Value>(text) else { return };
        match m.get("t").and_then(Value::as_str) {
            Some("hello") => (self.on)(ProviderEvent::Hello(m)),
            Some("members") => (self.on)(ProviderEvent::Members(m.get("members").cloned().unwrap_or_else(|| json!([])))),
            Some("meta") => (self.on)(ProviderEvent::Meta(m)),
            Some("error") => {
                let code = m.get("code").and_then(Value::as_str).unwrap_or("").to_owned();
                if code == "too_big" {
                    self.big = true;
                }
                (self.on)(ProviderEvent::Error(code));
            }
            _ => {}
        }
    }

    fn binary(&mut self, buf: &[u8]) {
        let Ok(msg) = Message::decode_v1(buf) else { return };
        match msg {
            Message::Sync(SyncMessage::SyncStep1(sv)) => {
                let update = self.doc.transact().encode_state_as_update_v1(&sv);
                self.send(Message::Sync(SyncMessage::SyncStep2(update)).encode_v1());
            }
            Message::Sync(SyncMessage::SyncStep2(u)) => {
                self.apply(&u);
                // Its step2 (the answer to our request): the two sides are level. What was typed meanwhile goes now.
                if !self.synced {
                    self.synced = true;
                    self.wait = MIN_WAIT;
                    self.ticket_fails = 0;
                    if !self.held.is_empty() {
                        let held = std::mem::take(&mut self.held);
                        let merged = yrs::merge_updates_v1(&held).unwrap_or_else(|_| held.concat());
                        self.send(Message::Sync(SyncMessage::Update(merged)).encode_v1());
                    }
                    self.set("live");
                    // Our own cursor state is told now that the line is level.
                    if self.awareness.local_state_raw().is_some_and(|s| &*s != "null") {
                        let me = self.awareness.client_id();
                        if let Ok(u) = self.awareness.update_with_clients([me]) {
                            self.send(Message::Awareness(u).encode_v1());
                        }
                    }
                }
            }
            Message::Sync(SyncMessage::Update(u)) => self.apply(&u),
            Message::Awareness(u) => {
                let _ = self.awareness.apply_update_with(u, origin::REMOTE);
                (self.on)(ProviderEvent::Cursors);
            }
            _ => {}
        }
    }

    fn apply(&self, update: &[u8]) {
        match Update::decode_v1(update) {
            Ok(u) => {
                if let Err(e) = self.doc.transact_mut_with(origin::REMOTE).apply_update(u) {
                    tracing::debug!("update not applied: {e}");
                }
            }
            Err(e) => tracing::debug!("bad update from the line: {e}"),
        }
    }

    fn closed(&mut self, code: u16) -> After {
        match code {
            4003 => After::Gone("removed"),
            4004 => After::Gone("unshared"),
            // The server said the note is too big: trying again would only be refused again (until it is shortened).
            4008 if self.big => {
                self.set("big");
                After::Stop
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
                let w = self.jitter(self.wait);
                self.wait = (self.wait * 2).min(MAX_WAIT);
                After::Retry(w)
            }
        }
    }
}

enum After {
    Stop,
    Gone(&'static str),
    Retry(u64),
}

// ---------- the rules of sharing ----------

/// The server's `v1/social` answer's account id (None when it can't be asked or nobody is signed in).
fn account_of(server: &dyn NotesServer) -> Option<String> {
    let r = server.request("GET", "v1/social", None).ok()?;
    if r.get("error").is_some() {
        return None;
    }
    r.get("me")?.get("id").map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned))
}

fn error_of(r: &Value) -> Option<String> {
    r.get("error").map(|e| e.as_str().map_or_else(|| e.to_string(), str::to_owned))
}

/// What came of asking whether this account is still in a note.
#[derive(Debug, PartialEq, Eq)]
pub enum Gone {
    Yes,
    /// Another account is signed in: nothing of this account's notes is wiped.
    Other,
    /// Couldn't ask (no connection just now).
    Fail,
}

/// The rules for the notes that are shared, on top of the library and a server.
pub struct Sharing {
    pub library: Arc<Library>,
    pub server: Arc<dyn NotesServer>,
    /// Shared ids this app is ending itself (stop, leave, delete): what comes of its own doing is not wiped from here.
    ending: Mutex<std::collections::HashMap<String, Instant>>,
    since: Mutex<std::collections::HashMap<String, Instant>>,
}

impl Sharing {
    pub fn new(library: Arc<Library>, server: Arc<dyn NotesServer>) -> Self {
        Self { library, server, ending: Mutex::new(Default::default()), since: Mutex::new(Default::default()) }
    }

    fn is_ending(&self, sid: &str) -> bool {
        self.ending.lock().get(sid).is_some_and(|t| t.elapsed() < Duration::from_secs(20) || t.elapsed() > Duration::from_secs(86_400 * 365))
    }

    fn shared_of(&self, id: &str) -> Option<Value> {
        self.library.note(id)?.get("shared").cloned()
    }

    fn find_by_shared(&self, shared_id: &str) -> Option<String> {
        self.library.rows().into_iter().find(|r| r.id == shared_id).map(|r| r.id).or_else(|| {
            self.library.shared_note_ids().into_iter().find(|(_, s)| s == shared_id).map(|(id, _)| id)
        })
    }

    /// The note's sharing fields changed (who is in it, whether AI may read it): kept with the note.
    pub fn set_meta(&self, id: &str, patch: Value) {
        self.library.edit_note(id, |n| {
            let Some(cur) = n.get("shared").cloned() else { return };
            let mut merged = cur.as_object().cloned().unwrap_or_default();
            if let Some(p) = patch.as_object() {
                for (k, v) in p {
                    merged.insert(k.clone(), v.clone());
                }
            }
            if let Some(s) = shared_keep(Some(&Value::Object(merged))) {
                n.insert("shared".into(), s);
            }
        });
    }

    /// Shares a private note with `members` (account ids): a fresh document of the note as it reads now goes (no history of edits,
    /// nothing deleted), and it is what the note is bound to afterwards, so the server's copy and this one are the same document.
    pub fn share(&self, id: &str, members: &[String]) -> Result<()> {
        let blocks = self.library.blocks(id).ok_or_else(|| anyhow!("no such note"))?;
        let title = self.library.name_of(id).unwrap_or_default();
        let fresh = NoteDoc::new(crate::document::live_of(&blocks));
        let state = fresh.encode_state();
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&state);
        let r = self.server.request("POST", "v1/notes", Some(json!({ "title": title, "state": b64, "members": members })))?;
        let Some(view) = r.get("note").filter(|n| n.is_object()) else { return Err(anyhow!(error_of(&r).unwrap_or_else(|| "failed".into()))) };
        let owner = view.get("owner").and_then(|o| o.get("id")).cloned().unwrap_or(Value::Null);
        let mut shared = view.as_object().cloned().unwrap_or_default();
        shared.insert("mine".into(), true.into());
        shared.insert("me".into(), owner);
        let Some(keep) = shared_keep(Some(&Value::Object(shared))) else { return Err(anyhow!("the server's answer had no note")) };
        self.since.lock().insert(id.to_owned(), Instant::now());
        self.library.close_doc(id);
        self.library.edit_note(id, |n| {
            n.insert("shared".into(), keep);
        });
        self.library.store.save_y(id, Some(&state)).map_err(|e| anyhow!("{e}"))?;
        // The document is the one the server holds: opened again from it.
        self.library.with_doc(id, |d| d.shared = true);
        Ok(())
    }

    /// Invites friends to a shared note.
    pub fn invite(&self, id: &str, accounts: &[String]) -> Result<()> {
        let sid = self.shared_of(id).and_then(|s| s.get("id").and_then(Value::as_str).map(str::to_owned)).ok_or_else(|| anyhow!("not shared"))?;
        for a in accounts {
            let r = self.server.request("POST", &format!("v1/notes/{sid}/members"), Some(json!({ "id": a })))?;
            if let Some(e) = error_of(&r) {
                return Err(anyhow!(e));
            }
        }
        let list = self.server.request("GET", "v1/notes", None)?;
        if let Some(mine) = list.get("notes").and_then(Value::as_array).and_then(|l| l.iter().find(|x| x.get("id").and_then(Value::as_str) == Some(sid.as_str()))) {
            self.set_meta(id, json!({ "members": mine.get("members").cloned().unwrap_or_else(|| json!([])) }));
        }
        Ok(())
    }

    pub fn remove_member(&self, id: &str, member: &str) -> Result<()> {
        let s = self.shared_of(id).ok_or_else(|| anyhow!("not shared"))?;
        let sid = s.get("id").and_then(Value::as_str).unwrap_or("");
        let r = self.server.request("DELETE", &format!("v1/notes/{sid}/members/{member}"), None)?;
        if let Some(e) = error_of(&r) {
            return Err(anyhow!(e));
        }
        let members: Vec<Value> = s.get("members").and_then(Value::as_array).map(|l| l.iter().filter(|m| m.get("id").and_then(Value::as_str) != Some(member)).cloned().collect()).unwrap_or_default();
        self.set_meta(id, json!({ "members": members }));
        Ok(())
    }

    /// The note stops being shared here: a private note again, the content as it is now (the files stay as files of this computer).
    fn make_private(&self, id: &str) {
        let blocks = self.library.blocks(id).unwrap_or_default();
        self.library.close_doc(id);
        let _ = self.library.store.save_y(id, None);
        self.library.edit_note(id, |n| {
            n.remove("shared");
            n.insert("blocks".into(), Value::Array(blocks));
        });
    }

    /// Ends the sharing from here (stop, leave, delete): the server closes the line and tells the account before it answers, so this
    /// app lets go of the line first and ignores what comes of its own doing. If the call fails the line goes on.
    fn end_call(&self, sid: &str, method: &str, path: &str) -> Result<()> {
        self.ending.lock().insert(sid.to_owned(), Instant::now());
        match self.server.request(method, path, None) {
            Ok(r) if error_of(&r).is_some_and(|e| e != "not_found") => {
                self.ending.lock().remove(sid);
                Err(anyhow!(error_of(&r).unwrap_or_default()))
            }
            Err(e) => {
                self.ending.lock().remove(sid);
                Err(e)
            }
            Ok(_) => Ok(()),
        }
    }

    /// The owner stops sharing: a private note again. The files must have been copied to this computer first.
    pub fn stop_sharing(&self, id: &str) -> Result<()> {
        let s = self.shared_of(id).ok_or_else(|| anyhow!("not shared"))?;
        if s.get("mine") != Some(&Value::Bool(true)) {
            return Err(anyhow!("not the owner"));
        }
        let sid = s["id"].as_str().unwrap_or("").to_owned();
        self.end_call(&sid, "DELETE", &format!("v1/notes/{sid}"))?;
        self.make_private(id);
        Ok(())
    }

    /// A member leaves, keeping a copy (a private note) or not (the note is wiped from here).
    pub fn leave(&self, id: &str, keep: bool) -> Result<()> {
        let s = self.shared_of(id).ok_or_else(|| anyhow!("not shared"))?;
        if s.get("mine") == Some(&Value::Bool(true)) {
            return Err(anyhow!("the owner stops sharing instead"));
        }
        let sid = s["id"].as_str().unwrap_or("").to_owned();
        let me = account_of(&*self.server).or_else(|| s.get("me").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
        self.end_call(&sid, "DELETE", &format!("v1/notes/{sid}/members/{me}"))?;
        if keep { self.make_private(id) } else { self.wipe(id) };
        Ok(())
    }

    /// Ends the sharing before a shared note is deleted: the owner stops it, a member leaves. False when it couldn't be done.
    pub fn end_sharing(&self, id: &str) -> bool {
        let Some(s) = self.shared_of(id) else { return true };
        let sid = s["id"].as_str().unwrap_or("").to_owned();
        let me = account_of(&*self.server).or_else(|| s.get("me").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
        let path = if s.get("mine") == Some(&Value::Bool(true)) { format!("v1/notes/{sid}") } else { format!("v1/notes/{sid}/members/{me}") };
        self.end_call(&sid, "DELETE", &path).is_ok()
    }

    /// The line or the account says this account is no longer in the note. Checked first: it must be this note's own account
    /// (signed in as someone else, nothing of this account's notes is wiped), and the server must be reachable to say so.
    pub fn confirm_gone(&self, id: &str) -> Gone {
        let Some(acct) = account_of(&*self.server) else { return Gone::Fail };
        match self.shared_of(id).and_then(|s| s.get("me").and_then(Value::as_str).map(str::to_owned)).filter(|m| !m.is_empty()) {
            Some(me) if me != acct => Gone::Other,
            _ => Gone::Yes,
        }
    }

    /// No longer in the note (removed, the owner stopped sharing, or left without a copy): nothing of it stays on this computer.
    pub fn wipe(&self, id: &str) {
        let _ = self.library.store.save_y(id, None);
        self.library.remove_note(id, true);
    }

    /// The line or the server said this account is out of the note `shared_id`. Returns what was done.
    pub fn dropped(&self, shared_id: &str, window_holds: bool) -> Option<Gone> {
        let id = self.find_by_shared(shared_id)?;
        if self.is_ending(shared_id) || window_holds {
            return None;
        }
        let v = self.confirm_gone(&id);
        if v == Gone::Yes {
            self.wipe(&id);
        }
        Some(v)
    }

    /// A shared note seen by the server's list, as a note here (`viewToNote`).
    fn view_to_note(&self, v: &Value, me: &str) -> note::Note {
        let mut n = note::blank(&note::next_name(&self.library.all_notes()));
        n.insert("at".into(), (orbiterm_base::now_ms() as i64).into());
        let mut view = v.as_object().cloned().unwrap_or_default();
        view.insert("mine".into(), false.into());
        view.insert("me".into(), me.into());
        if let Some(s) = shared_keep(Some(&Value::Object(view))) {
            n.insert("shared".into(), s);
        }
        n
    }

    /// A note somebody shared with this account: added to the notes (first on the board), or its members brought up to date.
    pub fn add_shared(&self, v: &Value) {
        let Some(sid) = v.get("id").and_then(Value::as_str).filter(|s| is_uuid(s)) else { return };
        if v.get("pending").is_some_and(|p| p.as_bool() == Some(true)) {
            return;
        }
        if let Some(id) = self.find_by_shared(sid) {
            self.set_meta(&id, json!({ "members": v.get("members").cloned().unwrap_or_else(|| json!([])), "ai": v.get("ai").cloned().unwrap_or(Value::Null) }));
            return;
        }
        let me = account_of(&*self.server).unwrap_or_default();
        let n = note::keep_note(&self.view_to_note(v, &me));
        self.since.lock().insert(id_of(&n).to_owned(), Instant::now());
        self.library.add_note(n);
    }

    /// The server's list, once the line is (re)connected: what happened while it was down (a removal, a new note). Only notes that
    /// were shared before the question was asked can be told gone by its answer, and only for the account that is signed in now.
    pub fn reconcile(&self) {
        let asked = Instant::now();
        let (Ok(r), Some(acct)) = (self.server.request("GET", "v1/notes", None), account_of(&*self.server)) else { return };
        let Some(list) = r.get("notes").and_then(Value::as_array).filter(|_| r.get("error").is_none()) else { return };
        let mine_in: Vec<&Value> = list.iter().filter(|v| v.get("pending").and_then(Value::as_bool) != Some(true)).collect();
        for (id, sid) in self.library.shared_note_ids() {
            let Some(shared) = self.shared_of(&id) else { continue };
            match mine_in.iter().find(|v| v.get("id").and_then(Value::as_str) == Some(sid.as_str())) {
                None => {
                    // One the server doesn't list and that belongs to another account is left alone.
                    if shared.get("me").and_then(Value::as_str).is_some_and(|m| !m.is_empty() && m != acct) {
                        continue;
                    }
                    let seen = self.since.lock().get(&id).copied();
                    if seen.is_none_or(|t| t < asked) && !self.is_ending(&sid) {
                        self.wipe(&id);
                    }
                }
                Some(v) => {
                    let owner = v.get("owner").and_then(|o| o.get("id")).and_then(Value::as_str) == Some(acct.as_str());
                    self.set_meta(&id, json!({ "members": v.get("members").cloned().unwrap_or_else(|| json!([])), "ai": v.get("ai").cloned().unwrap_or(Value::Null), "mine": owner, "me": acct }));
                }
            }
        }
        for v in mine_in {
            self.add_shared(v);
        }
    }

    /// What the account's live line says (the app's own socket): hello, note.added, note.removed, note.unshared, note.meta,
    /// note.members. Returns the shared id of a note whose document should be visited (`note.changed`).
    pub fn event(&self, ev: &Value) -> Option<String> {
        match ev.get("type").and_then(Value::as_str)? {
            "hello" => self.reconcile(),
            "note.added" => self.add_shared(ev.get("note")?),
            "note.removed" => {
                self.dropped(ev.get("id")?.as_str()?, false);
            }
            "note.unshared" => {
                self.dropped(ev.get("id")?.as_str()?, false);
            }
            "note.meta" => {
                let id = self.find_by_shared(ev.get("id")?.as_str()?)?;
                self.set_meta(&id, json!({ "ai": ev.get("ai").and_then(Value::as_bool).unwrap_or(false) }));
            }
            "note.members" => {
                let id = self.find_by_shared(ev.get("id")?.as_str()?)?;
                self.set_meta(&id, json!({ "members": ev.get("members").cloned().unwrap_or_else(|| json!([])) }));
            }
            "note.changed" => return ev.get("id").and_then(Value::as_str).map(str::to_owned),
            _ => {}
        }
        None
    }

    /// The document of a shared note, kept (`saveY`): what the live line has, written to the note's `.ydoc` file.
    pub fn keep_doc(&self, id: &str) {
        let Some(state) = self.library.with_doc(id, |d| d.encode_state()) else { return };
        if state.len() > crate::store::Y_MAX {
            return;
        }
        if let Err(e) = self.library.store.save_y(id, Some(&state)) {
            tracing::warn!("shared note's document not kept: {e}");
        }
    }

    /// Opens the live line of a shared note for the document the library holds (the note on show). The line's events are told to
    /// `on`; the note's sharing fields follow `hello`, `members` and `meta` by themselves.
    pub fn open_line(self: &Arc<Self>, id: &str, quiet: bool, on: Arc<dyn Fn(ProviderEvent) + Send + Sync>) -> Option<Provider> {
        let sid = self.shared_of(id)?.get("id")?.as_str()?.to_owned();
        // Another account is signed in: this account's note stays as it is (no line).
        let doc = self.library.with_doc(id, |d| {
            d.shared = true;
            d.ydoc()
        })?;
        let (me, note_id) = (Arc::clone(self), id.to_owned());
        let sid2 = sid.clone();
        let handler: Arc<dyn Fn(ProviderEvent) + Send + Sync> = Arc::new(move |e| {
            match &e {
                ProviderEvent::Hello(h) => {
                    let who = h.get("me").and_then(|m| m.get("id")).and_then(Value::as_str).unwrap_or("").to_owned();
                    me.library.with_doc(&note_id, |d| d.account = who.clone());
                    me.set_meta(&note_id, json!({ "me": who, "mine": h.get("owner").and_then(Value::as_bool).unwrap_or(false), "ai": h.get("ai").and_then(Value::as_bool).unwrap_or(false), "members": h.get("members").cloned().unwrap_or_else(|| json!([])) }));
                }
                ProviderEvent::Members(m) => me.set_meta(&note_id, json!({ "members": m })),
                ProviderEvent::Meta(m) => me.set_meta(&note_id, json!({ "ai": m.get("ai").and_then(Value::as_bool).unwrap_or(false) })),
                ProviderEvent::Gone(why) => {
                    me.dropped(&sid2, false);
                    let _ = why;
                }
                ProviderEvent::Status(s) if s == "live" => me.keep_doc(&note_id),
                _ => {}
            }
            on(e);
        });
        Some(Provider::start(doc, Arc::clone(&self.server), sid, quiet, handler))
    }
}
