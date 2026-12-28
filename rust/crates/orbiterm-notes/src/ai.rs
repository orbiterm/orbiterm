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

fn quote(s: &str) -> String {
    if cfg!(windows) { format!("\"{}\"", s.replace('"', "\\\"")) } else { format!("'{}'", s.replace('\'', "'\\''")) }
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

    pub fn add(self, name: &str, launcher: &str) -> String {
        let q = quote(launcher);
        match self {
            Tool::Claude => format!("claude mcp add --scope user {name} -- {q}"),
            Tool::Codex => format!("codex mcp add {name} -- {q}"),
            Tool::Agy => format!("agy mcp add {name} {q}"),
            Tool::Cursor => String::new(),
        }
    }

    pub fn remove(self, name: &str) -> String {
        match self {
            Tool::Claude => format!("claude mcp remove --scope user {name}"),
            Tool::Codex => format!("codex mcp remove {name}"),
            Tool::Agy => format!("agy mcp remove {name}"),
            Tool::Cursor => String::new(),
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
        if inside && line.starts_with("command")
            && let (Some(a), Some(b)) = (line.find('"'), line.rfind('"'))
                && a < b {
                    return Some(line[a + 1..b].to_owned());
                }
    }
    if inside || text.contains(&format!("[mcp_servers.{name}]")) { Some(String::new()) } else { None }
}

/// Puts our server into Cursor's mcp.json (`mcpServers.<name>` = `{"command": launcher}`), or takes it out (`launcher` None), the
/// user's own servers and every other key left as they are. A file that isn't JSON is left alone.
pub fn cursor_set(name: &str, launcher: Option<&str>) {
    let mut file = cursor_home().join("mcp.json");
    // A link (dotfiles) is written through: its target changes, the link stays.
    if let Ok(real) = std::fs::canonicalize(&file) {
        file = real;
    }
    let mut root = Map::new();
    match std::fs::read(&file) {
        Ok(data) => match serde_json::from_slice::<Value>(&data).ok().and_then(|v| v.as_object().cloned()) {
            Some(o) => root = o,
            None => return,
        },
        Err(_) if launcher.is_none() => return,
        Err(_) => {}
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
    if let Ok(out) = serde_json::to_vec_pretty(&Value::Object(root))
        && let Err(e) = crate::store::atomic_write(&file, &out) {
            tracing::warn!("cursor mcp.json not written: {e}");
        }
}

fn run(shell: &str, command: &str) -> bool {
    let mut c = Command::new(shell);
    if cfg!(windows) {
        c.args(["/C", command]);
    } else {
        c.args(["-ilc", command]);
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn user_shell() -> String {
    if cfg!(windows) {
        return std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
    }
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into())
}

/// The tools as the mode says (on a thread of its own: it starts each one's command from the user's login shell, where they are
/// on the PATH). `launcher` is the notes-only launcher the AIs run; None while the app has none (nothing is added then).
pub fn sync(name: String, launcher: Option<PathBuf>, done: impl FnOnce() + Send + 'static) {
    let want = (mode() != Mode::Off).then(|| launcher.clone()).flatten().map(|p| p.to_string_lossy().into_owned());
    let known = launcher.is_some();
    std::thread::spawn(move || {
        if known {
            let shell = user_shell();
            for tool in TOOLS.iter().copied().filter(|t| t.present()) {
                let now = tool.registered(&name);
                if tool == Tool::Cursor {
                    if want.is_some() && now != want || want.is_none() && now.is_some() {
                        cursor_set(&name, want.as_deref());
                    }
                    continue;
                }
                match &want {
                    Some(w) => {
                        if now.as_deref() == Some(w.as_str()) {
                            continue;
                        }
                        if now.is_some() {
                            run(&shell, &tool.remove(&name));
                        }
                        run(&shell, &tool.add(&name, w));
                    }
                    None => {
                        if now.is_some() {
                            run(&shell, &tool.remove(&name));
                        }
                    }
                }
            }
        }
        done();
    });
}

/// For Settings: the mode, whether the server is in this build, and which tools have it.
pub fn state(name: &str, has_launcher: bool) -> Value {
    let mut tools = Map::new();
    for t in TOOLS.iter().copied().filter(|t| t.present()) {
        tools.insert(t.name().into(), t.registered(name).is_some().into());
    }
    json!({ "mode": mode().name(), "ready": has_launcher, "tools": tools, "outsideWriteNeedsType": false })
}
