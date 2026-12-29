//! The env view of a folder (mac `EnvModel`, `EnvPanel`, `EnvBands`): its env files, the one that is open and what is typed in
//! it, saving and reloading with the "never overwrite what changed on disk" rule, and what the shared env has to say about the
//! file. A file opens straight in the text editor, as in VS Code, and nothing else. A screen draws `state()`, puts `text()` in its
//! field and calls the actions; none of them waits for the disk or the server.

mod saving;
mod view;

pub use view::{Band, BandKind, DOTS, EditorState, Notice, Phase, PickerFile, PickerGroup, ShareButton, SyncWord, Text, Tone, masked_display, words};
use saving::*;

use crate::actions::FileView;
use crate::api::Msg;
use crate::clock;
use crate::files::{self, Bom, Content, Failure, Found, Line, LineKind};
use crate::kit;
use crate::streamer;
use crate::sync::EnvSync;
use crate::types::{EnvDeleted, EnvPerson, EnvShare};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

/// What the sync needs to know of an editor, apart from its main lock (the sync reads it while holding its own).
struct Tiny {
    open: Option<String>,
    dirty: bool,
    visible: bool,
}

struct Inner {
    phase: Phase,
    files: Vec<Found>,
    truncated: bool,
    has_list: bool,
    query: String,
    selection: usize,
    open: Option<Found>,
    /// The file's text as it was last read or saved.
    base_text: String,
    /// The same as the text field holds it ("\n" only), and what is typed.
    base_draft: String,
    draft: String,
    text_rev: u64,
    doc: u64,
    bom: Bom,
    /// The date of the file `base_text` is of.
    base: f64,
    lone_cr: bool,
    dirty: bool,
    /// A save is on its way; asked again meanwhile (with force), it runs once more after it.
    saving: bool,
    save_again: Option<bool>,
    /// Who asked for a save while one was on its way.
    waiting: Vec<Answer>,
    notice: Option<Notice>,
    reveal_line: Option<usize>,
    /// The names in the draft, a moment after the last key: what the shared env is asked about.
    keys: Vec<String>,
    /// The draft's lines, until it changes.
    parsed: Option<Arc<Vec<Line>>>,
    show_deleted: bool,
    /// To open again once the folder is looked through.
    last: Option<String>,
    /// The newest ask wins.
    scan_run: u64,
    load_run: u64,
}

pub struct EditorModel {
    sync: Arc<EnvSync>,
    me: u64,
    folder: String,
    tiny: Mutex<Tiny>,
    st: Mutex<Inner>,
}

impl EditorModel {
    /// The env view of a folder. The folder is looked through at once, on another thread. `last`: the file that was open when the
    /// view was left; it opens again.
    pub fn new(sync: &Arc<EnvSync>, folder: &str, last: Option<String>) -> Arc<EditorModel> {
        let m = Arc::new(EditorModel {
            sync: sync.clone(),
            me: clock::owner(),
            folder: folder.to_owned(),
            tiny: Mutex::new(Tiny { open: None, dirty: false, visible: true }),
            st: Mutex::new(Inner {
                phase: Phase::Scanning,
                files: Vec::new(),
                truncated: false,
                has_list: false,
                query: String::new(),
                selection: 0,
                open: None,
                base_text: String::new(),
                base_draft: String::new(),
                draft: String::new(),
                text_rev: 0,
                doc: 0,
                bom: Bom::None,
                base: 0.0,
                lone_cr: false,
                dirty: false,
                saving: false,
                save_again: None,
                waiting: Vec::new(),
                notice: None,
                reveal_line: None,
                keys: Vec::new(),
                parsed: None,
                show_deleted: false,
                last,
                scan_run: 0,
                load_run: 0,
            }),
        });
        sync.register_editor(&m);
        sync.view_opened(folder);
        m.scan(false);
        m
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Something typed isn't saved. Cheap: every head asks on every draw.
    pub fn dirty(&self) -> bool {
        self.tiny.lock().dirty
    }

    /// The open file's path below the folder.
    pub fn open_file(&self) -> Option<String> {
        self.tiny.lock().open.clone()
    }

    /// The open file when it has unsaved edits (the sync leaves such a file alone): the view's folder and the path below it.
    pub(crate) fn dirty_file(&self) -> Option<(String, String)> {
        let t = self.tiny.lock();
        t.open.clone().filter(|_| t.dirty).map(|r| (self.folder.clone(), r))
    }

    /// The open file while the view is on the screen: watched like a linked one.
    pub(crate) fn shown_file(&self) -> Option<(String, String)> {
        let t = self.tiny.lock();
        t.open.clone().filter(|_| t.visible).map(|r| (self.folder.clone(), r))
    }

    fn tell_tiny(&self, s: &Inner) {
        let mut t = self.tiny.lock();
        t.open = s.open.as_ref().map(|o| o.rel.clone());
        t.dirty = s.dirty;
    }

    /// Runs `f` on a thread of its own with this model.
    fn work(self: &Arc<Self>, name: &str, f: impl FnOnce(&Arc<Self>) + Send + 'static) -> bool {
        let me = self.clone();
        self.sync.work(name, move |_| f(&me))
    }

    /// Runs `f` after `wait`, unless the view is gone by then.
    fn after(self: &Arc<Self>, what: &'static str, wait: Duration, f: impl FnOnce(&Arc<Self>) + Send + 'static) {
        let me = Arc::downgrade(self);
        self.sync.after((self.me, what), wait, move |_| {
            if let Some(m) = me.upgrade() {
                f(&m);
            }
        });
    }

    // MARK: files

    /// Looks for env files again. `refresh`: what is on the screen stays meanwhile (the view is shown again).
    pub fn scan(self: &Arc<Self>, refresh: bool) {
        let run = {
            let mut s = self.st.lock();
            s.scan_run += 1;
            if !refresh {
                s.phase = Phase::Scanning;
            }
            s.scan_run
        };
        self.sync.notify();
        let started = self.work("env-scan", move |m| {
            let l = files::discover(&m.folder);
            let mut only = None;
            {
                let mut s = m.st.lock();
                if s.scan_run != run {
                    return;
                }
                s.files = l.files;
                s.truncated = l.truncated;
                s.selection = 0;
                match s.files.as_slice() {
                    [] => {
                        if s.open.is_none() {
                            s.phase = Phase::Empty;
                        }
                    }
                    [f] => {
                        if s.open.as_ref().map(|o| &o.rel) != Some(&f.rel) || s.phase != Phase::Editor {
                            only = Some(f.rel.clone());
                        }
                        s.has_list = false;
                    }
                    many => {
                        // Still in a file after a refresh: it stays. Unsaved edits of a file that is gone stay too.
                        let stays = s.open.as_ref().is_some_and(|o| s.dirty || many.iter().any(|f| f.rel == o.rel));
                        s.has_list = true;
                        if stays {
                            if s.phase == Phase::Scanning {
                                s.phase = Phase::Editor;
                            }
                        } else {
                            s.open = None;
                            s.phase = Phase::Picker;
                            m.tell_tiny(&s);
                            only = s.last.take().filter(|l| s.files.iter().any(|f| f.rel == *l));
                        }
                    }
                }
                // Unsaved edits are never left for the one file that was found.
                if only.is_some() && s.dirty {
                    only = None;
                    s.phase = Phase::Editor;
                }
            }
            m.sync.notify();
            if let Some(rel) = only {
                m.open(&rel);
            }
        });
        if !started {
            self.st.lock().phase = Phase::Empty;
        }
    }

    pub fn set_query(&self, q: &str) {
        let mut s = self.st.lock();
        s.query = q.to_owned();
        s.selection = 0;
        drop(s);
        self.sync.notify();
    }

    fn listed(s: &Inner) -> Vec<Found> {
        let q = s.query.trim().to_lowercase();
        s.files.iter().filter(|f| q.is_empty() || format!("{}/{}", f.folder, f.name).to_lowercase().contains(&q)).cloned().collect()
    }

    /// The arrow keys in the list.
    pub fn move_selection(&self, step: i64) {
        let mut s = self.st.lock();
        let n = Self::listed(&s).len() as i64;
        if n > 0 {
            s.selection = (s.selection as i64 + step).clamp(0, n - 1) as usize;
        }
        drop(s);
        self.sync.notify();
    }

    pub fn open_selected(self: &Arc<Self>) {
        let rel = {
            let s = self.st.lock();
            Self::listed(&s).get(s.selection).map(|f| f.rel.clone())
        };
        if let Some(rel) = rel {
            self.open(&rel);
        }
    }

    /// Opens a file of the list. What was typed in the one before is dropped: the screen asks first (`state().dirty`).
    pub fn open(self: &Arc<Self>, rel: &str) {
        self.st.lock().phase = Phase::Scanning;
        self.sync.notify();
        self.fetch(rel, |m, rel, read| {
            match read {
                Ok(c) => m.load(c, &rel, None),
                Err(f) => {
                    {
                        let mut s = m.st.lock();
                        Self::clear(&mut s);
                        s.phase = if s.has_list { Phase::Picker } else { Phase::Empty };
                        m.tell_tiny(&s);
                    }
                    m.say(Notice::Error(words(f)));
                }
            }
        });
    }

    /// Reads a file on another thread; only the newest ask is answered.
    fn fetch(self: &Arc<Self>, rel: &str, then: impl FnOnce(&Arc<Self>, String, Result<Content, Failure>) + Send + 'static) {
        let run = {
            let mut s = self.st.lock();
            s.load_run += 1;
            s.load_run
        };
        let path = rel.to_owned();
        let started = self.work("env-read", move |m| {
            let c = files::read(&path, &m.folder);
            if m.st.lock().load_run == run {
                then(m, path, c);
            }
        });
        if !started {
            self.say(Notice::Error(words(Failure::Failed)));
        }
    }

    fn load(self: &Arc<Self>, c: Content, rel: &str, say: Option<Notice>) {
        {
            let mut s = self.st.lock();
            let open = s.files.iter().find(|f| f.rel == rel).or(s.open.as_ref().filter(|f| f.rel == rel)).cloned();
            let doc = s.doc;
            let (again, deleted) = (say == Some(Notice::Reloaded), s.show_deleted);
            Self::clear(&mut s);
            if again {
                (s.doc, s.show_deleted) = (doc, deleted);
            }
            s.lone_cr = c.text.replace("\r\n", "").contains('\r');
            s.base_draft = c.text.replace("\r\n", "\n");
            s.draft = s.base_draft.clone();
            s.base_text = c.text;
            s.bom = c.bom;
            s.base = c.mtime;
            s.open = open;
            // A file the list no longer has (the folder was looked through again meanwhile).
            s.phase = if s.open.is_some() { Phase::Editor } else { Phase::Picker };
            self.tell_tiny(&s);
        }
        self.update_keys();
        if let Some(n) = say {
            self.say(n);
        } else if cfg!(windows) && self.st.lock().open.as_ref().is_some_and(|o| o.hard_linked) {
            // Windows says it as the file opens (env.js); the band says it too.
            self.say(Notice::Error(Msg::new("env.locked.copy.w")));
        }
        self.sync.notify();
        // What waited for the edits applies now; and the file is watched.
        self.sync.editor_settled(&self.folder);
        self.sync.look_in(Duration::ZERO);
    }

    /// Nothing is open, nothing is typed, nothing is shown.
    fn clear(s: &mut Inner) {
        s.open = None;
        s.base_text = String::new();
        s.base_draft = String::new();
        s.draft = String::new();
        s.text_rev += 1;
        s.doc = s.text_rev;
        s.lone_cr = false;
        s.dirty = false;
        s.save_again = None;
        s.notice = None;
        s.reveal_line = None;
        s.keys.clear();
        s.parsed = None;
        s.show_deleted = false;
        s.load_run += 1;
    }

    /// Back to the list. What was typed is dropped: the screen asks first.
    pub fn back_to_list(self: &Arc<Self>) {
        self.forget(Phase::Picker);
    }

    /// The view closes. What was typed is dropped, and nothing of the file stays in memory.
    pub fn close(self: &Arc<Self>) {
        self.forget(Phase::Empty);
        for t in ["keys", "notice"] {
            self.sync.clock.cancel((self.me, t));
        }
    }

    fn forget(self: &Arc<Self>, phase: Phase) {
        {
            let mut s = self.st.lock();
            Self::clear(&mut s);
            s.phase = if s.files.is_empty() { Phase::Empty } else { phase };
            self.tell_tiny(&s);
        }
        self.sync.notify();
        self.sync.editor_settled(&self.folder);
    }

    /// The view is on the screen, or not: only then is its file watched.
    pub fn set_visible(self: &Arc<Self>, visible: bool) {
        let was = std::mem::replace(&mut self.tiny.lock().visible, visible);
        if visible != was {
            self.sync.look_in(Duration::ZERO);
        }
    }

    // MARK: the text

    /// What to put in the text field.
    pub fn text(&self) -> Text {
        let s = self.st.lock();
        Text { rev: s.text_rev, doc: s.doc, text: if streamer::is_on() { masked_display(&s.draft) } else { s.draft.clone() } }
    }

    /// What the text field holds now (it tells at every change), typed into the text of `rev`. The answer is the `rev` the field
    /// then shows. None when it isn't taken: the file is only read, another one is open, or the text is the masked one of the
    /// streamer mode, which is drawn and is never the file.
    pub fn typed(self: &Arc<Self>, rev: u64, text: &str) -> Option<u64> {
        // The field holds \n only; each line's own end is put back when it is saved.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let now = {
            let mut s = self.st.lock();
            let taken = s.open.as_ref().is_some_and(|o| !o.hard_linked) && s.phase == Phase::Editor && !s.lone_cr && !streamer::is_on() && rev >= s.doc;
            if !taken {
                return None;
            }
            if text == s.draft {
                return Some(s.text_rev);
            }
            let lines = files::parse(&text);
            if lines.iter().any(|l| l.kind == LineKind::Pair && l.value == DOTS) || text == masked_display(&s.draft) {
                return None;
            }
            s.draft = text;
            s.parsed = Some(Arc::new(lines));
            s.dirty = true;
            s.reveal_line = None;
            if s.notice == Some(Notice::Saved) {
                s.notice = None;
            }
            if rev != s.text_rev {
                // The file was loaded again while this was typed: what is typed stays, and a save asks first.
                s.base = 0.0;
                s.notice = Some(Notice::ChangedOnDisk);
            }
            self.tell_tiny(&s);
            s.text_rev
        };
        self.sync.notify();
        // The names are looked at a moment after the last key.
        if self.sync.link_for(&self.folder).is_some() {
            self.after("keys", Duration::from_millis(300), |m| {
                m.update_keys();
                m.sync.notify();
            });
        }
        Some(now)
    }

    fn lines(s: &mut Inner) -> Arc<Vec<Line>> {
        s.parsed.get_or_insert_with(|| Arc::new(files::parse(&s.draft))).clone()
    }

    fn update_keys(&self) {
        let mut s = self.st.lock();
        let mut seen = HashSet::new();
        s.keys = Self::lines(&mut s).iter().filter(|l| l.kind == LineKind::Pair && seen.insert(l.key.clone())).map(|l| l.key.clone()).collect();
    }

    fn say(self: &Arc<Self>, n: Notice) {
        let passes = matches!(n, Notice::Saved | Notice::Reloaded);
        self.st.lock().notice = Some(n.clone());
        self.sync.clock.cancel((self.me, "notice"));
        if passes {
            self.after("notice", Duration::from_millis(2500), move |m| {
                let mut s = m.st.lock();
                if s.notice.as_ref() == Some(&n) {
                    s.notice = None;
                }
                drop(s);
                m.sync.notify();
            });
        }
        self.sync.notify();
    }

    /// The streamer mode was turned on or off: the text field shows the other text now, as another document.
    pub fn streamer_changed(&self) {
        {
            let mut s = self.st.lock();
            s.text_rev += 1;
            s.doc = s.text_rev;
        }
        self.sync.notify();
    }

    pub fn toggle_deleted(&self) {
        let mut s = self.st.lock();
        s.show_deleted = !s.show_deleted;
        drop(s);
        self.sync.notify();
    }

    // MARK: what the shared env's bands and rows do (for the open file)

    fn open_rel(&self) -> Option<String> {
        self.st.lock().open.as_ref().map(|o| o.rel.clone())
    }

    /// A conflict's "Theirs" or "Mine", and a dangerous name's "Apply" (theirs).
    pub fn resolve(&self, name: &str, theirs: bool) {
        if let Some(rel) = self.open_rel() {
            self.sync.resolve(&self.folder, &rel, name, theirs, true);
        }
    }

    /// "Don't apply": the name stays as it is here, on this computer only.
    pub fn skip_danger(&self, name: &str) {
        if let Some(rel) = self.open_rel() {
            self.sync.skip_danger(&self.folder, &rel, name);
        }
    }

    /// Brings back what a friend changed or deleted (`version`: the row's or the deleted name's).
    pub fn restore(&self, name: &str, version: i64) {
        if let Some(rel) = self.open_rel() {
            self.sync.restore(&self.folder, &rel, name, version);
        }
    }
}
