//! The notes as one thing the app holds (what the page's one writer was): every note, which is pinned, the documents of those
//! being written, saving, the undo of a delete, and what an AI does to the notes. Screens ask it for state and tell it what
//! the user did; it tells them what changed through `events()`.

use crate::document::{origin, Block, Focus, NoteDoc};
use crate::markdown::{from_text, to_text};
use crate::note::{self, ai_off, blank, id_of, keep_note, migrate, next_name, Note, AI_MAX, VERSION};
use crate::store::{Pad, Store, StoreError};
use crate::util::{hash_of, len16};
use anyhow::Result;
use async_channel::{Receiver, Sender};
use parking_lot::{Condvar, Mutex};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// What the screens are told.
#[derive(Debug, Clone)]
pub enum Event {
    /// The list of notes, their order, names or pins changed.
    Board,
    /// A note's blocks changed from outside the editor (an AI, another window, the live line): draw it again.
    Changed { id: String },
    /// The notes were kept (true) or could not be (false: `unsaved` says why).
    Saved(bool),
    /// An AI reached for the notes without being allowed (the board's chip gets a dot).
    AiAsked { by: String, need: String },
    /// An AI is in a note (state "reading" or "writing") or left it ("idle", by `key`).
    AiHere { id: String, by: String, state: String, key: String, label: String, ttl: u64 },
    /// A note was deleted: an undo waits a few seconds.
    Deleted { id: String },
}

/// What an AI last did to a note (the strip's Undo).
#[derive(Debug, Clone, Default)]
pub struct AiRecord {
    pub id: String,
    pub by: String,
    pub at: f64,
    /// "" for a change of the text, "create" or "pin".
    pub kind: String,
    pub before: Vec<Value>,
    pub after: String,
    pub steps: i64,
    pub ids: Vec<String>,
    pub fresh: Vec<String>,
    pub sum: String,
    pub prev: Option<String>,
}

/// What the board draws for a note.
#[derive(Debug, Clone)]
pub struct NoteRow {
    pub id: String,
    pub name: String,
    pub title: String,
    pub created: f64,
    pub changed: f64,
    pub pinned: bool,
    pub in_window: bool,
    pub session: Option<(String, String)>,
    pub project: Option<(String, String)>,
    pub shared: bool,
    pub ai_hidden: bool,
    pub chars: usize,
    pub version: String,
    pub preview: String,
}

#[derive(Debug, Clone)]
pub struct ProjectRow {
    pub dir: String,
    pub name: String,
    pub label: String,
    pub count: usize,
    pub last: f64,
}

struct Gone {
    note: Note,
    index: usize,
    at: Instant,
}

struct State {
    notes: Vec<Note>,
    pinned: String,
    current: String,
    docs: HashMap<String, NoteDoc>,
    /// The ids the notes had in their file (a note that isn't v4 yet is written without the ids made for it).
    orig_ids: HashMap<String, HashSet<String>>,
    out: HashSet<String>,
    typed_at: Option<Instant>,
    gone: Option<Gone>,
    last_ai: Option<AiRecord>,
    ai_log: Vec<AiRecord>,
    unsaved: String,
    backed_up: bool,
    dirty: bool,
    ready: bool,
    /// When the next save is due (a typing pause): the saver waits until then.
    due: Option<Instant>,
}

pub struct Library {
    pub store: Arc<Store>,
    st: Mutex<State>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    wake: Condvar,
    wake_lock: Mutex<()>,
}

const TYPING: Duration = Duration::from_millis(1500);
const SAVE_AFTER: Duration = Duration::from_millis(400);

/// An error the AI's tools answer with: a code the page gave, and the words.
#[derive(Debug, Clone)]
pub struct AgentError {
    pub code: String,
    pub message: String,
    pub version: Option<String>,
}

impl AgentError {
    fn new(code: &str, message: &str) -> Self {
        Self { code: code.into(), message: message.into(), version: None }
    }

    fn with_version(mut self, v: &str) -> Self {
        self.version = Some(v.to_owned());
        self
    }
}

pub type AgentResult<T> = std::result::Result<T, AgentError>;

fn gone_error() -> AgentError {
    AgentError::new("not_found", "No note has this id. List the notes again.")
}

/// A note, where it is (what the AI's list says before the app adds windows and sessions).
#[derive(Debug, Clone)]
pub struct AgentRow {
    pub id: String,
    pub title: String,
    pub created: f64,
    pub changed: f64,
    pub version: String,
    pub chars: usize,
    pub preview: String,
    pub pinned_to_dashboard: bool,
    pub shared: Option<Vec<String>>,
    pub in_window: bool,
    pub session: Option<String>,
    pub session_label: Option<String>,
    pub project: Option<(String, String)>,
    pub order: usize,
}

pub struct AgentNote {
    pub id: String,
    pub title: String,
    pub version: String,
    pub changed: f64,
    pub chars: usize,
    pub markdown: String,
}

pub struct Applied {
    pub op: String,
    pub version: String,
    pub title: String,
    pub saved: bool,
}

impl Library {
    /// The notes read from `store` (a new, empty one when there are none).
    pub fn open(store: Store) -> Result<Arc<Self>> {
        let (tx, rx) = async_channel::unbounded();
        let pad = store.load().map_err(|e| anyhow::anyhow!("{e}"))?;
        let me = Arc::new(Self {
            store: Arc::new(store),
            st: Mutex::new(State {
                notes: vec![],
                pinned: String::new(),
                current: String::new(),
                docs: HashMap::new(),
                orig_ids: HashMap::new(),
                out: HashSet::new(),
                typed_at: None,
                gone: None,
                last_ai: None,
                ai_log: vec![],
                unsaved: String::new(),
                backed_up: false,
                dirty: false,
                ready: false,
                due: None,
            }),
            tx,
            rx,
            wake: Condvar::new(),
            wake_lock: Mutex::new(()),
        });
        me.load_all(pad);
        let weak = Arc::downgrade(&me);
        std::thread::Builder::new().name("notes-saver".into()).spawn(move || saver(weak))?;
        Ok(me)
    }

    pub fn events(&self) -> Receiver<Event> {
        self.rx.clone()
    }

    fn tell(&self, e: Event) {
        let _ = self.tx.try_send(e);
    }

    /// The notes read in (`loadAll`): each cleaned, v4 when the folder is backed up, every note with a name, in its order.
    fn load_all(&self, pad: Option<Pad>) {
        let mut st = self.st.lock();
        let mut changed = false;
        let mut list: Vec<Note> = vec![];
        let (mut ordered, mut pinned, mut current) = (true, None, None);
        if let Some(p) = &pad {
            ordered = p.ordered;
            pinned = p.pinned.clone();
            current = p.current.clone();
            st.backed_up = p.backed_up;
            list = p.notes.iter().filter(|n| n.get("id").is_some_and(Value::is_string)).map(keep_note).collect();
        }
        for n in &list {
            let had: HashSet<String> = note::blocks_in(n).iter().filter_map(|b| b.get("id").and_then(Value::as_str).filter(|s| crate::util::valid_id(s)).map(str::to_owned)).collect();
            st.orig_ids.insert(id_of(n).to_owned(), had);
        }
        if st.backed_up {
            for n in &mut list {
                changed = migrate(n) || changed;
            }
        }
        // Every note keeps a noteN name for when it has no heading: one without gets one in the order the notes were made.
        let is_n = |s: &str| s.strip_prefix("note").is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
        let mut unnamed = 0;
        for n in &mut list {
            if !n.get("name").and_then(Value::as_str).is_some_and(is_n) {
                n.insert("name".into(), "".into());
                unnamed += 1;
            }
        }
        let mut by_made: Vec<usize> = (0..list.len()).collect();
        by_made.sort_by(|a, b| note::created_of(&list[*a]).partial_cmp(&note::created_of(&list[*b])).unwrap_or(std::cmp::Ordering::Equal));
        for i in by_made {
            if list[i].get("name").and_then(Value::as_str) == Some("") {
                let name = next_name(&list);
                list[i].insert("name".into(), name.into());
            }
        }
        // Notes from before the order was the user's keep the one they showed in: the last changed first.
        if !ordered {
            list.sort_by(|a, b| {
                let ka = if note::at_of(a) != 0.0 { note::at_of(a) } else { note::created_of(a) };
                let kb = if note::at_of(b) != 0.0 { note::at_of(b) } else { note::created_of(b) };
                kb.partial_cmp(&ka).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        if list.is_empty() {
            list.push(blank("note1"));
        }
        let pick = |want: &Option<String>| want.as_ref().and_then(|w| list.iter().find(|n| id_of(n) == w)).map(|n| id_of(n).to_owned());
        st.pinned = pick(&pinned).or_else(|| pick(&current)).unwrap_or_else(|| id_of(&list[0]).to_owned());
        st.current = st.pinned.clone();
        st.notes = list;
        st.ready = true;
        if pad.is_some() && (unnamed > 0 || changed || !ordered) {
            st.dirty = true;
            st.due = Some(Instant::now());
        }
        drop(st);
        self.wake.notify_all();
    }

    // ---------- keeping ----------

    fn pad(st: &State) -> Pad {
        let all4 = st.notes.iter().all(|n| n.get("v").and_then(Value::as_i64) == Some(VERSION));
        let notes = st
            .notes
            .iter()
            .map(|n| {
                let mut n = n.clone();
                let blocks = Self::blocks_of_in(st, &n);
                n.insert("blocks".into(), Value::Array(blocks));
                n
            })
            .collect();
        Pad { v: if all4 { VERSION } else { 3 }, ordered: true, pinned: Some(st.pinned.clone()), current: Some(st.current.clone()), backed_up: st.backed_up, notes }
    }

    /// A note's blocks as they are now: from its live document when it has one. A note that isn't v4 yet is written without
    /// the ids made for the page: only those its file had stay.
    fn blocks_of_in(st: &State, n: &Note) -> Vec<Value> {
        let id = id_of(n);
        let list = match st.docs.get(id) {
            Some(d) => d.snapshot(),
            None => note::blocks_in(n),
        };
        if n.get("v").and_then(Value::as_i64) == Some(VERSION) {
            return list;
        }
        let had = st.orig_ids.get(id);
        list.into_iter()
            .map(|b| match b {
                Value::Object(mut o) => {
                    if !o.get("id").and_then(Value::as_str).is_some_and(|i| had.is_some_and(|h| h.contains(i))) {
                        o.remove("id");
                    }
                    Value::Object(o)
                }
                other => other,
            })
            .collect()
    }

    /// A live document's blocks written into its note (and the time it changed).
    fn pull(st: &mut State) {
        let ids: Vec<String> = st.docs.keys().cloned().collect();
        for id in ids {
            let Some(plain) = st.docs.get_mut(&id).map(|d| d.to_plain()) else { continue };
            if let Some(n) = st.notes.iter_mut().find(|n| id_of(n) == id)
                && note::blocks_in(n) != plain {
                    n.insert("blocks".into(), Value::Array(plain));
                    n.insert("at".into(), (orbiterm_base::now_ms() as i64).into());
                    st.dirty = true;
                }
        }
    }

    /// Everything kept now. False when it could not be (the reason is in `unsaved()`).
    pub fn save_now(&self) -> bool {
        let (pad, store) = {
            let mut st = self.st.lock();
            if !st.ready {
                return true;
            }
            Self::pull(&mut st);
            st.due = None;
            st.dirty = false;
            (Self::pad(&st), self.store.clone())
        };
        let r = store.save(&pad);
        let ok = r.is_ok();
        self.st.lock().unsaved = match r {
            Ok(()) => String::new(),
            Err(e) => e.to_string(),
        };
        if !ok {
            let mut st = self.st.lock();
            st.dirty = true;
            st.due = Some(Instant::now() + Duration::from_secs(5));
            drop(st);
            self.wake.notify_all();
        }
        self.tell(Event::Saved(ok));
        ok
    }

    /// Something changed: kept after a short pause.
    pub fn changed(&self) {
        let mut st = self.st.lock();
        st.dirty = true;
        st.due = Some(Instant::now() + SAVE_AFTER);
        drop(st);
        self.wake.notify_all();
    }

    /// Why the last save failed ("" when it didn't).
    pub fn unsaved(&self) -> String {
        self.st.lock().unsaved.clone()
    }

    // ---------- the notes ----------

    fn index(st: &State, id: &str) -> Option<usize> {
        st.notes.iter().position(|n| id_of(n) == id)
    }

    fn blocks_of(st: &State, id: &str) -> Option<Vec<Value>> {
        let n = st.notes.iter().find(|n| id_of(n) == id)?;
        Some(Self::blocks_of_in(st, n))
    }

    /// A note's blocks as they are now.
    pub fn blocks(&self, id: &str) -> Option<Vec<Value>> {
        Self::blocks_of(&self.st.lock(), id)
    }

    pub fn markdown(&self, id: &str) -> Option<String> {
        self.blocks(id).map(|b| note::markdown_of(&b))
    }

    pub fn name_of(&self, id: &str) -> Option<String> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id)?;
        Some(note::name_of(n, &Self::blocks_of_in(&st, n)))
    }

    pub fn pinned(&self) -> String {
        self.st.lock().pinned.clone()
    }

    /// The notes in the board's order, each as the board draws it.
    pub fn rows(&self) -> Vec<NoteRow> {
        let st = self.st.lock();
        st.notes
            .iter()
            .map(|n| {
                let blocks = Self::blocks_of_in(&st, n);
                let md = note::markdown_of(&blocks);
                let id = id_of(n).to_owned();
                NoteRow {
                    name: n.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                    title: note::name_of(n, &blocks),
                    created: note::created_of(n),
                    changed: note::at_of(n),
                    pinned: id == st.pinned,
                    in_window: st.out.contains(&id),
                    session: note::session_of(n),
                    project: note::project_of(n.get("project")).map(|p| (p["dir"].as_str().unwrap_or("").to_owned(), p["name"].as_str().unwrap_or("").to_owned())),
                    shared: n.get("shared").is_some(),
                    ai_hidden: ai_off(n),
                    chars: len16(&md),
                    version: hash_of(&md),
                    preview: crate::util::cut16(&crate::secrets::veil(&md), 160),
                    id,
                }
            })
            .collect()
    }

    /// The whole note as JSON (a copy).
    pub fn note(&self, id: &str) -> Option<Note> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id)?;
        let mut n = n.clone();
        n.insert("blocks".into(), Value::Array(Self::blocks_of_in(&st, n_ref(&n))));
        Some(n)
    }

    /// A new note, first on the board. With `project` (dir, name) it is made in that project.
    pub fn new_note(&self, project: Option<(&str, &str)>) -> String {
        let mut st = self.st.lock();
        let mut n = blank(&next_name(&st.notes));
        if let Some((dir, name)) = project
            && let Some(p) = note::project_of(Some(&json!({ "dir": dir, "name": name }))) {
                n.insert("project".into(), p);
            }
        let id = id_of(&n).to_owned();
        st.notes.insert(0, n);
        drop(st);
        self.board();
        id
    }

    fn board(&self) {
        self.changed();
        self.tell(Event::Board);
    }

    /// "Pin to dashboard": the panel shows this note from now on.
    pub fn pin_note(&self, id: &str) -> bool {
        let mut st = self.st.lock();
        if Self::index(&st, id).is_none() {
            return false;
        }
        st.pinned = id.to_owned();
        st.current = id.to_owned();
        drop(st);
        self.board();
        true
    }

    /// A note moved before or after another.
    pub fn move_note(&self, id: &str, to: &str, after: bool) {
        let mut st = self.st.lock();
        let Some(from) = Self::index(&st, id) else { return };
        if id == to {
            return;
        }
        let n = st.notes.remove(from);
        let at = Self::index(&st, to).map_or(st.notes.len(), |t| t + usize::from(after));
        st.notes.insert(at, n);
        drop(st);
        self.board();
    }

    /// A note deleted; an undo waits a few seconds (`restore_note`). `hard`: gone for good (taken out of a shared note).
    pub fn remove_note(&self, id: &str, hard: bool) {
        let mut st = self.st.lock();
        let Some(i) = Self::index(&st, id) else { return };
        Self::pull(&mut st);
        st.docs.remove(id);
        st.out.remove(id);
        let mut removed = st.notes.remove(i);
        if !hard {
            // A deleted shared note's copy comes back as a private note.
            removed.remove("shared");
            st.gone = Some(Gone { note: removed, index: i, at: Instant::now() });
        }
        if st.notes.is_empty() {
            st.notes.push(blank("note1"));
        }
        if st.pinned == id {
            st.pinned = id_of(&st.notes[0]).to_owned();
            st.current = st.pinned.clone();
        }
        drop(st);
        self.board();
        self.tell(Event::Deleted { id: id.to_owned() });
    }

    /// The last deleted note back where it was, within six seconds.
    pub fn restore_note(&self) -> bool {
        let mut st = self.st.lock();
        let Some(g) = st.gone.take() else { return false };
        if g.at.elapsed() > Duration::from_secs(6) {
            return false;
        }
        let at = g.index.min(st.notes.len());
        st.notes.insert(at, g.note);
        drop(st);
        self.board();
        true
    }

    /// Whether a delete can still be taken back.
    pub fn can_restore(&self) -> bool {
        self.st.lock().gone.as_ref().is_some_and(|g| g.at.elapsed() <= Duration::from_secs(6))
    }

    /// A note moved to a project (dir, name), or (None) out of any: the user's own choice (the notes tools can't).
    pub fn set_project(&self, id: &str, p: Option<(&str, &str)>) {
        self.edit_note(id, |n| match p.and_then(|(d, nm)| note::project_of(Some(&json!({ "dir": d, "name": nm })))) {
            Some(v) => {
                n.insert("project".into(), v);
            }
            None => {
                n.remove("project");
            }
        });
    }

    /// The note hidden from AI (the eye), or shown again.
    pub fn set_ai_hidden(&self, id: &str, hidden: bool) {
        self.edit_note(id, |n| {
            if hidden {
                n.insert("aiHidden".into(), true.into());
            } else {
                n.remove("aiHidden");
            }
        });
    }

    /// A note's own fields changed (not its blocks).
    pub fn edit_note(&self, id: &str, f: impl FnOnce(&mut Note)) {
        let mut st = self.st.lock();
        if let Some(i) = Self::index(&st, id) {
            f(&mut st.notes[i]);
        }
        drop(st);
        self.board();
    }

    /// The note is out in a window of its own (or back).
    pub fn set_out(&self, id: &str, out: bool) {
        let mut st = self.st.lock();
        if out { st.out.insert(id.to_owned()) } else { st.out.remove(id) };
    }

    /// The projects notes are in, the one used last first.
    pub fn projects(&self) -> Vec<ProjectRow> {
        let st = self.st.lock();
        let mut by: Vec<ProjectRow> = vec![];
        for n in &st.notes {
            let Some(p) = note::project_of(n.get("project")) else { continue };
            let (dir, name) = (p["dir"].as_str().unwrap_or("").to_owned(), p["name"].as_str().unwrap_or("").to_owned());
            let seen = note::at_of(n).max(note::created_of(n));
            match by.iter_mut().find(|r| r.dir == dir) {
                Some(r) => {
                    r.count += 1;
                    r.last = r.last.max(seen);
                }
                None => by.push(ProjectRow { dir, label: name.clone(), name, count: 1, last: seen }),
            }
        }
        by.sort_by(|a, b| b.last.partial_cmp(&a.last).unwrap_or(std::cmp::Ordering::Equal));
        labelled(by)
    }

    // ---------- the documents being written ----------

    /// The user is typing now (a key, or a composition not finished).
    pub fn typed(&self) {
        self.st.lock().typed_at = Some(Instant::now());
    }

    fn typing(st: &State) -> bool {
        st.typed_at.is_some_and(|t| t.elapsed() < TYPING)
    }

    /// Runs `f` with the note's live document (made from its blocks the first time). Whatever it changes is kept after a
    /// pause. None when there is no such note.
    pub fn with_doc<R>(&self, id: &str, f: impl FnOnce(&mut NoteDoc) -> R) -> Option<R> {
        let mut st = self.st.lock();
        let i = Self::index(&st, id)?;
        if !st.docs.contains_key(id) {
            let blocks = note::blocks_in(&st.notes[i]);
            let mut d = NoteDoc::new(crate::document::live_of(&blocks));
            if let Some(s) = st.notes[i].get("shared") {
                d.shared = true;
                d.account = s.get("me").and_then(Value::as_str).unwrap_or("").to_owned();
            }
            st.docs.insert(id.to_owned(), d);
        }
        let r = f(st.docs.get_mut(id)?);
        st.dirty = true;
        st.due = Some(Instant::now() + SAVE_AFTER);
        drop(st);
        self.wake.notify_all();
        Some(r)
    }

    /// The live document let go (its blocks are kept in the note first).
    pub fn close_doc(&self, id: &str) {
        let mut st = self.st.lock();
        Self::pull(&mut st);
        st.docs.remove(id);
    }

    // ---------- what an AI sees and does ----------

    fn ai_text(blocks: &[Value]) -> (String, String, String) {
        // (the Markdown, with a stand-in for each masked letter, as an AI reads it)
        let specs: Vec<Block> = blocks.iter().filter_map(|b| crate::document::spec_of(b, "")).collect();
        let plain = to_text(&specs, 0);
        let holed: Vec<Block> = specs
            .iter()
            .map(|b| {
                let mut b = b.clone();
                if b.has_text() {
                    b.text = crate::secrets::holes(&b.text, &b.hide, &b.show);
                }
                b
            })
            .collect();
        let holed_md = to_text(&holed, 0);
        let for_ai = crate::secrets::for_ai(&holed_md);
        (plain, holed_md, for_ai)
    }

    /// Every note, where it is, never its text (`agent_read` has that). A hidden note isn't here at all.
    pub fn agent_list(&self) -> Vec<AgentRow> {
        let st = self.st.lock();
        st.notes
            .iter()
            .enumerate()
            .filter(|(_, n)| !ai_off(n))
            .map(|(i, n)| {
                let blocks = Self::blocks_of_in(&st, n);
                let (md, _, shown) = Self::ai_text(&blocks);
                let preview = if len16(&shown) > 160 {
                    let cut = crate::util::slice16(&shown, 0, 160);
                    cut.trim_end_matches(|c: char| !c.is_whitespace()).to_owned()
                } else {
                    shown
                };
                let id = id_of(n).to_owned();
                AgentRow {
                    title: note::name_of(n, &blocks),
                    order: i + 1,
                    created: note::created_of(n),
                    changed: note::at_of(n),
                    version: hash_of(&md),
                    chars: len16(&md),
                    preview,
                    pinned_to_dashboard: id == st.pinned,
                    shared: n.get("shared").map(|s| s.get("members").and_then(Value::as_array).map(|m| m.iter().filter_map(|x| x.get("name").and_then(Value::as_str).map(str::to_owned)).collect()).unwrap_or_default()),
                    in_window: st.out.contains(&id),
                    session: n.get("session").and_then(Value::as_str).map(str::to_owned),
                    session_label: n.get("sessionLabel").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned),
                    project: note::project_of(n.get("project")).map(|p| (p["dir"].as_str().unwrap_or("").to_owned(), p["name"].as_str().unwrap_or("").to_owned())),
                    id,
                }
            })
            .collect()
    }

    pub fn agent_read(&self, id: &str) -> AgentResult<AgentNote> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id).filter(|n| !ai_off(n)).ok_or_else(|| AgentError::new("not_found", ""))?;
        let blocks = Self::blocks_of_in(&st, n);
        let (md, _, shown) = Self::ai_text(&blocks);
        Ok(AgentNote { id: id.to_owned(), title: note::name_of(n, &blocks), version: hash_of(&md), changed: note::at_of(n), chars: len16(&md), markdown: shown })
    }

    /// The Markdown of a note with each masked letter a stand-in, and the plain one (the tools check what they write against it).
    pub fn agent_texts(&self, id: &str) -> Option<(String, String)> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id).filter(|n| !ai_off(n))?;
        let (md, holed, _) = Self::ai_text(&Self::blocks_of_in(&st, n));
        Some((md, holed))
    }

    /// A pause in the user's typing, waited for up to 10 s: false while they still type.
    pub fn pause(&self) -> bool {
        let mut waited = 0;
        while Self::typing(&self.st.lock()) {
            if waited >= 10_000 {
                return false;
            }
            std::thread::sleep(Duration::from_millis(200));
            waited += 200;
        }
        true
    }

    /// An AI's change: `req` is { id, op: append | edit | write, text, old, new, version, by }.
    #[allow(clippy::too_many_arguments)]
    pub fn agent_apply(&self, id: &str, op: &str, text: &str, old: &str, new: &str, version: &str, by: &str) -> AgentResult<Applied> {
        let bad = |m: &str| AgentError::new("bad_request", m);
        {
            let st = self.st.lock();
            if !st.notes.iter().any(|n| id_of(n) == id && !ai_off(n)) {
                return Err(gone_error());
            }
        }
        if !["append", "edit", "write"].contains(&op) {
            return Err(bad("Unknown operation."));
        }
        // An addition goes in at once. Anything that rewrites waits for a pause in typing.
        if op != "append" && !self.pause() {
            return Err(AgentError::new("busy", "The user is typing in this note right now. Try again in a few seconds."));
        }
        let mut st = self.st.lock();
        let Some(i) = Self::index(&st, id).filter(|i| !ai_off(&st.notes[*i])) else { return Err(gone_error()) };
        let have = Self::blocks_of_in(&st, &st.notes[i]);
        let (md, holed, _) = Self::ai_text(&have);
        let ver = hash_of(&md);
        let base: Vec<Block> = crate::document::live_of(&have);
        let next: Vec<Block> = match op {
            "append" => {
                if text.trim().is_empty() {
                    return Err(bad("Nothing to add."));
                }
                let add = from_text(text);
                let empty = base.len() == 1 && base[0].kind == "p" && base[0].text.is_empty();
                let mut v = if empty { vec![] } else { base };
                v.extend(add);
                v
            }
            "edit" => {
                if old.is_empty() {
                    return Err(bad("old_text is empty."));
                }
                let count = md.matches(old).count();
                if count == 0 {
                    return Err(AgentError::new("text_not_found", "That text is not in the note (it may have changed). Read the note again.").with_version(&ver));
                }
                if count > 1 {
                    return Err(AgentError::new("ambiguous", &format!("That text is in the note {count} times. Give a longer piece that is there once.")).with_version(&ver));
                }
                if crate::secrets::edit_hits_mask(&md, &holed, old) {
                    return Err(AgentError::new("masked", "That part of the note is on a line with a masked secret (‹•••›): it can't be edited from here. The user can change it in Orbiterm.").with_version(&ver));
                }
                // In one block's own text: that block alone changes. Else the Markdown is changed and read back into blocks.
                let hit: Vec<usize> = base.iter().enumerate().filter(|(_, b)| b.has_text() && b.text.contains(old)).map(|(i, _)| i).collect();
                if hit.len() == 1 && base[hit[0]].text.matches(old).count() == 1 && (!new.contains('\n') || matches!(base[hit[0]].kind.as_str(), "code" | "p")) {
                    let mut v = base;
                    v[hit[0]].text = v[hit[0]].text.replacen(old, new, 1);
                    v
                } else {
                    from_text(&md.replacen(old, new, 1))
                }
            }
            _ => {
                // A whole rewrite would drop what the AI only saw as masked (a found secret, or text hidden by hand).
                if holed != md {
                    return Err(bad("This note holds masked secrets: rewriting it whole would destroy them. Use note_edit or note_append."));
                }
                if !md.trim().is_empty() && version.is_empty() {
                    return Err(bad("version is required to rewrite a note: read it first and pass its version."));
                }
                if !version.is_empty() && version != ver {
                    return Err(AgentError::new("changed", "The note changed since you read it. Read it again.").with_version(&ver));
                }
                from_text(text)
            }
        };
        if len16(&to_text(&next, 0)) > 400_000 {
            return Err(bad("The note would be too long."));
        }
        Ok(self.commit_ai(&mut st, i, next, by, have, op))
    }

    /// The blocks of a note made `next` as one step of AI, by the fewest changes to its document.
    fn set_blocks(st: &mut State, i: usize, next: &[Block], by: &str) {
        let id = id_of(&st.notes[i]).to_owned();
        let blocks = note::blocks_in(&st.notes[i]);
        let doc = st.docs.entry(id.clone()).or_insert_with(|| {
            let mut d = NoteDoc::new(crate::document::live_of(&blocks));
            if let Some(s) = st.notes[i].get("shared") {
                d.shared = true;
                d.account = s.get("me").and_then(Value::as_str).unwrap_or("").to_owned();
            }
            d
        });
        doc.stop_capturing();
        doc.as_origin(origin::AI, by, |d| d.replace_all(next));
        doc.stop_capturing();
        let plain = doc.to_plain();
        st.notes[i].insert("blocks".into(), Value::Array(plain));
        st.notes[i].insert("at".into(), (orbiterm_base::now_ms() as i64).into());
    }

    fn commit_ai(&self, st: &mut State, i: usize, next: Vec<Block>, by: &str, before: Vec<Value>, op: &str) -> Applied {
        let id = id_of(&st.notes[i]).to_owned();
        let keep = before;
        let steps0 = st.docs.get(&id).map_or(0, |d| d.ai_undo_steps());
        Self::set_blocks(st, i, &next, by);
        let now = Self::blocks_of_in(st, &st.notes[i]);
        let after = hash_of(&note::markdown_of(&now));
        let (c_ids, c_fresh, added, changed, todos) = changed_ids(&keep, &now);
        let steps = st.docs.get(&id).map_or(-1, |d| if d.ai_undo_steps() > steps0 { d.ai_undo_steps() as i64 } else { -1 });
        let by = crate::util::cut16(if by.is_empty() { "AI" } else { by }, 24);
        let rec = AiRecord { id: id.clone(), by, at: orbiterm_base::now_ms(), kind: String::new(), before: keep, after: after.clone(), steps, ids: c_ids, fresh: c_fresh, sum: change_text(op, added, changed, todos), prev: None };
        st.last_ai = Some(rec.clone());
        st.ai_log.push(rec);
        if st.ai_log.len() > 10 {
            st.ai_log.remove(0);
        }
        st.dirty = true;
        st.due = Some(Instant::now() + SAVE_AFTER);
        let title = note::name_of(&st.notes[i], &now);
        let saved = st.unsaved.is_empty();
        self.wake.notify_all();
        self.tell(Event::Changed { id });
        self.tell(Event::Board);
        Applied { op: op.to_owned(), version: after, title, saved }
    }

    /// The last AI change in a note while it is still as the AI left it (the strip's "Undo" and its words).
    pub fn ai_tag(&self, id: &str) -> Option<AiRecord> {
        let st = self.st.lock();
        let rec = st.last_ai.clone().filter(|a| a.id == id && orbiterm_base::now_ms() - a.at < 600_000.0)?;
        let blocks = Self::blocks_of(&st, id)?;
        (hash_of(&note::markdown_of(&blocks)) == rec.after).then_some(rec)
    }

    /// The strip's Undo: takes back what the AI did, and nothing else.
    pub fn agent_undo(&self, id: &str) -> AgentResult<()> {
        let Some(a) = self.ai_tag(id) else { return Err(AgentError::new("nothing_to_undo", "")) };
        {
            let mut st = self.st.lock();
            let Some(i) = Self::index(&st, id) else { return Err(AgentError::new("nothing_to_undo", "")) };
            st.last_ai = None;
            st.ai_log.retain(|x| !(x.id == a.id && x.at == a.at));
            match a.kind.as_str() {
                "create" => {
                    drop(st);
                    self.remove_note(id, false);
                    return Ok(());
                }
                "pin" => {
                    if let Some(p) = a.prev.as_ref().filter(|p| Self::index(&st, p).is_some()) {
                        st.pinned = p.clone();
                        st.current = p.clone();
                    }
                    drop(st);
                    self.board();
                    return Ok(());
                }
                _ => {}
            }
            let live = st.docs.get(id).is_some_and(|d| a.steps > 0 && d.ai_undo_steps() as i64 == a.steps);
            if live {
                if let Some(d) = st.docs.get_mut(id) {
                    d.stop_capturing();
                    d.ai_undo();
                    d.stop_capturing();
                    let plain = d.to_plain();
                    st.notes[i].insert("blocks".into(), Value::Array(plain));
                }
            } else {
                let specs = crate::document::live_of(&a.before);
                Self::set_blocks(&mut st, i, &specs, &a.by);
            }
            st.dirty = true;
            st.due = Some(Instant::now() + SAVE_AFTER);
        }
        self.wake.notify_all();
        self.tell(Event::Changed { id: id.to_owned() });
        self.tell(Event::Board);
        Ok(())
    }

    /// A note pinned to a terminal (its detached session's name) or let go (`session` ""). Another note held by this terminal
    /// lets go: a terminal has one note.
    pub fn agent_session(&self, id: &str, session: &str, label: &str) -> AgentResult<()> {
        let mut st = self.st.lock();
        let Some(i) = Self::index(&st, id).filter(|i| !ai_off(&st.notes[*i])) else { return Err(AgentError::new("not_found", "")) };
        if !session.is_empty() {
            for (j, o) in st.notes.iter_mut().enumerate() {
                if j != i && !ai_off(o) && o.get("session").and_then(Value::as_str) == Some(session) {
                    o.remove("session");
                    o.remove("sessionLabel");
                }
            }
            st.notes[i].insert("session".into(), session.into());
            st.notes[i].insert("sessionLabel".into(), crate::util::cut16(label, 60).into());
        } else {
            st.notes[i].remove("session");
            st.notes[i].remove("sessionLabel");
        }
        drop(st);
        self.board();
        Ok(())
    }

    /// A terminal's session was renamed: the notes pinned to it follow the new name.
    pub fn rename_session(&self, from: &str, to: &str) {
        if from.is_empty() || to.is_empty() || from == to {
            return;
        }
        let mut st = self.st.lock();
        let mut moved = false;
        for n in &mut st.notes {
            if n.get("session").and_then(Value::as_str) == Some(from) {
                n.insert("session".into(), to.into());
                moved = true;
            }
        }
        drop(st);
        if moved {
            self.board();
        }
    }

    /// A new note an AI made (title + Markdown), first on the board; it isn't opened or pinned.
    pub fn agent_create(&self, title: &str, text: &str, by: &str, project: Option<(&str, &str)>) -> AgentResult<(String, String, String, bool)> {
        let squeezed: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let title = squeezed.trim_start_matches('#').trim_start().trim();
        let title = crate::util::cut16(title, 80);
        if title.is_empty() {
            return Err(AgentError::new("bad_request", "Give a title: one line with words in it."));
        }
        if len16(text) > AI_MAX {
            return Err(AgentError::new("bad_request", &format!("The text is longer than {AI_MAX} characters.")));
        }
        let md = format!("# {title}\n\n{text}");
        let md = md.trim_end();
        let mut st = self.st.lock();
        let mut n = blank(&next_name(&st.notes));
        let blocks: Vec<Value> = from_text(md).iter().map(Block::plain).collect();
        n.insert("blocks".into(), Value::Array(blocks.clone()));
        n.insert("at".into(), (orbiterm_base::now_ms() as i64).into());
        if let Some((dir, name)) = project
            && let Some(p) = note::project_of(Some(&json!({ "dir": dir, "name": name }))) {
                n.insert("project".into(), p);
            }
        let id = id_of(&n).to_owned();
        let after = hash_of(&note::markdown_of(&blocks));
        let name = note::name_of(&n, &blocks);
        st.notes.insert(0, n);
        let rec = AiRecord { id: id.clone(), by: crate::util::cut16(by, 24), at: orbiterm_base::now_ms(), kind: "create".into(), after: after.clone(), ..Default::default() };
        st.last_ai = Some(rec.clone());
        st.ai_log.push(rec);
        if st.ai_log.len() > 10 {
            st.ai_log.remove(0);
        }
        st.dirty = true;
        st.due = Some(Instant::now());
        drop(st);
        self.wake.notify_all();
        let saved = self.save_now();
        self.tell(Event::Board);
        Ok((id, name, after, saved))
    }

    /// Which note the dashboard's panel shows. `unpin` goes back to the board's first note (the panel always shows one).
    /// Returns (id, title, unchanged).
    pub fn agent_pin(&self, id: Option<&str>, unpin: bool, by: &str) -> AgentResult<(String, String, bool)> {
        if !self.pause() {
            return Err(AgentError::new("busy", ""));
        }
        let mut st = self.st.lock();
        let prev = Self::index(&st, &st.pinned).unwrap_or(0);
        let target = if unpin {
            st.notes.iter().position(|n| !ai_off(n))
        } else {
            match st.notes.iter().position(|n| Some(id_of(n)) == id) {
                Some(i) if !ai_off(&st.notes[i]) => Some(i),
                _ => return Err(gone_error()),
            }
        };
        // A note the user hid from AI stays pinned: pinning another one, as unpinning, would take it off the panel.
        if ai_off(&st.notes[prev]) {
            return Err(AgentError::new("locked", ""));
        }
        let title_of = |st: &State, i: usize| note::name_of(&st.notes[i], &Self::blocks_of_in(st, &st.notes[i]));
        let Some(t) = target.filter(|t| *t != prev) else { return Ok((id_of(&st.notes[prev]).to_owned(), title_of(&st, prev), true)) };
        let (nid, prev_id) = (id_of(&st.notes[t]).to_owned(), id_of(&st.notes[prev]).to_owned());
        st.pinned = nid.clone();
        st.current = nid.clone();
        let after = hash_of(&note::markdown_of(&Self::blocks_of_in(&st, &st.notes[t])));
        let rec = AiRecord { id: nid.clone(), by: crate::util::cut16(if by.is_empty() { "AI" } else { by }, 24), at: orbiterm_base::now_ms(), kind: "pin".into(), after, prev: Some(prev_id), ..Default::default() };
        st.last_ai = Some(rec.clone());
        st.ai_log.push(rec);
        let title = title_of(&st, t);
        drop(st);
        self.board();
        Ok((nid, title, false))
    }

    /// The note's title for a window call (a hidden note is not found).
    pub fn agent_window(&self, id: &str) -> AgentResult<String> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id).filter(|n| !ai_off(n)).ok_or_else(|| AgentError::new("not_found", ""))?;
        Ok(note::name_of(n, &Self::blocks_of_in(&st, n)))
    }

    /// Whether a hidden-from-AI flag is on in the notes held now (the store's own copy is asked by the tools as well).
    pub fn is_ai_hidden(&self, id: &str) -> bool {
        self.st.lock().notes.iter().any(|n| id_of(n) == id && ai_off(n))
    }

    /// The caret the user had when a step was taken, for the screens (the editor's undo).
    pub fn undo(&self, id: &str) -> Option<Option<Focus>> {
        self.with_doc(id, |d| d.undo()).flatten()
    }

    pub fn redo(&self, id: &str) -> Option<Option<Focus>> {
        self.with_doc(id, |d| d.redo()).flatten()
    }
}

fn n_ref(n: &Note) -> &Note {
    n
}

fn labelled(mut list: Vec<ProjectRow>) -> Vec<ProjectRow> {
    let names: Vec<String> = list.iter().map(|p| p.name.clone()).collect();
    for p in &mut list {
        p.label = if names.iter().filter(|n| **n == p.name).count() > 1 {
            let parts: Vec<&str> = p.dir.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
            let up = if parts.len() >= 2 { parts[parts.len() - 2] } else { p.dir.as_str() };
            format!("{} ({up})", p.name)
        } else {
            p.name.clone()
        };
    }
    list
}

/// What an AI's change touched: the blocks that are new, or whose text, kind or tick differ (their ids), and how many.
fn changed_ids(before: &[Value], after: &[Value]) -> (Vec<String>, Vec<String>, usize, usize, usize) {
    let sig = |b: &Value| {
        format!(
            "{}|{}|{}|{}",
            b.get("type").and_then(Value::as_str).unwrap_or(""),
            b.get("text").and_then(Value::as_str).unwrap_or(""),
            u8::from(b.get("checked").and_then(Value::as_bool).unwrap_or(false)),
            b.get("indent").and_then(Value::as_u64).unwrap_or(0)
        )
    };
    let was: HashMap<&str, String> = before.iter().filter_map(|b| Some((b.get("id")?.as_str()?, sig(b)))).collect();
    let (mut ids, mut fresh, mut added, mut changed, mut todos) = (vec![], vec![], 0, 0, 0);
    for b in after {
        let text = b.get("text").and_then(Value::as_str).unwrap_or("");
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("");
        if text.is_empty() && kind == "p" {
            continue;
        }
        let Some(id) = b.get("id").and_then(Value::as_str) else { continue };
        match was.get(id) {
            None => {
                added += 1;
                ids.push(id.to_owned());
                fresh.push(id.to_owned());
                if kind == "todo" {
                    todos += 1;
                }
            }
            Some(s) if *s != sig(b) => {
                changed += 1;
                ids.push(id.to_owned());
            }
            _ => {}
        }
    }
    (ids, fresh, added, changed, todos)
}

/// What the strip says an AI did, in the user's words (the same catalog keys as the page).
fn change_text(op: &str, added: usize, changed: usize, todos: usize) -> String {
    use orbiterm_base::tp;
    if op == "write" {
        return orbiterm_base::t("notes.ai.sum.rewrote");
    }
    let (a, c) = (added.to_string(), changed.to_string());
    if added > 0 && changed == 0 {
        return if todos == added { tp("notes.ai.sum.addedTodo", &[("count", &a)]) } else { tp("notes.ai.sum.addedLine", &[("count", &a)]) };
    }
    if changed > 0 && added == 0 {
        return tp("notes.ai.sum.changed", &[("count", &c)]);
    }
    if added > 0 {
        return tp("notes.ai.sum.both", &[("added", &a), ("count", &c)]);
    }
    orbiterm_base::t("notes.ai.sum.none")
}

/// The saver: waits until a save is due, then keeps the notes. A note changed again meanwhile moves the time on.
fn saver(weak: Weak<Library>) {
    loop {
        let Some(lib) = weak.upgrade() else { return };
        let due = lib.st.lock().due;
        match due {
            None => {
                let mut g = lib.wake_lock.lock();
                // Wakes when something is due, or every minute to see if the library is gone.
                lib.wake.wait_for(&mut g, Duration::from_secs(60));
                drop(g);
                drop(lib);
            }
            Some(at) => {
                let now = Instant::now();
                if at <= now {
                    lib.save_now();
                } else {
                    let mut g = lib.wake_lock.lock();
                    lib.wake.wait_for(&mut g, at - now);
                }
            }
        }
    }
}

impl From<StoreError> for AgentError {
    fn from(e: StoreError) -> Self {
        AgentError::new("save_failed", &e.to_string())
    }
}

/// Used by the callers that hold plain note maps.
pub fn plain_map(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

impl Library {
    /// Tells the screens something the notes themselves didn't change (an AI asked, an AI is in a note).
    pub fn announce(&self, e: Event) {
        self.tell(e);
    }

    /// How many notes the user hid from AI, as the library has them now.
    pub fn hidden_count(&self) -> usize {
        self.st.lock().notes.iter().filter(|n| ai_off(n)).count()
    }
}

impl Library {
    /// Every note as JSON (blocks as they are now).
    pub fn all_notes(&self) -> Vec<Note> {
        let st = self.st.lock();
        st.notes.iter().map(|n| {
            let mut n = n.clone();
            let blocks = Self::blocks_of_in(&st, &n);
            n.insert("blocks".into(), Value::Array(blocks));
            n
        }).collect()
    }

    /// (note id, shared id) of every shared note.
    pub fn shared_note_ids(&self) -> Vec<(String, String)> {
        let st = self.st.lock();
        st.notes.iter().filter_map(|n| Some((id_of(n).to_owned(), n.get("shared")?.get("id")?.as_str()?.to_owned()))).collect()
    }

    /// A note put first on the board (one somebody shared with this account).
    pub fn add_note(&self, n: Note) {
        let mut st = self.st.lock();
        let id = id_of(&n).to_owned();
        let had: HashSet<String> = note::blocks_in(&n).iter().filter_map(|b| b.get("id").and_then(Value::as_str).map(str::to_owned)).collect();
        st.orig_ids.insert(id, had);
        st.notes.insert(0, n);
        drop(st);
        self.board();
    }
}
