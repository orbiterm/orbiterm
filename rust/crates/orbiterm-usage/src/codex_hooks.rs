//! Codex's approval prompts for the dashboard, as exact as Claude Code's own status: Codex runs our script on its hooks
//! (~/.codex/hooks.json, https://developers.openai.com/codex/hooks). A PermissionRequest (Codex is about to ask the user to
//! approve a command; it doesn't run for commands that need no approval) is kept by Codex session in `dir`; that
//! session's next tool output, stop, interrupt or prompt drops it. The script decides nothing, so Codex asks as usual.
//! Codex runs a new hook only once the user trusts it in its `/hooks`.
//!
//! On Windows Codex runs a hook with its shell, PowerShell (`powershell -NoProfile -Command "<command>"`; pwsh when it's
//! installed, cmd.exe /C without either), so the script is PowerShell's and a command is a plain program with its
//! arguments. The hooks that only drop a request start it only while one waits: cmd's `if exist` costs next to nothing,
//! and PostToolUse runs after every tool call.
//!
//! Another Orbiterm's hooks already there serve this copy too (`copies`): nothing is written, and the requests are read
//! from that copy's folder. Codex knows a hook it trusts by its place in the file, so no entry is ever taken out.

use crate::copies::{self, Folder, Owner};
use crate::support::{edit_object, read_object, read_text, sqlite_uri, write_script};
use orbiterm_base::shell::shell_quote;
use orbiterm_base::text::clip;
use orbiterm_base::paths;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What waits for the user's approval in one Codex session.
#[derive(Clone, Debug)]
pub struct Waiting {
    /// The command (or Codex's reason, or the tool).
    pub command: String,
    /// Since when, in ms.
    pub since: f64,
}

static FOLDER: Folder = Folder::new();

/// Where the script keeps the requests.
pub fn dir() -> PathBuf {
    FOLDER.get(other_copy).join("codex-waiting")
}

fn hooks_file() -> PathBuf {
    paths::codex().join("hooks.json")
}

fn owner(cmd: &str) -> Owner {
    copies::owner(cmd, &script_file(), "codex-waiting")
}

/// The data folder of another Orbiterm whose hooks Codex runs, when this copy's aren't there.
fn other_copy() -> Option<PathBuf> {
    let root = read_object(&hooks_file())?;
    let groups = root.get("hooks")?.get("PermissionRequest")?.as_array()?;
    let mut other = None;
    for cmd in groups.iter().filter_map(|g| g.get("hooks")?.as_array()).flatten().filter_map(|h| h.get("command")?.as_str()) {
        match owner(cmd) {
            Owner::Ours => return None,
            Owner::Other(dir) => other = other.or(Some(dir)),
            _ => {}
        }
    }
    other
}

fn script_file() -> PathBuf {
    paths::data().join(if cfg!(windows) { "codex-hook.ps1" } else { "codex-hook.sh" })
}

#[cfg(not(windows))]
const SCRIPT: &str = r#"#!/bin/sh
# Orbiterm: Codex runs this on its hooks (~/.codex/hooks.json), the event's JSON on stdin. A PermissionRequest
# (Codex is about to ask you to approve a command) is kept for the dashboard; the same session's next tool output, stop,
# interrupt or prompt drops it. It prints nothing: Codex decides nothing differently and asks as usual.
dir="$(cd "$(dirname "$0")" && pwd)/codex-waiting"
json=$(cat)
sid=$(printf '%s' "$json" | grep -o '"session_id"[[:space:]]*:[[:space:]]*"[A-Za-z0-9._-]*"' | head -n 1 | sed 's/.*"\([^"]*\)"$/\1/')
[ -n "$sid" ] || exit 0
if [ "$1" = PermissionRequest ]; then
  mkdir -p "$dir" 2>/dev/null
  printf '%s' "$json" > "$dir/.$sid.$$" && mv -f "$dir/.$sid.$$" "$dir/$sid.json"
else
  rm -f "$dir/$sid.json"
fi
exit 0
"#;

#[cfg(windows)]
const SCRIPT: &str = r#"# Orbiterm: Codex runs this on its hooks (~/.codex/hooks.json), the event's JSON on stdin. A PermissionRequest
# (Codex is about to ask you to approve a command) is kept for the dashboard; the same session's next tool output, stop,
# interrupt or prompt drops it. It prints nothing: Codex decides nothing differently and asks as usual.
$ErrorActionPreference = 'SilentlyContinue'
$dir = Join-Path (Split-Path -Parent $MyInvocation.MyCommand.Path) 'codex-waiting'
# The JSON's own bytes (UTF-8), not the console code page's reading of them.
$buf = New-Object IO.MemoryStream
[Console]::OpenStandardInput().CopyTo($buf)
$bytes = $buf.ToArray()
$m = [regex]::Match([Text.Encoding]::UTF8.GetString($bytes), '"session_id"\s*:\s*"([A-Za-z0-9._-]+)"')
if (-not $m.Success) { exit 0 }
$sid = $m.Groups[1].Value
$file = Join-Path $dir ($sid + '.json')
if ($args[0] -eq 'PermissionRequest') {
  [void][IO.Directory]::CreateDirectory($dir)
  $tmp = Join-Path $dir ('.' + $sid + '.' + $PID)
  [IO.File]::WriteAllBytes($tmp, $bytes)
  Move-Item -Force -LiteralPath $tmp -Destination $file
} else {
  Remove-Item -Force -LiteralPath $file
}
exit 0
"#;

/// The hooks it takes: PermissionRequest keeps a request (Codex waits for it, a moment), the others answer it (in the
/// background, Codex doesn't wait for them). Interrupt's can't be (Codex's rule: 1 s, at most 3): 3 on Windows, as
/// PowerShell can take over a second to start on a busy PC, and it only starts while a request waits.
const EVENTS: [(&str, bool); 5] =
    [("PermissionRequest", false), ("PostToolUse", true), ("Stop", true), ("Interrupt", false), ("UserPromptSubmit", true)];

fn timeout(event: &str) -> i64 {
    match (event, cfg!(windows)) {
        ("Interrupt", true) => 3,
        ("Interrupt", false) => 1,
        _ => 5,
    }
}

fn command(event: &str) -> String {
    let script = script_file().to_string_lossy().into_owned();
    if cfg!(windows) {
        let run = format!("powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{script}\"");
        if event == "PermissionRequest" {
            format!("{run} {event}")
        } else {
            format!("cmd.exe /d /c if exist \"{}\" {run} {event}", paths::data().join("codex-waiting").join("*.json").display())
        }
    } else {
        format!("/bin/sh {} {event}", shell_quote(&script))
    }
}

fn has_command(groups: &[Value], cmd: &str) -> bool {
    groups.iter().any(|g| g.get("hooks").and_then(Value::as_array).is_some_and(|h| h.iter().any(|h| h.get("command").and_then(Value::as_str) == Some(cmd))))
}

/// Writes the script and adds its hooks to Codex's hooks.json, next to the user's own; once there, nothing changes (a
/// changed hook would need trusting again). A hooks.json that doesn't read as JSON is left alone; without Codex, or with
/// another Orbiterm's hooks in it, nothing.
pub fn install() {
    if !paths::codex().exists() {
        return;
    }
    let other = other_copy();
    FOLDER.set(other.clone());
    if let Some(dir) = other {
        return tracing::info!("codex hooks: Codex runs those of the Orbiterm in {}, read from there", dir.display());
    }
    if let Err(e) = std::fs::create_dir_all(dir()) {
        return tracing::warn!("codex hooks: cannot make {}: {e}", dir().display());
    }
    let script = script_file();
    if read_text(&script).as_deref() != Some(SCRIPT)
        && let Err(e) = write_script(&script, SCRIPT) {
            return tracing::warn!("codex hooks: cannot write {}: {e}", script.display());
        }
    if let Err(e) = edit_object(&hooks_file(), true, add_hooks) {
        tracing::warn!("codex hooks: cannot write {}: {e}", hooks_file().display());
    }
}

/// The app's hooks into Codex's file; whether anything changed. What the user wrote as something else than hooks.json's
/// objects and lists stays theirs.
fn add_hooks(root: &mut Map<String, Value>) -> bool {
    let Some(hooks) = root.entry("hooks").or_insert_with(|| json!({})).as_object_mut() else {
        tracing::warn!("codex hooks: the \"hooks\" in {} is no object, left as it is", hooks_file().display());
        return false;
    };
    let mut changed = false;
    for (event, background) in EVENTS {
        let cmd = command(event);
        let Some(groups) = hooks.entry(event).or_insert_with(|| json!([])).as_array_mut() else { continue };
        if has_command(groups, &cmd) {
            continue;
        }
        let mut handler = json!({"type": "command", "command": cmd, "timeout": timeout(event)});
        if background {
            handler["async"] = json!(true);
        }
        // An earlier version's own hook (written differently) or one of an Orbiterm that is gone: replaced where it is.
        let stale = |h: &&mut Value| h.get("command").and_then(Value::as_str).is_some_and(|c| matches!(owner(c), Owner::Ours | Owner::Gone));
        let old = groups.iter_mut().filter_map(|g| g.get_mut("hooks").and_then(Value::as_array_mut)).flatten().find(stale);
        match old {
            Some(old) => *old = handler,
            None => groups.push(json!({"hooks": [handler]})),
        }
        changed = true;
    }
    changed
}

/// What waits for the user's approval now, by Codex session id: the command (or Codex's reason, or the tool) and since
/// when (ms). One a day old was left by a Codex that quit while asking, and goes.
pub fn waiting() -> HashMap<String, Waiting> {
    let mut out = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir()) else { return out };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.starts_with('.') {
            continue;
        }
        let path = e.path();
        let Some(mtime) = paths::modified_ms(&path) else { continue };
        if orbiterm_base::now_ms() - mtime > 86_400_000.0 {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let mut what = String::new();
        if let Some(text) = read_text(&path)
            && let Ok(j) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
                let input = j.get("tool_input").filter(|i| i.is_object()).cloned().unwrap_or(Value::Null);
                let command = match input.get("command") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Array(words)) => words.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
                    _ => String::new(),
                };
                let description = input.get("description").and_then(Value::as_str).unwrap_or("").to_owned();
                let tool = j.get("tool_name").and_then(Value::as_str).unwrap_or("").to_owned();
                what = [command, description, tool].into_iter().find(|c| !c.is_empty()).unwrap_or_default();
            }
        out.insert(name[..name.len() - 5].to_owned(), Waiting { command: clip(&what.replace('\n', " "), 120), since: mtime });
    }
    out
}

/// Codex's own log (a SQLite database it writes as things happen), where the moment the user answers is.
pub fn log_database() -> PathBuf {
    paths::codex().join("logs_2.sqlite")
}

/// Whether the user has answered a request made at `since` (ms), as Codex's own log says: its session's approval of a
/// command, a patch or an MCP server's question (`operation="exec_approval"` … `decision: approved`), or an interrupt.
pub fn answered(session: &str, since: f64) -> bool {
    answered_in(&log_database(), session, since)
}

pub fn answered_in(log: &Path, session: &str, since: f64) -> bool {
    if !log.exists() {
        return false;
    }
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI;
    let Ok(conn) = rusqlite::Connection::open_with_flags(sqlite_uri(log, "mode=ro"), flags) else { return false };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(200));
    let sql = "SELECT 1 FROM logs WHERE thread_id = ?1 AND ts >= ?2 AND target = 'codex_core::session::handlers'
          AND (feedback_log_body LIKE '%operation=\"exec_approval\"%' OR feedback_log_body LIKE '%operation=\"patch_approval\"%'
            OR feedback_log_body LIKE '%operation=\"resolve_elicitation\"%' OR feedback_log_body LIKE '%operation=\"interrupt\"%')
          AND ts * 1000 + ts_nanos / 1000000 > ?3
        LIMIT 1";
    let Ok(mut stmt) = conn.prepare(sql) else { return false };
    stmt.exists(rusqlite::params![session, (since / 1000.0) as i64 - 1, since]).unwrap_or(false)
}

/// Drops a request once answered (Codex's own hooks that would drop it run only once trusted), unless a newer one has
/// taken its place meanwhile.
pub fn drop_request(session: &str, since: f64) {
    let path = dir().join(format!("{session}.json"));
    if paths::modified_ms(&path).is_some_and(|m| (m - since).abs() < 1.0) {
        let _ = std::fs::remove_file(path);
    }
}

/// A Codex session's id, from its log's name (rollout-2026-11-09T23-47-11-<session id>.jsonl).
pub fn session_of_log(path: &str) -> Option<String> {
    let name = path.rsplit(['/', '\\']).next()?;
    if !name.starts_with("rollout-") || !name.ends_with(".jsonl") || name.chars().count() <= 42 {
        return None;
    }
    let stem: Vec<char> = name[..name.len() - 6].chars().collect();
    Some(stem[stem.len().saturating_sub(36)..].iter().collect())
}
