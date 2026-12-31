//! The AIs that can work for one another. Everything the helpers' code knows of a single AI is its row here; the code itself treats
//! them all alike and names none. A new AI is one new row.
//!
//! Sources of the command lines: Claude Code, Codex, Antigravity and Cursor: `--help` of the installed ones (claude [prompt],
//! codex [PROMPT], agy --prompt-interactive, cursor-agent [prompt...]); Gemini CLI: docs/cli/cli-reference.md of
//! google-gemini/gemini-cli (`--prompt-interactive`/`-i`); Factory Droid: docs.factory.com CLI reference (`droid "prompt"`); GitHub
//! Copilot CLI: its command reference (`-i`/`--interactive`); Kiro: kiro.dev CLI commands (`kiro-cli chat "question"`); Augment:
//! docs.augmentcode.com CLI reference (`auggie "instruction"`). Only the first four were run. Left out, with no documented way to
//! start interactively on a first prompt: Aider, Amp, Crush, Grok, Kimi, Plandex, Cline, Kilo Code, OpenCode, Qwen Code.

use crate::mcp::{Host, reply};
use orbiterm_base::ais::{is_claude, other_ai};
use orbiterm_base::program;
use parking_lot::Mutex;
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct Agent {
    /// What the tools call it, what the user reads, the name the dashboard knows it by, and its command.
    pub key: &'static str,
    pub title: &'static str,
    pub proc: &'static str,
    pub binary: &'static str,
    /// Other names it is asked for by.
    pub aliases: &'static [&'static str],
    /// The session tools reach it too, not only the helpers'.
    pub sessions: bool,
    /// Options it is started with when its `--help` lists them.
    pub wants: &'static [&'static str],
    /// Its option for the model, when it has one.
    pub model: Option<&'static str>,
    /// How many seconds it waits for a tool's answer, with room to spare. Under the bridge's own limit (`bridge::LIMIT`).
    pub patience: u64,
    /// It draws its caret itself, as one inverse cell, and only while its terminal has the keyboard.
    pub own_caret: bool,
    /// Its last reply, by the session's id; None for one that keeps no record Orbiterm reads.
    pub reply: Option<fn(&dyn Host, &str) -> Option<String>>,
    /// Its arguments for an interactive chat that starts on this first prompt. The prompt never starts with "-" (`tools::start`).
    pub prompt: fn(String) -> Vec<String>,
}

fn after_dashes(task: String) -> Vec<String> {
    vec!["--".into(), task]
}

fn interactive(task: String) -> Vec<String> {
    vec![format!("--prompt-interactive={task}")]
}

const PLAIN: Agent = Agent {
    key: "",
    title: "",
    proc: "",
    binary: "",
    aliases: &[],
    sessions: false,
    wants: &[],
    model: None,
    patience: 45,
    own_caret: false,
    reply: None,
    prompt: |task| vec![task],
};

pub static ALL: [Agent; 9] = [
    Agent {
        key: "claude", title: "Claude", proc: "Claude Code", binary: "claude", aliases: &["claude code", "claude-code"], sessions: true,
        model: Some("--model"), patience: 170, reply: Some(|host, id| host.claude_reply(id)), prompt: after_dashes, ..PLAIN
    },
    // Without its background service its tools run under its own process, so a call from it is known by its terminal.
    Agent {
        key: "codex", title: "Codex", proc: "Codex", binary: "codex", sessions: true, wants: &["--no-daemon"], model: Some("--model"),
        reply: Some(|host, id| reply::codex(&host.log_path(id)?)), prompt: after_dashes, ..PLAIN
    },
    Agent {
        key: "agy", title: "Antigravity", proc: "Antigravity", binary: "agy", aliases: &["antigravity"], sessions: true, model: Some("--model"),
        reply: Some(|host, id| reply::agy(&host.log_path(id)?)), prompt: interactive, ..PLAIN
    },
    Agent {
        key: "cursor", title: "Cursor", proc: "Cursor", binary: "cursor-agent", aliases: &["cursor agent"], sessions: true, model: Some("--model"),
        own_caret: true, reply: Some(|host, id| reply::cursor(&host.log_path(id)?)), prompt: after_dashes, ..PLAIN
    },
    Agent { key: "gemini", title: "Gemini", proc: "Gemini", binary: "gemini", model: Some("--model"), prompt: interactive, ..PLAIN },
    Agent { key: "droid", title: "Droid", proc: "Droid", binary: "droid", ..PLAIN },
    Agent { key: "copilot", title: "Copilot", proc: "Copilot", binary: "copilot", prompt: |task| vec!["--interactive".into(), task], ..PLAIN },
    Agent { key: "kiro", title: "Kiro", proc: "Kiro", binary: "kiro-cli", prompt: |task| vec!["chat".into(), task], ..PLAIN },
    Agent { key: "auggie", title: "Auggie", proc: "Auggie", binary: "auggie", ..PLAIN },
];

/// By any name it goes by.
pub fn named(raw: &str) -> Option<&'static Agent> {
    let s = raw.trim().to_lowercase();
    ALL.iter().find(|a| a.key == s || a.binary == s || a.aliases.contains(&s.as_str()))
}

/// By the dashboard's name for it.
pub fn of_proc(name: &str) -> Option<&'static Agent> {
    ALL.iter().find(|a| a.proc == name)
}

/// The one this process is; None when it is none of them.
pub fn running(pid: i32) -> Option<&'static Agent> {
    if is_claude(pid) { named("claude") } else { other_ai(pid).and_then(of_proc) }
}

impl Agent {
    /// The command line of a chat that starts on this task.
    pub fn command(&self, task: String, model: Option<String>) -> Vec<String> {
        let mut words = vec![self.binary.to_owned()];
        let found = FOUND.lock();
        words.extend(self.wants.iter().filter(|w| found.as_ref().is_some_and(|f| f.options.contains(&(self.key, **w)))).map(|w| (*w).to_owned()));
        if let (Some(option), Some(name)) = (self.model, model) {
            words.extend([option.to_owned(), name]);
        }
        words.extend((self.prompt)(task));
        words
    }
}

/// The AIs this computer has, and which of their `wants` their `--help` lists.
struct Found {
    at: Instant,
    agents: Vec<&'static Agent>,
    options: Vec<(&'static str, &'static str)>,
}

static FOUND: Mutex<Option<Found>> = Mutex::new(None);
const REMEMBERED: Duration = Duration::from_secs(300);
const LIMIT: Duration = Duration::from_secs(10);

/// Those a chat opened from the menu would find, in the table's order. Takes a moment (not on the window's thread); remembered
/// for five minutes.
pub fn installed() -> Vec<&'static Agent> {
    if let Some(f) = FOUND.lock().as_ref().filter(|f| f.at.elapsed() < REMEMBERED) {
        return f.agents.clone();
    }
    let found = look();
    let agents = found.agents.clone();
    *FOUND.lock() = Some(found);
    agents
}

/// What was last found, however long ago; before the first look the ones the session tools reach.
pub fn known() -> Vec<&'static Agent> {
    FOUND.lock().as_ref().filter(|f| !f.agents.is_empty()).map_or_else(|| ALL.iter().filter(|a| a.sessions).collect(), |f| f.agents.clone())
}

/// One run of the user's login shell for all of them.
#[cfg(not(windows))]
fn look() -> Found {
    use orbiterm_base::shell;
    let script: Vec<String> = ALL
        .iter()
        .map(|a| {
            let name = shell::quote(a.binary);
            let wants: String = a.wants.iter().map(|w| format!("; {name} --help 2>/dev/null | grep -q -- {} && echo {}", shell::quote(w), shell::quote(&format!("{} {w}", a.binary)))).collect();
            format!("if command -v -- {name} >/dev/null 2>&1; then echo {name}{wants}; fi")
        })
        .collect();
    let mut cmd = Command::new(shell::user_shell());
    cmd.args(["-ilc", &format!("{}; true", script.join("; "))]);
    let out = program::run(&mut cmd, LIMIT, true).map(|(_, out)| String::from_utf8_lossy(&out).into_owned()).unwrap_or_default();
    let has = |line: &str| out.lines().any(|l| l.trim() == line);
    let agents: Vec<_> = ALL.iter().filter(|a| has(a.binary)).collect();
    let options = agents.iter().flat_map(|a| a.wants.iter().map(|w| (a.key, *w)).filter(|(_, w)| has(&format!("{} {w}", a.binary)))).collect();
    Found { at: Instant::now(), agents, options }
}

/// The folders their installers use, then the PATH.
#[cfg(windows)]
fn look() -> Found {
    use orbiterm_base::paths::home;
    let env = |k: &str, or: &str| std::env::var_os(k).map_or_else(|| home().join(or), Into::into);
    let local: std::path::PathBuf = env("LOCALAPPDATA", r"AppData\Local");
    let own = [home().join(r".local\bin"), env("APPDATA", r"AppData\Roaming").join("npm"), local.join(r"agy\bin"), local.join("cursor-agent")];
    let mut options = Vec::new();
    let agents = ALL
        .iter()
        .filter(|a| {
            let Some(file) = program::find(&[a.binary], &own) else { return false };
            if !a.wants.is_empty() {
                let mut cmd = Command::new(file);
                cmd.arg("--help");
                program::no_window(&mut cmd);
                let help = program::run(&mut cmd, LIMIT, true).map(|(_, out)| String::from_utf8_lossy(&out).into_owned()).unwrap_or_default();
                options.extend(a.wants.iter().filter(|w| help.contains(**w)).map(|w| (a.key, *w)));
            }
            true
        })
        .collect();
    Found { at: Instant::now(), agents, options }
}
