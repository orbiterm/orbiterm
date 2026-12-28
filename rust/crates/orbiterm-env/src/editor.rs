//! The env view of a folder (mac `EnvModel`, `EnvPanel`, `EnvBands`): its env files, the one that is open and what is typed in
//! it, saving and reloading with the "never overwrite what changed on disk" rule, the variables as rows with their values hidden
//! until asked for, and what the shared env has to say about the file. A screen draws `state()` and calls the actions; none of
//! them waits for the disk or the server.

use crate::actions::FileView;
use crate::api::Msg;
use crate::clock;
use crate::files::{self, Bom, Content, Failure, Found, Kind, Line, LineKind};
use crate::kit;
use crate::streamer;
use crate::sync::EnvSync;
use crate::types::{EnvDeleted, EnvPerson, EnvRowInfo, EnvShare};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// What stands for a value that isn't shown.
pub const DOTS: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

/// What the sync needs to know of an editor, apart from its main lock (the sync reads it while holding its own).
struct Tiny {
    open: Option<String>,
    dirty: bool,
    visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Looking for files, or reading the one just chosen.
    Scanning,
    /// No env file in the folder.
    Empty,
    /// Several files: pick one.
    Picker,
    Editor,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Saved,
    Reloaded,
    CopiedAll,
    /// The file changed on disk while there were unsaved edits (a band asks: load it, or keep mine).
    ChangedOnDisk,
    Error(Msg),
}

/// A variable of the open file: its name and which one of that name it is (a name may stand twice).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RowId {
    pub key: String,
    pub nth: usize,
}

#[derive(Clone, PartialEq)]
pub struct Row {
    pub id: RowId,
    /// Its first line in the text, from 1.
    pub line: usize,
    pub enabled: bool,
    /// Only while it is revealed; never while the streamer mode is on.
    pub value: Option<String>,
    pub copied: bool,
    /// What the shared env says of it; None when the file isn't synced here.
    pub shared: Option<EnvRowInfo>,
}

/// The value is a secret: Debug never shows it.
impl std::fmt::Debug for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Row").field("id", &self.id).field("line", &self.line).field("enabled", &self.enabled).field("revealed", &self.value.is_some()).finish_non_exhaustive()
    }
}

/// A file in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerFile {
    pub file: Found,
    /// Chosen with the arrow keys.
    pub selected: bool,
    pub linked: bool,
    pub shared: bool,
    /// "Not syncing here", with "Sync here again".
    pub ignored: bool,
    /// "Not shared", with "Share too".
    pub can_share: bool,
    pub can_unshare: bool,
}

/// The files of one folder below the env view's own ("" for that folder itself).
#[derive(Clone, Debug, PartialEq)]
pub struct PickerGroup {
    pub folder: String,
    /// As the screen shows it (made up in streamer mode).
    pub shown: String,
    pub files: Vec<PickerFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Warn,
    Danger,
}

/// What a band is about; its buttons follow from it.
#[derive(Clone, Debug, PartialEq)]
pub enum BandKind {
    /// "Add here" (`LinkModel::for_share`), "Not here" (`dismiss_offer`).
    Offer { share: Box<EnvShare>, root: String },
    /// `dismiss_ended`
    Ended,
    /// `dismiss_linked_note`
    Linked,
    /// "Stop syncing this file here" (`stop_syncing_here`).
    Missing { path: String },
    Error,
    HardLinked,
    /// "Load from disk" (`reload(true)`), "Keep mine" (`save(true)`).
    ChangedOnDisk,
    /// "Save" (`save(false)`).
    Held { people: Vec<EnvPerson> },
    FileLocked,
    LoneCr,
    /// A friend's name that makes programs run code: "Don't apply" (`skip_danger`), "Apply" (`resolve`, theirs).
    Danger { name: String },
    /// A friend's value this file can't hold: "Don't apply" (`skip_danger`).
    Unwritable { name: String },
    /// "Theirs", "Mine" (`resolve`).
    Conflict { name: String, tail: Option<String>, deleted: bool },
    OnlyMe { names: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub kind: BandKind,
    pub tone: Tone,
    pub text: Msg,
}

/// The Share button of the strip: before a share, and with its people.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShareButton {
    pub linked: bool,
    pub people: Vec<EnvPerson>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncWord {
    Offline,
    Syncing,
    Synced,
}

impl SyncWord {
    pub fn key(self) -> &'static str {
        match self {
            SyncWord::Offline => "env.editor.sync.offline",
            SyncWord::Syncing => "env.share.syncing",
            SyncWord::Synced => "env.share.synced",
        }
    }
}

/// What the screen draws and which buttons work.
#[derive(Clone)]
pub struct EditorState {
    pub phase: Phase,
    /// The folder as the screen shows it, and the open file's path below it.
    pub folder: String,
    pub open: Option<Found>,
    pub open_shown: String,
    /// "Files": the folder has several.
    pub has_list: bool,
    pub groups: Vec<PickerGroup>,
    pub query: String,
    pub file_count: usize,
    pub truncated: bool,
    /// The text to show: what is typed, or its masked form while the streamer mode hides values.
    pub text: String,
    /// Goes up when the text is another one than the screen typed (a file opened, loaded again): the text field takes it.
    pub text_rev: u64,
    pub masked: bool,
    pub editable: bool,
    /// Another name for the same file exists: it is only read and copied here.
    pub hard_linked: bool,
    pub dirty: bool,
    pub saving: bool,
    pub can_save: bool,
    pub rows: Vec<Row>,
    pub all_revealed: bool,
    pub notice: Option<Notice>,
    /// The line of the last error: the text field shows it.
    pub reveal_line: Option<usize>,
    pub bands: Vec<Band>,
    pub deleted: Vec<EnvDeleted>,
    pub show_deleted: bool,
    /// What a friend's change did a moment ago; the button undoes it (`undo_applied`).
    pub applied: Option<Msg>,
    pub sync: Option<SyncWord>,
    pub share: ShareButton,
    /// The installed Orbiterm syncs this folder: here it is a plain folder, and the Share button says so.
    pub other_app: bool,
}

/// The text is a secret: Debug shows its size only.
impl std::fmt::Debug for EditorState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorState").field("phase", &self.phase).field("text_bytes", &self.text.len()).field("dirty", &self.dirty).field("notice", &self.notice).field("bands", &self.bands).finish_non_exhaustive()
    }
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
    bom: Bom,
    /// The date of the file `base_text` is of.
    base: f64,
    lone_cr: bool,
    dirty: bool,
    /// A save is on its way; asked again meanwhile (with force), it runs once more after it.
    saving: bool,
    save_again: Option<bool>,
    notice: Option<Notice>,
    reveal_line: Option<usize>,
    revealed: HashSet<RowId>,
    reveal_all: bool,
    copied: Option<RowId>,
    /// The names in the draft, a moment after the last key: what the shared env is asked about.
    keys: Vec<String>,
    /// The draft's lines, until it changes.
    parsed: Option<Arc<Vec<Line>>>,
    show_deleted: bool,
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
    /// The env view of a folder. The folder is looked through at once, on another thread.
    pub fn new(sync: &Arc<EnvSync>, folder: &str) -> Arc<EditorModel> {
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
                bom: Bom::None,
                base: 0.0,
                lone_cr: false,
                dirty: false,
                saving: false,
                save_again: None,
                notice: None,
                reveal_line: None,
                revealed: HashSet::new(),
                reveal_all: false,
                copied: None,
                keys: Vec::new(),
                parsed: None,
                show_deleted: false,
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
            Self::clear(&mut s);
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
        s.lone_cr = false;
        s.dirty = false;
        s.save_again = None;
        s.notice = None;
        s.reveal_line = None;
        s.revealed.clear();
        s.reveal_all = false;
        s.copied = None;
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
        for t in ["keys", "notice", "copied"] {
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

    /// The view is on the screen, or not: only then is its file watched. Shown values hide when it leaves.
    pub fn set_visible(self: &Arc<Self>, visible: bool) {
        let was = std::mem::replace(&mut self.tiny.lock().visible, visible);
        if !visible {
            self.hide_all();
        }
        if visible != was {
            self.sync.look_in(Duration::ZERO);
        }
    }

    // MARK: the text

    /// What the text field holds now (it tells at every change). False when it isn't taken: the file is only read, or the text is
    /// the masked one of the streamer mode, which is drawn and is never the file.
    pub fn typed(self: &Arc<Self>, text: &str) -> bool {
        // The field holds \n only; each line's own end is put back when it is saved.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        {
            let mut s = self.st.lock();
            let taken = s.open.as_ref().is_some_and(|o| !o.hard_linked) && s.phase == Phase::Editor && !s.lone_cr && !streamer::is_on();
            if !taken || text == s.draft {
                return taken;
            }
            let lines = files::parse(&text);
            if lines.iter().any(|l| l.kind == LineKind::Pair && l.value == DOTS) || text == masked_display(&s.draft) {
                return false;
            }
            s.draft = text;
            s.parsed = Some(Arc::new(lines));
            s.dirty = true;
            s.reveal_line = None;
            if s.notice == Some(Notice::Saved) {
                s.notice = None;
            }
            self.tell_tiny(&s);
        }
        self.sync.notify();
        // The names are looked at a moment after the last key.
        if self.sync.link_for(&self.folder).is_some() {
            self.after("keys", Duration::from_millis(300), |m| {
                m.update_keys();
                m.sync.notify();
            });
        }
        true
    }

    /// The text field refused a text put in (it was typed in meanwhile): the file is another one now, so a save asks first.
    pub fn remote_refused(&self) {
        let mut s = self.st.lock();
        s.base = 0.0;
        s.notice = Some(Notice::ChangedOnDisk);
        drop(s);
        self.sync.notify();
    }

    fn lines(s: &mut Inner) -> Arc<Vec<Line>> {
        s.parsed.get_or_insert_with(|| Arc::new(files::parse(&s.draft))).clone()
    }

    fn update_keys(&self) {
        let mut s = self.st.lock();
        let mut seen = HashSet::new();
        s.keys = Self::lines(&mut s).iter().filter(|l| l.kind == LineKind::Pair && seen.insert(l.key.clone())).map(|l| l.key.clone()).collect();
    }

    /// Saves what is typed. Without `force` a file that changed on disk since it was read is not overwritten (a band asks).
    pub fn save(self: &Arc<Self>, force: bool) {
        self.save_then(force, |_| {});
    }

    /// The same; `then` hears, on another thread, whether it is saved (for "Save before closing?").
    pub fn save_then(self: &Arc<Self>, force: bool, then: impl FnOnce(bool) + Send + 'static) {
        let job = {
            let mut s = self.st.lock();
            if s.saving {
                // One at a time: what is typed by then goes after it.
                s.save_again = Some(force || s.save_again == Some(true));
                None
            } else {
                match Self::to_save(&mut s) {
                    Ok(j) => {
                        s.saving = true;
                        Some(j)
                    }
                    Err(None) => None,
                    Err(Some(n)) => {
                        drop(s);
                        self.say(n);
                        return then(false);
                    }
                }
            }
        };
        let Some((rel, text, draft, bom, base)) = job else {
            // Answered when the one on its way is done.
            if self.st.lock().saving {
                let me = Arc::downgrade(self);
                self.sync.work("env-save", move |_| {
                    let answer = loop {
                        std::thread::sleep(Duration::from_millis(20));
                        let Some(m) = me.upgrade() else { break false };
                        let s = m.st.lock();
                        if !s.saving {
                            break !s.dirty;
                        }
                    };
                    then(answer);
                });
            } else {
                then(false);
            }
            return;
        };
        self.sync.notify();
        let started = self.work("env-save", move |m| {
            let mut next = (rel, text, draft, bom, base, force);
            loop {
                let (rel, text, draft, bom, base, force) = next;
                let written = files::write(&text, bom, &rel, &m.folder, if force { None } else { Some(base) });
                let mut again = None;
                let notice = {
                    let mut s = m.st.lock();
                    let same = s.open.as_ref().is_some_and(|o| o.rel == rel);
                    let notice = match written {
                        Ok(w) => {
                            if let Some(l) = m.sync.link_for(&m.folder) {
                                m.sync.remember(&l.root, &l.share_path(&rel), w.sig);
                            }
                            if same {
                                s.base = w.mtime;
                                s.base_text = text;
                                s.base_draft = draft;
                                // Typed on while it was written: that is still to be saved.
                                s.dirty = s.draft != s.base_draft;
                                m.tell_tiny(&s);
                            }
                            (same && !s.dirty).then_some(Notice::Saved)
                        }
                        Err(Failure::Conflict) => same.then_some(Notice::ChangedOnDisk),
                        Err(f) => same.then(|| Notice::Error(words(f))),
                    };
                    if let Some(force) = s.save_again.take().filter(|_| same && s.dirty && notice.is_none())
                        && let Ok(j) = Self::to_save(&mut s) {
                            again = Some((j.0, j.1, j.2, j.3, j.4, force));
                        }
                    if again.is_none() {
                        s.saving = false;
                    }
                    notice
                };
                match notice {
                    Some(n) => m.say(n),
                    None => m.sync.notify(),
                }
                match again {
                    Some(a) => next = a,
                    None => break,
                }
            }
            m.update_keys();
            // What was saved goes out, and what was held back while editing applies.
            m.sync.editor_settled(&m.folder);
            let saved = !m.st.lock().dirty;
            then(saved);
        });
        if !started {
            self.st.lock().saving = false;
            self.say(Notice::Error(words(Failure::Failed)));
        }
    }

    /// What a save writes: the path, the text, the draft it is made of, the mark and the date it was read at. The error says why it
    /// can't be saved (None: nothing is open).
    #[allow(clippy::type_complexity)]
    fn to_save(s: &mut Inner) -> Result<(String, String, String, Bom, f64), Option<Notice>> {
        let Some(open) = s.open.clone().filter(|_| s.phase == Phase::Editor) else { return Err(None) };
        let no = |key: &str| Err(Some(Notice::Error(Msg::new(key))));
        if open.hard_linked {
            return no("env.err.hardLinked");
        }
        let text = apply_draft(&s.base_text, &s.base_draft, &s.draft);
        if text.len() + 3 > files::MAX_SIZE {
            return no("env.err.tooBig");
        }
        if let Some((line, m)) = bad_assignment(&Self::lines(s)) {
            s.reveal_line = Some(line);
            return Err(Some(Notice::Error(m)));
        }
        s.reveal_line = None;
        Ok((open.rel, text, s.draft.clone(), s.bom, s.base))
    }

    /// Reads the file again. Without `force` unsaved edits are kept and a band asks.
    pub fn reload(self: &Arc<Self>, force: bool) {
        let (rel, draft) = {
            let s = self.st.lock();
            let Some(o) = &s.open else { return };
            (o.rel.clone(), s.draft.clone())
        };
        self.fetch(&rel, move |m, rel, read| match read {
            Ok(c) => {
                // Typed while the file was read: it isn't thrown away, unless it is just what "Load from disk" was pressed on.
                let keep = {
                    let s = m.st.lock();
                    s.saving || (s.dirty && !(force && s.draft == draft))
                };
                if keep {
                    m.say(Notice::ChangedOnDisk);
                } else {
                    m.load(c, &rel, Some(Notice::Reloaded));
                }
            }
            Err(_) => m.say(Notice::Error(Msg::new("env.err.unreadable"))),
        });
    }

    /// The watch heard something: is the open file another one now? A change on disk (an AI tool, an editor) is loaded at once when
    /// nothing is typed here, else a band asks.
    pub(crate) fn look(self: &Arc<Self>) {
        let (rel, base) = {
            let s = self.st.lock();
            let Some(o) = s.open.as_ref().filter(|_| s.phase == Phase::Editor && !s.saving) else { return };
            (o.rel.clone(), s.base)
        };
        let now = files::modified(&rel, &self.folder);
        let (dirty, notice) = {
            let s = self.st.lock();
            // Saved, or another file opened, since.
            if s.saving || s.base != base || s.open.as_ref().is_none_or(|o| o.rel != rel) {
                return;
            }
            (s.dirty, s.notice.clone())
        };
        let gone = Notice::Error(Msg::new("env.err.gone"));
        match now {
            None => {
                if notice.as_ref() != Some(&gone) {
                    self.say(gone);
                }
            }
            Some(t) if (t - base).abs() <= 0.0005 => {
                // Back as it was.
                if notice == Some(gone) {
                    self.st.lock().notice = None;
                    self.sync.notify();
                }
            }
            Some(_) if dirty => {
                if notice != Some(Notice::ChangedOnDisk) {
                    self.say(Notice::ChangedOnDisk);
                }
            }
            Some(_) => self.reload(false),
        }
    }

    /// The sync wrote this file: shown again unless something there isn't saved.
    pub(crate) fn sync_written(self: &Arc<Self>, root: &str, path: &str) {
        let rel = self.st.lock().open.as_ref().map(|o| o.rel.clone());
        let hit = rel.is_some_and(|rel| self.sync.st.lock().link_for(&self.folder).is_some_and(|l| l.root == root && l.share_path(&rel) == path));
        if hit {
            self.look();
        }
    }

    fn say(self: &Arc<Self>, n: Notice) {
        let passes = matches!(n, Notice::Saved | Notice::Reloaded | Notice::CopiedAll);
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

    // MARK: rows: showing, hiding and copying a value

    /// Shows a value, or hides it again. Never while the streamer mode is on.
    pub fn toggle_reveal(&self, id: &RowId) {
        if streamer::is_on() {
            return;
        }
        let mut s = self.st.lock();
        if !s.revealed.remove(id) {
            s.revealed.insert(id.clone());
        }
        drop(s);
        self.sync.notify();
    }

    pub fn reveal_all(&self, on: bool) {
        if on && streamer::is_on() {
            return;
        }
        let mut s = self.st.lock();
        s.reveal_all = on;
        s.revealed.clear();
        drop(s);
        self.sync.notify();
    }

    /// Every value hides: the view was left, or the streamer mode came on.
    pub fn hide_all(&self) {
        self.reveal_all(false);
    }

    /// The streamer mode was turned on or off.
    pub fn streamer_changed(&self, on: bool) {
        if on {
            self.hide_all();
        }
        // The text field shows the other text now.
        self.st.lock().text_rev += 1;
        self.sync.notify();
    }

    /// A variable's value for the clipboard; the screen puts it there marked as a secret (`org.nspasteboard.ConcealedType`, on
    /// Windows the history and cloud formats).
    pub fn copy_value(self: &Arc<Self>, id: &RowId) -> Option<String> {
        let value = {
            let mut s = self.st.lock();
            let lines = Self::lines(&mut s);
            let line = lines.iter().filter(|l| l.kind == LineKind::Pair && l.key == id.key).nth(id.nth)?;
            s.copied = Some(id.clone());
            files::canonical(line)
        };
        self.after("copied", Duration::from_millis(1200), |m| {
            m.st.lock().copied = None;
            m.sync.notify();
        });
        self.sync.notify();
        Some(value)
    }

    /// The whole text for "Copy all" (never the masked form), for the clipboard like `copy_value`.
    pub fn copy_all(self: &Arc<Self>) -> String {
        let t = self.st.lock().draft.clone();
        self.say(Notice::CopiedAll);
        t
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

    pub fn set_only_me(&self, name: &str, on: bool) {
        if let Some(rel) = self.open_rel() {
            self.sync.set_local(&self.folder, &rel, name, on);
        }
    }

    /// Brings back what a friend changed or deleted (`version`: the row's or the deleted name's).
    pub fn restore(&self, name: &str, version: i64) {
        if let Some(rel) = self.open_rel() {
            self.sync.restore(&self.folder, &rel, name, version);
        }
    }

    // MARK: what the screen draws

    pub fn state(&self) -> EditorState {
        let masked = streamer::is_on();
        let link = self.sync.link_for(&self.folder);
        let mut s = self.st.lock();
        let lines = Self::lines(&mut s);
        let mut out = EditorState {
            phase: s.phase,
            folder: streamer::folder_text(&self.folder),
            open: s.open.clone(),
            open_shown: s.open.as_ref().map(|o| streamer::alias_path(&o.rel)).unwrap_or_default(),
            has_list: s.has_list,
            groups: Vec::new(),
            query: s.query.clone(),
            file_count: s.files.len(),
            truncated: s.truncated,
            text: if masked { masked_display(&s.draft) } else { s.draft.clone() },
            text_rev: s.text_rev,
            masked,
            editable: s.phase == Phase::Editor && !masked && !s.lone_cr && s.open.as_ref().is_some_and(|o| !o.hard_linked),
            hard_linked: s.open.as_ref().is_some_and(|o| o.hard_linked),
            dirty: s.dirty,
            saving: s.saving,
            can_save: s.dirty && !s.saving && s.phase == Phase::Editor && s.open.as_ref().is_some_and(|o| !o.hard_linked),
            rows: Vec::new(),
            all_revealed: s.reveal_all && !masked,
            notice: s.notice.clone(),
            reveal_line: s.reveal_line,
            bands: Vec::new(),
            deleted: Vec::new(),
            show_deleted: s.show_deleted,
            applied: None,
            sync: None,
            share: ShareButton::default(),
            other_app: self.sync.other_app(&self.folder),
        };
        let listed = if s.phase == Phase::Picker { Self::listed(&s) } else { Vec::new() };
        let (selection, keys, lone_cr) = (s.selection, s.keys.clone(), s.lone_cr);
        let (revealed, copied) = (s.revealed.clone(), s.copied.clone());
        drop(s);

        out.groups = self.groups(listed, selection);
        if let Some(l) = &link {
            let me = self.sync.account_id();
            out.share = ShareButton { linked: true, people: self.sync.shared_with(&l.share) };
            out.sync = Some(if !self.sync.online() {
                SyncWord::Offline
            } else if self.sync.syncing() {
                SyncWord::Syncing
            } else {
                SyncWord::Synced
            });
            debug_assert!(out.share.people.iter().all(|p| Some(&p.id) != me.as_ref()));
        }
        let view = out.open.as_ref().map(|o| self.sync.file_view(&self.folder, &o.rel, o.kind, &keys)).unwrap_or_default();
        out.bands = self.bands(&out, &view, link.as_ref().map(|l| l.share.id.as_str()), &keys, lone_cr);
        out.rows = rows(&lines, &view, |id| !masked && (out.all_revealed || revealed.contains(id)), copied.as_ref());
        out.deleted = view.deleted;
        out.applied = view.applied;
        out
    }

    fn groups(&self, listed: Vec<Found>, selection: usize) -> Vec<PickerGroup> {
        let mut groups: Vec<PickerGroup> = Vec::new();
        for (i, f) in listed.into_iter().enumerate() {
            let v = self.sync.file_view(&self.folder, &f.rel, f.kind, &[]);
            let file = PickerFile { selected: i == selection, linked: v.linked, shared: v.shared, ignored: v.ignored, can_share: v.can_share, can_unshare: v.shared && v.can_unshare, file: f };
            match groups.last_mut().filter(|g| g.folder == file.file.folder) {
                Some(g) => g.files.push(file),
                None => groups.push(PickerGroup { shown: streamer::alias_dir(&file.file.folder), folder: file.file.folder.clone(), files: vec![file] }),
            }
        }
        groups
    }

    fn bands(&self, st: &EditorState, view: &FileView, share: Option<&str>, keys: &[String], lone_cr: bool) -> Vec<Band> {
        let mut out = Vec::new();
        let mut add = |kind, tone, text| out.push(Band { kind, tone, text });
        let sync = &self.sync;
        let last = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
        if let Some(s) = sync.offer_for(&self.folder)
            && let Some(root) = sync.share_root(&self.folder) {
                let text = Msg::with("env.share.offer", &[("name", s.owner.name.clone())]);
                add(BandKind::Offer { share: Box::new(s), root }, Tone::Warn, text);
            }
        if let Some(m) = sync.ended() {
            add(BandKind::Ended, Tone::Info, m);
        }
        if let Some((root, name)) = sync.linked_note()
            && sync.share_root(&self.folder).as_deref() == Some(root.as_str()) {
                let folder = if st.masked { streamer::project(&root) } else { name };
                add(BandKind::Linked, Tone::Info, Msg::with("env.share.linked", &[("folder", folder)]));
            }
        for path in sync.missing_files(&self.folder) {
            let text = Msg::with("env.share.err.fileMissing", &[("file", last(&path))]);
            add(BandKind::Missing { path }, Tone::Warn, text);
        }
        if let Some(m) = share.and_then(|id| sync.error_text(id)) {
            add(BandKind::Error, Tone::Warn, m);
        }
        let Some(open) = st.open.as_ref().filter(|_| st.phase == Phase::Editor) else { return out };
        if st.hard_linked {
            add(BandKind::HardLinked, Tone::Warn, Msg::new(if cfg!(windows) { "env.locked.copy.w" } else { "env.locked.banner" }));
        }
        if st.notice == Some(Notice::ChangedOnDisk) {
            add(BandKind::ChangedOnDisk, Tone::Warn, Msg::new(if cfg!(windows) { "env.banner.conflict.w" } else { "env.changed.banner" }));
        }
        if view.held > 0 {
            add(BandKind::Held { people: st.share.people.clone() }, Tone::Info, Msg::with("env.share.held", &[("count", view.held.to_string())]));
        }
        if view.locked {
            add(BandKind::FileLocked, Tone::Info, Msg::with("env.share.err.fileLocked", &[("file", last(&open.rel))]));
        }
        let danger = |name: &str, by: &str| Msg::with("env.share.danger", &[("name", by.to_owned()), ("key", name.to_owned())]);
        let unwritable = |name: &str, by: &str| Msg::with("env.share.unwritable", &[("by", by.to_owned()), ("key", name.to_owned())]);
        for (name, by, bad) in sync.held_names(&self.folder, &open.rel, keys) {
            if bad {
                add(BandKind::Unwritable { name: name.clone() }, Tone::Warn, unwritable(&name, &by));
            } else {
                add(BandKind::Danger { name: name.clone() }, Tone::Danger, danger(&name, &by));
            }
        }
        if lone_cr {
            add(BandKind::LoneCr, Tone::Info, Msg::new("env.text.loneCR"));
        }
        let mut mine = Vec::new();
        for name in keys {
            let Some(i) = view.rows.get(name) else { continue };
            if i.conflict && i.unwritable {
                add(BandKind::Unwritable { name: name.clone() }, Tone::Warn, unwritable(name, &i.by));
            } else if i.conflict && i.danger {
                add(BandKind::Danger { name: name.clone() }, Tone::Danger, danger(name, &i.by));
            } else if i.conflict {
                let key = if i.conflict_deleted { "env.share.conflict.deleted" } else { "env.share.conflict" };
                add(BandKind::Conflict { name: name.clone(), tail: i.tail.clone(), deleted: i.conflict_deleted }, Tone::Warn, Msg::with(key, &[("name", i.by.clone())]));
            } else if i.local {
                mine.push(name.clone());
            }
        }
        if !mine.is_empty() {
            let text = Msg::with(&kit::os_key("env.text.onlyMe"), &[("names", mine.join(", "))]);
            add(BandKind::OnlyMe { names: mine }, Tone::Info, text);
        }
        out
    }
}

fn rows(lines: &[Line], view: &FileView, shown: impl Fn(&RowId) -> bool, copied: Option<&RowId>) -> Vec<Row> {
    let mut nth: BTreeMap<&str, usize> = BTreeMap::new();
    let mut line = 1;
    let mut out = Vec::new();
    for l in lines {
        if l.kind == LineKind::Pair {
            let n = nth.entry(&l.key).or_default();
            let id = RowId { key: l.key.clone(), nth: *n };
            *n += 1;
            out.push(Row { line, enabled: l.enabled, value: shown(&id).then(|| files::canonical(l)), copied: copied == Some(&id), shared: view.rows.get(&l.key).cloned(), id });
        }
        line += l.raw.matches('\n').count() + 1;
    }
    out
}

/// The words for a failure (`env.err.*`).
pub fn words(f: Failure) -> Msg {
    Msg::new(&format!("env.err.{}", f.key()))
}

/// The text with every value hidden, as the streamer mode draws it: only names, `=`, `export` and blank lines show; a value, a
/// comment and any other line are dots. Never the file.
pub fn masked_display(text: &str) -> String {
    let lines: Vec<String> = files::parse(text)
        .iter()
        .map(|l| match l.kind {
            LineKind::Blank => l.raw.clone(),
            LineKind::Pair => format!("{}{}{}{}{DOTS}", if l.enabled { "" } else { "# " }, if l.export { "export " } else { "" }, l.key, l.sep),
            LineKind::Comment | LineKind::Other => DOTS.to_owned(),
        })
        .collect();
    lines.join("\n") + if text.ends_with('\n') { "\n" } else { "" }
}

/// A line that is written like NAME=value but whose NAME can't be one (`1KEY=x`, `=secret`): the first, with its line number.
fn bad_assignment(lines: &[Line]) -> Option<(usize, Msg)> {
    let mut n = 1;
    for l in lines {
        let at = n;
        n += l.raw.matches('\n').count() + 1;
        let t = l.raw.trim_matches([' ', '\t']);
        if l.kind != LineKind::Other || t.starts_with('#') {
            continue;
        }
        let Some(eq) = t.find('=') else { continue };
        let mut name = t[..eq].trim_matches([' ', '\t']);
        if let Some(rest) = name.strip_prefix("export ") {
            name = rest.trim_matches([' ', '\t']);
        }
        if name.contains([' ', '\t']) || files::valid_key(name) {
            continue;
        }
        let why = if name.is_empty() { Msg::new("env.err.noName") } else { Msg::with(&kit::os_key("env.err.badName"), &[("key", name.to_owned())]) };
        return Some((at, Msg::with("env.err.line", &[("line", at.to_string()), ("message", why.render())])));
    }
    None
}

/// The file's text with what is typed in it: a line nobody touched keeps its own end of line, a new or changed one takes the
/// file's (its first line's). Nothing typed: the text as it was read.
fn apply_draft(base_text: &str, base_draft: &str, draft: &str) -> String {
    if draft == base_draft {
        return base_text.to_owned();
    }
    let old: Vec<&str> = base_draft.split('\n').collect();
    let now: Vec<&str> = draft.split('\n').collect();
    let ends: Vec<&str> = base_text.split_inclusive('\n').filter(|l| l.ends_with('\n')).map(|l| if l.ends_with("\r\n") { "\r\n" } else { "\n" }).collect();
    let main = ends.first().copied().unwrap_or("\n");
    let pre = old.iter().zip(&now).take_while(|(a, b)| a == b).count();
    let most = old.len().min(now.len()) - pre;
    let suf = old.iter().rev().zip(now.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    let mut out = String::with_capacity(draft.len() + now.len());
    for (i, line) in now.iter().enumerate() {
        out.push_str(line);
        if i + 1 == now.len() {
            break;
        }
        let was = if i < pre { Some(i) } else { (i >= now.len() - suf).then(|| old.len() - (now.len() - i)) };
        out.push_str(was.and_then(|j| ends.get(j).copied()).unwrap_or(main));
    }
    out
}

/// Whether the open file is a template (never shared).
pub fn is_template(f: &Found) -> bool {
    f.kind == Kind::Template
}
