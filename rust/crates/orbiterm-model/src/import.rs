//! One-time, read-only copy of the installed app's settings into this app's own store.
//!
//! Mac: the Swift app's preferences domain (`com.atalaykarahan.atalay-terminal`, read with `defaults export`, which only reads).
//! Windows: the Electron app's `settings.json` in its data folder (`%APPDATA%\Atalay's Terminal`). Plus the app's own small files
//! that live beside it (the accounts and the AI colours record). Nothing is ever written to, moved or deleted from the old app's
//! data. A setting this app already has is never overwritten, and the copy runs once (a marker in the new settings).
//!
//! The deleted chats come over too, and both apps empty that list by deleting files from the same folders (`~/.claude`,
//! `~/.codex`...). A chat put back in the old app after the copy must not be deleted by this one: which chats came from there is
//! kept (`chatTrashImported`), and `trash::due` asks the old app's list again (`old_trash`) before one of them goes.

use anyhow::{Context, Result};
use orbiterm_base::{now_ms, paths, prefs};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// The Mac app's preferences domain.
pub const MAC_DOMAIN: &str = "com.atalaykarahan.atalay-terminal";
/// The marker in the new settings: when it was copied, from where, how many settings.
const DONE_KEY: &str = "importedFromOldApp";
/// The old app's own files that come over when this app has none yet.
const FILES: [&str; 4] = ["claude-accounts.json", "ai-colors.json", "shortcuts.json", "picker-shortcuts.json"];
/// The account's on its server (`orbiterm_cloud::takeover` has the same ones for Windows).
const OF_ACCOUNT: [&str; 4] = ["xp", "hackerName", "hackerTag", "pendingHackerName"];
/// Where the dashboard was: AppKit's own setting on the Mac, a setting of the app's on Windows (`window::last_place` reads both).
const MAC_PLACE: &str = "NSWindow Frame atalay-terminal.main";
pub const PLACE: &str = "dashboardBounds";
/// The deleted chats that came from the old app: id to when it was deleted there (ms).
const TRASH_IMPORTED: &str = "chatTrashImported";
/// Windows keeps the whole chats list in one setting, `chatList`; here (as on the Mac) each part has its own.
const CHAT_LIST: [(&str, &str); 9] = [
    ("favorites", "chatFavorites"),
    ("archived", "chatArchived"),
    ("folders", "chatArchivedFolders"),
    ("restored", "chatRestored"),
    ("titles", "chatTitles"),
    ("titlesAt", "chatTitlesAt"),
    ("customSeen", "chatCustomSeen"),
    ("pinned", "chatListPinned"),
    ("trash", "chatTrash"),
];
/// The old app's own bookkeeping: its updates, and the panes and tabs of its own sessions.
const ITS_OWN: [&str; 6] = ["lastRunBuild", "whatsNewUnread", "standalonePanes", "parkedPanes", "tabNames", "aiColors"];

/// Names a secret would have, whole and in small letters. The old app keeps none in its settings (the device token is a file of its own,
/// `orbiterm_cloud::takeover` brings it over): these are left out should one ever be there. Whole names only: `shareTokens` is the
/// "share my token counts" switch, and left behind, sharing would be on again.
const SECRETS: [&str; 14] = [
    "token",
    "devicetoken",
    "authtoken",
    "accesstoken",
    "refreshtoken",
    "sessiontoken",
    "admintoken",
    "idtoken",
    "apikey",
    "clientkey",
    "secret",
    "password",
    "anthropic_api_key",
    "anthropic_auth_token",
];

/// Settings never copied: system noise, window frames, the old app's bookkeeping and secrets.
fn skip(key: &str) -> bool {
    let k = key.to_lowercase();
    k == DONE_KEY.to_lowercase()
        || key.starts_with("NS")
        || key.starts_with("Apple")
        || key.starts_with("SU")
        || key.starts_with("restoreStartedAt")
        || k.starts_with("com.apple.")
        || ITS_OWN.contains(&key)
        || SECRETS.contains(&k.as_str())
}

/// The old app's settings as JSON, read-only. Dates and data (which no setting of ours is) are left out.
pub fn legacy_settings() -> Result<Map<String, Value>> {
    #[cfg(target_os = "macos")]
    {
        // The system would give it this user's, whatever home it was started with.
        if paths::trying() {
            return Ok(Map::new());
        }
        crate::plist::domain(MAC_DOMAIN).context("cannot read the installed app's settings")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let Some(dir) = paths::legacy_data() else { anyhow::bail!("the installed app's data folder was not found") };
        let file = dir.join("settings.json");
        let bytes = std::fs::read(&file).with_context(|| format!("cannot read {}", file.display()))?;
        match serde_json::from_slice::<Value>(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes))? {
            Value::Object(m) => Ok(spread_chat_list(m)),
            _ => anyhow::bail!("{} is not a settings file", file.display()),
        }
    }
}

/// Windows' `chatList` taken apart into the settings this app keeps (a part that isn't there, or is empty, gives none).
pub fn spread_chat_list(mut settings: Map<String, Value>) -> Map<String, Value> {
    let Some(Value::Object(list)) = settings.shift_remove("chatList") else { return settings };
    for (part, key) in CHAT_LIST {
        let some = match list.get(part) {
            Some(Value::Array(a)) => !a.is_empty(),
            Some(Value::Object(m)) => !m.is_empty(),
            _ => false,
        };
        if some && !settings.contains_key(key) {
            settings.insert(key.into(), list[part].clone());
        }
    }
    settings
}

/// The old app's deleted chats as they are now.
pub enum OldTrash {
    /// The old app (its settings) is no longer on the computer.
    Gone,
    /// Its settings can't be read just now.
    Unreadable,
    /// Each chat's id, and when it was deleted there (ms).
    Now(BTreeMap<String, f64>),
}

/// Read again from the old app's settings (which are only read). Slow on the Mac (it asks `defaults`): off the main thread.
pub fn old_trash() -> OldTrash {
    match legacy_settings() {
        Ok(m) if m.is_empty() => OldTrash::Gone,
        Ok(m) => OldTrash::Now(deleted_at(m.get("chatTrash"))),
        Err(_) if paths::legacy_data().is_none_or(|d| !cfg!(target_os = "macos") && !d.join("settings.json").exists()) => OldTrash::Gone,
        Err(_) => OldTrash::Unreadable,
    }
}

fn deleted_at(trash: Option<&Value>) -> BTreeMap<String, f64> {
    trash.and_then(Value::as_object).into_iter().flatten().filter_map(|(id, c)| Some((id.clone(), c.get("at")?.as_f64()?))).collect()
}

/// The deleted chats that came from the old app, and when each was deleted there.
pub fn imported_trash() -> BTreeMap<String, f64> {
    prefs::get(TRASH_IMPORTED).as_ref().and_then(Value::as_object).into_iter().flatten().filter_map(|(id, at)| Some((id.clone(), at.as_f64()?))).collect()
}

/// Whether the copy was made already.
pub fn done() -> bool {
    prefs::get(DONE_KEY).is_some()
}

/// What a copy did, by names.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Settings copied.
    pub copied: Vec<String>,
    /// Settings this app already had, left as they were.
    pub kept: Vec<String>,
    /// Settings not copied on purpose (system noise, bookkeeping, secrets).
    pub skipped: Vec<String>,
    /// The old app's files brought over.
    pub files: Vec<String>,
}

/// Copies what is not here yet. Runs once: later calls do nothing unless `again`. The old app's data is only read. `same_server`:
/// see `webstore::run`.
pub fn run(again: bool, same_server: bool) -> Result<Report> {
    if done() && !again {
        return Ok(Report::default());
    }
    Ok(copy(&settings_now()?, paths::legacy_data().as_deref(), same_server))
}

/// The old app's settings for the copy. None there is an old app that never changed one, or no old app.
fn settings_now() -> Result<Map<String, Value>> {
    if cfg!(target_os = "macos") {
        return legacy_settings();
    }
    let Some(dir) = paths::legacy_data() else { return Ok(Map::new()) };
    let mut tries = 0;
    loop {
        match legacy_settings() {
            Ok(m) => return Ok(m),
            Err(e) => match std::fs::read(dir.join("settings.json")) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
                // The old app writes it in place: read in the middle of that, it is whole a moment later. Cut off for good,
                // the old app has no settings either.
                Ok(_) if tries == 10 => {
                    tracing::error!("the settings of the older Orbiterm are damaged, none come over: {e:#}");
                    return Ok(Map::new());
                }
                Err(_) if tries == 10 => return Err(e),
                _ => {}
            },
        }
        tries += 1;
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// The copy itself, from settings and a folder given (made-up ones, to try it).
pub fn copy(settings: &Map<String, Value>, folder: Option<&Path>, same_server: bool) -> Report {
    let mut report = Report::default();
    let mut whole = true;
    // Written together at the end: a start cut short leaves nothing half here.
    let mut new: Vec<(String, Value)> = Vec::new();
    let theirs = deleted_at(settings.get("chatTrash"));
    if !theirs.is_empty() && prefs::get("chatTrash").is_none() {
        new.push((TRASH_IMPORTED.into(), json!(theirs)));
    }
    let mut keys: Vec<&String> = settings.keys().collect();
    keys.sort();
    for key in keys {
        let name = if key == MAC_PLACE { PLACE } else { key };
        if skip(name) || (!same_server && OF_ACCOUNT.contains(&key.as_str())) {
            report.skipped.push(key.clone());
        } else if prefs::get(name).is_some() {
            report.kept.push(key.clone());
        } else {
            new.push((name.into(), settings[key].clone()));
            report.copied.push(key.clone());
        }
    }
    if let Some(dir) = folder {
        for name in FILES {
            let from = dir.join(name);
            let to = paths::data().join(name);
            if from.is_file() && !to.exists() {
                match copy_file(&from, &to) {
                    Ok(()) => report.files.push(name.to_owned()),
                    Err(e) => {
                        tracing::warn!("cannot copy {}: {e}", from.display());
                        whole = false;
                    }
                }
            }
        }
    }
    // Windows keeps the AI colours record inside its settings.
    if let Some(rec) = settings.get("aiColors").filter(|v| v.is_object()) {
        let to = paths::data().join("ai-colors.json");
        if !to.exists() && let Ok(bytes) = serde_json::to_vec_pretty(rec) {
            match paths::write_private(&to, &bytes) {
                Ok(()) => report.files.push("ai-colors.json".into()),
                Err(e) => {
                    tracing::warn!("cannot save the AI colours: {e}");
                    whole = false;
                }
            }
        }
    }
    // Else again at the next start, for what is missing.
    if whole {
        new.push((DONE_KEY.into(), json!({"at": now_ms(), "from": if cfg!(target_os = "macos") { MAC_DOMAIN } else { "settings.json" }, "count": report.copied.len()})));
    }
    prefs::set_all(new);
    report
}

/// A copy of one file, 0600, whole or not at all. The source is only read.
fn copy_file(from: &Path, to: &Path) -> Result<()> {
    let bytes = std::fs::read(from)?;
    paths::write_private(to, &bytes)?;
    Ok(())
}
