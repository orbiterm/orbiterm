//! Orbiterm's MCP server: the AI sessions and the notes as tools for Claude Desktop, Claude Code, Codex, Antigravity and
//! Cursor (Swift's Mcp.swift, NotesTools.swift, NotesAI.swift; Windows' mcp.js, mcpshared.js, notestools.js, mcpbridge.cs).
//!
//!   an AI (stdio) -> the app itself, run as `--mcp-bridge` ([`bridge::run`]) -> a local socket (on Windows a named pipe) + token file ->
//!   the running app ([`server::Server`]) -> [`dispatch::run`] -> the sessions (through [`Host`]) and the notes ([`Library`])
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

use crate::library::Library;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Everything the server needs to know about this build.
#[derive(Debug, Clone)]
pub struct Config {
    /// One socket and one token per build (installed app "", staging "s", a development run…), as the sessions are.
    /// See `new` for the copy that runs beside the installed app.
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
        // The plain names (`orbiterm`, `orbiterm-notes`) are the installed app's in the AIs' settings. A copy that works in a folder of
        // its own beside it goes by another one, or it would put itself in the installed app's place there.
        let tag = if tag.is_empty() && orbiterm_base::paths::legacy_data().is_none_or(|d| d != orbiterm_base::paths::data()) { "rust" } else { tag };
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
}

/// An AI session that runs in one of Orbiterm's own terminals.
#[derive(Debug, Clone)]
pub struct Target {
    pub brief: Brief,
    /// "claude", "codex", "agy" or "cursor".
    pub kind: String,
    /// The session that hosts it.
    pub screen: String,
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
    fn codex_asks(&self, _conv_id: &str) -> Option<String> {
        None
    }
    /// The folders the live terminals are in (for "move to project").
    fn live_folders(&self) -> Vec<String> {
        vec![]
    }
    /// A note's own window: where each is (onTop, visible), by note id.
    fn note_windows(&self) -> HashMap<String, (bool, bool)> {
        HashMap::new()
    }
    fn dashboard_visible(&self) -> bool {
        false
    }
    /// Opens a note's window without taking the keyboard (`keep_on_top` None keeps the last setting), or closes it.
    fn present_note(&self, _id: &str, _keep_on_top: Option<bool>) {}
    fn close_note(&self, _id: &str) {}
    /// A note's live document is being written in a window of its own now (the typing pause is that window's to wait for).
    fn note_live_in_window(&self, _id: &str) -> bool {
        false
    }
    /// The name of the app's terminal session prefix check: whether a session name is one of Orbiterm's own.
    fn is_own_session(&self, session: &str) -> bool;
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
}

impl Shared {
    fn new() -> Self {
        Self { inner: Mutex::new(SharedInner { mode: "off".into(), stamps: HashMap::new(), sent: HashMap::new(), worked: HashSet::new() }) }
    }

    /// The Claude access: "off", "watch" or "write".
    pub fn mode(&self) -> String {
        self.inner.lock().mode.clone()
    }

    pub fn set_mode(&self, m: &str) {
        self.inner.lock().mode = m.to_owned();
    }

    /// The engine's sessions changed: a session that took a prompt of ours and worked on it since (busy) is noted.
    pub fn note_briefs(&self, briefs: &[Brief]) {
        let mut g = self.inner.lock();
        for b in briefs.iter().filter(|b| b.status == "busy") {
            if g.sent.contains_key(&b.id) {
                g.worked.insert(b.id.clone());
            }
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
}

/// Rotating log of 1 MB: `file`, and `file.1` the one before.
pub(crate) fn append_log(path: &std::path::Path, mut row: serde_json::Map<String, serde_json::Value>) {
    use std::io::Write;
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
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    match opts.open(path) {
        Ok(mut f) => {
            let _ = f.write_all(line.as_bytes());
        }
        Err(e) => tracing::debug!("audit log not written: {e}"),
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
