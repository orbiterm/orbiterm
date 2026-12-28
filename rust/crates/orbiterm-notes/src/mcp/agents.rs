//! Which AI runs a process: Claude Code, Codex, Antigravity or Cursor (Swift's `Proc.isClaude` and `Proc.otherAI`), found from
//! the process's name, path and arguments, and up the chain of parents for the AI that started a bridge.

use orbiterm_base::proc;

fn low(s: Option<String>) -> String {
    s.unwrap_or_default().to_lowercase().replace('\\', "/")
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether `pid` is Claude Code (its own binary, or Node running its package).
pub fn is_claude(pid: i32) -> bool {
    let name = low(proc::name(pid));
    let path = low(proc::path(pid));
    if name == "claude" || name == "claude.exe" || file_name(&path) == "claude" || file_name(&path) == "claude.exe" {
        return !path.contains("/claude.app/");
    }
    if path.contains("/claude.app/") {
        return false;
    }
    if file_name(&path).starts_with("node") {
        return proc::arguments(pid).is_some_and(|a| a.iter().skip(1).take(2).any(|x| {
            let x = x.to_lowercase().replace('\\', "/");
            x.contains("@anthropic-ai/claude-code") || file_name(&x) == "claude" || file_name(&x) == "claude.js"
        }));
    }
    false
}

/// The AI that is not Claude Code: "Codex", "Antigravity" or "Cursor".
pub fn other_ai(pid: i32) -> Option<&'static str> {
    let name = low(proc::name(pid));
    let path = low(proc::path(pid));
    let exe = file_name(&path).trim_end_matches(".exe").to_owned();
    let n = name.trim_end_matches(".exe");
    if n == "codex" || exe == "codex" {
        return Some("Codex");
    }
    if n == "agy" || exe == "agy" || exe.contains("antigravity") || n.contains("antigravity") {
        return Some("Antigravity");
    }
    if n == "cursor-agent" || exe == "cursor-agent" || n == "agent" && path.contains("cursor") {
        return Some("Cursor");
    }
    if exe.starts_with("node") {
        let args = proc::arguments(pid).unwrap_or_default();
        for a in args.iter().skip(1).take(2) {
            let a = a.to_lowercase().replace('\\', "/");
            if a.contains("/codex") || a.contains("@openai/codex") {
                return Some("Codex");
            }
            if a.contains("cursor-agent") {
                return Some("Cursor");
            }
            if a.contains("antigravity") {
                return Some("Antigravity");
            }
        }
    }
    None
}

fn in_claude_app(pid: i32) -> bool {
    low(proc::path(pid)).contains("/claude.app/") || low(proc::path(pid)).ends_with("/claude/claude.exe") && low(proc::path(pid)).contains("anthropicclaude")
}

/// Which AI runs the bridge: found up the process chain from the process that asked.
pub fn owner_ai(peer: i32) -> String {
    let mut pid = peer;
    for _ in 0..12 {
        if pid <= 1 {
            break;
        }
        if is_claude(pid) {
            return "Claude Code".into();
        }
        if let Some(o) = other_ai(pid) {
            return o.into();
        }
        if in_claude_app(pid) {
            return "Claude Desktop".into();
        }
        match proc::parent(pid) {
            Some(p) => pid = p,
            None => break,
        }
    }
    "AI".into()
}

/// The AI's own process (what the engine lists as a session's pid); None for Claude Desktop or when none is found.
pub fn owner_ai_pid(peer: i32) -> Option<i32> {
    let mut pid = peer;
    for _ in 0..12 {
        if pid <= 1 {
            break;
        }
        if is_claude(pid) {
            return Some(pid);
        }
        if other_ai(pid).is_some() {
            // A launcher's child is the same session, and the engine lists the launcher (Codex's Node script).
            let mut top = pid;
            for _ in 0..4 {
                match proc::parent(top) {
                    Some(p) if p > 1 && other_ai(p).is_some() => top = p,
                    _ => break,
                }
            }
            return Some(top);
        }
        if in_claude_app(pid) {
            return None;
        }
        match proc::parent(pid) {
            Some(p) => pid = p,
            None => break,
        }
    }
    None
}
