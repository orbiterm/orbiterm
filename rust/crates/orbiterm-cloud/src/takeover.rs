//! What comes over from the app this one takes the place of (the Swift app's folder, the Electron app's), and whether that
//! app runs beside this one. Its files are only read: this app keeps its own copy of the device token, so neither app can
//! take the other's file away.
//!
//! The device token is the only key to an account that never signed in (the API recognises no computer by its hash any
//! more), so it is brought over before the first call. Two copies of the app then share one token and one device row, which
//! the API allows; what they must not do both is speak for the computer (`old_app_running`, `Cloud`'s `beside`).

use crate::client::{Client, PRODUCTION_API, api_name, api_url};
use orbiterm_base::{now_ms, paths, prefs, proc};
use std::sync::atomic::{AtomicBool, Ordering};

/// The old app's settings could not be read at this start: whether the user shares token counts isn't known.
static UNKNOWN: AtomicBool = AtomicBool::new(false);

/// Someone who turned the sharing of token counts off must not find it on again: nothing is shared until the settings are read.
pub fn settings_unknown() {
    UNKNOWN.store(true, Ordering::Relaxed);
}

pub(crate) fn settings_known() -> bool {
    !UNKNOWN.load(Ordering::Relaxed)
}

fn token_done(api: &str) -> String {
    format!("tokenTookOver.{api}")
}

/// Whether this app talks to the server the old one does. A trial talks to the staging one, where the account is another.
pub fn same_server() -> bool {
    url::Url::parse(PRODUCTION_API).is_ok_and(|old| api_name(&old) == api_name(&api_url()))
}

/// The device token the old app keeps for this API, both apps naming the file alike.
pub fn old_token(api: &str) -> std::io::Result<Option<String>> {
    let Some(dir) = paths::legacy_data() else { return Ok(None) };
    let text = match std::fs::read(dir.join(format!("device-token-{api}"))) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        b => String::from_utf8(b?).unwrap_or_default(),
    };
    let t = text.trim();
    Ok((!t.is_empty() && t.len() <= 512 && t.bytes().all(|b| b.is_ascii_graphic())).then(|| t.to_owned()))
}

/// Before the first call: the old app's token, when this one has none, and its settings about the server. Once each. False: there is
/// a token that can't be read now, and an account made without it would be a second one.
pub fn run(client: &Client) -> bool {
    #[cfg(not(target_os = "macos"))]
    settings();
    let done = token_done(&client.api_name());
    if client.has_token() || prefs::get(&done).is_some() {
        return true;
    }
    match old_token(&client.api_name()) {
        Ok(None) => {}
        Ok(Some(t)) => {
            client.set_token(Some(&t));
            // Not taken as done until it is on the disk: the next launch tries again then.
            if client.token_kept() {
                prefs::set(&done, now_ms());
            }
        }
        Err(e) => {
            tracing::error!("the older Orbiterm's account can't be read: {e}");
            return false;
        }
    }
    true
}

/// The Electron app keeps what it knows of the server in a file of its own, `cloud.json` (cloud.js). Whatever is set here already
/// stays. (The Swift app's is among its other settings, which orbiterm-model brings.)
#[cfg(not(target_os = "macos"))]
fn settings() {
    const DONE: &str = "cloudTookOver";
    const OF_ACCOUNT: [&str; 4] = ["hackerName", "hackerTag", "pendingHackerName", "xp"];
    const OTHERS: [&str; 4] = ["updateRightAway", "shareTokens", "shareTokensFrom", "fallbackDeviceID"];
    let Some(dir) = paths::legacy_data().filter(|_| prefs::get(DONE).is_none()) else { return };
    let mut all = match std::fs::read(dir.join("cloud.json")) {
        // (Not JSON: the old app starts with nothing then too.)
        Ok(b) => serde_json::from_slice(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).unwrap_or_default(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
        Err(e) => {
            tracing::error!("the older Orbiterm's cloud.json can't be read, the next start tries again: {e}");
            return settings_unknown();
        }
    };
    let keys = OTHERS.iter().chain(OF_ACCOUNT.iter().filter(|_| same_server()));
    let mut new: Vec<(String, serde_json::Value)> = keys
        .filter_map(|k| {
            let v = all.remove(*k).filter(|v| !v.is_null() && prefs::get(k).is_none())?;
            // This app keeps the level as text.
            Some(((*k).to_owned(), if *k == "xp" && v.is_object() { v.to_string().into() } else { v }))
        })
        .collect();
    new.push((DONE.into(), now_ms().into()));
    prefs::set_all(new);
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
