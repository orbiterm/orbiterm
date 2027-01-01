//! Which AI a process is: Claude Code or one of the other tools, found from its name, its path and its arguments.

use crate::folders::last_part;
use crate::{paths, proc};
use parking_lot::Mutex;
use std::path::Path;

/// The other Claude accounts' folders (the engine keeps them up to date): their registries name Claude's processes too.
static ACCOUNT_DIRS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn set_account_dirs(dirs: Vec<String>) {
    *ACCOUNT_DIRS.lock() = dirs;
}

/// Whether `pid` is a running Claude Code. On the Mac npm and Homebrew installs run as "claude" or "claude.exe" (the
/// desktop app is "Claude", with a capital: not one); the native installer's binary is named after its version
/// (~/.local/share/claude/versions/2.1.316), whatever CLAUDE_CONFIG_DIR it runs with. On Windows it is claude.exe, or node
/// running the npm package. Any other install is known by its `sessions/<pid>.json` in an account's folder (the engine's
/// registry).
pub fn is_claude(pid: i32) -> bool {
    let name = proc::name(pid).unwrap_or_default();
    let program = if cfg!(windows) {
        // The package runs under Node or Bun, or under the shell npm's launcher is.
        const RUNS_PACKAGE: [&str; 6] = ["node", "bun", "deno", "cmd", "powershell", "pwsh"];
        let name = name.to_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        name == "claude"
            || (RUNS_PACKAGE.contains(&name)
                && proc::arguments(pid).is_some_and(|a| a.iter().any(|a| a.replace('\\', "/").to_lowercase().contains("/@anthropic-ai/claude-code/"))))
    } else {
        name.starts_with("claude")
    };
    if program || proc::path(pid).is_some_and(|p| p.replace('\\', "/").contains("/claude/versions/")) {
        return true;
    }
    let file = format!("{pid}.json");
    let registered = |dir: &Path| dir.join("sessions").join(&file).exists();
    registered(paths::claude()) || ACCOUNT_DIRS.lock().iter().any(|d| registered(Path::new(d)))
}

/// AI coding tools besides Claude Code, by the command they run as (the program itself, or the script Node, Bun or
/// Python runs for one written in them), with the name the dashboard gives them. A running one is a session there too,
/// a planet like Claude's, without a transcript to read: its CPU tells when it works.
const OTHER_AIS: [(&str, &str); 19] = [
    ("codex", "Codex"),
    ("gemini", "Gemini"),
    ("opencode", "OpenCode"),
    ("aider", "Aider"),
    ("cursor-agent", "Cursor"),
    ("amp", "Amp"),
    ("qwen", "Qwen Code"),
    ("crush", "Crush"),
    ("droid", "Droid"),
    ("copilot", "Copilot"),
    ("kiro-cli", "Kiro"),
    ("grok", "Grok"),
    ("auggie", "Auggie"),
    ("cline", "Cline"),
    ("kimi", "Kimi"),
    ("kilocode", "Kilo Code"),
    ("plandex", "Plandex"),
    ("agy", "Antigravity"),
    ("cursor-agent-sea", "Cursor"),
];

fn other_ai_name(program: &str) -> Option<&'static str> {
    OTHER_AIS.iter().find(|(k, _)| *k == program).map(|(_, v)| *v)
}

const INTERPRETERS: [&str; 6] = ["node", "bun", "deno", "python", "python3", "Python"];

/// The AI tool `pid` is (its name in OTHER_AIS), if it's one of them.
pub fn other_ai(pid: i32) -> Option<&'static str> {
    let name = binary_name(&proc::name(pid)?);
    let mut found = other_ai_name(&name);
    if found.is_none() {
        let lower = name.to_lowercase();
        if !(INTERPRETERS.contains(&name.as_str()) || INTERPRETERS.contains(&lower.as_str()) || name.starts_with("python")) {
            return None;
        }
        let args = proc::arguments(pid)?;
        // The script, past the interpreter's options (`node --no-warnings .../bin/gemini`, `python -m aider`).
        let script = args.iter().skip(1).find(|a| !a.starts_with('-'))?;
        let file = last_part(script);
        let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
        found = other_ai_name(&binary_name(stem));
        // Cursor's CLI runs as `node .../cursor-agent/versions/<version>/index.js` (its `agent` and `cursor-agent`
        // commands are a bash launcher that execs its bundled Node): known by that folder, never by the name `agent`.
        if found.is_none() && script.replace('\\', "/").contains("/cursor-agent/versions/") && file == "index.js" {
            found = Some("Cursor");
        }
    }
    // Cursor's one-shot commands (`agent status`, `agent ls`, `agent mcp ...`, its `-p` runs) are no session.
    if found == Some("Cursor")
        && let Some(args) = proc::arguments(pid) {
            let rest: Vec<&String> = args.iter().skip_while(|a| !a.ends_with("index.js")).skip(1).collect();
            if rest.iter().any(|a| *a == "-p" || *a == "--print") {
                return None;
            }
            if let Some(sub) = rest.iter().find(|a| !a.starts_with('-')) {
                const ONE_SHOT: [&str; 16] = [
                    "status", "whoami", "about", "login", "logout", "ls", "mcp", "update", "upgrade", "install-shell-integration",
                    "uninstall-shell-integration", "worker-server", "create-chat", "generate-rule", "rule", "models",
                ];
                if ONE_SHOT.contains(&sub.as_str()) || ["help", "agent-pool"].contains(&sub.as_str()) {
                    return None;
                }
            }
        }
    if found == Some("Antigravity")
        && let Some(args) = proc::arguments(pid)
            && args.iter().any(|a| a == "-p" || a == "--prompt" || a == "/usage") {
                return None;
            }
    found
}

/// A program's name as it is told: lower case on Windows without its extension.
pub fn binary_name(bin: &str) -> String {
    if cfg!(windows) {
        let l = bin.trim_matches(['\'', '"']).to_lowercase();
        for ext in [".cmd", ".exe", ".ps1", ".bat"] {
            if let Some(s) = l.strip_suffix(ext) {
                return s.to_owned();
            }
        }
        l
    } else {
        bin.to_owned()
    }
}
