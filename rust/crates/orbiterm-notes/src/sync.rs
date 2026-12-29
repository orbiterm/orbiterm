//! Shared notes: who has which line open, and the rules for sharing, inviting, leaving and being removed (web/notes.js). Every
//! member sees the same page: what is kept of a shared note here is a copy of its document, nothing of this computer's own.

use crate::document::NoteDoc;
use crate::library::{Event, Library, Live};
pub use crate::line::{DocPort, LineEvents, NotesServer, Provider, ProviderEvent, Socket, SocketEvent, Ticket};
use crate::note::{self, shared_keep};
use orbiterm_base::json::text;
use orbiterm_base::text::is_uuid;
use anyhow::{anyhow, bail, Result};
use parking_lot::{Condvar, Mutex};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// How long an AI's change waits for a line, and a visit of the app's own.
const VISIT_WAIT: Duration = Duration::from_secs(10);
const PEEK_WAIT: Duration = Duration::from_secs(20);
/// What the others wrote arrives just after the line is live; a change goes out before it is closed.
const SETTLE: Duration = Duration::from_millis(250);
const SEND: Duration = Duration::from_millis(300);
const ENDED_FOR: Duration = Duration::from_secs(20);

pub type Listener = Arc<dyn Fn(&ProviderEvent) + Send + Sync>;

/// A note's document in the library, for its line.
struct NoteOf {
    library: Weak<Library>,
    id: String,
}

impl DocPort for NoteOf {
    fn with(&self, f: &mut dyn FnMut(&mut NoteDoc)) -> bool {
        self.library.upgrade().is_some_and(|l| l.line_doc(&self.id, f).is_some())
    }
}

/// The one line of a shared note here: every screen that shows the note and every visit use it.
struct LineOf {
    /// None while the sharing is being ended, or when it was closed for good.
    provider: Option<Provider>,
    /// Which provider: what an earlier one still says isn't listened to.
    run: u64,
    status: String,
    errors: u32,
    screens: HashMap<u64, Listener>,
    visits: u32,
}

#[derive(Default)]
struct Peeks {
    queue: VecDeque<String>,
    running: bool,
}

/// What came of asking whether this account is still in a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    me: Weak<Sharing>,
    lines: Mutex<HashMap<String, LineOf>>,
    ring: Condvar,
    count: Mutex<u64>,
    /// Shared ids this app is ending itself (stop, leave, delete), since when that is done (None: not yet): what comes of its own
    /// doing is not wiped from here.
    ending: Mutex<HashMap<String, Option<Instant>>>,
    since: Mutex<HashMap<String, Instant>>,
    /// Notes being asked about after their line said this account is out.
    asking: Mutex<HashSet<String>>,
    peeks: Mutex<Peeks>,
    reconciling: Mutex<()>,
    /// The account that is signed in, as last heard.
    account: Mutex<Option<String>>,
    /// Who is in which shared note now (`note.presence`).
    presence: Mutex<HashMap<String, Value>>,
    no_network: AtomicBool,
}

/// A screen's hold on a note's line; dropped, it lets go (the last one closes the line).
pub struct Joined {
    sharing: Weak<Sharing>,
    id: String,
    n: u64,
}

impl Joined {
    fn line(&self, f: impl FnOnce(&Provider)) {
        if let Some(s) = self.sharing.upgrade()
            && let Some(p) = s.lines.lock().get(&self.id).filter(|l| l.screens.contains_key(&self.n)).and_then(|l| l.provider.as_ref()) {
                f(p);
            }
    }

    /// My cursor: `{ b: blockId, a: relPos, h: relPos }` or None.
    pub fn set_cursor(&self, c: Option<Value>) {
        self.line(|p| p.set_cursor(c));
    }

    /// My AI while it works in the note: `{ by, s: "working" | "waiting" }` or None.
    pub fn set_ai(&self, a: Option<Value>) {
        self.line(|p| p.set_ai(a));
    }

    /// The others in the note: (client id, state JSON).
    pub fn others(&self) -> Vec<(u64, String)> {
        let mut out = vec![];
        self.line(|p| out = p.others());
        out
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        if let Some(s) = self.sharing.upgrade() {
            s.leave_line(&self.id, |l| {
                if l.screens.remove(&self.n).is_some()
                    && l.screens.is_empty()
                    && let Some(p) = &l.provider {
                        p.show(false);
                    }
            });
        }
    }
}

/// A visit's hold on a note's line.
struct Visit<'a> {
    sharing: &'a Sharing,
    id: &'a str,
    /// `LineOf::errors` when it began.
    errors: u32,
    /// The line was live already.
    warm: bool,
}

impl Visit<'_> {
    /// Waits for the line to be live and what the others wrote to be in. False when it isn't in time, or can't be.
    fn live(&self, wait: Duration, offline_ends: bool) -> bool {
        if self.warm {
            return true;
        }
        let until = Instant::now() + wait;
        let mut lines = self.sharing.lines.lock();
        loop {
            match lines.get(self.id) {
                Some(l) if l.status == "live" => break,
                Some(l) if l.errors != self.errors || offline_ends && l.status == "offline" => return false,
                Some(_) => {}
                None => return false,
            }
            if self.sharing.ring.wait_until(&mut lines, until).timed_out() {
                return false;
            }
        }
        drop(lines);
        std::thread::sleep(SETTLE);
        true
    }
}

impl Drop for Visit<'_> {
    fn drop(&mut self) {
        self.sharing.leave_line(self.id, |l| l.visits = l.visits.saturating_sub(1));
    }
}

fn error_of(r: &Value) -> Option<String> {
    r.get("error").filter(|e| !e.is_null()).map(|e| e.as_str().map_or_else(|| e.to_string(), str::to_owned))
}

fn list_of(v: &Value, k: &str) -> Value {
    v.get(k).filter(|l| l.is_array()).cloned().unwrap_or_else(|| json!([]))
}

impl Sharing {
    pub fn new(library: Arc<Library>, server: Arc<dyn NotesServer>) -> Arc<Self> {
        let me = Arc::new_cyclic(|me| Self {
            library,
            server,
            me: me.clone(),
            lines: Mutex::default(),
            ring: Condvar::new(),
            count: Mutex::default(),
            ending: Mutex::default(),
            since: Mutex::default(),
            asking: Mutex::default(),
            peeks: Mutex::default(),
            reconciling: Mutex::default(),
            account: Mutex::default(),
            presence: Mutex::default(),
            no_network: AtomicBool::new(false),
        });
        let live: Weak<dyn Live> = me.me.clone();
        me.library.set_live(live);
        me
    }

    /// Who is signed in changed (None: nobody, or not known yet).
    pub fn set_account(&self, id: Option<String>) {
        *self.account.lock() = id;
    }

    /// The account that is signed in, asked of the server (None when it can't be asked or nobody is signed in).
    fn ask_account(&self) -> Option<String> {
        let r = self.server.request("GET", "v1/social", None).ok().filter(|r| error_of(r).is_none())?;
        let id = r.get("me")?.get("id")?;
        let id = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
        *self.account.lock() = Some(id.clone());
        Some(id)
    }

    fn others_note(&self, shared: &Value) -> bool {
        let me = text(shared, "me");
        !me.is_empty() && self.account.lock().as_deref().is_some_and(|a| a != me)
    }

    fn is_ending(&self, sid: &str) -> bool {
        let mut e = self.ending.lock();
        e.retain(|_, t| t.is_none_or(|t| t.elapsed() < ENDED_FOR));
        e.contains_key(sid)
    }

    fn next(&self) -> u64 {
        let mut c = self.count.lock();
        *c += 1;
        *c
    }

    // ---------- the lines ----------

    /// A screen shows the note: its line is open while the returned hold is kept, and what it says goes to `on` (from the line's
    /// thread; the note's sharing fields, text and files follow by themselves). None for a note that isn't shared, or that
    /// belongs to another account than the one signed in.
    pub fn join(&self, id: &str, on: Listener) -> Option<Joined> {
        let n = self.next();
        let status = self.enter_line(id, |l| {
            l.screens.insert(n, Arc::clone(&on));
            if let Some(p) = &l.provider {
                p.show(true);
            }
            l.status.clone()
        })?;
        if !status.is_empty() {
            on(&ProviderEvent::Status(status));
        }
        Some(Joined { sharing: self.me.clone(), id: id.to_owned(), n })
    }

    fn enter_line<R>(&self, id: &str, f: impl FnOnce(&mut LineOf) -> R) -> Option<R> {
        let shared = self.library.shared_of(id)?;
        if self.others_note(&shared) {
            return None;
        }
        let mut lines = self.lines.lock();
        if !lines.contains_key(id) {
            if !self.library.hold_doc(id) {
                return None;
            }
            lines.insert(id.to_owned(), LineOf { provider: None, run: 0, status: String::new(), errors: 0, screens: HashMap::new(), visits: 0 });
        }
        let l = lines.get_mut(id)?;
        self.open(id, text(&shared, "id"), l);
        Some(f(l))
    }

    fn leave_line(&self, id: &str, f: impl FnOnce(&mut LineOf)) {
        let mut lines = self.lines.lock();
        let Some(l) = lines.get_mut(id) else { return };
        f(l);
        if l.screens.is_empty() && l.visits == 0 {
            lines.remove(id);
            drop(lines);
            self.library.release_doc(id);
        }
    }

    /// Opens the line of a note somebody has on show, unless it is open or its sharing is being ended.
    fn open(&self, id: &str, sid: &str, l: &mut LineOf) {
        if l.provider.is_some() || self.is_ending(sid) {
            return;
        }
        l.run = self.next();
        l.status = String::new();
        let (me, note, shared_id, run) = (self.me.clone(), id.to_owned(), sid.to_owned(), l.run);
        let on = Arc::new(move |e| {
            if let Some(me) = me.upgrade() {
                me.heard(&note, &shared_id, run, e);
            }
        });
        let port = Arc::new(NoteOf { library: Arc::downgrade(&self.library), id: id.to_owned() });
        match Provider::start(port, Arc::clone(&self.server), sid.to_owned(), on) {
            Ok(p) => {
                if !l.screens.is_empty() {
                    p.show(true);
                }
                l.provider = Some(p);
            }
            Err(e) => tracing::warn!("a shared note's line can't be opened: {e:#}"),
        }
    }

    /// The line of a note, closed before, opened again if somebody has the note.
    fn reopen(&self, id: &str) {
        if let Some(s) = self.library.shared_of(id).filter(|s| !self.others_note(s))
            && let Some(l) = self.lines.lock().get_mut(id) {
                self.open(id, text(&s, "id"), l);
            }
    }

    fn close_line(&self, id: &str) {
        if let Some(l) = self.lines.lock().get_mut(id) {
            l.provider = None;
            l.status = "offline".into();
        }
        self.ring.notify_all();
    }

    fn tell_screens(&self, id: &str, e: &ProviderEvent) {
        let screens: Vec<Listener> = self.lines.lock().get(id).map(|l| l.screens.values().cloned().collect()).unwrap_or_default();
        screens.iter().for_each(|on| on(e));
    }

    /// What a line said.
    fn heard(&self, id: &str, sid: &str, run: u64, e: ProviderEvent) {
        {
            let mut lines = self.lines.lock();
            let Some(l) = lines.get_mut(id).filter(|l| l.run == run) else { return };
            match &e {
                ProviderEvent::Status(s) => l.status = s.clone(),
                ProviderEvent::Error(_) => l.errors += 1,
                ProviderEvent::Gone(_) => {
                    l.errors += 1;
                    l.provider = None;
                    l.status = "offline".into();
                }
                _ => {}
            }
        }
        self.ring.notify_all();
        match &e {
            ProviderEvent::Hello(h) => {
                let me = h.get("me").map(|m| text(m, "id")).unwrap_or("");
                self.library.line_doc(id, |d| d.account = me.to_owned());
                self.set_meta(id, json!({ "me": me, "mine": h.get("owner") == Some(&true.into()), "ai": h.get("ai") == Some(&true.into()), "members": list_of(h, "members") }));
            }
            ProviderEvent::Members(m) => self.set_meta(id, json!({ "members": m })),
            ProviderEvent::Meta(m) => self.set_meta(id, json!({ "ai": m.get("ai") == Some(&true.into()) })),
            // Asked first; the screens hear of it when it is so.
            ProviderEvent::Gone(why) => {
                self.tell_screens(id, &ProviderEvent::Status("offline".into()));
                return self.dropped(sid, why);
            }
            _ => {}
        }
        self.tell_screens(id, &e);
    }

    fn enter<'a>(&'a self, id: &'a str) -> Option<Visit<'a>> {
        let (errors, warm) = self.enter_line(id, |l| {
            l.visits += 1;
            (l.errors, l.status == "live")
        })?;
        Some(Visit { sharing: self, id, errors, warm })
    }

    /// The network went, or is back.
    pub fn network(&self, up: bool) {
        self.no_network.store(!up, Ordering::Relaxed);
        if up {
            self.net_back();
        }
    }

    /// This computer has no network: a line that is down can't come back soon.
    pub fn no_network(&self) -> bool {
        self.no_network.load(Ordering::Relaxed)
    }

    /// The network is back, or the computer woke up: every line tries now, and the notes nobody has open are visited.
    pub fn net_back(&self) {
        let mut shut = vec![];
        for (id, l) in self.lines.lock().iter() {
            match &l.provider {
                Some(p) => p.net_back(),
                None => shut.push(id.clone()),
            }
        }
        // A line that was closed for good (that couldn't be checked) is opened anew: that asks the server again.
        shut.iter().for_each(|id| self.reopen(id));
        for (id, _) in self.library.shared_note_ids() {
            self.peek(&id);
        }
    }

    /// A visit to a shared note nobody has open here: its document is synced once and kept, and the board follows. One at a time.
    pub fn peek(&self, id: &str) {
        if self.lines.lock().contains_key(id) || self.library.shared_of(id).is_none_or(|s| self.others_note(&s)) {
            return;
        }
        let mut p = self.peeks.lock();
        if p.queue.iter().any(|q| q == id) {
            return;
        }
        p.queue.push_back(id.to_owned());
        if p.running {
            return;
        }
        let me = self.me.clone();
        let started = std::thread::Builder::new().name("note-visits".into()).spawn(move || {
            while let Some(s) = me.upgrade() {
                let id = {
                    let mut p = s.peeks.lock();
                    let next = p.queue.pop_front();
                    p.running = next.is_some();
                    next
                };
                let Some(id) = id else { return };
                if s.lines.lock().contains_key(&id) {
                    continue;
                }
                let Some(v) = s.enter(&id) else { continue };
                // Offline, no other visit gets through either: they are all made when the network is back.
                if !v.live(PEEK_WAIT, true) && s.lines.lock().get(&id).is_some_and(|l| l.status == "offline" && l.provider.is_some()) {
                    s.peeks.lock().queue.clear();
                }
            }
        });
        match started {
            Ok(_) => p.running = true,
            Err(e) => {
                tracing::warn!("shared notes can't be visited: {e}");
                p.queue.clear();
            }
        }
    }

    // ---------- sharing, inviting, leaving ----------

    /// The note's sharing fields changed (who is in it, whether AI may read it): kept with the note.
    fn set_meta(&self, id: &str, patch: Value) {
        self.library.edit_shared(id, |was| {
            let mut merged = was.as_object().cloned().unwrap_or_default();
            merged.extend(patch.as_object().cloned().unwrap_or_default());
            // (What a newer version keeps there stays.)
            let mut next = was.as_object().cloned().unwrap_or_default();
            next.extend(shared_keep(Some(&Value::Object(merged)))?.as_object().cloned().unwrap_or_default());
            // A face keeps the colour it once had here: only the open note's line tells them.
            for m in next.get_mut("members").and_then(Value::as_array_mut).into_iter().flatten().filter(|m| text(m, "color").is_empty()) {
                let had = was.get("members").and_then(Value::as_array).and_then(|l| l.iter().find(|w| text(w, "id") == text(m, "id"))).map(|w| w["color"].clone());
                m["color"] = had.unwrap_or_default();
            }
            Some(Value::Object(next))
        });
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let r = self.server.request(method, path, body)?;
        match error_of(&r) {
            Some(e) => Err(anyhow!(e)),
            None => Ok(r),
        }
    }

    /// Shares a private note with `members` (account ids): a fresh document of the note as it reads now goes (no history of edits,
    /// nothing deleted), and it is what the note is bound to afterwards, so the server's copy and this one are the same document.
    /// The error is the API's code. The note's files are the caller's to upload once this is done.
    pub fn share(&self, id: &str, members: &[String]) -> Result<()> {
        if self.library.shared_of(id).is_some() {
            bail!("already_shared");
        }
        let blocks = self.library.blocks(id).ok_or_else(|| anyhow!("no such note"))?;
        // The ids the document gets are the ones the note's blocks have from here on.
        let fresh = NoteDoc::new(crate::document::live_of(&blocks));
        let (sent, state) = (fresh.to_plain(), fresh.encode_state());
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&state);
        let r = self.call("POST", "v1/notes", Some(json!({ "title": self.library.name_of(id).unwrap_or_default(), "state": b64, "members": members })))?;
        let view = r.get("note").filter(|n| n.is_object()).ok_or_else(|| anyhow!("failed"))?;
        let me = view.get("owner").map(|o| text(o, "id")).unwrap_or("").to_owned();
        let mut shared = view.as_object().cloned().unwrap_or_default();
        shared.insert("mine".into(), true.into());
        shared.insert("me".into(), me.into());
        let keep = shared_keep(Some(&Value::Object(shared))).ok_or_else(|| anyhow!("failed"))?;
        self.since.lock().insert(id.to_owned(), Instant::now());
        self.library.become_shared(id, keep, &state, &sent)
    }

    /// Invites friends to a shared note.
    pub fn invite(&self, id: &str, accounts: &[String]) -> Result<()> {
        let shared = self.library.shared_of(id).ok_or_else(|| anyhow!("not shared"))?;
        let sid = text(&shared, "id");
        let done = accounts.iter().try_for_each(|a| self.call("POST", &format!("v1/notes/{sid}/members"), Some(json!({ "id": a }))).map(|_| ()));
        // Those invited before one that failed are in the note all the same.
        if let Ok(list) = self.call("GET", "v1/notes", None)
            && let Some(v) = list.get("notes").and_then(Value::as_array).and_then(|l| l.iter().find(|x| text(x, "id") == sid)) {
                self.set_meta(id, json!({ "members": list_of(v, "members") }));
            }
        done
    }

    pub fn remove_member(&self, id: &str, member: &str) -> Result<()> {
        let s = self.library.shared_of(id).ok_or_else(|| anyhow!("not shared"))?;
        self.call("DELETE", &format!("v1/notes/{}/members/{member}", text(&s, "id")), None)?;
        let members: Vec<Value> = s.get("members").and_then(Value::as_array).map(|l| l.iter().filter(|m| text(m, "id") != member).cloned().collect()).unwrap_or_default();
        self.set_meta(id, json!({ "members": members }));
        Ok(())
    }

    /// Ends the sharing from here (stop, leave, delete): the server closes the line and tells the account before it answers, so this
    /// app lets go of the line first and ignores what comes of its own doing. If the call fails the line goes on.
    fn end_call(&self, id: &str, shared: &Value) -> Result<()> {
        let sid = text(shared, "id");
        let path = if shared.get("mine") == Some(&true.into()) {
            format!("v1/notes/{sid}")
        } else {
            // The account the note is this one's of: "not found" for another one would be taken for having left.
            let acct = self.ask_account().ok_or_else(|| anyhow!("offline"))?;
            if self.others_note(shared) {
                bail!("other_account");
            }
            format!("v1/notes/{sid}/members/{acct}")
        };
        self.ending.lock().insert(sid.to_owned(), None);
        self.close_line(id);
        match self.call("DELETE", &path, None) {
            Err(e) if e.to_string() != "not_found" => {
                self.ending.lock().remove(sid);
                self.reopen(id);
                Err(e)
            }
            _ => {
                self.ending.lock().insert(sid.to_owned(), Some(Instant::now()));
                Ok(())
            }
        }
    }

    /// The note's line and what goes with it let go of for good.
    fn forget_line(&self, id: &str) -> Vec<Listener> {
        let had = self.lines.lock().remove(id);
        self.since.lock().remove(id);
        self.ring.notify_all();
        had.map(|l| l.screens.into_values().collect()).unwrap_or_default()
    }

    /// The owner stops sharing: a private note again. Its files must have been copied to this computer first.
    pub fn stop_sharing(&self, id: &str) -> Result<()> {
        let s = self.library.shared_of(id).ok_or_else(|| anyhow!("not shared"))?;
        if s.get("mine") != Some(&true.into()) {
            bail!("not the owner");
        }
        self.end_call(id, &s)?;
        self.forget_line(id);
        self.library.become_private(id);
        Ok(())
    }

    /// A member leaves, keeping a copy (a private note; its files must have been copied to this computer first) or not (the note is
    /// wiped from here).
    pub fn leave(&self, id: &str, keep: bool) -> Result<()> {
        let s = self.library.shared_of(id).ok_or_else(|| anyhow!("not shared"))?;
        if s.get("mine") == Some(&true.into()) {
            bail!("the owner stops sharing instead");
        }
        self.end_call(id, &s)?;
        if keep {
            self.forget_line(id);
            self.library.become_private(id);
        } else {
            self.wipe(id, "left");
        }
        Ok(())
    }

    /// Ends the sharing before a shared note is deleted: the owner stops it, a member leaves. False when it couldn't be done.
    pub fn end_sharing(&self, id: &str) -> bool {
        let Some(s) = self.library.shared_of(id) else { return true };
        match self.end_call(id, &s) {
            Ok(()) => {
                self.forget_line(id);
                true
            }
            Err(e) => {
                tracing::info!("a shared note's sharing wasn't ended: {e:#}");
                false
            }
        }
    }

    /// The line or the account says this account is no longer in the note. Checked first: it must be this note's own account
    /// (signed in as someone else, nothing of this account's notes is wiped), and the server must be reachable to say so.
    fn confirm_gone(&self, shared: &Value) -> Gone {
        match self.ask_account() {
            None => Gone::Fail,
            Some(_) if self.others_note(shared) => Gone::Other,
            Some(_) => Gone::Yes,
        }
    }

    /// No longer in the note (removed, the owner stopped sharing, or left without a copy): nothing of it stays on this computer.
    fn wipe(&self, id: &str, why: &str) {
        let title = self.library.name_of(id).unwrap_or_default();
        let screens = self.forget_line(id);
        self.library.remove_note(id, true);
        screens.iter().for_each(|on| on(&ProviderEvent::Gone(why.to_owned())));
        self.library.announce(Event::SharedGone { id: id.to_owned(), title, why: why.to_owned() });
    }

    /// The line or the server said this account is out of the note `shared_id` ("removed" or "unshared"): asked first, for half a
    /// minute at most, then the line is opened again, which asks anew.
    pub fn dropped(&self, shared_id: &str, why: &str) {
        let Some(id) = self.library.find_shared(shared_id) else { return };
        if self.is_ending(shared_id) || !self.asking.lock().insert(id.clone()) {
            return;
        }
        let (me, sid, why, note) = (self.me.clone(), shared_id.to_owned(), why.to_owned(), id.clone());
        let started = std::thread::Builder::new().name("note-gone".into()).spawn(move || {
            for tries in 0..7 {
                if tries > 0 {
                    std::thread::sleep(Duration::from_secs(5));
                }
                let Some(s) = me.upgrade() else { return };
                let shared = s.library.shared_of(&note).filter(|_| !s.is_ending(&sid));
                let end = match shared.map(|shared| s.confirm_gone(&shared)) {
                    None => true,
                    Some(Gone::Yes) if s.is_ending(&sid) => true,
                    Some(Gone::Yes) => {
                        s.wipe(&note, &why);
                        true
                    }
                    Some(Gone::Other) => {
                        s.close_line(&note);
                        s.library.announce(Event::OtherAccount { id: note.clone() });
                        true
                    }
                    Some(Gone::Fail) => false,
                };
                if end || tries == 6 {
                    s.asking.lock().remove(&note);
                }
                if end {
                    return;
                }
                if tries == 6 {
                    s.reopen(&note);
                }
            }
        });
        if let Err(e) = started {
            tracing::warn!("a shared note can't be asked about: {e}");
            self.asking.lock().remove(&id);
        }
    }

    // ---------- what the account's own line says ----------

    /// A note somebody shared with this account: added to the notes (first on the board), or its members brought up to date.
    /// `v` is the API's view of it (`POST v1/notes/:id/accept`, `note.added`, the list).
    pub fn add_shared(&self, v: &Value) {
        let sid = text(v, "id");
        if !is_uuid(sid) || v.get("pending") == Some(&true.into()) {
            return;
        }
        if let Some(id) = self.library.find_shared(sid) {
            return self.set_meta(&id, json!({ "members": list_of(v, "members"), "ai": v.get("ai") == Some(&true.into()) }));
        }
        // Left a moment ago, and in it again.
        self.ending.lock().remove(sid);
        let acct = self.account.lock().clone().or_else(|| self.ask_account()).unwrap_or_default();
        let mut view = v.as_object().cloned().unwrap_or_default();
        view.insert("mine".into(), (!acct.is_empty() && v.get("owner").map(|o| text(o, "id")) == Some(&acct)).into());
        view.insert("me".into(), acct.into());
        let Some(shared) = shared_keep(Some(&Value::Object(view))) else { return };
        let mut n = note::blank(&note::next_name(&self.library.all_notes()));
        n.insert("id".into(), sid.into());
        n.insert("at".into(), (orbiterm_base::now_ms() as i64).into());
        n.insert("shared".into(), shared);
        // (A copy kept when this account left the note before has its id: this one gets another.)
        let id = self.library.add_note(n);
        self.since.lock().insert(id.clone(), Instant::now());
        self.peek(&id);
    }

    /// The server's list, once the account's line is (re)connected: what happened while it was down (a removal, a new note). Only
    /// notes that were shared before the question was asked can be told gone by its answer, and only for the account that is
    /// signed in now.
    pub fn reconcile(&self) {
        let _one = self.reconciling.lock();
        let asked = Instant::now();
        let (Ok(r), Some(acct)) = (self.call("GET", "v1/notes", None), self.ask_account()) else { return };
        let Some(list) = r.get("notes").and_then(Value::as_array) else { return };
        let mine_in: Vec<&Value> = list.iter().filter(|v| v.get("pending") != Some(&true.into())).collect();
        for (id, sid) in self.library.shared_note_ids() {
            let Some(shared) = self.library.shared_of(&id) else { continue };
            match mine_in.iter().find(|v| text(v, "id") == sid) {
                // One the server doesn't list and that belongs to another account is left alone.
                None => {
                    let old = self.since.lock().get(&id).is_none_or(|t| *t < asked);
                    if old && !self.others_note(&shared) && !self.is_ending(&sid) {
                        self.wipe(&id, "removed");
                    }
                }
                // One it lists is this account's (a merge moved it here): its `me` follows.
                Some(v) => {
                    let mine = v.get("owner").map(|o| text(o, "id")) == Some(&acct);
                    self.set_meta(&id, json!({ "members": list_of(v, "members"), "ai": v.get("ai") == Some(&true.into()), "mine": mine, "me": acct }));
                    self.reopen(&id);
                    self.peek(&id);
                }
            }
        }
        // One left while the list was on its way isn't added again.
        for v in mine_in.into_iter().filter(|v| !self.is_ending(text(v, "id"))) {
            self.add_shared(v);
        }
    }

    /// Something of the account's live line (the app's own socket). Asking the server happens on a thread of its own.
    pub fn event(&self, ev: &Value) {
        let sid = text(ev, "id");
        let later = |f: fn(&Sharing, &Value)| {
            let (me, ev) = (self.me.clone(), ev.clone());
            if let Err(e) = std::thread::Builder::new().name("notes-account".into()).spawn(move || me.upgrade().map(|s| f(&s, &ev))) {
                tracing::warn!("shared notes can't be asked about: {e}");
            }
        };
        match text(ev, "type") {
            "hello" => later(|s, _| s.reconcile()),
            "note.added" => later(|s, ev| s.add_shared(ev.get("note").unwrap_or(&Value::Null))),
            "note.removed" => self.dropped(sid, "removed"),
            "note.unshared" => self.dropped(sid, "unshared"),
            "note.meta" | "note.members" => {
                if let Some(id) = self.library.find_shared(sid) {
                    self.set_meta(&id, if text(ev, "type") == "note.meta" { json!({ "ai": ev.get("ai") == Some(&true.into()) }) } else { json!({ "members": list_of(ev, "members") }) });
                }
            }
            "note.presence" => {
                self.presence.lock().insert(sid.to_owned(), list_of(ev, "here"));
                self.library.announce(Event::Board);
            }
            "note.changed" => {
                if let Some(id) = self.library.find_shared(sid) {
                    self.peek(&id);
                }
            }
            _ => {}
        }
    }

    /// Who is in the shared note now, as the account's line last said (the API's list).
    pub fn presence(&self, shared_id: &str) -> Value {
        self.presence.lock().get(shared_id).cloned().unwrap_or_else(|| json!([]))
    }
}

impl Live for Sharing {
    fn visit(&self, id: &str, f: &mut dyn FnMut()) -> bool {
        let Some(v) = self.enter(id).filter(|v| v.live(VISIT_WAIT, false)) else { return false };
        f();
        if !v.warm {
            std::thread::sleep(SEND);
        }
        true
    }
}
