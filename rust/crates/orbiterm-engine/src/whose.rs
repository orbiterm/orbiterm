//! Which conversation an AI that runs right now is in, from what the AI itself leaves behind: Claude's registry entry, Codex's log
//! database, Antigravity's log, the pointer Cursor's hooks write, else the words it was started with. No answer where two
//! conversations would fit: a plain shell is better than somebody else's chat.

use std::path::{Path, PathBuf};

use chrono::{Duration, Local};
use orbiterm_base::proc::{self, Pid};
use orbiterm_usage::{codex_hooks, cursor_hooks};
use serde_json::Value;

use crate::agy;
use crate::chat_paths::is_session_id;
use crate::codex::{codex_sessions_root, same_folder};
use crate::sqlite::{agy_open, agy_rows};
use orbiterm_base::ais::{is_claude, other_ai};
use orbiterm_usage::support::parse_iso;

#[derive(Clone, Debug, PartialEq)]
pub struct Whose {
    /// "claude", "codex", "agy" or "cursor".
    pub tool: &'static str,
    pub id: String,
    /// The folder it works in.
    pub cwd: Option<String>,
}

/// The conversation of the AI nearest a shell (a launcher and the program it starts are the same AI). `claude_dirs`: the folders of
/// the Claude accounts.
pub fn under(shell: Pid, claude_dirs: &[PathBuf]) -> Option<Whose> {
    let below = proc::descendants(shell, 8);
    let tool = below.iter().find_map(|p| tool_of(*p))?;
    below.into_iter().filter(|p| tool_of(*p) == Some(tool)).find_map(|p| conversation(tool, p, claude_dirs))
}

fn tool_of(pid: Pid) -> Option<&'static str> {
    if is_claude(pid) {
        return Some("claude");
    }
    match other_ai(pid)? {
        "Codex" => Some("codex"),
        "Antigravity" => Some("agy"),
        "Cursor" => Some("cursor"),
        _ => None,
    }
}

fn conversation(tool: &'static str, pid: Pid, claude_dirs: &[PathBuf]) -> Option<Whose> {
    // In milliseconds, as the files' times are compared.
    let since = proc::info(pid)?.started as f64 / 1000.0;
    let mut cwd = proc::cwd(pid).map(|p| p.to_string_lossy().into_owned());
    let own = match tool {
        "claude" => registered(pid, since, claude_dirs).map(|(id, folder)| {
            cwd = folder.or(cwd.take());
            id
        }),
        "codex" => codex_logged(&codex_hooks::log_database(), pid, since).map(|(id, _)| id),
        "agy" => agy_logged(&agy::agy_root(), pid, since),
        _ => cursor_hooks::conversation(pid as u32, since),
    };
    let id = own.or_else(|| asked_for(&proc::arguments(pid)?)).or_else(|| (tool == "codex").then(|| only_rollout(cwd.as_deref()?, since)).flatten())?;
    // It goes on a command line: nothing but an id, whatever a file says.
    is_session_id(&id).then_some(Whose { tool, id, cwd })
}

/// A Claude's entry in an account's registry, written since it started: its session and its folder.
fn registered(pid: Pid, since: f64, claude_dirs: &[PathBuf]) -> Option<(String, Option<String>)> {
    claude_dirs.iter().find_map(|d| {
        let file = d.join("sessions").join(format!("{pid}.json"));
        if written(&file)? < since - 5000.0 {
            return None;
        }
        let entry: Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
        let cwd = entry.get("cwd").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_owned);
        Some((entry.get("sessionId")?.as_str()?.to_owned(), cwd))
    })
}

fn written(file: &Path) -> Option<f64> {
    Some(file.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64() * 1000.0)
}

/// Codex's log database names each thread with the process it is in. Of a process' threads the one with a log of its own is the
/// user's (the others make titles and the like), the last one it wrote about the one on the screen.
fn codex_logged(database: &Path, pid: Pid, since: f64) -> Option<(String, String)> {
    let db = agy_open(&database.to_string_lossy())?;
    let (process, from) = (format!("pid:{pid}:%"), format!("{}", since / 1000.0 - 5.0));
    let mut threads = Vec::new();
    // Bound as text: the column is a number, so it is compared as one.
    let sql = "SELECT thread_id FROM logs WHERE process_uuid LIKE ?1 AND ts >= CAST(?2 AS REAL) AND thread_id IS NOT NULL GROUP BY thread_id ORDER BY max(id) DESC";
    agy_rows(&db, sql, &[&process, &from], |col| {
        threads.push(col(0));
        true
    });
    let logs = if threads.is_empty() { Vec::new() } else { rollouts(None) };
    threads.into_iter().find_map(|t| {
        let log = logs.iter().find(|l| codex_hooks::session_of_log(l).as_ref() == Some(&t) && begun(l).is_some_and(|b| !b.helper))?.clone();
        Some((t, log))
    })
}

/// The log a Codex without a background service writes itself: `known` for as long as it goes on with that one. The first one, when a
/// subagent's is open beside it.
#[cfg(target_os = "macos")]
pub(crate) fn own_rollout(pid: Pid, _since: f64, known: Option<&str>) -> Option<String> {
    let mut open: Vec<String> = std::iter::once(pid).chain(proc::children(pid)).flat_map(proc::open_files).filter(|p| p.contains("/rollout-") && p.ends_with(".jsonl")).collect();
    open.sort();
    if known.is_some_and(|k| open.iter().any(|o| o == k)) { known.map(str::to_owned) } else { open.into_iter().next() }
}

/// (Windows doesn't say which files a process has open; Codex's database names its processes.)
#[cfg(windows)]
pub(crate) fn own_rollout(pid: Pid, since: f64, _known: Option<&str>) -> Option<String> {
    std::iter::once(pid).chain(proc::children(pid)).find_map(|p| codex_logged(&codex_hooks::log_database(), p, since)).map(|(_, log)| log)
}

/// The log of the conversation a Codex was started on (`codex resume <id>`), known before it writes there again.
pub(crate) fn resumed_rollout(pid: Pid) -> Option<String> {
    let id = asked_for(&proc::arguments(pid)?)?;
    rollouts(None).into_iter().find(|l| codex_hooks::session_of_log(l).as_ref() == Some(&id))
}

/// Codex's logs, those of the last week or all.
fn rollouts(days: Option<i64>) -> Vec<String> {
    let mut dirs = vec![PathBuf::from(codex_sessions_root())];
    if let Some(days) = days {
        let day = |back| (Local::now() - Duration::days(back)).format("%Y/%m/%d").to_string();
        dirs = (0..days).map(|back| dirs[0].join(day(back))).collect();
    } else {
        // Year, month, day.
        for _ in 0..3 {
            dirs = dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flat_map(|d| d.flatten()).map(|e| e.path()).collect();
        }
    }
    dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flat_map(|d| d.flatten()).map(|e| e.path().to_string_lossy().into_owned()).filter(|p| p.ends_with(".jsonl")).collect()
}

struct Begun {
    /// When (ms) and in which folder.
    at: f64,
    cwd: String,
    /// A subagent's, not a chat of the user's.
    helper: bool,
}

/// What the first line of a Codex log says.
fn begun(log: &str) -> Option<Begun> {
    use std::io::{BufRead, Read};
    let mut line = Vec::new();
    std::io::BufReader::new(std::fs::File::open(log).ok()?).take(1 << 20).read_until(b'\n', &mut line).ok()?;
    let first: Value = serde_json::from_slice(&line).ok()?;
    let p = first.get("payload")?;
    Some(Begun { at: parse_iso(p.get("timestamp").or(first.get("timestamp")).and_then(Value::as_str)), cwd: p.get("cwd")?.as_str()?.to_owned(), helper: p.get("source").is_some_and(|s| s.get("subagent").is_some()) })
}

/// An older Codex, which keeps no such database: the only conversation begun in its folder since it started, if it began with it.
/// More than one, and it can't be told which.
fn only_rollout(cwd: &str, since: f64) -> Option<String> {
    let mut later = rollouts(Some(7)).into_iter().filter_map(|log| Some((begun(&log).filter(|b| !b.helper && b.at > since - 2000.0 && same_folder(&b.cwd, cwd))?.at, log)));
    let (at, log) = later.next()?;
    (later.next().is_none() && at < since + 15_000.0).then(|| codex_hooks::session_of_log(&log)).flatten()
}

/// The conversation an Antigravity CLI's own log says the last prompt went to.
fn agy_logged(root: &str, pid: Pid, since: f64) -> Option<String> {
    let log = std::fs::read(agy::log_of(root, pid, since)?).ok()?;
    String::from_utf8_lossy(&log).lines().rev().find_map(agy::sent_to)
}

/// The conversation an AI was started to resume, from its words.
fn asked_for(args: &[String]) -> Option<String> {
    let at = args.iter().position(|a| matches!(a.as_str(), "resume" | "--resume" | "-r" | "--conversation"));
    let given = at.and_then(|at| args.get(at + 1)).map(String::as_str);
    given.or_else(|| args.iter().find_map(|a| a.strip_prefix("--resume=").or_else(|| a.strip_prefix("--conversation=")))).filter(|id| is_session_id(id)).map(str::to_owned)
}
