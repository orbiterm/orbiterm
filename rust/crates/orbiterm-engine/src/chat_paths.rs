//! Where Codex and Cursor keep their chats, and what a chat's id and files look like (ChatTrash.swift).

use orbiterm_base::text::is_uuid;
use std::path::Path;

/// A conversation's id as all the tools write it (8-4-4-4-12 hex digits), and the name their files go by. An empty or odd one
/// would name a whole folder.
pub fn is_session_id(id: &str) -> bool {
    is_uuid(id)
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

fn is_sep(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// The last part of a path.
pub fn file_name(p: &str) -> &str {
    p.rsplit(is_sep).next().unwrap_or(p)
}

/// Whether the part of `path` under `root` is plain names (no "..", "." or empty one), `count` of them.
pub fn plain(path: &str, root: &Path, count: Option<usize>) -> bool {
    let root = root.to_string_lossy();
    let root = root.trim_end_matches(is_sep);
    if root.chars().count() < 2 || path.len() <= root.len() + 1 {
        return false;
    }
    let (Some(head), Some(rest)) = (path.get(..root.len()), path.get(root.len()..)) else { return false };
    // Windows reads either slash, in any case.
    let same = if cfg!(windows) { head.replace('/', "\\").eq_ignore_ascii_case(&root.replace('/', "\\")) } else { head == root };
    let mut chars = rest.chars();
    if !same || !chars.next().is_some_and(is_sep) {
        return false;
    }
    let names: Vec<&str> = chars.as_str().split(is_sep).collect();
    !names.iter().any(|n| n.is_empty() || *n == "." || *n == "..") && count.is_none_or(|c| names.len() == c)
}

/// Whether `path` is the log Codex keeps of conversation `id`: sessions/.../rollout-...-<id>.jsonl in its folder.
pub fn is_codex_log(path: &str, id: &str, home: &Path) -> bool {
    let name = file_name(path);
    is_session_id(id) && plain(path, &home.join("sessions"), None) && name.starts_with("rollout-") && name.ends_with(&format!("-{id}.jsonl"))
}
