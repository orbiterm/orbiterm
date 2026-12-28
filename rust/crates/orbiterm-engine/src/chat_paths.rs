//! Where Codex and Cursor keep their chats, and what a chat's id looks like (the parts of ChatTrash.swift the engine reads).

use std::path::PathBuf;

use orbiterm_base::paths;

/// A conversation's id as all three tools write it (8-4-4-4-12 hex digits).
pub fn is_session_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    parts.len() == 5 && [8, 4, 4, 4, 12].iter().zip(&parts).all(|(n, p)| p.len() == *n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Codex's folder (CODEX_HOME, else ~/.codex).
pub fn codex_home() -> PathBuf {
    paths::codex().to_path_buf()
}

/// Cursor's folder (CURSOR_CONFIG_DIR, else ~/.cursor).
pub fn cursor_home() -> PathBuf {
    std::env::var_os("CURSOR_CONFIG_DIR").filter(|v| !v.is_empty()).map_or_else(|| paths::home().join(".cursor"), PathBuf::from)
}

/// Cursor files a project's transcripts under its folder's path with every other character a dash.
pub fn cursor_project_slug(cwd: &str) -> String {
    let mut out = String::new();
    for c in cwd.chars() {
        let c = if c.is_ascii_alphanumeric() { c } else { '-' };
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('-').to_owned()
}

/// Whether the part of `path` under `root` is plain names (no "..", "." or empty one), `count` of them.
fn plain(path: &str, root: &str, count: Option<usize>) -> bool {
    let norm = path.replace('\\', "/");
    let root = root.replace('\\', "/");
    if root.len() <= 1 {
        return false;
    }
    let Some(rest) = norm.strip_prefix(&format!("{root}/")) else { return false };
    let parts: Vec<&str> = rest.split('/').collect();
    !parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") && count.is_none_or(|n| parts.len() == n)
}

/// Whether `path` is the log Codex keeps of conversation `id`: sessions/.../rollout-...-<id>.jsonl in its folder.
pub fn is_codex_log(path: &str, id: &str, home: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    is_session_id(id) && plain(path, &format!("{home}/sessions"), None) && name.starts_with("rollout-") && name.ends_with(&format!("-{id}.jsonl"))
}
