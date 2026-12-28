//! Whether the AIs may read and edit the user's notes (prefs key `notesAI`: off, read, write), and getting the notes server to them:
//! when it is on, Orbiterm's MCP server is added to each AI under a name of its own (`orbiterm-notes`, a suffix for the other
//! builds), through each one's own `mcp add` command (never by editing their files: Claude Code rewrites ~/.claude.json all the
//! time; Cursor has no such command, its mcp.json is written directly). Off removes them again.
//! The page (or screen) can't turn it on by itself: the app asks the user first, with the texts `notewin.ai.read.*` and
//! `notewin.ai.write.*`.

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
    orbiterm_base::paths::home()
}

pub fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".codex"))
}

pub fn cursor_home() -> PathBuf {
    std::env::var_os("CURSOR_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home().join(".cursor"))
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
            Tool::Claude => orbiterm_base::paths::claude().exists() || home().join(".claude.json").exists(),
            Tool::Codex => codex_home().exists(),
            Tool::Agy => ["antigravity-cli", "antigravity", "antigravity-ide"].iter().any(|d| home().join(".gemini").join(d).exists()) || home().join(".gemini/config").exists(),
            Tool::Cursor => cursor_home().exists(),
        }
    }

    /// Adds `launcher` under `name` through the tool's own command. True when it did.
    pub fn add(self, name: &str, launcher: &str) -> bool {
        match self {
            Tool::Claude => run(self, &["mcp", "add", "--scope", "user", name, "--", launcher]),
            Tool::Codex => run(self, &["mcp", "add", name, "--", launcher]),
            Tool::Agy => run(self, &["mcp", "add", name, launcher]),
            Tool::Cursor => cursor_set(name, Some(launcher)),
        }
    }

    pub fn remove(self, name: &str) -> bool {
        match self {
            Tool::Claude => run(self, &["mcp", "remove", "--scope", "user", name]),
            Tool::Codex | Tool::Agy => run(self, &["mcp", "remove", name]),
            Tool::Cursor => cursor_set(name, None),
        }
    }

    /// What the tool has under `name` now: the command it runs, None when none (read from its own settings file).
    pub fn registered(self, name: &str) -> Option<String> {
        let from = |file: PathBuf| -> Option<String> {
            let root = json_file(&file)?;
            let s = root.get("mcpServers")?.as_object()?.get(name)?.as_object()?;
            Some(s.get("command").and_then(Value::as_str).unwrap_or("").to_owned())
        };
        match self {
            Tool::Claude => from(orbiterm_base::paths::claude().join(".claude.json")).or_else(|| from(home().join(".claude.json"))),
            Tool::Agy => from(home().join(".gemini/config/mcp_config.json")),
            Tool::Codex => codex_command(name),
            Tool::Cursor => from(cursor_home().join("mcp.json")),
        }
    }
}

/// `command = "…"` under `[mcp_servers.<name>]` in Codex's config.toml.
pub fn codex_command(name: &str) -> Option<String> {
    let text = std::fs::read_to_string(codex_home().join("config.toml")).ok()?;
    let mut inside = false;
    for raw in text.split('\n') {
        let line = raw.trim();
        if line.starts_with('[') {
            inside = line == format!("[mcp_servers.{name}]") || line == format!("[mcp_servers.\"{name}\"]");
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
    if inside || text.contains(&format!("[mcp_servers.{name}]")) { Some(String::new()) } else { None }
}

/// Puts our server into Cursor's mcp.json (`mcpServers.<name>` = `{"command": launcher}`), or takes it out (`launcher` None), the
/// user's own servers and every other key left as they are. A file that isn't JSON is left alone.
pub fn cursor_set(name: &str, launcher: Option<&str>) -> bool {
    let mut file = cursor_home().join("mcp.json");
    // A link (dotfiles) is written through: its target changes, the link stays.
    if let Ok(real) = std::fs::canonicalize(&file) {
        file = real;
    }
    let mut root = Map::new();
    match std::fs::read(&file) {
        Ok(data) => match serde_json::from_slice::<Value>(&data).ok().and_then(|v| v.as_object().cloned()) {
            Some(o) => root = o,
            None => return false,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && launcher.is_none() => return true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        // One that can't be read isn't written over.
        Err(_) => return false,
    }
    let mut servers = root.get("mcpServers").and_then(Value::as_object).cloned().unwrap_or_default();
    match launcher {
        Some(l) => {
            servers.insert(name.to_owned(), json!({ "command": l }));
        }
        None => {
            servers.remove(name);
        }
    }
    root.insert("mcpServers".into(), Value::Object(servers));
    let written = serde_json::to_vec_pretty(&Value::Object(root)).map_err(std::io::Error::from).and_then(|out| crate::store::atomic_write(&file, &out));
    if let Err(e) = &written {
        tracing::warn!("cursor mcp.json not written: {e}");
    }
    written.is_ok()
}

/// One of a tool's own commands, from the user's login shell (where the tool is on the PATH). True when it worked.
#[cfg(not(windows))]
fn run(tool: Tool, args: &[&str]) -> bool {
    let quote = |s: &&str| format!("'{}'", s.replace('\'', "'\\''"));
    let line = format!("{} {}", tool.name(), args.iter().map(quote).collect::<Vec<_>>().join(" "));
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/zsh".into());
    let mut c = Command::new(shell);
    c.args(["-ilc", &line]);
    finish(c, tool)
}

/// One of a tool's own commands, run directly. npm's tools are .cmd files, which go through cmd.exe with every word in double quotes;
/// a word cmd.exe would still read something into isn't run at all (windows/src/notesai.js).
#[cfg(windows)]
fn run(tool: Tool, args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    let Some(program) = program(tool) else { return false };
    let mut c;
    if program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")) {
        let program = program.to_string_lossy();
        let words: Vec<&str> = std::iter::once(&*program).chain(args.iter().copied()).collect();
        if words.iter().any(|w| w.contains(['"', '%', '!', '\r', '\n', '\0'])) {
            return false;
        }
        let line = words.iter().map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(" ");
        let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        c = Command::new(root.join("System32").join("cmd.exe"));
        // /s: cmd.exe takes off the outer quotes and runs the line between as it is. /v:off: no !delayed! expansion.
        c.raw_arg(format!("/d /v:off /s /c \"{line}\""));
    } else {
        c = Command::new(program);
        c.args(args);
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.current_dir(home()).creation_flags(CREATE_NO_WINDOW);
    finish(c, tool)
}

/// The tool's program: on the PATH, else where its installer puts it (the app may have started before the install).
#[cfg(windows)]
fn program(tool: Tool) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let env = |k: &str, or: &str| std::env::var_os(k).map_or_else(|| home().join(or), PathBuf::from);
    let (roaming, local) = (env("APPDATA", r"AppData\Roaming"), env("LOCALAPPDATA", r"AppData\Local"));
    let mut places: Vec<PathBuf> = [".exe", ".cmd"].iter().flat_map(|ext| std::env::split_paths(&path).map(move |d| d.join(format!("{}{ext}", tool.name())))).collect();
    places.extend(match tool {
        Tool::Claude => vec![home().join(r".local\bin\claude.exe"), roaming.join(r"npm\claude.cmd")],
        Tool::Codex => vec![roaming.join(r"npm\codex.cmd")],
        Tool::Agy => vec![local.join(r"agy\bin\agy.exe")],
        Tool::Cursor => vec![],
    });
    places.into_iter().find(|p| p.is_absolute() && p.is_file())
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
                if now.is_some() {
                    tool.remove(&name);
                }
                if on && !tool.add(&name, &launcher) {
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

/// For Settings: the mode, whether the server is in this build, and which tools have it.
pub fn state(name: &str, has_launcher: bool) -> Value {
    let mut tools = Map::new();
    for t in TOOLS.iter().copied().filter(|t| t.present()) {
        tools.insert(t.name().into(), t.registered(name).is_some().into());
    }
    json!({ "mode": mode().name(), "ready": has_launcher, "tools": tools, "outsideWriteNeedsType": false })
}
