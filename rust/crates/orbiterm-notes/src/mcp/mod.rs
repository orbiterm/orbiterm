//! Orbiterm's MCP server: the AI sessions and the notes as tools for Claude Desktop, Claude Code, Codex, Antigravity and
//! Cursor (Swift's Mcp.swift, NotesTools.swift, NotesAI.swift; Windows' mcp.js, mcpshared.js, notestools.js, mcpbridge.cs).
//!
//!   an AI (stdio) -> the app itself, run as `--mcp-bridge` ([`bridge::run`]) -> a local socket (on Windows a named pipe) + token file ->
//!   the running app ([`server::Server`]) -> [`dispatch::run`] -> the sessions (through [`Host`]) and the notes ([`Library`])
//!
//! A caller's scope is one of three: "full" (the sessions, the notes), "notes", or "helpers" (`crate::helpers`), each with a server
//! name and a launcher of its own.
//!
//! The app implements [`Host`] for what only it knows (its terminals, their text, the AI sessions, the note windows).

pub mod agents;
pub mod bridge;
pub mod connect;
pub mod dispatch;
pub mod notes_tools;
#[cfg(windows)]
mod pipe;
pub mod reply;
pub mod send;
pub mod server;
pub mod tools;
pub mod wrap;

use crate::helpers::agent::Agent;
use crate::helpers::work::Work;
use crate::helpers::{Helpers, Opening};
use crate::library::Library;
use orbiterm_base::report::Report;
use orbiterm_base::screen::Screen;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Everything the server needs to know about this build.
#[derive(Debug, Clone)]
pub struct Config {
    /// One socket, one token and one name in the AIs' settings per build: "" is the installed app, a trial beside it has a tag, or it
    /// would put itself in the installed app's place there.
    pub tag: String,
    /// The app's executable, as the AIs run it (`<exe> --mcp-bridge`).
    pub exe: PathBuf,
    /// The prefixes of the terminals' session names (any build's): a caller whose process chain leads to one of them runs inside
    /// Orbiterm.
    pub session_prefixes: Vec<String>,
    /// The folder with the socket, token and audit log (`<app data>/mcp`).
    pub dir: PathBuf,
}

impl Config {
    pub fn new(tag: &str, exe: PathBuf, session_prefixes: Vec<String>) -> Self {
        Self { tag: tag.to_owned(), exe, session_prefixes, dir: orbiterm_base::paths::data().join("mcp") }
    }

    fn suffix(&self) -> String {
        if self.tag.is_empty() { String::new() } else { format!("-{}", self.tag) }
    }

    pub fn socket(&self) -> PathBuf {
        self.dir.join(format!("{}.sock", if self.tag.is_empty() { "orbiterm" } else { &self.tag }))
    }

    /// The pipe's name (Windows): one per build and user.
    #[cfg(windows)]
    pub fn pipe(&self) -> std::io::Result<String> {
        Ok(format!(r"\\.\pipe\orbiterm-mcp-{}-{}", if self.tag.is_empty() { "atl" } else { &self.tag }, pipe::my_sid()?))
    }

    pub fn token_file(&self) -> PathBuf {
        self.dir.join(format!("mcp-token{}", if self.tag.is_empty() { "-orbiterm".to_owned() } else { self.suffix() }))
    }

    pub fn audit(&self) -> PathBuf {
        self.dir.join("audit.log")
    }

    /// The name the AIs know the session server by.
    pub fn server_name(&self) -> String {
        format!("orbiterm{}", self.suffix())
    }

    /// The name of the notes-only server the AIs inside Orbiterm get.
    pub fn notes_name(&self) -> String {
        format!("orbiterm-notes{}", self.suffix())
    }

    /// The name of the server they give one another work through.
    pub fn helpers_name(&self) -> String {
        format!("orbiterm-helpers{}", self.suffix())
    }

    /// The names of all three.
    pub fn names(&self) -> [String; 3] {
        [self.server_name(), self.notes_name(), self.helpers_name()]
    }

    /// This build and the other one that can run beside it (the installed app, a trial), each with its data in a folder of its own.
    fn builds(&self) -> Vec<Config> {
        let mut out = vec![self.clone()];
        let there = |(folder, tag): (&str, &str)| {
            let dir = self.dir.parent()?.parent()?.join(folder).join("mcp");
            (dir != self.dir && dir.is_dir()).then(|| Config { tag: tag.to_owned(), dir, ..self.clone() })
        };
        out.extend(orbiterm_base::paths::BUILDS.into_iter().filter_map(there));
        out
    }
}

/// What a caller's server offers: a name nobody knows is the whole one.
fn scope(asked: Option<&str>) -> &'static str {
    ["notes", "helpers"].into_iter().find(|s| asked == Some(s)).unwrap_or("full")
}

/// An AI session as the app's engine sees it.
#[derive(Debug, Clone, Default)]
pub struct Brief {
    pub id: String,
    pub name: String,
    pub title: String,
    pub cwd: String,
    /// "busy", "waiting", "idle" or "ended".
    pub status: String,
    pub waiting_for: Option<String>,
    pub action_label: String,
    pub pid: Option<i32>,
    pub live: bool,
    pub conv_id: Option<String>,
    /// The engine only guesses its status, from the CPU.
    pub guessed: bool,
}

/// An AI session that runs in one of Orbiterm's own terminals.
#[derive(Debug, Clone)]
pub struct Target {
    pub brief: Brief,
    pub agent: &'static Agent,
    /// The session that hosts it.
    pub screen: String,
    /// What it is doing, by its own word when it gives one.
    pub work: Work,
}

/// What only the app knows. Methods are called from the server's threads: they must not block on the interface for long.
pub trait Host: Send + Sync {
    /// The AI sessions the engine lists (live ones).
    fn briefs(&self) -> Vec<Brief>;
    /// The terminal session (name) whose process tree holds `pid` (any build's), if it runs in one of Orbiterm's terminals.
    fn session_hosting(&self, pid: i32) -> Option<String>;
    /// The pid of the shell of a terminal session, and the process group in front on it.
    fn shell_pid(&self, session: &str) -> Option<i32>;
    fn foreground_group(&self, shell: i32) -> Option<i32>;
    /// The end of the terminal's screen text (at most the last 60 000 bytes).
    fn terminal_text(&self, session: &str) -> Option<String>;
    /// Text typed into a session's input (one write). False when it didn't go.
    fn write_session(&self, session: &str, text: &str) -> bool;
    /// The AI's last reply for Claude sessions (from its own transcript).
    fn claude_reply(&self, session_id: &str) -> Option<String>;
    /// The log or transcript the engine matched to an AI session other than Claude.
    fn log_path(&self, session_id: &str) -> Option<String>;
    /// What a waiting Codex asks to run, by its conversation (its hook's), when the engine has no words for it.
    fn codex_asks(&self, conv_id: &str) -> Option<String>;
    /// The notes in windows of their own: (on top, visible) by note id.
    fn note_windows(&self) -> HashMap<String, (bool, bool)>;
    fn dashboard_visible(&self) -> bool;
    /// Opens a note's window without taking the keyboard (`keep_on_top` None keeps the last setting), or closes it.
    fn present_note(&self, id: &str, keep_on_top: Option<bool>);
    fn close_note(&self, id: &str);
    /// Whether a terminal session's name is one of Orbiterm's own.
    fn is_own_session(&self, session: &str) -> bool;
    /// What the program in a session says it is doing (`orbiterm_base::report`).
    fn report(&self, session: &str) -> Option<Report>;
    /// The end of a session's screen, cell by cell.
    fn screen(&self, session: &str) -> Option<Screen>;
    /// When the user last typed into a session (ms since 1970; 0: never seen).
    fn typed_at(&self, session: &str) -> f64;
    /// A session's program is told that its terminal has the keyboard (some draw their caret only then), or that this is over.
    fn report_focus(&self, session: &str, on: bool);
    /// Opens a helper's chat beside its giver's, without moving the keyboard: its session's name.
    fn open_helper(&self, opening: Opening) -> Option<String>;
    /// Ends a helper's chat and closes its pane, wherever it is. Doesn't wait for it: this may come from the window's thread.
    fn end_helper(&self, session: &str);
    /// The app is quitting: its sessions end, and come back at its next start.
    fn stopping(&self) -> bool;
}

/// What the server threads read (the app writes it).
pub struct Shared {
    inner: Mutex<SharedInner>,
}

struct SharedInner {
    mode: String,
    stamps: HashMap<String, Vec<Instant>>,
    sent: HashMap<String, Instant>,
    worked: HashSet<String>,
    /// The AIs' processes at work, as last told.
    busy: HashSet<i32>,
}

impl Shared {
    fn new() -> Self {
        Self { inner: Mutex::new(SharedInner { mode: "off".into(), stamps: HashMap::new(), sent: HashMap::new(), worked: HashSet::new(), busy: HashSet::new() }) }
    }

    /// The Claude access: "off", "watch" or "write".
    pub fn mode(&self) -> String {
        self.inner.lock().mode.clone()
    }

    pub fn set_mode(&self, m: &str) {
        self.inner.lock().mode = m.to_owned();
    }

    /// The engine's sessions changed: a session that took a prompt of ours and worked on it since (busy) is noted, and an AI
    /// that is done leaves the note it worked in.
    pub fn note_briefs(&self, briefs: &[Brief], library: &Library) {
        let mut g = self.inner.lock();
        for b in briefs.iter().filter(|b| b.status == "busy") {
            if g.sent.contains_key(&b.id) {
                g.worked.insert(b.id.clone());
            }
        }
        let busy: HashSet<i32> = briefs.iter().filter(|b| b.status == "busy").filter_map(|b| b.pid).collect();
        let was = std::mem::replace(&mut g.busy, busy.clone());
        drop(g);
        for pid in was.difference(&busy) {
            notes_tools::session_idle(library, *pid);
        }
    }

    /// A call inside its limit (`limit` a minute for its kind): counted when it is let through.
    pub fn allow(&self, bucket: &str, limit: usize) -> bool {
        let mut g = self.inner.lock();
        let now = Instant::now();
        let list = g.stamps.entry(bucket.to_owned()).or_default();
        list.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        if list.len() >= limit {
            return false;
        }
        list.push(now);
        true
    }

    pub fn mark_sent(&self, id: &str) {
        let mut g = self.inner.lock();
        g.sent.insert(id.to_owned(), Instant::now());
        g.worked.remove(id);
    }

    pub fn saw_busy_after_send(&self, id: &str) -> bool {
        self.inner.lock().worked.contains(id)
    }

    /// A prompt may go into `id` when none was sent in the last 20 seconds, or the AI has worked on the last one since.
    pub fn prompt_gate(&self, id: &str) -> bool {
        let g = self.inner.lock();
        match g.sent.get(id) {
            None => true,
            Some(t) => t.elapsed() >= Duration::from_secs(20) || g.worked.contains(id),
        }
    }

    pub fn sent_ago(&self, id: &str) -> Option<f64> {
        self.inner.lock().sent.get(id).map(|t| t.elapsed().as_secs_f64())
    }
}

pub static SHARED: LazyLock<Shared> = LazyLock::new(Shared::new);

/// The things a running server holds.
pub struct Context {
    pub config: Config,
    pub host: Arc<dyn Host>,
    pub library: Arc<Library>,
    pub helpers: Arc<Helpers>,
}

/// Rotating log of 1 MB: `file`, and `file.1` the one before.
pub(crate) fn append_log(path: &std::path::Path, mut row: serde_json::Map<String, serde_json::Value>) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        orbiterm_base::paths::make_private(dir);
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 1 << 20) {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(path, &old);
    }
    row.insert("t".into(), ((orbiterm_base::now_ms() / 1000.0) as i64).into());
    let mut line = crate::util::sorted_compact(&serde_json::Value::Object(row));
    line.push('\n');
    if let Err(e) = orbiterm_base::paths::append_private(path, line.as_bytes()) {
        tracing::debug!("audit log not written: {e}");
    }
}

/// The audit log: what was asked, never the content (when, which tool, which session, the outcome and the size).
pub fn audit(config: &Config, tool: &str, session: Option<&str>, ok: bool, bytes: usize, note: &str) {
    let mut row = serde_json::Map::new();
    row.insert("tool".into(), tool.into());
    row.insert("ok".into(), ok.into());
    row.insert("bytes".into(), bytes.into());
    if let Some(s) = session {
        row.insert("session".into(), s.into());
    }
    if !note.is_empty() {
        row.insert("note".into(), note.into());
    }
    append_log(&config.audit(), row);
}
