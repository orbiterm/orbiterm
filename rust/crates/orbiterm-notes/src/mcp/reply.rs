//! The AI's last reply for Codex, Cursor and Antigravity, from their own records (Swift's `McpReply`).

use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};

const TAIL: u64 = 4 << 20;

/// The JSON lines of a file's last 4 MB (the first, cut line dropped).
fn lines(path: &std::path::Path) -> Vec<Value> {
    let Ok(mut f) = std::fs::File::open(path) else { return vec![] };
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    if size > TAIL && f.seek(SeekFrom::Start(size - TAIL)).is_err() {
        return vec![];
    }
    let mut data = Vec::new();
    if f.read_to_end(&mut data).is_err() {
        return vec![];
    }
    let mut parts = data.split(|b| *b == b'\n').filter(|p| !p.is_empty());
    if size > TAIL {
        parts.next();
    }
    parts.filter_map(|p| serde_json::from_slice::<Value>(p).ok().filter(Value::is_object)).collect()
}

fn joined(parts: Vec<String>) -> Option<String> {
    let mut out: Vec<String> = vec![];
    for p in parts {
        if !p.trim().is_empty() && out.last() != Some(&p) {
            out.push(p);
        }
    }
    if out.is_empty() { None } else { Some(out.join("\n\n")) }
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// Codex's: its answers since the last thing the user wrote (its log writes each as an event, an item, or both).
pub fn codex(path: &str) -> Option<String> {
    let mut parts: Vec<String> = vec![];
    for j in lines(std::path::Path::new(path)).iter().rev() {
        let Some(p) = j.get("payload").filter(|p| p.is_object()) else { continue };
        match (s(j, "type"), s(p, "type")) {
            (Some("event_msg"), Some("user_message")) => return joined(parts),
            (Some("event_msg"), Some("agent_message")) => {
                if let Some(m) = s(p, "message") {
                    parts.insert(0, m.to_owned());
                }
            }
            (Some("event_msg"), Some("item_completed")) => {
                let item = p.get("item");
                let text = item.and_then(|i| i.get("content")).and_then(Value::as_array).and_then(|c| c.iter().find_map(|x| s(x, "text"))).map(str::to_owned);
                match item.and_then(|i| s(i, "type")) {
                    Some("UserMessage") => return joined(parts),
                    Some("AgentMessage") => {
                        if let Some(t) = text {
                            parts.insert(0, t);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    joined(parts)
}

/// Cursor's: what it wrote since the last prompt in its own transcript of the chat; without one, its last `afterAgentResponse`
/// text from the hooks' event file of the conversation.
pub fn cursor(path: &str) -> Option<String> {
    let p = std::path::Path::new(path);
    let conv = p.file_stem().and_then(|x| x.to_str()).unwrap_or("");
    if let Some(t) = cursor_transcript(conv) {
        return Some(t);
    }
    for j in lines(p).iter().rev() {
        if s(j, "e") == Some("afterAgentResponse") {
            let text = j.get("p").and_then(|x| s(x, "text"))?;
            return if text.trim().is_empty() { None } else { Some(text.to_owned()) };
        }
    }
    None
}

fn session_id_like(s: &str) -> bool {
    s.len() >= 8 && s.len() <= 80 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The assistant's text after the last prompt in Cursor's transcript of chat `conv`
/// (~/.cursor/projects/<folder>/agent-transcripts/<chat id>/<chat id>.jsonl; tool results aren't in it).
fn cursor_transcript(conv: &str) -> Option<String> {
    if !session_id_like(conv) {
        return None;
    }
    let root = orbiterm_base::paths::cursor().join("projects");
    for folder in std::fs::read_dir(&root).ok()?.flatten() {
        let file = folder.path().join("agent-transcripts").join(conv).join(format!("{conv}.jsonl"));
        if !file.exists() {
            continue;
        }
        let mut parts: Vec<String> = vec![];
        for j in lines(&file).iter().rev() {
            match s(j, "role") {
                Some("user") => return joined(parts),
                Some("assistant") => {
                    let content = j.get("message").and_then(|m| m.get("content")).and_then(Value::as_array).cloned().unwrap_or_default();
                    let mut texts: Vec<String> = content.iter().filter(|c| s(c, "type") == Some("text")).filter_map(|c| s(c, "text").map(str::to_owned)).collect();
                    texts.append(&mut parts);
                    parts = texts;
                }
                _ => {}
            }
        }
        return joined(parts);
    }
    None
}

/// Antigravity's: the planner's replies since the last USER_INPUT in its transcript.
pub fn agy(path: &str) -> Option<String> {
    let mut parts: Vec<String> = vec![];
    for j in lines(std::path::Path::new(path)).iter().rev() {
        match s(j, "type") {
            Some("USER_INPUT") => return joined(parts),
            Some("PLANNER_RESPONSE") => {
                if let Some(t) = s(j, "content") {
                    parts.insert(0, t.to_owned());
                }
            }
            _ => {}
        }
    }
    joined(parts)
}
