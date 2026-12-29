//! Streamer and party mode (mac `Streamer.swift`, `EnvAlias`): the screens show made-up names for projects and folders,
//! and never a value. The app switches it with `set_on`, for party mode too; the names are the base's `streamer`.

use orbiterm_base::folders::tildify;
use orbiterm_base::streamer::{fake, folder};
pub use orbiterm_base::streamer::project;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// A project's title as the screens show it (made up in streamer mode).
pub fn shown(title: &str) -> String {
    if is_on() { fake("project", title) } else { title.to_owned() }
}

/// A folder as the screens show it: `~/...`, or the made-up one in streamer mode.
pub fn folder_text(path: &str) -> String {
    if is_on() { folder(path) } else { tildify(path) }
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
