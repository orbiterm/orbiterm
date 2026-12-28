//! The file editor's tabs (web/file-editor.js), without the drawing: files opened beside the diff, new ones that have no file
//! yet, what is unsaved, the save that comes by itself, the look at the disk, and new files' text kept over a quit.
//!
//! `Editor` lives with the window. It does no file work itself: every call gives back `Next`, whose jobs run on a
//! background thread (`Job::run`) and come back through `finish`, and whose events are the window's to carry out. It runs no
//! timer either: `tick` is due at `due`, and with nothing to do there is no `due`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use orbiterm_base::{now_ms, paths, t, tp};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::files::{self, Asked, Gate, ReadResult, Refused};
use crate::fsx;

const WIN: bool = cfg!(windows);
/// After a change: a file is saved by itself, a new one's text is kept.
const SAVE_AFTER: f64 = 1000.0;
const KEEP_AFTER: f64 = 400.0;
/// Between two looks at the files on the disk, while the window shows.
const LOOK_EVERY: f64 = 1500.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Code,
    Preview,
}

/// A line and a column to go to, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub line: u32,
    pub column: u32,
}

#[derive(Debug)]
pub struct Tab {
    pub id: u64,
    /// None: a new file, not on the disk yet.
    pub path: Option<String>,
    pub name: String,
    /// A new file's number ("Untitled-2"), 0 for a file.
    pub number: u32,
    /// The folder it was opened from.
    pub cwd: String,
    /// It has a preview.
    pub markdown: bool,
    pub mode: Mode,
    pub bom: bool,
    /// How its lines end on the disk; `text` has "\n" only.
    pub crlf: bool,
    /// The app it opens in otherwise, for "Open in ..." (the window finds it).
    pub app: Option<String>,
    /// No longer on the disk.
    pub gone: bool,
    /// Changed on the disk while it had unsaved changes: the user picks (`use_disk`, `keep_mine`).
    pub conflict: bool,
    /// Why the last save failed.
    pub error: Option<String>,
    text: Arc<str>,
    saved: Arc<str>,
    mtime: f64,
    go_to: Option<Place>,
    save_at: Option<f64>,
    /// What a save under way is writing, and whether another is wanted after it (over anything: `Some(true)`).
    saving: Option<Arc<str>>,
    again: Option<bool>,
    /// The question before its first save is up.
    asking: bool,
    closing: bool,
}

impl Tab {
    pub fn untitled(&self) -> bool {
        self.path.is_none()
    }

    pub fn dirty(&self) -> bool {
        if self.untitled() { !self.text.is_empty() } else { !Arc::ptr_eq(&self.text, &self.saved) && self.text != self.saved }
    }

    /// The text as the editor holds it.
    pub fn text(&self) -> &Arc<str> {
        &self.text
    }
}

/// Work for a background thread; its answer goes to `Editor::finish`.
#[must_use]
#[derive(Debug)]
pub enum Job {
    Read { path: String },
    Reload { id: u64, path: String, forced: bool },
    Write { id: u64, path: String, text: Arc<str>, bom: bool, crlf: bool, base: Option<f64> },
    SaveAs { id: u64, path: String, text: Arc<str>, crlf: bool },
    Look { files: Vec<(u64, String)> },
    /// The new files' text, for the next start; `turn` keeps an older one from being written over a newer.
    Keep { turn: u64, new: Vec<Kept> },
}

#[derive(Debug)]
pub enum Done {
    Read { path: String, result: Result<ReadResult, Refused> },
    Reload { id: u64, forced: bool, result: Result<ReadResult, Refused> },
    Write { id: u64, result: Result<f64, Refused> },
    SaveAs { id: u64, path: String, text: Arc<str>, result: Result<f64, Refused> },
    Look { times: Vec<(u64, Option<f64>)> },
    Keep,
}

/// What the window has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Show this tab (`Editor::show`).
    Show(u64),
    /// The tab's text was read again: put it in the buffer, as one step the user can undo.
    Text(u64),
    /// Say this in passing.
    Say(String),
    /// Ask before the first save of a file the page asked for (`chat.file.save.title` and `.text`), then `confirmed`.
    Confirm { id: u64, path: String, from: String },
    /// Ask where a new file goes, `name` suggested, then `save_as` (or `not_saved`).
    SaveAs { id: u64, name: String },
    /// Ask whether to keep a new file's text (`editor.saveAsk.title` and `.detail`), then `close_answer`.
    AskClose { id: u64, name: String },
    Closed(u64),
    /// Not a text: open it in its app, or show it in the file manager when opening it would start something.
    Outside(String),
}

#[must_use]
#[derive(Debug, Default)]
pub struct Next {
    pub jobs: Vec<Job>,
    pub events: Vec<Event>,
}

impl Next {
    fn job(j: Job) -> Next {
        Next { jobs: vec![j], events: vec![] }
    }
    fn event(e: Event) -> Next {
        Next { jobs: vec![], events: vec![e] }
    }
    pub fn and(mut self, other: Next) -> Next {
        self.jobs.extend(other.jobs);
        self.events.extend(other.events);
        self
    }
}

/// The user's answer when a new file with text is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAnswer {
    Save,
    DontSave,
    Cancel,
}

/// A new file's text, kept over a quit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Kept {
    pub n: u32,
    pub text: String,
}

fn kept_file() -> PathBuf {
    paths::data().join("untitled-files.json")
}

/// A file's text as the buffer holds it, and whether its lines end with CR LF: the kind most of them have (none: the
/// system's own). A file that mixes them is made one kind, on the disk only when it is saved.
fn from_disk(text: &str) -> (Arc<str>, bool) {
    if !text.contains('\r') {
        return (text.into(), WIN && !text.contains('\n'));
    }
    let pairs = text.matches("\r\n").count();
    let (cr, lf) = (text.matches('\r').count(), text.matches('\n').count());
    let ends = cr + lf - pairs;
    (one_kind(text).into(), cr * 2 > ends)
}

fn one_kind(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn to_disk(text: &str, crlf: bool) -> String {
    if crlf { text.replace('\n', "\r\n") } else { text.to_string() }
}

impl Job {
    pub fn run(self) -> Done {
        match self {
            Job::Read { path } => Done::Read { result: files::read_file(&path), path },
            Job::Reload { id, path, forced } => Done::Reload { id, forced, result: files::read_file(&path) },
            Job::Write { id, path, text, bom, crlf, base } => Done::Write { id, result: files::write_file(&path, &to_disk(&text, crlf), bom, base) },
            Job::SaveAs { id, path, text, crlf } => Done::SaveAs { id, result: files::write_file(&path, &to_disk(&text, crlf), false, None), path, text },
            Job::Look { files } => Done::Look { times: files.into_iter().map(|(id, p)| (id, files::mtime(&p))).collect() },
            Job::Keep { turn, new } => {
                static LAST: Mutex<u64> = Mutex::new(0);
                let mut last = LAST.lock();
                if turn > *last {
                    *last = turn;
                    let file = kept_file();
                    let r = if new.is_empty() { std::fs::remove_file(&file) } else { paths::write_private(&file, &serde_json::to_vec(&new).unwrap_or_default()) };
                    if let Err(e) = r.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound && new.is_empty() { Ok(()) } else { Err(e) }) {
                        tracing::warn!("cannot keep the new files' text: {e}");
                    }
                }
                Done::Keep
            }
        }
    }
}

/// One tab as the tab strip shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: u64,
    pub name: String,
    pub tip: String,
    /// The folder's name, when another tab has the same name.
    pub twin: String,
    pub dirty: bool,
    pub gone: bool,
    pub untitled: bool,
}

/// A button over the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub act: Act,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// The Markdown preview, or back (`toggle_mode`).
    Mode,
    /// Where a new file goes (`save_key`).
    SaveAs,
    /// In its app, once saved (`save`).
    External,
    /// In the file manager.
    Reveal,
}

/// The line over the text when something needs the user.
#[derive(Debug, Clone, PartialEq)]
pub enum Banner {
    /// `editor.useDisk` and `editor.keepMine`.
    Conflict(String),
    /// `common.retry`.
    Failed(String),
}

/// Where a link in a Markdown preview goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Href {
    Anchor(String),
    Web(String),
    File { path: String, line: Option<u32> },
    Nothing,
}

pub struct Editor {
    pub gate: Gate,
    tabs: Vec<Tab>,
    current: Option<u64>,
    seq: u64,
    /// Files being read, with where to go in them and the folder each was opened from.
    loading: HashMap<String, (Option<Place>, String)>,
    shown: bool,
    looking: bool,
    look_at: f64,
    keep_at: Option<f64>,
}

impl Editor {
    /// With the new files the last quit left.
    pub fn new() -> Editor {
        let mut e = Editor { gate: Gate::new(), tabs: vec![], current: None, seq: 0, loading: HashMap::new(), shown: false, looking: false, look_at: 0.0, keep_at: None };
        let file = kept_file();
        match std::fs::read(&file) {
            Ok(b) => match serde_json::from_slice::<Vec<Kept>>(&b) {
                Ok(new) => {
                    for k in new.into_iter().filter(|k| !k.text.is_empty()) {
                        e.add_new(k.n, k.text.into());
                    }
                }
                Err(err) => {
                    // Kept aside: it is text the user never saved.
                    tracing::warn!("cannot read {}: {err}", file.display());
                    let _ = std::fs::rename(&file, file.with_extension("json.broken"));
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => tracing::warn!("cannot read {}: {err}", file.display()),
        }
        e
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn tab(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn current(&self) -> Option<&Tab> {
        self.tab(self.current?)
    }

    fn next_id(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    // ---------- opening ----------

    /// A file the user clicked in a terminal (or picked in the app): it may be read and written.
    pub fn open(&mut self, path: &str, at: Option<Place>, cwd: &str) -> Next {
        self.gate.allow(path);
        self.load(path, at, cwd)
    }

    /// A file a page asked for, right after a click: a link in the Markdown tab `from`, or (None) Source Control's Open File,
    /// inside one of `roots`. Read only until the user agrees to a save.
    pub fn ask(&mut self, path: &str, line: Option<u32>, from: Option<u64>, roots: &[String], cwd: &str) -> Next {
        let from = match from {
            Some(id) => match self.tab(id).and_then(|t| t.path.clone()) {
                Some(p) => Some(p),
                None => return Next::default(),
            },
            None => None,
        };
        match self.gate.ask(path, from.as_deref(), roots, &fsx::home()) {
            Ok(Asked::Editor(p)) => self.load(&p, line.filter(|l| *l > 0).map(|line| Place { line, column: 1 }), cwd),
            Ok(Asked::Outside(p)) => Next::event(Event::Outside(p)),
            Err(Refused::NotOpened) => {
                tracing::info!("not opened: outside the folder it was asked from");
                Next::default()
            }
            Err(e) => Next::event(Event::Say(e.message())),
        }
    }

    fn load(&mut self, path: &str, at: Option<Place>, cwd: &str) -> Next {
        let path = match self.gate.may_read(path) {
            Ok(p) => p,
            Err(_) => return Next::event(Event::Say(Refused::NotText(fsx::leaf(path)).message())),
        };
        let key = fsx::key(&path);
        if let Some(t) = self.tabs.iter_mut().find(|t| t.path.as_ref().is_some_and(|p| fsx::key(p) == key)) {
            if at.is_some() {
                (t.go_to, t.mode) = (at, Mode::Code);
            }
            return Next::event(Event::Show(t.id));
        }
        if let Some((place, _)) = self.loading.get_mut(&path) {
            *place = at.or(*place);
            return Next::default();
        }
        self.loading.insert(path.clone(), (at, cwd.to_string()));
        Next::job(Job::Read { path })
    }

    /// A new file, with the lowest number that is free.
    pub fn new_file(&mut self) -> Next {
        let n = (1..).find(|n| !self.tabs.iter().any(|t| t.untitled() && t.number == *n)).unwrap_or(1);
        Next::event(Event::Show(self.add_new(n, "".into())))
    }

    fn add_new(&mut self, n: u32, text: Arc<str>) -> u64 {
        let id = self.next_id();
        let name = tp("editor.untitled", &[("n", &n.to_string())]);
        self.tabs.push(Tab {
            id,
            path: None,
            name,
            number: n,
            cwd: String::new(),
            markdown: false,
            mode: Mode::Code,
            bom: false,
            crlf: WIN,
            app: None,
            gone: false,
            conflict: false,
            error: None,
            text,
            saved: "".into(),
            mtime: 0.0,
            go_to: None,
            save_at: None,
            saving: None,
            again: None,
            asking: false,
            closing: false,
        });
        id
    }

    /// The tab is in front now; the place to go to, once.
    pub fn show(&mut self, id: u64) -> Option<Place> {
        self.tab(id)?;
        self.current = Some(id);
        self.tab_mut(id)?.go_to.take()
    }

    pub fn toggle_mode(&mut self, id: u64) {
        if let Some(t) = self.tab_mut(id).filter(|t| t.markdown) {
            t.mode = if t.mode == Mode::Preview { Mode::Code } else { Mode::Preview };
        }
    }

    pub fn set_app(&mut self, id: u64, app: Option<String>) {
        if let Some(t) = self.tab_mut(id) {
            t.app = app;
        }
    }

    // ---------- changing and saving ----------

    /// The buffer's text after a change of the user's.
    pub fn edited(&mut self, id: u64, text: &str) {
        let now = now_ms();
        let Some(t) = self.tab_mut(id) else { return };
        if *t.text == *text {
            return;
        }
        // Back to what is on the disk: one copy again.
        t.text = if text == &*t.saved && !t.untitled() {
            t.saved.clone()
        } else if text.contains('\r') {
            one_kind(text).into()
        } else {
            text.into()
        };
        if t.untitled() {
            self.keep_at = Some(now + KEEP_AFTER);
        } else {
            t.save_at = Some(now + SAVE_AFTER);
        }
    }

    /// Saves a file that has unsaved changes and no conflict: when the editor loses the focus, and before it opens in its app.
    /// Nothing for a new file.
    pub fn save(&mut self, id: u64) -> Next {
        self.write(id, false)
    }

    /// The save key: a new file asks where it goes.
    pub fn save_key(&mut self, id: u64) -> Next {
        match self.tab(id) {
            Some(t) if t.untitled() => Next::event(Event::SaveAs { id, name: format!("{}.txt", t.name) }),
            _ => self.write(id, false),
        }
    }

    /// The app is no longer in front.
    pub fn save_all(&mut self) -> Next {
        let ids: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        ids.into_iter().fold(Next::default(), |n, id| n.and(self.write(id, false)))
    }

    /// "Keep my changes": over what is on the disk.
    pub fn keep_mine(&mut self, id: u64) -> Next {
        self.write(id, true)
    }

    /// "Use the file on disk".
    pub fn use_disk(&mut self, id: u64) -> Next {
        match self.tab(id).and_then(|t| t.path.clone()) {
            Some(path) => Next::job(Job::Reload { id, path, forced: true }),
            None => Next::default(),
        }
    }

    pub fn retry(&mut self, id: u64) -> Next {
        if let Some(t) = self.tab_mut(id) {
            t.error = None;
        }
        self.write(id, false)
    }

    fn write(&mut self, id: u64, over: bool) -> Next {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else { return Next::default() };
        let Some(path) = t.path.clone() else { return Next::default() };
        t.save_at = None;
        if t.saving.is_some() {
            t.again = Some(over || t.again == Some(true));
            return Next::default();
        }
        if !t.dirty() || (t.conflict && !over) || t.asking {
            return Next::default();
        }
        match self.gate.may_write(&path) {
            Ok(path) => {
                t.saving = Some(t.text.clone());
                Next::job(Job::Write { id, path, text: t.text.clone(), bom: t.bom, crlf: t.crlf, base: (!over).then_some(t.mtime) })
            }
            Err(Refused::Unconfirmed(from)) => {
                t.asking = true;
                t.again = Some(over);
                Next::event(Event::Confirm { id, path, from })
            }
            Err(e) => {
                t.error = Some(e.message());
                t.closing = false;
                Next::default()
            }
        }
    }

    /// The answer to `Event::Confirm`.
    pub fn confirmed(&mut self, id: u64, yes: bool) -> Next {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else { return Next::default() };
        t.asking = false;
        let over = t.again.take() == Some(true);
        let Some(path) = t.path.clone() else { return Next::default() };
        if yes {
            self.gate.confirm(&path);
            return self.write(id, over);
        }
        t.closing = false;
        t.error = self.gate.may_write(&path).err().map(|e| e.message());
        Next::default()
    }

    /// Where the user said a new file goes.
    pub fn save_as(&mut self, id: u64, path: &str) -> Next {
        match self.tab(id) {
            Some(t) if t.untitled() => Next::job(Job::SaveAs { id, path: files::tidy(path), text: t.text.clone(), crlf: t.crlf }),
            _ => Next::default(),
        }
    }

    /// The user didn't say where: the tab stays.
    pub fn not_saved(&mut self, id: u64) {
        if let Some(t) = self.tab_mut(id) {
            t.closing = false;
        }
    }

    // ---------- closing ----------

    /// A file is saved first, and stays open when it couldn't be; a new one with text asks.
    pub fn close(&mut self, id: u64) -> Next {
        let Some(t) = self.tab_mut(id) else { return Next::default() };
        if !t.dirty() && t.saving.is_none() {
            return self.remove(id);
        }
        if t.untitled() {
            return Next::event(Event::AskClose { id, name: t.name.clone() });
        }
        if t.conflict {
            return Next::default();
        }
        t.closing = true;
        self.write(id, false)
    }

    pub fn close_answer(&mut self, id: u64, answer: CloseAnswer) -> Next {
        match answer {
            CloseAnswer::Cancel => Next::default(),
            CloseAnswer::DontSave => self.remove(id),
            CloseAnswer::Save => {
                if let Some(t) = self.tab_mut(id) {
                    t.closing = true;
                }
                self.save_key(id)
            }
        }
    }

    fn remove(&mut self, id: u64) -> Next {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return Next::default() };
        let was_new = self.tabs.remove(i).untitled();
        if self.current == Some(id) {
            self.current = None;
        }
        let closed = Next::event(Event::Closed(id));
        if was_new { closed.and(self.keep()) } else { closed }
    }

    /// The app quits: the new files' text is kept, everything else saved. What `unsaved` still names after the jobs came
    /// back would be lost.
    pub fn quit(&mut self) -> Next {
        self.keep().and(self.save_all())
    }

    /// Files (not new ones) whose changes aren't on the disk.
    pub fn unsaved(&self) -> Vec<&Tab> {
        self.tabs.iter().filter(|t| !t.untitled() && (t.dirty() || t.saving.is_some())).collect()
    }

    fn keep(&mut self) -> Next {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TURN: AtomicU64 = AtomicU64::new(1);
        self.keep_at = None;
        let new = self.tabs.iter().filter(|t| t.untitled() && t.dirty()).map(|t| Kept { n: t.number, text: t.text.to_string() }).collect();
        Next::job(Job::Keep { turn: TURN.fetch_add(1, Ordering::Relaxed), new })
    }

    // ---------- time ----------

    /// When `tick` has something to do (epoch milliseconds); None: nothing until something else happens.
    pub fn due(&self) -> Option<f64> {
        let look = (self.shown && !self.looking && self.tabs.iter().any(|t| !t.untitled())).then_some(self.look_at);
        self.tabs.iter().filter_map(|t| t.save_at).chain(self.keep_at).chain(look).min_by(f64::total_cmp)
    }

    pub fn tick(&mut self) -> Next {
        let now = now_ms();
        let ids: Vec<u64> = self.tabs.iter().filter(|t| t.save_at.is_some_and(|at| at <= now)).map(|t| t.id).collect();
        let mut n = ids.into_iter().fold(Next::default(), |n, id| n.and(self.write(id, false)));
        if self.keep_at.is_some_and(|at| at <= now) {
            n = n.and(self.keep());
        }
        if self.shown && self.look_at <= now { n.and(self.look()) } else { n }
    }

    /// The window is on the screen, or no longer is.
    pub fn set_shown(&mut self, shown: bool) -> Next {
        let was = std::mem::replace(&mut self.shown, shown);
        if shown && !was { self.look() } else { Next::default() }
    }

    /// The files on the disk: also when the app comes to the front.
    pub fn look(&mut self) -> Next {
        let files: Vec<(u64, String)> = self.tabs.iter().filter_map(|t| Some((t.id, t.path.clone()?))).collect();
        if files.is_empty() || !self.shown || self.looking {
            return Next::default();
        }
        self.looking = true;
        Next::job(Job::Look { files })
    }

    // ---------- what the jobs found ----------

    pub fn finish(&mut self, done: Done) -> Next {
        match done {
            Done::Keep => Next::default(),
            Done::Read { path, result } => self.was_read(path, result),
            Done::Reload { id, forced, result } => self.was_read_again(id, forced, result),
            Done::Write { id, result } => self.was_written(id, result),
            Done::SaveAs { id, path, text, result } => self.was_saved_as(id, path, text, result),
            Done::Look { times } => {
                self.looking = false;
                self.look_at = now_ms() + LOOK_EVERY;
                times.into_iter().fold(Next::default(), |n, (id, time)| n.and(self.seen(id, time)))
            }
        }
    }

    fn was_read(&mut self, path: String, result: Result<ReadResult, Refused>) -> Next {
        let (go_to, cwd) = self.loading.remove(&path).unwrap_or_default();
        let r = match result {
            Ok(r) => r,
            Err(e) => return Next::event(Event::Say(e.message())),
        };
        let (text, crlf) = from_disk(&r.text);
        let markdown = files::is_markdown(&path);
        let id = self.add_new(0, text.clone());
        if let Some(t) = self.tab_mut(id) {
            t.name = fsx::leaf(&path);
            t.path = Some(path);
            t.cwd = cwd;
            t.markdown = markdown;
            t.mode = if markdown && go_to.is_none() { Mode::Preview } else { Mode::Code };
            t.go_to = go_to;
            t.saved = text;
            (t.bom, t.crlf, t.mtime) = (r.bom, crlf, r.mtime);
        }
        Next::event(Event::Show(id))
    }

    fn was_read_again(&mut self, id: u64, forced: bool, result: Result<ReadResult, Refused>) -> Next {
        let (Some(t), Ok(r)) = (self.tab_mut(id), result) else { return Next::default() };
        if t.saving.is_some() {
            return Next::default();
        }
        // Typed while it was read: those changes aren't thrown away without a word.
        if !forced && t.dirty() {
            t.conflict = true;
            return Next::default();
        }
        let (text, crlf) = from_disk(&r.text);
        let same = text == t.text;
        if !same {
            t.text = text;
        }
        t.saved = t.text.clone();
        (t.bom, t.crlf, t.mtime) = (r.bom, crlf, r.mtime);
        (t.gone, t.conflict, t.error, t.save_at) = (false, false, None, None);
        if same { Next::default() } else { Next::event(Event::Text(id)) }
    }

    fn was_written(&mut self, id: u64, result: Result<f64, Refused>) -> Next {
        let Some(t) = self.tab_mut(id) else { return Next::default() };
        let sent = t.saving.take();
        let again = t.again.take();
        match result {
            Ok(mtime) => {
                if let Some(sent) = sent {
                    // One copy of the text again when nothing was typed meanwhile.
                    t.saved = if sent == t.text { t.text.clone() } else { sent };
                }
                t.mtime = mtime;
                (t.gone, t.conflict, t.error) = (false, false, None);
            }
            Err(Refused::Conflict) => t.conflict = true,
            Err(e) => t.error = Some(e.message()),
        }
        if !t.dirty() {
            return if t.closing { self.remove(id) } else { Next::default() };
        }
        // Not on the disk: it doesn't close, whatever the reason.
        if t.conflict || t.error.is_some() {
            t.closing = false;
            return if again == Some(true) && t.conflict { self.write(id, true) } else { Next::default() };
        }
        if t.closing || again.is_some() { self.write(id, again == Some(true)) } else { Next::default() }
    }

    fn was_saved_as(&mut self, id: u64, path: String, text: Arc<str>, result: Result<f64, Refused>) -> Next {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else { return Next::default() };
        let mtime = match result {
            Ok(m) => m,
            Err(e) => {
                t.closing = false;
                return Next::event(Event::Say(tp("editor.saveFailed", &[("name", &t.name), ("error", &e.message())])));
            }
        };
        self.gate.allow(&path);
        t.name = fsx::leaf(&path);
        t.markdown = files::is_markdown(&path);
        t.path = Some(path);
        (t.number, t.mtime, t.bom, t.saved) = (0, mtime, false, text);
        let (closing, dirty) = (t.closing, t.dirty());
        if dirty {
            t.save_at = Some(now_ms() + SAVE_AFTER);
        }
        let kept = self.keep();
        if closing && !dirty { kept.and(self.remove(id)) } else { kept }
    }

    fn seen(&mut self, id: u64, time: Option<f64>) -> Next {
        let Some(t) = self.tab_mut(id) else { return Next::default() };
        let Some(time) = time else {
            t.gone = true;
            return Next::default();
        };
        t.gone = false;
        if t.saving.is_some() || files::same_time(time, t.mtime) {
            return Next::default();
        }
        if t.dirty() {
            t.conflict = true;
            return Next::default();
        }
        match t.path.clone() {
            Some(path) => Next::job(Job::Reload { id, path, forced: false }),
            None => Next::default(),
        }
    }

    // ---------- what the window shows ----------

    pub fn list(&self) -> Vec<Row> {
        let row = |tab: &Tab| {
            let twin = self.tabs.iter().filter(|x| x.name == tab.name).count() > 1;
            Row {
                id: tab.id,
                name: tab.name.clone(),
                tip: tab.path.as_ref().map_or(tab.name.clone(), |p| format!("{}{}", fsx::tildify(p), if tab.gone { " \u{2022} Deleted" } else { "" })),
                twin: tab.path.as_ref().filter(|_| twin).map(|p| fsx::leaf(&fsx::parent(p))).unwrap_or_default(),
                dirty: tab.dirty(),
                gone: tab.gone,
                untitled: tab.untitled(),
            }
        };
        self.tabs.iter().map(row).collect()
    }

    pub fn actions(&self, id: u64) -> Vec<Action> {
        let Some(tab) = self.tab(id) else { return vec![] };
        let (save, preview) = if WIN { ("Ctrl+S", "Ctrl+Shift+V") } else { ("\u{2318}S", "\u{21E7}\u{2318}V") };
        let mut out = vec![];
        if tab.markdown {
            let key = if tab.mode == Mode::Preview { "editor.edit.title" } else { "editor.preview.title" };
            out.push(Action { act: Act::Mode, title: tp(key, &[("key", preview)]) });
        }
        if tab.untitled() {
            out.push(Action { act: Act::SaveAs, title: tp("editor.saveAs.title", &[("key", save)]) });
        } else {
            let app = tab.app.clone().unwrap_or_else(|| t("editor.itsApp"));
            out.push(Action { act: Act::External, title: tp("editor.openIn", &[("app", &app)]) });
            out.push(Action { act: Act::Reveal, title: t(if WIN { "editor.reveal.win" } else { "editor.reveal.mac" }) });
        }
        out
    }

    pub fn banner(&self, id: u64) -> Option<Banner> {
        let tab = self.tab(id)?;
        if tab.conflict {
            return Some(Banner::Conflict(tp("editor.conflict", &[("name", &tab.name)])));
        }
        tab.error.as_ref().map(|e| Banner::Failed(tp("editor.saveFailed", &[("name", &tab.name), ("error", e)])))
    }

    /// The path over the text: inside the folder it was opened from, else from "~".
    pub fn crumbs(&self, id: u64) -> Vec<String> {
        let Some(tab) = self.tab(id) else { return vec![] };
        let Some(path) = &tab.path else { return vec![tab.name.clone()] };
        let inside = !tab.cwd.is_empty() && fsx::within(path, &tab.cwd) && fsx::key(path) != fsx::key(&tab.cwd);
        let cwd = fsx::standard(&tab.cwd);
        let shown = if inside { fsx::standard(path).get(cwd.len()..).unwrap_or(path).to_string() } else { fsx::tildify(path) };
        shown.split(|c| c == '/' || (WIN && c == '\\')).filter(|p| !p.is_empty()).map(String::from).collect()
    }

    /// "UTF-8" and "LF", as the status bar has them.
    pub fn encoding(&self, id: u64) -> Option<(&'static str, &'static str)> {
        let tab = self.tab(id)?;
        Some((if tab.bom { "UTF-8 with BOM" } else { "UTF-8" }, if tab.crlf { "CRLF" } else { "LF" }))
    }

    /// Where a link in the preview of `id` goes: a file is then asked for with `ask`.
    pub fn href(&self, id: u64, href: &str) -> Href {
        if let Some(a) = href.strip_prefix('#') {
            return Href::Anchor(files::percent_decode(a));
        }
        let scheme = href.split_once(':').map(|(s, _)| s.to_lowercase()).filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
        match scheme.as_deref() {
            Some("http" | "https" | "mailto") => return Href::Web(href.into()),
            Some("file") | None => {}
            // "C:\x" is a file, not a scheme.
            Some(s) if WIN && s.len() == 1 => {}
            Some(_) => return Href::Nothing,
        }
        let Some(dir) = self.tab(id).and_then(|t| t.path.as_ref()).map(|p| fsx::parent(p)) else { return Href::Nothing };
        let rest = if scheme.as_deref() == Some("file") { href.get(5..).map(|r| r.strip_prefix("//").unwrap_or(r)).unwrap_or("") } else { href };
        let (rel, frag) = rest.split_once('#').unwrap_or((rest, ""));
        let rel = files::percent_decode(rel);
        if rel.is_empty() || files::is_unc(&rel) {
            return Href::Nothing;
        }
        let rel = if WIN && matches!(rel.as_bytes(), [b'/', d, b':', ..] if d.is_ascii_alphabetic()) { rel[1..].to_string() } else { rel };
        let path = if std::path::Path::new(&rel).is_absolute() { rel } else { format!("{dir}/{rel}") };
        let line = frag.strip_prefix('L').map(|l| l.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).and_then(|l| l.parse().ok());
        Href::File { path: files::tidy(&path), line }
    }
}

impl Default for Editor {
    fn default() -> Self {
        Editor::new()
    }
}
