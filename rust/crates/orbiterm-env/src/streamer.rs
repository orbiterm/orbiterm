//! Streamer and party mode (mac `Streamer.swift`, `EnvAlias`): the screens show made-up names for projects and folders,
//! and never a value. The app switches it with `set_on`; the made-up names are the dashboard's own list.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

const NAMES_JS: &str = include_str!("../../../../mac/Resources/web/streamer-names.js");

fn names() -> &'static HashMap<String, Vec<String>> {
    static N: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    N.get_or_init(|| {
        let Some(eq) = NAMES_JS.find("STREAMER_NAMES =") else { return HashMap::new() };
        let tail = &NAMES_JS[eq + "STREAMER_NAMES =".len()..];
        let (Some(open), Some(close)) = (tail.find('{'), tail.rfind('}')) else { return HashMap::new() };
        if open >= close {
            return HashMap::new();
        }
        serde_json::from_str(&tail[open..=close]).unwrap_or_default()
    })
}

/// A made-up one of `kind` for `real` (FNV-1a over its UTF-16 units, as the dashboard picks).
pub fn fake(kind: &str, real: &str) -> String {
    let list = names().get(kind).or_else(|| names().get("title"));
    let Some(list) = list.filter(|l| !l.is_empty()) else { return real.to_owned() };
    if real.is_empty() {
        return real.to_owned();
    }
    let mut h: u32 = 0x811c9dc5;
    for u in real.encode_utf16() {
        h ^= u32::from(u);
        h = h.wrapping_mul(0x01000193);
    }
    list[(h as usize) % list.len()].clone()
}

fn last_component(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("")
}

/// A folder's made-up project, by its last part.
pub fn project(path: &str) -> String {
    let last = last_component(path);
    fake("project", if last.is_empty() { path } else { last })
}

/// Where the dashboard says a folder is: `~/code/<project>`.
pub fn folder(path: &str) -> String {
    if path.is_empty() { path.to_owned() } else { format!("~/code/{}", project(path)) }
}

/// A project's title as the screens show it (made up in streamer mode).
pub fn shown(title: &str) -> String {
    if is_on() { fake("project", title) } else { title.to_owned() }
}

/// A folder as the screens show it: `~/...`, or the made-up one in streamer mode.
pub fn folder_text(path: &str) -> String {
    if is_on() { folder(path) } else { orbiterm_base::paths::tilde(std::path::Path::new(path)) }
}

const WORDS: [&str; 20] = [
    "AMBER", "RIVER", "NORTH", "PINE", "CEDAR", "MAPLE", "BIRCH", "EMBER", "CORAL", "DELTA", "ORBIT", "SOLAR", "LUNAR", "STONE", "CLOUD",
    "FROST", "OCEAN", "MESA", "TIDE", "ASPEN",
];

/// A variable's name, keeping its tail ("STRIPE_KEY" -> "AMBER_KEY"), the same every time.
pub fn alias_name(n: &str) -> String {
    if !is_on() || n.is_empty() {
        return n.to_owned();
    }
    let mut h: u32 = 0x811c9dc5;
    for u in n.encode_utf16() {
        h = (h ^ u32::from(u)).wrapping_mul(0x01000193);
    }
    let fake = WORDS[(h as usize) % WORDS.len()];
    let parts: Vec<&str> = n.split('_').collect();
    if parts.len() > 1 { format!("{fake}_{}", parts[parts.len() - 1]) } else { fake.to_owned() }
}

/// A file's path: each folder a made-up project name; the env file's own name (".env", ".env.local") stays.
pub fn alias_path(path: &str) -> String {
    if !is_on() || path.is_empty() {
        return path.to_owned();
    }
    let mut parts: Vec<String> = path.split('/').map(str::to_owned).collect();
    let n = parts.len();
    for p in parts.iter_mut().take(n - 1) {
        if !p.is_empty() {
            *p = fake("project", p);
        }
    }
    parts.join("/")
}

/// A folder inside a project ("apps/web"): each part made up.
pub fn alias_dir(d: &str) -> String {
    if !is_on() || d.is_empty() {
        return d.to_owned();
    }
    d.split('/').map(|p| if p.is_empty() { String::new() } else { fake("project", p) }).collect::<Vec<_>>().join("/")
}
