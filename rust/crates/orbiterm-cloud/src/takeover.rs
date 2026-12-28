//! What comes over from the app this one takes the place of (the Swift app's folder, the Electron app's), and whether that
//! app runs beside this one. Its files are only read: this app keeps its own copy of the device token, so neither app can
//! take the other's file away.
//!
//! The device token is the only key to an account that never signed in (the API recognises no computer by its hash any
//! more), so it is brought over before the first call. Two copies of the app then share one token and one device row, which
//! the API allows; what they must not do both is speak for the computer (`old_app_running`, `Cloud`'s `beside`).

use crate::client::Client;
use orbiterm_base::{now_ms, paths, prefs, proc};
use serde_json::Value;
use std::path::PathBuf;

/// Set once the old app's settings of this crate were looked at.
const SETTINGS_DONE: &str = "cloudTookOver";

fn token_done(api: &str) -> String {
    format!("tokenTookOver.{api}")
}

/// The device token the old app keeps for this API, both apps naming the file alike.
pub fn old_token(api: &str) -> Option<String> {
    let file = paths::legacy_data()?.join(format!("device-token-{api}"));
    let text = std::fs::read_to_string(file).ok()?;
    let t = text.trim();
    (!t.is_empty() && t.len() <= 512 && t.bytes().all(|b| b.is_ascii_graphic())).then(|| t.to_owned())
}

/// Before the first call: the old app's token, when this one has none, and its settings about the server. Once each.
pub fn run(client: &Client) {
    settings();
    let done = token_done(&client.api_name());
    if client.has_token() || prefs::get(&done).is_some() {
        return;
    }
    if let Some(t) = old_token(&client.api_name()) {
        client.set_token(Some(&t));
        // Not taken as done until it is on the disk: the next launch tries again then.
        if client.token_kept() {
            prefs::set(&done, now_ms());
        }
    }
}

/// The old app's settings this crate reads. `shareTokens` matters most: someone who turned the sharing of token counts off
/// must not find it on again. Whatever is set here already stays.
fn settings() {
    if prefs::get(SETTINGS_DONE).is_some() || paths::legacy_data().is_none() {
        return;
    }
    for (key, value) in old_settings() {
        if !value.is_null() && prefs::get(&key).is_none() {
            prefs::set(&key, value);
        }
    }
    prefs::set(SETTINGS_DONE, now_ms());
}

/// The Mac: from the Swift app's preferences, with `defaults read`, which only reads. The rest of them are
/// orbiterm-model's to bring over; it leaves out every name with "token" in it, these two among them.
#[cfg(target_os = "macos")]
fn old_settings() -> Vec<(String, Value)> {
    let read = |key: &str| -> Option<String> {
        let out = std::process::Command::new("/usr/bin/defaults").args(["read", "com.atalaykarahan.atalay-terminal", key]).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|s| !s.is_empty())
    };
    let mut found = Vec::new();
    if let Some(v) = read("shareTokens") {
        found.push(("shareTokens".to_owned(), Value::Bool(v != "0")));
    }
    if let Some(day) = read("shareTokensFrom") {
        found.push(("shareTokensFrom".to_owned(), Value::String(day)));
    }
    found
}

/// Windows: the Electron app's `cloud.json` (cloud.js), beside its settings.
#[cfg(not(target_os = "macos"))]
fn old_settings() -> Vec<(String, Value)> {
    const KEYS: [&str; 8] = ["hackerName", "hackerTag", "pendingHackerName", "xp", "updateRightAway", "shareTokens", "shareTokensFrom", "fallbackDeviceID"];
    let file: Option<PathBuf> = paths::legacy_data().map(|d| d.join("cloud.json"));
    let all = file.and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<Value>(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).ok());
    let Some(Value::Object(mut all)) = all else { return Vec::new() };
    KEYS.iter()
        .filter_map(|k| {
            let v = all.shift_remove(*k)?;
            // This app keeps the level as text.
            Some(((*k).to_owned(), if *k == "xp" && v.is_object() { Value::String(v.to_string()) } else { v }))
        })
        .collect()
}

/// Whether the app this one replaces runs now, talking to the same API (`staging`: the staging one; its staging build is
/// another app with another account).
pub fn old_app_running(staging: bool) -> bool {
    if paths::legacy_data().is_none() {
        return false;
    }
    let me = std::process::id() as proc::Pid;
    let own = std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned());
    proc::all().into_iter().filter(|pid| *pid != me).any(|pid| is_old_app(pid, own.as_deref(), staging))
}

#[cfg(target_os = "macos")]
fn is_old_app(pid: proc::Pid, own: Option<&str>, staging: bool) -> bool {
    if proc::name(pid).as_deref() != Some("atalay-terminal") {
        return false;
    }
    let Some(path) = proc::path(pid) else { return false };
    if Some(path.as_str()) == own || path.contains("Staging") != staging {
        return false;
    }
    // The same program also runs as a terminal's link to its session and as an AI's link to the app; both outlive the app.
    !proc::arguments(pid).is_some_and(|a| a.get(1).is_some_and(|a| a == "--sync-relay" || a == "--mcp-bridge"))
}

/// Electron's program, whatever it is called by now, has its code in `resources\app.asar` beside it.
#[cfg(not(target_os = "macos"))]
fn is_old_app(pid: proc::Pid, own: Option<&str>, staging: bool) -> bool {
    let Some(name) = proc::name(pid) else { return false };
    if !(name.starts_with("Orbiterm") || name.starts_with("Atalay's Terminal")) || name.contains("Staging") != staging {
        return false;
    }
    let Some(path) = proc::path(pid) else { return false };
    Some(path.as_str()) != own && std::path::Path::new(&path).parent().is_some_and(|d| d.join("resources").join("app.asar").is_file())
}
