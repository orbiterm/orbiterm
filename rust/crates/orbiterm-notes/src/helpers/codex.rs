//! Which terminal a call from Codex comes from. Codex (0.17x on) runs its MCP servers in a background service of its own
//! (`codex app-server … --managed-daemon`), one for every Codex window on the computer, so the bridge's process chain never reaches
//! a terminal. Its calls carry the chat's id instead (`_meta.threadId`), and that chat's window is looked for among the Codex
//! windows running. Never a guess: when more than one window fits, the answer is None and the call is refused.

use crate::mcp::{Host, send};
use chrono::{Duration, Local, TimeZone};
use orbiterm_base::{paths, proc, text::is_uuid};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

/// What an app answers when the chat isn't in one of its terminals, or can't be told apart from another one.
pub const NOT_HERE: &str = "Refused: Orbiterm can't tell which of its terminals this Codex chat runs in, or it runs outside Orbiterm. Tell the user; don't try again.";

fn is_codex(pid: i32) -> bool {
    proc::name(pid).is_some_and(|n| n.trim_end_matches(".exe") == "codex")
}

/// Whether `pid` runs under Codex's background service (not the desktop app's own copy of it).
pub fn via_service(pid: i32) -> bool {
    let mut cur = pid;
    for _ in 0..6 {
        if is_codex(cur) && proc::arguments(cur).is_some_and(|a| a.iter().any(|w| w == "app-server")) {
            return !proc::path(cur).is_some_and(|p| p.contains(".app/Contents/"));
        }
        let Some(up) = proc::parent(cur).filter(|p| *p > 1) else { return false };
        cur = up;
    }
    false
}

/// The chat's id in a call's `_meta`.
pub fn thread(meta: Option<&Value>) -> Option<String> {
    let id = meta?.get("threadId").or_else(|| meta?.get("x-codex-turn-metadata")?.get("thread_id"))?.as_str()?;
    is_uuid(id).then(|| id.to_lowercase())
}

/// A Codex on a screen.
struct Window {
    pid: i32,
    /// Seconds since 1970.
    started: f64,
    cwd: PathBuf,
    args: Vec<String>,
}

/// The chats matched so far, each to its window's process (its start too: a pid is used again).
static KNOWN: Mutex<Option<HashMap<String, (i32, f64)>>> = Mutex::new(None);

/// The session (of any build) whose terminal shows the chat `thread`.
pub fn session_of(host: &dyn Host, thread: &str) -> Option<String> {
    let windows = windows();
    let kept = {
        let mut known = KNOWN.lock();
        let known = known.get_or_insert_default();
        known.retain(|_, k| windows.iter().any(|w| (w.pid, w.started) == *k));
        known.clone()
    };
    let w = kept.get(thread).and_then(|k| windows.iter().find(|w| w.pid == k.0)).or_else(|| matching(host, thread, &windows, &kept))?;
    KNOWN.lock().get_or_insert_default().insert(thread.to_owned(), (w.pid, w.started));
    host.session_hosting(w.pid)
}

fn matching<'a>(host: &dyn Host, thread: &str, windows: &'a [Window], kept: &HashMap<String, (i32, f64)>) -> Option<&'a Window> {
    // `codex resume <id>`
    if let Some(w) = windows.iter().find(|w| w.args.iter().any(|a| a == thread)) {
        return Some(w);
    }
    let made = made(thread)?;
    let (cwd, from) = begun(&log_of(thread, made)?)?;
    if !from.contains("tui") {
        return None;
    }
    let here: Vec<&Window> = windows.iter().filter(|w| w.cwd == cwd).collect();
    // A new window begins its chat as it opens: the one that opened right before the chat did, and has no chat of its own yet.
    let fresh: Vec<&&Window> = here.iter().filter(|w| made >= w.started - 1.0 && made - w.started <= 10.0 && !kept.values().any(|k| k.0 == w.pid)).collect();
    if let [one] = fresh[..] {
        return Some(one);
    }
    // Its chat began later (/new, /resume): the only window in that folder.
    if let [one] = here[..] {
        return Some(one);
    }
    if !fresh.is_empty() {
        return None;
    }
    // Several: the one whose log the engine follows.
    let pid = send::targets(host, false).into_iter().find(|t| t.brief.conv_id.as_deref() == Some(thread))?.brief.pid?;
    here.into_iter().find(|w| w.pid == pid)
}

fn windows() -> Vec<Window> {
    let window = |pid: i32| {
        let info = proc::info(pid).filter(|i| i.mine && (cfg!(windows) || i.tty.is_some()))?;
        let args = proc::arguments(pid)?;
        // One that runs without the service runs its MCP servers itself.
        let alone = args.iter().take_while(|a| *a != "--").any(|a| a == "--no-daemon");
        if alone || args.iter().any(|a| a == "app-server" || a == "exec") {
            return None;
        }
        Some(Window { pid, started: info.started as f64 / 1e6, cwd: real(&proc::cwd(pid)?), args: args.iter().map(|a| a.to_lowercase()).collect() })
    };
    proc::all().into_iter().filter(|p| is_codex(*p)).filter_map(window).collect()
}

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// When the chat began, in seconds: its id is a UUIDv7, which opens with the time in milliseconds.
fn made(thread: &str) -> Option<f64> {
    let hex: String = thread.chars().filter(|c| *c != '-').collect();
    let ms = u64::from_str_radix(hex.get(..12)?, 16).ok()?;
    (hex.len() == 32 && hex.as_bytes()[12] == b'7').then_some(ms as f64 / 1000.0)
}

/// The chat's folder and what began it, from the first line of its log.
fn begun(log: &Path) -> Option<(PathBuf, String)> {
    let mut line = Vec::new();
    BufReader::new(std::fs::File::open(log).ok()?.take(512 << 10)).read_until(b'\n', &mut line).ok()?;
    let v: Value = serde_json::from_slice(&line).ok()?;
    let p = v.get("payload")?;
    Some((real(Path::new(p.get("cwd")?.as_str()?)), p.get("originator").and_then(Value::as_str).unwrap_or_default().to_lowercase()))
}

/// `sessions/<local day>/rollout-…-<id>.jsonl` in Codex's folder.
fn log_of(thread: &str, made: f64) -> Option<PathBuf> {
    let day = Local.timestamp_opt(made as i64, 0).single()?;
    [0, -1, 1].into_iter().find_map(|off| {
        let dir = paths::codex().join("sessions").join((day + Duration::days(off)).format("%Y/%m/%d").to_string());
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(&format!("{thread}.jsonl")))
    })
}
