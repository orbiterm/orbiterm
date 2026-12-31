//! What comes back after an update's restart or a crash: every live terminal session of the app, with the AI conversation running in
//! it, in `sessions-<prefix>.json` next to the app's other data (0600). Written whenever it changes, deleted when the app quits for
//! good, written once more with reason "update" when it restarts to update. And the rules by which a session comes back: when an AI
//! is resumed, with which command, and what is not resumed twice.

use crate::launch::{Tool, resuming_note};
use crate::util::{is_dir, last_part};
use orbiterm_base::{now_ms, paths, prefs, proc, t, tp};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// This app's own sessions: `atlr-<uuid>`.
pub const OWN_PREFIX: &str = "atlr-";

/// The prefix of this build's session names: the installed app's is `atl-`, its staging build's `atls-`, a development run's `atld-`,
/// this app's `atlr-`. Each build keeps its own sessions, so it never ends another's (the installed app's Clean Up goes by it).
/// `ORBITERM_SESSION_PREFIX` (ending in "-", and not the start of another build's) picks another, as a demo recording does.
pub fn prefix() -> String {
    const ALL: [&str; 4] = ["atl-", "atls-", "atld-", OWN_PREFIX];
    match std::env::var("ORBITERM_SESSION_PREFIX") {
        Ok(p) if p.len() > 1 && p.ends_with('-') && !ALL.iter().any(|a| p.starts_with(a) || a.starts_with(p.as_str())) => p,
        _ => OWN_PREFIX.into(),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ai {
    pub tool: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub cwd: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai: Option<Ai>,
    /// The Claude account it ran with (None: the default one, and what a file from an older build says).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub v: u32,
    /// "running" (what a crash leaves) or "update".
    pub reason: String,
    pub sessions: Vec<Entry>,
}

impl SessionSnapshot {
    pub fn new(reason: &str, sessions: Vec<Entry>) -> Self {
        Self { v: 1, reason: reason.into(), sessions }
    }

    pub fn path() -> PathBuf {
        let p = prefix();
        paths::data().join(format!("sessions-{}.json", p.trim_end_matches('-')))
    }

    pub fn read() -> Option<Self> {
        Self::read_from(&Self::path())
    }

    pub fn read_from(path: &Path) -> Option<Self> {
        let s: Self = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        (s.v == 1).then_some(s)
    }

    /// Written (0600, whole or not at all); an empty one deletes the file.
    pub fn write(&self) -> anyhow::Result<()> {
        self.write_to(&Self::path())
    }

    pub fn write_to(&self, path: &Path) -> anyhow::Result<()> {
        if self.sessions.is_empty() {
            Self::delete_at(path);
            return Ok(());
        }
        paths::write_private(path, &serde_json::to_vec(self)?)?;
        Ok(())
    }

    pub fn delete() {
        Self::delete_at(&Self::path());
    }

    fn delete_at(path: &Path) {
        if let Err(e) = std::fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("cannot delete {}: {e}", path.display());
        }
    }
}

// ---------- what a session runs ----------

/// What a terminal session runs now, as the window manager sees it.
#[derive(Clone, Debug, Default)]
pub struct SessionState {
    /// The AI it was started to resume (or the one seen under its shell), for the snapshot.
    pub ai: Option<(Tool, String)>,
    /// An AI (the one in `ai`) was seen running under the shell: from then on the AI leaving ends its being resumed, instead of
    /// waiting for it to show up.
    pub ai_seen: bool,
    /// When it started, or last restarted with another Claude account (ms).
    pub started: f64,
}

/// How long after a start the AI may take to show under the shell (ms).
pub const AI_SHOWS: f64 = 15_000.0;

/// The live AI nearest the session's shell, as its brief says.
pub struct NearestBrief {
    /// Claude's session id, or the live id of another tool ("ai:<pid>:<start>").
    pub id: String,
    /// "Codex", "Antigravity", "Cursor" or the Claude's own name.
    pub name: String,
    pub conv_id: Option<String>,
}

/// The one place that decides what AI a session of the app runs now, for the snapshot and for what a restart would cut off. The AI
/// under its shell (a brief gives its conversation: Claude's id, Codex's, Antigravity's and Cursor's `conv_id`; once known it is kept
/// in `state.ai` while a process of that tool still runs under the shell, so a later gap in the briefs doesn't lose it).
/// `tool_runs`: a process of that tool runs under the shell.
pub fn inspect(state: &mut SessionState, nearest: Option<&NearestBrief>, tool_runs: impl Fn(Tool) -> bool, now: f64) {
    // The session's own AI is the one nearest its shell: a Codex that Claude runs through its Bash tool is under the same shell,
    // further down.
    if let Some(b) = nearest {
        let found = if !b.id.starts_with("ai:") {
            Some((Tool::Claude, b.id.clone()))
        } else {
            b.conv_id.as_ref().and_then(|c| match b.name.as_str() {
                "Codex" => Some((Tool::Codex, c.clone())),
                "Antigravity" => Some((Tool::Agy, c.clone())),
                "Cursor" => Some((Tool::Cursor, c.clone())),
                _ => None,
            })
        };
        // A nested AI of another tool never replaces the one the session runs while that one still runs.
        if let Some(found) = found
            && !state.ai.as_ref().is_some_and(|(tool, _)| *tool != found.0 && tool_runs(*tool))
        {
            state.ai = Some(found);
        }
    }
    if let Some((tool, _)) = &state.ai {
        if tool_runs(*tool) {
            state.ai_seen = true;
        } else if state.ai_seen || now - state.started > AI_SHOWS {
            // It quit (or never started): not resumed.
            state.ai = None;
            state.ai_seen = false;
        }
    }
}

/// One live session of the app, as the snapshot asks about it.
#[derive(Clone)]
pub struct LiveSession {
    pub name: String,
    /// The folder it was started in.
    pub cwd: String,
    /// The folder its shell is in now.
    pub shell_cwd: Option<String>,
    pub account: Option<String>,
    pub ai: Option<(Tool, String)>,
    /// The nearest brief's folder and title.
    pub brief_cwd: Option<String>,
    pub brief_title: Option<String>,
}

/// Every terminal session of the app with the AI conversation running in it, the sessions by name.
pub fn current_snapshot(reason: &str, mut sessions: Vec<LiveSession>) -> SessionSnapshot {
    sessions.sort_by(|a, b| a.name.cmp(&b.name));
    let entries = sessions
        .into_iter()
        .map(|s| {
            let folder = s.brief_cwd.filter(|c| !c.is_empty()).or(s.shell_cwd).unwrap_or(s.cwd);
            let title = s.brief_title.filter(|t| !t.is_empty()).unwrap_or_else(|| last_part(&folder));
            Entry { name: s.name, cwd: folder, title, ai: s.ai.map(|(t, id)| Ai { tool: t.key().into(), id }), account: s.account }
        })
        .collect();
    SessionSnapshot::new(reason, entries)
}

// ---------- coming back ----------

fn restore_key() -> String {
    format!("restoreStartedAt-{}", prefix().trim_end_matches('-'))
}

/// At a launch with a snapshot: whether the previous run died within a minute of restoring (the mark is cleared a minute after a
/// restore): resuming the AI again could loop, so the sessions come back as plain shells. Sets the mark now; the caller clears it
/// 60 seconds later with `end_restore_mark`. Without a snapshot the mark is cleared at once.
pub fn begin_restore(snapshot_present: bool) -> bool {
    let key = restore_key();
    let looping = snapshot_present && prefs::get(&key).is_some();
    if snapshot_present {
        prefs::set(&key, now_ms() / 1000.0);
    } else {
        prefs::remove(&key);
    }
    looping
}

pub fn end_restore_mark() {
    prefs::remove(&restore_key());
}

/// One session that starts again.
#[derive(Clone, Debug)]
pub struct Restored {
    pub name: String,
    /// The folder it comes back in (the home folder when its own is gone).
    pub cwd: String,
    /// What the shell runs first (`claudeArgs`), None for a plain shell.
    pub args: Option<Vec<String>>,
    /// The AI it resumes, for the snapshot until one shows under the shell.
    pub resumed: Option<(Tool, String)>,
    /// The dimmed line shown over what it showed before: why, and whether its AI chat resumes.
    pub notice: String,
    pub title: String,
    pub account: Option<String>,
    /// The conversation of a resumed Claude (the window's session id), else None.
    pub claude_session_id: Option<String>,
}

/// The snapshot's sessions start again, each in a pty of its own, with a dimmed note on top: why, and whether its AI chat resumes.
/// After a crash a conversation that still runs somewhere (`elsewhere`) isn't resumed a second time (Claude would fork it): a plain
/// shell then. `looping`: they come back as plain shells with how to resume by hand. `live`: sessions of this run already (not
/// started again). Only this build's sessions (`prefix`) come back.
pub fn plan_restore(snapshot: &SessionSnapshot, elsewhere: &HashSet<String>, looping: bool, live: &HashSet<String>) -> Vec<Restored> {
    let why = if looping {
        t("dialog.restored.loop")
    } else if snapshot.reason == "update" {
        t("dialog.restored.update")
    } else {
        t("dialog.restored.crash")
    };
    let pre = prefix();
    let mut out = Vec::new();
    for e in snapshot.sessions.iter().filter(|e| e.name.starts_with(&pre) && !live.contains(&e.name)) {
        let cwd = if is_dir(&e.cwd) { e.cwd.clone() } else { paths::home().to_string_lossy().into_owned() };
        let mut args: Option<Vec<String>> = None;
        let mut resumed: Option<(Tool, String)> = None;
        let mut what = t("dialog.restored.shellStopped");
        if let Some(a) = &e.ai {
            let tool = Tool::from_key(&a.tool);
            args = tool.map(|t| t.resume_args(&a.id));
            if let Some(tool) = tool.filter(|_| args.is_some()) {
                if looping {
                    // Said how to resume it by hand instead.
                    args = None;
                    what = tp("dialog.restored.resumeWith", &[("command", &format!("{}{}", tool.resume_prefix(), a.id))]);
                } else if elsewhere.contains(&a.id) {
                    args = None;
                    what = t("dialog.restored.elsewhere");
                } else {
                    resumed = Some((tool, a.id.clone()));
                    what = resuming_note(&a.tool);
                }
            }
        }
        out.push(Restored {
            name: e.name.clone(),
            cwd,
            claude_session_id: resumed.as_ref().filter(|(t, _)| *t == Tool::Claude).map(|(_, id)| id.clone()),
            args,
            resumed,
            notice: format!("{why}{what}"),
            title: e.title.clone(),
            account: e.account.clone(),
        });
    }
    out
}

/// The snapshot's AI conversations that run somewhere right now (so not in a session of this app: it just started): a Claude with a
/// live entry in its session registry (`<claude folder>/sessions/<pid>.json`), a Codex, Antigravity or Cursor process with the id in
/// its arguments. Reads processes (call it off the main thread).
pub fn running_elsewhere(snapshot: &SessionSnapshot, registry: &Path) -> HashSet<String> {
    // After an update's restart nothing runs elsewhere: the sessions were just ended.
    if snapshot.reason == "update" {
        return HashSet::new();
    }
    let wanted: Vec<&Ai> = snapshot.sessions.iter().filter_map(|s| s.ai.as_ref()).collect();
    let mut found = HashSet::new();
    let claude_ids: HashSet<&str> = wanted.iter().filter(|a| a.tool == "claude").map(|a| a.id.as_str()).collect();
    // Another Claude account's chats have their entries in its own folder.
    let mut registries = vec![registry.to_path_buf()];
    registries.extend(crate::accounts::ClaudeAccounts::all().into_iter().filter_map(|a| Some(Path::new(&a.dir?).join("sessions"))));
    if !claude_ids.is_empty() {
        for file in registries.iter().filter_map(|d| std::fs::read_dir(d).ok()).flat_map(|d| d.flatten()) {
            let name = file.file_name().to_string_lossy().into_owned();
            let Some(stem) = name.strip_suffix(".json") else { continue };
            let Ok(bytes) = std::fs::read(file.path()) else { continue };
            let Ok(entry) = serde_json::from_slice::<serde_json::Value>(&bytes) else { continue };
            let Some(sid) = entry.get("sessionId").and_then(|s| s.as_str()).filter(|s| claude_ids.contains(s)) else { continue };
            let pid = entry.get("pid").and_then(|p| p.as_i64()).or_else(|| stem.parse().ok()).unwrap_or(0);
            if pid > 0 && proc::info(pid as proc::Pid).is_some() {
                found.insert(sid.to_owned());
            }
        }
    }
    let others: Vec<&str> = wanted.iter().filter(|a| a.tool != "claude").map(|a| a.id.as_str()).collect();
    if !others.is_empty() {
        let me = std::process::id() as proc::Pid;
        for pid in proc::all().into_iter().filter(|p| *p != me) {
            let Some(args) = proc::arguments(pid) else { continue };
            for id in &others {
                if args.iter().any(|a| a.contains(id)) {
                    found.insert((*id).to_owned());
                }
            }
        }
    }
    found
}

// ---------- history across restarts ----------

fn history_dir() -> PathBuf {
    let dir = paths::data().join("history");
    paths::make_private(&dir);
    dir
}

/// Each window's scrollback is kept on quit (`rows`: the rows on screen, which the new shell repaints), and the new window takes it
/// back before it starts.
pub fn save_history(name: &str, text: &str, rows: usize) -> std::io::Result<()> {
    paths::write_private(&history_dir().join(format!("{name}.txt")), format!("{rows}\n{text}").as_bytes())
}

/// The kept scrollback (without the rows that were on screen), once: the file goes.
pub fn take_history(name: &str) -> Vec<String> {
    let path = history_dir().join(format!("{name}.txt"));
    let text = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    let Ok(text) = text else { return Vec::new() };
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let Ok(rows) = lines.remove(0).trim().parse::<usize>() else { return Vec::new() };
    for l in &mut lines {
        l.truncate(l.trim_end_matches(' ').len());
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.truncate(lines.len().saturating_sub(rows));
    let first = lines.iter().position(|l| !l.is_empty()).unwrap_or(lines.len());
    lines.drain(..first);
    let from = lines.len().saturating_sub(10_000);
    lines.split_off(from)
}

pub fn forget_history(name: &str) {
    let _ = std::fs::remove_file(history_dir().join(format!("{name}.txt")));
}
