//! The notes that are open: their live documents, and those a shared line holds.
use super::*;

/// A note's document while somebody has it open.
pub(super) struct Open {
    pub(super) doc: NoteDoc,
    /// A screen has it (until `close_doc`); how many lines and visits have it.
    pub(super) screen: bool,
    pub(super) users: u32,
    /// Its blocks as last taken into the note, and `changes()` when that was.
    pub(super) bound: Vec<Value>,
    pub(super) taken: u64,
    /// `changes()` when a shared note's document was last kept in its file.
    pub(super) kept: u64,
    /// The files its blocks have named since it was opened: an undo may bring them back.
    pub(super) files: HashSet<String>,
}

impl Open {
    /// A shared document with something its file hasn't got.
    pub(super) fn unkept(&self) -> bool {
        self.doc.shared && self.doc.changes() != self.kept && !self.doc.waiting()
    }
}

impl Library {
    /// The note's document, opened the first time: a shared one from its own file, never from the note's blocks.
    pub(super) fn open_doc<'a>(&self, st: &'a mut State, id: &str) -> Option<&'a mut Open> {
        let i = Self::index(st, id)?;
        if !st.docs.contains_key(id) {
            let blocks = note::blocks_in(&st.notes[i]);
            let unwritten = st.closed.contains_key(id);
            let mut doc = match st.notes[i].get("shared") {
                None => NoteDoc::new(crate::document::live_of(&blocks)),
                Some(s) => {
                    let me = s.get("me").and_then(Value::as_str).unwrap_or("");
                    let state = match st.closed.remove(id) {
                        Some(s) => Some(s),
                        None => self.store.load_y(id).unwrap_or_else(|e| {
                            tracing::warn!("notes: a shared note's document can't be read: {e}");
                            None
                        }),
                    };
                    let doc = NoteDoc::shared(state.as_deref(), me).or_else(|e| {
                        tracing::warn!("notes: a shared note's document isn't one: {e:#}");
                        NoteDoc::shared(None, me)
                    });
                    doc.ok()?
                }
            };
            let kept = if unwritten { NEVER } else { doc.changes() };
            doc.never_empty();
            let bound = doc.to_plain();
            // The document is what counts: the note's own copy may be of before the app was closed.
            if doc.shared && !doc.waiting() && blocks != bound {
                st.notes[i].insert("blocks".into(), Value::Array(bound.clone()));
                self.touch(st);
            }
            let files = files_of(&bound);
            st.docs.insert(id.to_owned(), Open { taken: doc.changes(), kept, doc, screen: false, users: 0, bound, files });
        }
        st.docs.get_mut(id)
    }

    /// Runs `f` with the note's live document (open from the first time until `close_doc`). What it changes is kept after a
    /// pause. None when there is no such note.
    pub fn with_doc<R>(&self, id: &str, f: impl FnOnce(&mut NoteDoc) -> R) -> Option<R> {
        let mut st = self.st.lock();
        let o = self.open_doc(&mut st, id)?;
        o.screen = true;
        let was = o.doc.changes();
        let r = f(&mut o.doc);
        if o.doc.changes() != was {
            self.touch(&mut st);
        }
        Some(r)
    }

    /// The screen lets the document go (its blocks are kept in the note first).
    pub fn close_doc(&self, id: &str) {
        let mut st = self.st.lock();
        if let Some(o) = st.docs.get_mut(id) {
            o.screen = false;
        }
        self.unused(&mut st, id);
    }

    pub(super) fn unused(&self, st: &mut State, id: &str) {
        if !st.docs.get(id).is_some_and(|o| !o.screen && o.users == 0) {
            return;
        }
        Self::pull(st);
        if let Some(o) = st.docs.remove(id).filter(Open::unkept) {
            st.closed.insert(id.to_owned(), o.doc.encode_state());
            self.touch(st);
        }
    }

    /// Whether a screen has the note's document.
    pub fn on_screen(&self, id: &str) -> bool {
        self.st.lock().docs.get(id).is_some_and(|o| o.screen)
    }

    /// The document opened (and kept open) for a line; false when there is no such shared note.
    pub(crate) fn hold_doc(&self, id: &str) -> bool {
        let mut st = self.st.lock();
        let Some(o) = self.open_doc(&mut st, id).filter(|o| o.doc.shared) else { return false };
        o.users += 1;
        true
    }

    pub(crate) fn release_doc(&self, id: &str) {
        let mut st = self.st.lock();
        if let Some(o) = st.docs.get_mut(id) {
            o.users = o.users.saturating_sub(1);
        }
        self.unused(&mut st, id);
    }

    /// The open document for its live line. What the line changed is kept and told to the screens.
    pub(crate) fn line_doc<R>(&self, id: &str, f: impl FnOnce(&mut NoteDoc) -> R) -> Option<R> {
        let mut st = self.st.lock();
        let o = st.docs.get_mut(id)?;
        let was = o.doc.changes();
        let r = f(&mut o.doc);
        o.doc.never_empty();
        let changed = o.doc.changes() != was;
        if changed {
            self.touch(&mut st);
        }
        drop(st);
        if changed {
            self.tell(Event::Changed { id: id.to_owned() });
        }
        Some(r)
    }

    /// A private note is shared now: bound to the document the server was sent (`state`), with what was written here since
    /// (`sent` are the blocks that document was made of).
    pub(crate) fn become_shared(&self, id: &str, shared: Value, state: &[u8], sent: &[Value]) -> Result<()> {
        let me = shared.get("me").and_then(Value::as_str).unwrap_or("").to_owned();
        let mut doc = NoteDoc::shared(Some(state), &me)?;
        let mut st = self.st.lock();
        let i = Self::index(&st, id).ok_or_else(|| anyhow::anyhow!("no such note"))?;
        let typed = Self::blocks_of_in(&st, &st.notes[i]);
        if typed != sent {
            doc.follow(&crate::document::live_of(&typed));
        }
        // An old document of the same name (the note was shared before) is another document: not joined with this one.
        self.store.save_y(id, None).map_err(|e| anyhow::anyhow!("{e}"))?;
        let (screen, users) = st.docs.remove(id).map_or((false, 0), |o| (o.screen, o.users));
        let bound = doc.to_plain();
        st.notes[i].insert("shared".into(), shared);
        st.notes[i].insert("blocks".into(), Value::Array(bound.clone()));
        let files = files_of(&bound);
        st.docs.insert(id.to_owned(), Open { taken: doc.changes(), kept: NEVER, doc, screen, users, bound, files });
        self.touch(&mut st);
        self.unused(&mut st, id);
        drop(st);
        self.tell(Event::Changed { id: id.to_owned() });
        self.tell(Event::Board);
        self.save_now();
        Ok(())
    }

    /// A shared note is private again, with the text it has now; its files are this computer's own.
    pub(crate) fn become_private(&self, id: &str) {
        let mut st = self.st.lock();
        Self::pull(&mut st);
        let Some(i) = Self::index(&st, id) else { return };
        let mut blocks = Self::blocks_of_in(&st, &st.notes[i]);
        note::local_files(&mut blocks);
        st.docs.remove(id);
        st.closed.remove(id);
        st.notes[i].remove("shared");
        st.notes[i].insert("blocks".into(), Value::Array(blocks));
        self.touch(&mut st);
        drop(st);
        self.tell(Event::Changed { id: id.to_owned() });
        self.tell(Event::Board);
        // The document goes only once the note's own text is kept.
        if self.save_now()
            && let Err(e) = self.store.save_y(id, None) {
                tracing::warn!("notes: a note's document is still there: {e}");
            }
    }

    /// The caret the user had when a step was taken, for the screens (the editor's undo).
    pub fn undo(&self, id: &str) -> Option<Option<Focus>> {
        self.with_doc(id, |d| d.undo()).flatten()
    }

    pub fn redo(&self, id: &str) -> Option<Option<Focus>> {
        self.with_doc(id, |d| d.redo()).flatten()
    }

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

    /// The note that is shared under `shared_id`.
    pub fn find_shared(&self, shared_id: &str) -> Option<String> {
        self.shared_note_ids().into_iter().find(|(id, sid)| sid == shared_id || id == shared_id).map(|(id, _)| id)
    }

    /// The sharing fields of a note.
    pub fn shared_of(&self, id: &str) -> Option<Value> {
        self.st.lock().notes.iter().find(|n| id_of(n) == id)?.get("shared").cloned()
    }

    /// A shared note's fields changed by `f`; nothing is saved or told when they come out the same.
    pub(crate) fn edit_shared(&self, id: &str, f: impl FnOnce(&Value) -> Option<Value>) {
        let mut st = self.st.lock();
        let Some(i) = Self::index(&st, id) else { return };
        let Some((next, was)) = st.notes[i].get("shared").and_then(|was| Some((f(was)?, was))) else { return };
        if next == *was {
            return;
        }
        st.notes[i].insert("shared".into(), next);
        drop(st);
        self.board();
    }

    /// A note put first on the board (one somebody shared with this account). Its id (another one when a note here has its own).
    pub fn add_note(&self, n: Note) -> String {
        let mut st = self.st.lock();
        Self::adopt(&mut st, n, 0);
        let id = id_of(&st.notes[0]).to_owned();
        drop(st);
        self.board();
        id
    }
}
