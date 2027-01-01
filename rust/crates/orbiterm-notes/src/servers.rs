//! An AI's JSON settings file with its MCP servers (`mcpServers.<name>`): Claude Desktop's and Cursor's, which have no command of
//! their own for it. What else is in the file stays as it is, and a file that can't be read or isn't JSON is never written over.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The file it really is: a link (dotfiles) is written through, its target changes, the link stays.
fn real(file: &Path) -> PathBuf {
    std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf())
}

/// Its text and what is in it: nothing yet when it is missing or blank. None: it can't be read, or isn't JSON of the right kind.
fn read(file: &Path) -> Option<(String, Map<String, Value>)> {
    let text = match std::fs::read(file) {
        Ok(data) => String::from_utf8(data).ok()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return None,
    };
    let body = text.trim_start_matches('\u{feff}').trim();
    let root = if body.is_empty() { Map::new() } else { serde_json::from_str::<Value>(body).ok()?.as_object()?.clone() };
    Some((text, root))
}

pub fn readable(file: &Path) -> bool {
    read(file).is_some()
}

fn command_in(root: &Map<String, Value>, name: &str) -> Option<String> {
    Some(root.get("mcpServers")?.get(name)?.get("command")?.as_str()?.to_owned())
}

/// The command the file has under `name`.
pub fn command(file: &Path, name: &str) -> Option<String> {
    command_in(&read(file)?.1, name)
}

/// Puts `entry` (its `command` first) in the file under `name`, or takes it out. One that is there gets only the new command, in its
/// place in the text. True when the file is as asked.
pub fn set(file: &Path, name: &str, entry: Option<Value>) -> bool {
    let file = real(file);
    let Some((text, mut root)) = read(&file) else { return false };
    let had = command_in(&root, name);
    let new = entry.as_ref().and_then(|e| e["command"].as_str()).map(str::to_owned);
    if had.is_some() && had == new {
        return true;
    }
    let swapped = had.zip(new.as_ref()).and_then(|(had, new)| swap(&text, name, &had, new));
    let out = swapped.or_else(|| {
        let mut servers = root.get("mcpServers").and_then(Value::as_object).cloned().unwrap_or_default();
        match entry {
            Some(e) => _ = servers.insert(name.to_owned(), e),
            None => _ = servers.shift_remove(name)?,
        }
        root.insert("mcpServers".into(), Value::Object(servers));
        serde_json::to_string_pretty(&Value::Object(root)).ok()
    });
    // Nothing to take out.
    let Some(out) = out else { return true };
    let mode = std::fs::metadata(&file).ok().map(|m| m.permissions());
    if let Err(e) = orbiterm_base::paths::write_private(&file, out.as_bytes()) {
        tracing::warn!("{} not written: {e}", file.display());
        return false;
    }
    if let Some(mode) = mode {
        let _ = std::fs::set_permissions(&file, mode);
    }
    true
}

/// The text with the one command for the other, as either way of writing a slash has it. None: it isn't there word for word.
fn swap(text: &str, name: &str, had: &str, new: &str) -> Option<String> {
    let plain = |s: &str| Value::from(s).to_string();
    let escaped = |s: &str| plain(s).replace('/', "\\/");
    let out = if text.contains(&plain(had)) { text.replace(&plain(had), &plain(new)) } else { text.replace(&escaped(had), &escaped(new)) };
    let root = serde_json::from_str::<Value>(out.trim_start_matches('\u{feff}').trim()).ok()?;
    (command_in(root.as_object()?, name).as_deref() == Some(new)).then_some(out)
}
