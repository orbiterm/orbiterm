//! Streamer mode: chats, folders and terminals show made-up names, the same one the dashboard picks for the same real one. The lists
//! are the dashboard's own (`mac/Resources/web/streamer-names.js`), built in so they can't drift.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

const SOURCE: &str = include_str!("../../../../mac/Resources/web/streamer-names.js");

static ON: AtomicBool = AtomicBool::new(false);

/// On while the dashboard's mode is; off whenever the app starts.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn set_on(v: bool) {
    ON.store(v, Ordering::Relaxed);
}

static NAMES: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| {
    let parse = || -> Option<HashMap<String, Vec<String>>> {
        let eq = SOURCE.find("STREAMER_NAMES =")? + "STREAMER_NAMES =".len();
        let open = eq + SOURCE[eq..].find('{')?;
        let close = SOURCE.rfind('}')?;
        serde_json::from_str(SOURCE.get(open..=close)?).ok()
    };
    parse().unwrap_or_else(|| {
        tracing::warn!("the streamer names could not be read");
        HashMap::new()
    })
});

/// All the made-up texts of one kind (empty when the kind is unknown): what party mode picks from at random.
pub fn names(kind: &str) -> &'static [String] {
    NAMES.get(kind).map_or(&[], |l| l.as_slice())
}

/// A made-up one of `kind` for `real` (FNV-1a over its UTF-16 units, as app.js picks). One that is made up already, as party
/// mode's are, stays: every screen then has the same name for it.
pub fn fake(kind: &str, real: &str) -> String {
    if real.is_empty() {
        return real.to_owned();
    }
    let Some(list) = NAMES.get(kind).or_else(|| NAMES.get("title")).filter(|l| !l.is_empty()) else { return real.to_owned() };
    if list.iter().any(|name| name == real) {
        return real.to_owned();
    }
    let mut h: u32 = 0x811c_9dc5;
    for unit in real.encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(0x0100_0193);
    }
    list[h as usize % list.len()].clone()
}

/// A folder's made-up project, by its last part, as the dashboard names it.
pub fn project(path: &str) -> String {
    let sep = |c: char| c == '/' || (cfg!(windows) && c == '\\');
    let last = path.trim_end_matches(sep).rsplit(sep).next().unwrap_or("");
    fake("project", if last.is_empty() { path } else { last })
}

/// Where the dashboard says a folder is: ~/code/<project>.
pub fn folder(path: &str) -> String {
    if path.is_empty() { path.to_owned() } else { format!("~/code/{}", project(path)) }
}

/// A tool call's text by its kind (the categories the dashboard knows), or a prompt's, or a reply's.
pub fn call(kind: &str, text: &str) -> String {
    let k = match kind {
        "web" => "search",
        "browser" => "url",
        "read" | "edit" => "file",
        "search" => "grep",
        "bash" | "shell" => "cmd",
        "agent" | "agents" => "agent",
        "mcp" => "mcp",
        "plan" => "plan",
        "claude" | "reply" | "say" | "sys" | "system" => "reply",
        _ => "title",
    };
    fake(k, text)
}
