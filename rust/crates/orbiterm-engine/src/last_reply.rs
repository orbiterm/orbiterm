//! Claude's last reply in a conversation, read from its transcript: the text of everything Claude said since the last
//! thing you wrote. Claude's full-screen view keeps its history inside Claude, so on the terminal a reply can only be
//! selected as far as it fits the window; this gets the whole of it (the chat window's copy button).

use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use orbiterm_base::paths;
use serde_json::Value;

/// The text of Claude's last reply in session `session_id`, None when there is none.
pub fn text(session_id: &str) -> Option<String> {
    let file = transcript(session_id)?;
    let tail = read_tail(&file, 4 << 20)?;
    let mut parts: Vec<String> = Vec::new();
    for line in tail.lines().rev() {
        let Ok(rec) = serde_json::from_str::<Value>(line) else { continue };
        if rec.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let content = rec.get("message").and_then(|m| m.get("content"));
        match rec.get("type").and_then(Value::as_str) {
            Some("assistant") => {
                let texts = content
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("text")).filter_map(|b| b.get("text").and_then(Value::as_str)).filter(|t| !t.trim().is_empty()).map(str::to_owned).collect::<Vec<_>>())
                    .unwrap_or_default();
                parts.splice(0..0, texts);
            }
            Some("user") => {
                // What you wrote ends the reply; a tool's result is part of it.
                if content.is_some_and(Value::is_string) {
                    return joined(parts);
                }
                let has_text = content.and_then(Value::as_array).is_some_and(|a| a.iter().any(|b| b.get("type").and_then(Value::as_str) == Some("text")));
                if has_text && rec.get("isMeta").and_then(Value::as_bool) != Some(true) {
                    return joined(parts);
                }
            }
            _ => {}
        }
    }
    joined(parts)
}

fn joined(parts: Vec<String>) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// The conversation's file, in whichever project folder Claude keeps it.
fn transcript(session_id: &str) -> Option<PathBuf> {
    let projects = paths::claude().join("projects");
    let name = format!("{session_id}.jsonl");
    std::fs::read_dir(projects).ok()?.flatten().map(|d| d.path().join(&name)).find(|p| p.exists())
}

/// The last `max` bytes of a file, from the first whole line in them.
fn read_tail(path: &PathBuf, max: u64) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.seek(SeekFrom::End(0)).ok()?;
    let start = size.saturating_sub(max);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut data = Vec::new();
    f.read_to_end(&mut data).ok()?;
    // A character cut in two at the start only spoils the first line, which goes.
    let mut text = String::from_utf8_lossy(&data).into_owned();
    if start > 0
        && let Some(nl) = text.find('\n')
    {
        text.drain(..=nl);
    }
    Some(text)
}
