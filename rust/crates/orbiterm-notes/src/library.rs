//! The notes as one thing the app holds (what the page's one writer was): every note, which is pinned, the documents of those
//! being written, saving, the undo of a delete, and what an AI does to the notes. Screens ask it for state and tell it what
//! the user did; it tells them what changed through `events()`.

mod agent;
mod docs;
mod saving;
mod views;

pub use agent::{AgentError, AgentNote, AgentResult, AgentRow, AiRecord, Applied};
pub use views::{Brief, Card, NoteRow, ProjectRow};
use docs::*;
use saving::*;

use crate::document::{origin, Block, Focus, NoteDoc};
use crate::markdown::{from_text, to_text};
use crate::note::{self, ai_off, blank, id_of, keep_note, migrate, next_name, Note, AI_MAX, VERSION};
use crate::store::{referenced, Pad, Store, StoreError};
use crate::util::{hash_of, len16};
use anyhow::Result;
use async_channel::{Receiver, Sender};
use parking_lot::{Condvar, Mutex};
use serde_json::{json, Value};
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
    /// An AI is in a note (state "reading" or "writing"; "waiting" for a pause in the user's typing) or left it ("idle", by `key`).
    /// `blocks`: with "waiting", the blocks it is about to change.
    AiHere { id: String, by: String, state: String, key: String, label: String, ttl: u64, blocks: Vec<String> },
    /// A note was deleted: an undo waits a few seconds.
    Deleted { id: String },
    /// This account is out of a shared note, and nothing of it is here any more: "removed", "unshared" or "left".
    SharedGone { id: String, title: String, why: String },
    /// A shared note belongs to another account than the one signed in: it stays as it is, without its line.
    OtherAccount { id: String },
}

struct Gone {
    note: Note,
    index: usize,
    at: Instant,
}

#[derive(Default)]
struct State {
    notes: Vec<Note>,
    pinned: String,
    current: String,
    docs: HashMap<String, Open>,
    /// Shared documents closed before they were kept: written with the next save.
    closed: HashMap<String, Vec<u8>>,
    /// The ids the notes had in their file (a note that isn't v4 yet is written without the ids made for it).
    orig_ids: HashMap<String, HashSet<String>>,
    /// Notes whose fields were cleaned as they were read: not a change of the user's.
    cleaned: HashMap<String, Note>,
    out: HashSet<String>,
    typed_at: Option<Instant>,
    gone: Option<Gone>,
    last_ai: Option<AiRecord>,
    ai_log: Vec<AiRecord>,
    unsaved: String,
    backed_up: bool,
    dirty: bool,
}

/// The live line of shared notes, as the library needs it (`sync::Sharing`).
pub trait Live: Send + Sync {
    /// Runs `f` once while the note's document is level with the server's. False when that didn't come about in time: `f` wasn't run.
    fn visit(&self, id: &str, f: &mut dyn FnMut()) -> bool;
}

/// The app calls `close()` before it quits: a thread may still hold the library then, and what isn't kept yet is only written
/// by that, or when the last holder lets go.
pub struct Library {
    pub store: Arc<Store>,
    st: Mutex<State>,
    /// One save at a time: an older copy never lands over a newer one. Taken before `st`.
    saving: Mutex<()>,
    subs: Mutex<Vec<Sender<Event>>>,
    wake: Arc<Wake>,
    live: Mutex<Option<Weak<dyn Live>>>,
}

const TYPING: Duration = Duration::from_millis(1500);
const UNDO: Duration = Duration::from_secs(6);

impl Library {
    /// The notes read from `store` (a new, empty one when there are none). An error when there are notes and they can't be read:
    /// nothing is written then, so the notes stay as they are.
    pub fn open(store: Store) -> Result<Arc<Self>> {
        let pad = store.load().map_err(|e| anyhow::anyhow!("{e}"))?;
        let me = Arc::new(Self {
            store: Arc::new(store),
            st: Mutex::default(),
            saving: Mutex::default(),
            subs: Mutex::default(),
            wake: Arc::default(),
            live: Mutex::new(None),
        });
        me.load_all(pad);
        let (weak, wake) = (Arc::downgrade(&me), Arc::clone(&me.wake));
        std::thread::Builder::new().name("notes-saver".into()).spawn(move || saver(&weak, &wake))?;
        Ok(me)
    }

    /// What changes from here on, for one screen (each gets every event; dropped, it gets no more).
    pub fn events(&self) -> Receiver<Event> {
        let (tx, rx) = async_channel::unbounded();
        self.subs.lock().push(tx);
        rx
    }

    fn tell(&self, e: Event) {
        self.subs.lock().retain(|s| s.try_send(e.clone()).is_ok());
    }

    /// Who opens the lines of shared notes (an AI's change to one nobody has open goes through it).
    pub fn set_live(&self, live: Weak<dyn Live>) {
        *self.live.lock() = Some(live);
    }

    /// Everything kept, and the saver ended: the app is about to quit. False when something couldn't be kept.
    pub fn close(&self) -> bool {
        self.wake.due.lock().stop = true;
        self.wake.ring.notify_all();
        self.save_now()
    }

    // ---------- keeping ----------

    fn tell_all(&self, events: Vec<Event>) {
        for e in events {
            self.tell(e);
        }
    }

    /// The app is in front again: what another app did to the notes meanwhile is taken in.
    pub fn refresh(&self) {
        let _one = self.saving.lock();
        let mut st = self.st.lock();
        Self::pull(&mut st);
        let told = self.take_outside(&mut st);
        drop(st);
        self.tell_all(told);
    }

    /// Something changed: kept after a short pause.
    pub fn changed(&self) {
        self.touch(&mut self.st.lock());
    }

    /// The files that are there and couldn't be read: they stay as they are.
    pub fn unread(&self) -> Vec<String> {
        self.store.unread()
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

    /// The name of the note that was deleted last, while it can come back.
    pub fn deleted_name(&self) -> Option<String> {
        let st = self.st.lock();
        let g = st.gone.as_ref().filter(|g| g.at.elapsed() <= UNDO)?;
        Some(note::name_of(&g.note, &note::blocks_in(&g.note)))
    }

    /// The whole note as JSON (a copy).
    pub fn note(&self, id: &str) -> Option<Note> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id)?;
        let blocks = Self::blocks_of_in(&st, n);
        let mut n = n.clone();
        n.insert("blocks".into(), Value::Array(blocks));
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

    /// A note deleted; an undo waits a few seconds (`restore_note`). `hard`: gone for good (taken out of a shared note), with its
    /// document and the files no other note names. A shared note's sharing is ended first (`Sharing::end_sharing`).
    pub fn remove_note(&self, id: &str, hard: bool) {
        let mut st = self.st.lock();
        let Some(i) = Self::index(&st, id) else { return };
        Self::pull(&mut st);
        let mut removed = Self::take_out(&mut st, i);
        let mut files = vec![];
        if hard {
            let mut used = referenced(&st.notes);
            used.extend(st.gone.iter().flat_map(|g| files_of(&note::blocks_in(&g.note))));
            files = files_of(&note::blocks_in(&removed)).into_iter().filter(|f| !used.contains(f)).collect();
        } else {
            // A deleted shared note's copy comes back as a private note.
            if removed.remove("shared").is_some()
                && let Some(b) = removed.get_mut("blocks").and_then(Value::as_array_mut) {
                    note::local_files(b);
                }
            st.gone = Some(Gone { note: removed, index: i, at: Instant::now() });
        }
        drop(st);
        if !self.store.read_only() {
            if let Err(e) = self.store.save_y(id, None) {
                tracing::warn!("notes: a deleted note's document is still there: {e}");
            }
            self.store.remove_files(&files);
        }
        self.board();
        if !hard {
            self.tell(Event::Deleted { id: id.to_owned() });
        }
    }

    /// A note out of the list, with all that is kept about it here.
    fn take_out(st: &mut State, i: usize) -> Note {
        let removed = st.notes.remove(i);
        let id = id_of(&removed);
        st.docs.remove(id);
        st.closed.remove(id);
        st.out.remove(id);
        st.orig_ids.remove(id);
        st.cleaned.remove(id);
        if st.notes.is_empty() {
            st.notes.push(blank("note1"));
        }
        // The pinned note gone, the first on the board takes its place in the panel.
        if st.pinned == id {
            st.pinned = id_of(&st.notes[0]).to_owned();
            st.current = st.pinned.clone();
        }
        removed
    }

    /// The last deleted note back where it was, within six seconds.
    pub fn restore_note(&self) -> bool {
        let mut st = self.st.lock();
        let Some(g) = st.gone.take().filter(|g| g.at.elapsed() <= UNDO) else { return false };
        Self::adopt(&mut st, g.note, g.index);
        drop(st);
        self.board();
        true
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

    // ---------- the documents being written ----------

    /// The user is typing now (a key, or a composition not finished).
    pub fn typed(&self) {
        self.st.lock().typed_at = Some(Instant::now());
    }

    fn typing(st: &State) -> bool {
        st.typed_at.is_some_and(|t| t.elapsed() < TYPING)
    }
}

/// The files some blocks name.
fn files_of(blocks: &[Value]) -> HashSet<String> {
    blocks.iter().filter_map(|b| b.get("f")?.get("sha")?.as_str().map(str::to_owned)).collect()
}

impl Drop for Library {
    fn drop(&mut self) {
        self.close();
    }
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
}
