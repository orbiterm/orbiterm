//! Whether the AIs may read and edit the user's notes (prefs key `notesAI`: off, read, write), and getting the notes server to them:
//! when it is on, Orbiterm's MCP server is added to each AI under a name of its own (`orbiterm-notes`, a suffix for the other
//! builds), through each one's own `mcp add` command (never by editing their files: Claude Code rewrites ~/.claude.json all the
//! time; Cursor has no such command, its mcp.json is written directly). Off removes them again.
//! The page (or screen) can't turn it on by itself: the app asks the user first, with the texts `notewin.ai.read.*` and
//! `notewin.ai.write.*`.

use crate::servers;
use orbiterm_base::paths;
#[cfg(windows)]
use orbiterm_base::program;
#[cfg(not(windows))]
use orbiterm_base::shell;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const KEY: &str = "notesAI";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Off,
    Read,
    Write,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Read => "read",
            Mode::Write => "write",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Mode::Off),
            "read" => Some(Mode::Read),
            "write" => Some(Mode::Write),
            _ => None,
        }
    }
}

/// Read from any thread (the tools' handlers).
pub fn mode() -> Mode {
    orbiterm_base::prefs::string(KEY).and_then(|s| Mode::parse(&s)).unwrap_or(Mode::Off)
}

/// The mode kept. The app then calls [`sync`] and tells its windows.
pub fn set_mode(m: Mode) {
    orbiterm_base::prefs::set(KEY, m.name());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Codex,
    Agy,
    Cursor,
}

pub const TOOLS: [Tool; 4] = [Tool::Claude, Tool::Codex, Tool::Agy, Tool::Cursor];

fn home() -> &'static Path {
    paths::home()
}

fn json_file(path: &Path) -> Option<Map<String, Value>> {
    serde_json::from_slice::<Value>(&std::fs::read(path).ok()?).ok()?.as_object().cloned()
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
            Tool::Agy => "agy",
            Tool::Cursor => "cursor",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Codex => "Codex",
            Tool::Agy => "Antigravity",
            Tool::Cursor => "Cursor",
        }
    }

    /// Whether the tool is on this computer at all.
    pub fn present(self) -> bool {
        match self {
            Tool::Claude => paths::claude().exists() || home().join(".claude.json").exists(),
            Tool::Codex => paths::codex().exists(),
            Tool::Agy => ["antigravity-cli", "antigravity", "antigravity-ide"].iter().any(|d| home().join(".gemini").join(d).exists()) || home().join(".gemini/config").exists(),
            Tool::Cursor => paths::cursor().exists(),
        }
    }

    fn adding<'a>(self, name: &'a str, launcher: &'a str) -> Vec<&'a str> {
        match self {
            Tool::Claude => vec!["mcp", "add", "--scope", "user", name, "--", launcher],
            Tool::Codex => vec!["mcp", "add", name, "--", launcher],
            Tool::Agy | Tool::Cursor => vec!["mcp", "add", name, launcher],
        }
    }

    fn removing(self, name: &str) -> Vec<&str> {
        if self == Tool::Claude { vec!["mcp", "remove", "--scope", "user", name] } else { vec!["mcp", "remove", name] }
    }

    /// Adds `launcher` under `name` through the tool's own command. True when it did.
    pub fn add(self, name: &str, launcher: &str) -> bool {
        if self == Tool::Cursor { cursor_set(name, Some(launcher)) } else { run(self, &[&self.adding(name, launcher)]) }
    }

    /// `launcher` in the place of what is under `name`. The tools only take out and add: both in one command line, which goes on
    /// when the app quits in the middle.
    pub fn replace(self, name: &str, launcher: &str) -> bool {
        if self == Tool::Cursor { cursor_set(name, Some(launcher)) } else { run(self, &[&self.removing(name), &self.adding(name, launcher)]) }
    }

    pub fn remove(self, name: &str) -> bool {
        if self == Tool::Cursor { cursor_set(name, None) } else { run(self, &[&self.removing(name)]) }
    }

    /// What the tool has under `name` now: the command it runs, None when none (read from its own settings file).
    pub fn registered(self, name: &str) -> Option<String> {
        let from = |file: PathBuf| -> Option<String> {
            let root = json_file(&file)?;
            let s = root.get("mcpServers")?.as_object()?.get(name)?.as_object()?;
            Some(s.get("command").and_then(Value::as_str).unwrap_or("").to_owned())
        };
        match self {
            Tool::Claude => from(paths::claude().join(".claude.json")).or_else(|| from(home().join(".claude.json"))),
            Tool::Agy => from(home().join(".gemini/config/mcp_config.json")),
            Tool::Codex => codex_command(name),
            Tool::Cursor => from(paths::cursor().join("mcp.json")),
        }
    }
}

/// `command = "…"` under `[mcp_servers.<name>]` in Codex's config.toml.
pub fn codex_command(name: &str) -> Option<String> {
    let text = std::fs::read_to_string(paths::codex().join("config.toml")).ok()?;
    let heads = [format!("[mcp_servers.{name}]"), format!("[mcp_servers.\"{name}\"]"), format!("[mcp_servers.'{name}']")];
    let mut inside = false;
    for raw in text.split('\n') {
        let line = raw.trim();
        if line.starts_with('[') {
            inside = heads.iter().any(|h| h == line);
            continue;
        }
        if inside && let Some(value) = line.strip_prefix("command").and_then(|l| l.trim_start().strip_prefix('=')) {
            let value = value.trim_start();
            // 'as it is' (how a Windows path is written) or "with escapes".
            if let Some(rest) = value.strip_prefix('\'') {
                return rest.split('\'').next().map(str::to_owned);
            }
            if let Some(Ok(text)) = serde_json::Deserializer::from_str(value).into_iter::<String>().next() {
                return Some(text);
            }
        }
    }
    if inside || heads.iter().any(|h| text.contains(h)) { Some(String::new()) } else { None }
}

/// Our server in Cursor's mcp.json, or out of it (`launcher` None).
pub fn cursor_set(name: &str, launcher: Option<&str>) -> bool {
    servers::set(&paths::cursor().join("mcp.json"), name, launcher.map(|l| json!({ "command": l })))
}

/// A tool's own commands, one after the other, from the user's login shell (where the tool is on the PATH). True when the last worked.
#[cfg(not(windows))]
fn run(tool: Tool, commands: &[&[&str]]) -> bool {
    let one = |args: &&[&str]| format!("{} {}", tool.name(), args.iter().map(|a| shell::quote(a)).collect::<Vec<_>>().join(" "));
    let line = commands.iter().map(one).collect::<Vec<_>>().join("; ");
    let mut c = Command::new(shell::user_shell());
    c.args(["-ilc", &line]);
    finish(c, tool)
}

/// A tool's own commands, one after the other; true when the last worked. One is run directly. npm's tools (.cmd files) and more than
/// one command go through cmd.exe with every word in double quotes; a word cmd.exe would still read something into isn't given to it
/// (windows/src/notesai.js).
#[cfg(windows)]
fn run(tool: Tool, commands: &[&[&str]]) -> bool {
    use std::os::windows::process::CommandExt;
    let Some(program) = program_of(tool) else { return false };
    let script = program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let name = program.to_string_lossy();
    let safe = !commands.iter().copied().flatten().copied().chain([&*name]).any(|w| w.contains(['"', '%', '!', '\r', '\n', '\0']));
    if !safe && commands.len() > 1 {
        return commands.iter().fold(false, |_, one| run(tool, &[one]));
    }
    let mut c;
    if script || commands.len() > 1 {
        if !safe {
            return false;
        }
        let one = |args: &&[&str]| std::iter::once(&*name).chain(args.iter().copied()).map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(" ");
        let line = commands.iter().map(one).collect::<Vec<_>>().join(" & ");
        let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        c = Command::new(root.join("System32").join("cmd.exe"));
        // /s: cmd.exe takes off the outer quotes and runs the line between as it is. /v:off: no !delayed! expansion.
        c.raw_arg(format!("/d /v:off /s /c \"{line}\""));
    } else {
        c = Command::new(&program);
        c.args(commands.iter().copied().flatten());
    }
    c.current_dir(home());
    program::no_window(&mut c);
    finish(c, tool)
}

/// The tool's program: where its installer puts it (the app may have started before the install), else on the PATH.
#[cfg(windows)]
fn program_of(tool: Tool) -> Option<PathBuf> {
    let env = |k: &str, or: &str| std::env::var_os(k).map_or_else(|| home().join(or), PathBuf::from);
    let npm = env("APPDATA", r"AppData\Roaming").join("npm");
    let own = match tool {
        Tool::Claude => vec![home().join(r".local\bin"), npm],
        Tool::Codex => vec![npm],
        Tool::Agy => vec![env("LOCALAPPDATA", r"AppData\Local").join(r"agy\bin")],
        Tool::Cursor => vec![],
    };
    program::find(&[tool.name()], &own)
}

fn finish(mut c: Command, tool: Tool) -> bool {
    match c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status() {
        Ok(s) => s.success(),
        Err(e) => {
            tracing::warn!("{} not run: {e}", tool.name());
            false
        }
    }
}

/// The same program (Windows reads paths in any case, with either slash).
fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        let plain = |s: &str| s.replace('/', "\\").to_lowercase();
        return plain(a) == plain(b);
    }
    a == b
}

/// The tools as the mode says (on a thread of its own, one run at a time). `launcher` is the notes-only launcher the AIs run; None
/// while the app has none (nothing is added or taken out then).
pub fn sync(name: String, launcher: Option<PathBuf>, done: impl FnOnce() + Send + 'static) {
    static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let work = move || {
        let one = ONE.lock();
        if let Some(launcher) = launcher.map(|p| p.to_string_lossy().into_owned()) {
            // (Asked here: the switch may have moved on while another run was at it.)
            let on = mode() != Mode::Off;
            for tool in TOOLS.iter().copied().filter(|t| t.present()) {
                let now = tool.registered(&name);
                if on && now.as_deref().is_some_and(|n| same_path(n, &launcher)) {
                    continue;
                }
                let took = match (on, now) {
                    (true, Some(_)) => tool.replace(&name, &launcher),
                    (true, None) => tool.add(&name, &launcher),
                    (false, Some(_)) => {
                        tool.remove(&name);
                        true
                    }
                    (false, None) => true,
                };
                if !took {
                    tracing::warn!("{} didn't take the notes' server", tool.name());
                }
            }
        }
        drop(one);
        done();
    };
    if let Err(e) = std::thread::Builder::new().name("notes-ai".into()).spawn(work) {
        tracing::warn!("the AIs' settings can't be brought up to date: {e}");
    }
}

