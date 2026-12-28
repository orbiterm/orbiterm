//! The editor's model (mac `EnvModel`): which file is open, its text, saving and reloading with the "never overwrite what
//! changed on disk" rule, and what the sync may not touch while there are unsaved edits. The screen shows `state()`.

use crate::api::Msg;
use crate::files::{self, Bom, Failure, Found, Kind, Line, LineKind};
use crate::streamer;
use crate::sync::EnvSync;
use parking_lot::Mutex;
use std::sync::Arc;

/// What the sync needs to know of an editor, apart from its main lock (the sync reads it while holding its own).
pub(crate) struct Tiny {
    pub root: String,
    pub open_rel: Option<String>,
    pub dirty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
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
    /// The file changed on disk while there were unsaved edits.
    ChangedOnDisk,
    CopiedAll,
    Error(Msg),
}

/// What the screen draws and which buttons work.
#[derive(Clone)]
pub struct EditorState {
    pub phase: Phase,
    pub files: Vec<Found>,
    pub truncated: bool,
    pub open: Option<Found>,
    /// The text to show: the draft, or its masked form while the streamer mode hides values.
    pub text: String,
    pub masked: bool,
    pub dirty: bool,
    pub can_save: bool,
    pub can_reload: bool,
    pub read_only: bool,
    pub notice: Option<Notice>,
}

struct Inner {
    folder: String,
    phase: Phase,
    listing: files::Listing,
    open: Option<Found>,
    lines: Vec<Line>,
    draft: String,
    base_text: String,
    bom: Bom,
    mtime: f64,
    crlf: bool,
    final_newline: bool,
    dirty: bool,
    read_only: bool,
    notice: Option<Notice>,
    scan_gen: u64,
    notice_gen: u64,
}

pub struct EditorModel {
    sync: Arc<EnvSync>,
    pub(crate) tiny: Mutex<Tiny>,
    st: Mutex<Inner>,
}

impl EditorModel {
    /// An editor for a folder; the folder is scanned at once on another thread.
    pub fn new(sync: &Arc<EnvSync>, folder: &str) -> Arc<EditorModel> {
        let m = Arc::new(EditorModel {
            sync: sync.clone(),
            tiny: Mutex::new(Tiny { root: folder.to_owned(), open_rel: None, dirty: false }),
            st: Mutex::new(Inner {
                folder: folder.to_owned(),
                phase: Phase::Scanning,
                listing: files::Listing::default(),
                open: None,
                lines: Vec::new(),
                draft: String::new(),
                base_text: String::new(),
                bom: Bom::None,
                mtime: 0.0,
                crlf: false,
                final_newline: true,
                dirty: false,
                read_only: false,
                notice: None,
                scan_gen: 0,
                notice_gen: 0,
            }),
        });
        sync.register_editor(&m);
        m.rescan();
        m
    }

    pub fn folder(&self) -> String {
        self.st.lock().folder.clone()
    }

    /// The open file's folder and name when it has unsaved edits (the sync leaves such a file alone).
    pub(crate) fn dirty_file(&self) -> Option<(String, String)> {
        let t = self.tiny.lock();
        if t.dirty { t.open_rel.clone().map(|r| (t.root.clone(), r)) } else { None }
    }

    fn sync_tiny(&self, s: &Inner) {
        let mut t = self.tiny.lock();
        t.open_rel = s.open.as_ref().map(|o| o.rel.clone());
        t.dirty = s.dirty;
    }

    /// Looks for env files again (on another thread; the screen redraws when it is done).
    pub fn rescan(self: &Arc<Self>) {
        let (folder, gen_now) = {
            let mut s = self.st.lock();
            s.scan_gen += 1;
            if s.open.is_none() {
                s.phase = Phase::Scanning;
            }
            (s.folder.clone(), s.scan_gen)
        };
        let me = self.clone();
        std::thread::spawn(move || {
            let l = files::discover(&folder);
            {
                let mut s = me.st.lock();
                if s.scan_gen != gen_now {
                    return;
                }
                let pick = if s.open.is_some() {
                    None
                } else if l.files.is_empty() {
                    s.phase = Phase::Empty;
                    None
                } else if l.files.len() == 1 {
                    Some(l.files[0].rel.clone())
                } else {
                    s.phase = Phase::Picker;
                    None
                };
                s.listing = l;
                drop(s);
                if let Some(rel) = pick {
                    me.open(&rel);
                }
            }
            me.sync.notify();
        });
    }

    /// Opens a file of the listing (its text is read here and now).
    pub fn open(self: &Arc<Self>, rel: &str) {
        let folder = self.folder();
        let found = self.st.lock().listing.files.iter().find(|f| f.rel == rel).cloned();
        let Some(found) = found else { return };
        match files::read(rel, &folder) {
            Ok(c) => {
                let mut s = self.st.lock();
                s.lines = files::parse(&c.text);
                s.crlf = s.lines.first().is_some_and(|l| l.eol == "\r\n");
                s.final_newline = c.text.is_empty() || c.text.ends_with('\n');
                s.draft = c.text.clone();
                s.base_text = c.text;
                s.bom = c.bom;
                s.mtime = c.mtime;
                s.read_only = found.hard_linked;
                s.open = Some(found);
                s.dirty = false;
                s.phase = Phase::Editor;
                s.notice = None;
                self.sync_tiny(&s);
            }
            Err(f) => {
                let mut s = self.st.lock();
                s.notice = Some(Notice::Error(Self::words(f)));
            }
        }
        self.sync.notify();
    }

    /// Back to the file list.
    pub fn close_file(&self) {
        let mut s = self.st.lock();
        s.open = None;
        s.dirty = false;
        s.phase = if s.listing.files.is_empty() { Phase::Empty } else { Phase::Picker };
        self.sync_tiny(&s);
        drop(s);
        self.sync.notify();
    }

    /// The words for a failure (`env.err.*`).
    pub fn words(f: Failure) -> Msg {
        let key = match f {
            Failure::Busy => "env.err.busy",
            Failure::Denied => "env.err.denied",
            other => return Msg::new(&format!("env.err.{}", other.key())),
        };
        Msg::new(key)
    }

    pub fn state(&self) -> EditorState {
        let s = self.st.lock();
        let masked = streamer::is_on() && s.open.is_some();
        let text = if masked { masked_display(&s.draft) } else { s.draft.clone() };
        EditorState {
            phase: s.phase,
            files: s.listing.files.clone(),
            truncated: s.listing.truncated,
            open: s.open.clone(),
            text,
            masked,
            dirty: s.dirty,
            can_save: s.open.is_some() && s.dirty && !s.read_only,
            can_reload: s.open.is_some(),
            read_only: s.read_only,
            notice: s.notice.clone(),
        }
    }

    /// The text typed in the editor. Refused while the streamer mode shows dots instead of values (the dots are not the text).
    pub fn typed(&self, text: &str) -> bool {
        if streamer::is_on() {
            return false;
        }
        let mut s = self.st.lock();
        if s.open.is_none() || s.read_only {
            return false;
        }
        s.dirty = s.draft != text || s.dirty;
        s.draft = text.to_owned();
        s.dirty = s.draft != s.base_text;
        if matches!(s.notice, Some(Notice::Saved | Notice::Reloaded | Notice::CopiedAll)) {
            s.notice = None;
        }
        self.sync_tiny(&s);
        drop(s);
        self.sync.notify();
        true
    }

    /// Saves the draft. Without `force` a file that changed on disk since it was read is not overwritten (the notice says so).
    pub fn save(self: &Arc<Self>, force: bool) -> bool {
        let (folder, rel, text, bom, base) = {
            let mut s = self.st.lock();
            let Some(open) = s.open.clone() else { return false };
            if s.read_only {
                return false;
            }
            if let Some(bad) = bad_assignment(&s.draft) {
                s.notice = Some(Notice::Error(bad));
                return false;
            }
            // The draft is applied to the lines (a line the user didn't touch keeps its own end of line and its exact text).
            let lines = apply_draft(&s.lines, &s.base_text, &s.draft, s.crlf);
            let text = files::text_of(&lines, s.crlf, s.final_newline || s.draft.ends_with('\n'));
            s.lines = lines;
            (s.folder.clone(), open.rel, text, s.bom, if force { None } else { Some(s.mtime) })
        };
        match files::write(&text, bom, &rel, &folder, base) {
            Ok(m) => {
                {
                    let mut s = self.st.lock();
                    s.mtime = m;
                    s.lines = files::parse(&text);
                    s.base_text = text.clone();
                    s.draft = text;
                    s.dirty = false;
                    s.notice = Some(Notice::Saved);
                    self.sync_tiny(&s);
                }
                {
                    let mut st = self.sync.st.lock();
                    self.sync.remember(&mut st, &folder, &rel, m);
                }
                // What was saved goes out, and what was held back while editing applies.
                self.sync.editor_settled(&folder);
                self.expire_notice();
                self.sync.notify();
                true
            }
            Err(Failure::Conflict) => {
                self.st.lock().notice = Some(Notice::ChangedOnDisk);
                self.sync.notify();
                false
            }
            Err(f) => {
                self.st.lock().notice = Some(Notice::Error(Self::words(f)));
                self.sync.notify();
                false
            }
        }
    }

    /// Reads the file again. Without `force` unsaved edits are kept and the notice says the file changed.
    pub fn reload(self: &Arc<Self>, force: bool) {
        let (folder, rel, dirty) = {
            let s = self.st.lock();
            let Some(o) = s.open.clone() else { return };
            (s.folder.clone(), o.rel, s.dirty)
        };
        if dirty && !force {
            self.st.lock().notice = Some(Notice::ChangedOnDisk);
            self.sync.notify();
            return;
        }
        match files::read(&rel, &folder) {
            Ok(c) => {
                {
                    let mut s = self.st.lock();
                    s.lines = files::parse(&c.text);
                    s.crlf = s.lines.first().is_some_and(|l| l.eol == "\r\n");
                    s.final_newline = c.text.is_empty() || c.text.ends_with('\n');
                    s.draft = c.text.clone();
                    s.base_text = c.text;
                    s.bom = c.bom;
                    s.mtime = c.mtime;
                    s.dirty = false;
                    s.notice = Some(Notice::Reloaded);
                    self.sync_tiny(&s);
                }
                self.sync.editor_settled(&folder);
                self.expire_notice();
            }
            Err(f) => self.st.lock().notice = Some(Notice::Error(Self::words(f))),
        }
        self.sync.notify();
    }

    /// Every 1.5 s while the editor shows: the file changed on disk (by an AI tool, say). A clean editor shows the new text; one
    /// with unsaved edits says so and keeps them.
    pub fn poll(self: &Arc<Self>) {
        let (folder, rel, mtime, dirty) = {
            let s = self.st.lock();
            let Some(o) = s.open.clone() else { return };
            (s.folder.clone(), o.rel, s.mtime, s.dirty)
        };
        let Some(now) = files::modified(&rel, &folder) else { return };
        if (now - mtime).abs() <= 0.0005 {
            return;
        }
        if dirty {
            let mut s = self.st.lock();
            if s.notice != Some(Notice::ChangedOnDisk) {
                s.notice = Some(Notice::ChangedOnDisk);
                drop(s);
                self.sync.notify();
            }
        } else {
            self.reload(true);
        }
    }

    /// The sync wrote this file: shown again unless something there isn't saved.
    pub(crate) fn sync_written(self: &Arc<Self>, root: &str, path: &str) {
        let hit = {
            let s = self.st.lock();
            let mut st = self.sync.st.lock();
            let top = st.real(&s.folder);
            let r = st.real(root);
            let prefix = if top == r { String::new() } else { top.strip_prefix(&format!("{r}/")).unwrap_or("").to_owned() };
            let rel = s.open.as_ref().map(|o| if prefix.is_empty() { o.rel.clone() } else { format!("{prefix}/{}", o.rel) });
            rel.as_deref() == Some(path) && !s.dirty
        };
        if hit {
            self.reload(true);
        }
    }

    /// The whole text for "Copy all" (never the masked form); the screen puts it on the clipboard marked concealed.
    pub fn copy_all_text(self: &Arc<Self>) -> String {
        let mut s = self.st.lock();
        s.notice = Some(Notice::CopiedAll);
        let t = s.draft.clone();
        drop(s);
        self.expire_notice();
        self.sync.notify();
        t
    }

    fn expire_notice(self: &Arc<Self>) {
        let g = {
            let mut s = self.st.lock();
            s.notice_gen += 1;
            s.notice_gen
        };
        let me = Arc::downgrade(self);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            if let Some(m) = me.upgrade() {
                {
                    let mut s = m.st.lock();
                    if s.notice_gen != g || !matches!(s.notice, Some(Notice::Saved | Notice::Reloaded | Notice::CopiedAll)) {
                        return;
                    }
                    s.notice = None;
                }
                m.sync.notify();
            }
        });
    }

    /// Whether the open file is a template (never shared).
    pub fn is_template(&self) -> bool {
        self.st.lock().open.as_ref().is_some_and(|o| o.kind == Kind::Template)
    }
}

/// The text with every value replaced by dots (the streamer mode): names and comments stay.
pub fn masked_display(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, l) in files::parse(text).iter().enumerate() {
        let _ = i;
        match l.kind {
            LineKind::Pair => {
                let mut c = l.clone();
                c.value = "\u{2022}".repeat(9);
                c.quote = None;
                c.trailing = String::new();
                let mut s = String::new();
                if !l.enabled {
                    s.push_str("# ");
                }
                if l.export {
                    s.push_str("export ");
                }
                s.push_str(&l.key);
                s.push_str(&l.sep);
                s.push_str(&c.value);
                out.push_str(&s);
            }
            LineKind::Other | LineKind::Blank | LineKind::Comment => out.push_str(&files::serialize(l)),
        }
        out.push_str(if l.eol.is_empty() { "\n" } else { &l.eol });
    }
    out
}

/// A line that looks like an assignment with a name the file may not hold (`my var=1`); the words for it.
pub fn bad_assignment(draft: &str) -> Option<Msg> {
    for l in files::parse(draft) {
        if l.kind != LineKind::Other {
            continue;
        }
        let raw = l.raw.trim();
        if let Some(eq) = raw.find('=') {
            let key = raw[..eq].trim().trim_start_matches("export ").trim();
            if !key.is_empty() && !key.contains('#') && !files::valid_key(key) {
                let k = if cfg!(windows) { "env.err.badName.w" } else { "env.err.badName" };
                return Some(Msg::with(k, &[("key", key.to_owned())]));
            }
        }
    }
    None
}

/// The draft as lines: the lines the user did not touch (a common start and end) stay as they were, with their own end of line;
/// what lies between is parsed anew.
pub fn apply_draft(old: &[Line], base_text: &str, draft: &str, crlf: bool) -> Vec<Line> {
    let eol = if crlf { "\r\n" } else { "\n" };
    let new_text: Vec<&str> = split_lines(draft);
    let old_text: Vec<&str> = split_lines(base_text);
    if old_text.len() != old.len() {
        return files::parse(draft);
    }
    let mut pre = 0;
    while pre < old_text.len() && pre < new_text.len() && old_text[pre] == new_text[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < old_text.len() - pre && suf < new_text.len() - pre && old_text[old_text.len() - 1 - suf] == new_text[new_text.len() - 1 - suf] {
        suf += 1;
    }
    let mid: String = new_text[pre..new_text.len() - suf].iter().map(|l| format!("{l}{eol}")).collect();
    let mut out: Vec<Line> = old[..pre].to_vec();
    out.extend(files::parse(&mid));
    out.extend_from_slice(&old[old.len() - suf..]);
    out
}

fn split_lines(t: &str) -> Vec<&str> {
    if t.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<&str> = t.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    if t.ends_with('\n') {
        v.pop();
    }
    v
}

/// The text is a secret: Debug shows its size only.
impl std::fmt::Debug for EditorState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorState").field("phase", &self.phase).field("text_bytes", &self.text.len()).field("dirty", &self.dirty).finish()
    }
}
