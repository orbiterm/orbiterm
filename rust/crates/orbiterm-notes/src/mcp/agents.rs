//! Which AI asks: up the chain of parents from the process that did.

use orbiterm_base::ais::{is_claude, other_ai};
use orbiterm_base::proc;

/// Claude's own app, a chat of which can use the notes too.
fn in_claude_app(pid: i32) -> bool {
    let path = proc::path(pid).unwrap_or_default().to_lowercase().replace('\\', "/");
    path.contains("/claude.app/") || path.ends_with("/claude/claude.exe") && path.contains("anthropicclaude")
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
