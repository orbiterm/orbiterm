//! One-time, read-only copy of the installed app's settings into this app's own store.
//!
//! Mac: the Swift app's preferences domain (`com.atalaykarahan.atalay-terminal`, read with `defaults export`, which only reads).
//! Windows: the Electron app's `settings.json` in its data folder (`%APPDATA%\Atalay's Terminal`). Plus the app's own small files
//! that live beside it (the accounts and the AI colours record). Nothing is ever written to, moved or deleted from the old app's
//! data. A setting this app already has is never overwritten, and the copy runs once (a marker in the new settings).

use anyhow::{Context, Result};
use orbiterm_base::{now_ms, paths, prefs};
use serde_json::{Map, Value, json};
use std::path::Path;

/// The Mac app's preferences domain.
pub const MAC_DOMAIN: &str = "com.atalaykarahan.atalay-terminal";
/// The marker in the new settings: when it was copied, from where, how many settings.
const DONE_KEY: &str = "importedFromOldApp";
/// The old app's own files that come over when this app has none yet.
const FILES: [&str; 2] = ["claude-accounts.json", "ai-colors.json"];

/// Settings never copied: system noise, window frames, update bookkeeping and anything that looks like a secret.
fn skip(key: &str) -> bool {
    let k = key.to_lowercase();
    k == DONE_KEY.to_lowercase()
        || key.starts_with("NS")
        || key.starts_with("Apple")
        || key.starts_with("SU")
        || key.starts_with("restoreStartedAt")
        || k.starts_with("com.apple.")
        || k.contains("token")
        || k.contains("secret")
        || k.contains("password")
        || k.contains("credential")
        || k.contains("apikey")
        || k.contains("api_key")
        || k.contains("accesskey")
        || k.contains("privatekey")
}

/// The old app's settings as JSON, read-only. Dates and data (which no setting of ours is) are left out.
pub fn legacy_settings() -> Result<Map<String, Value>> {
    #[cfg(target_os = "macos")]
    {
        let mut m = crate::plist::domain(MAC_DOMAIN).context("cannot read the installed app's settings")?;
        m.retain(|_, v| !v.is_null());
        Ok(m)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let Some(dir) = paths::legacy_data() else { anyhow::bail!("the installed app's data folder was not found") };
        let file = dir.join("settings.json");
        let bytes = std::fs::read(&file).with_context(|| format!("cannot read {}", file.display()))?;
        match serde_json::from_slice::<Value>(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes))? {
            Value::Object(m) => Ok(m),
            _ => anyhow::bail!("{} is not a settings file", file.display()),
        }
    }
}

/// The names of the old app's settings that would be copied (never their values): what a check prints.
pub fn legacy_key_names() -> Result<Vec<String>> {
    let mut names: Vec<String> = legacy_settings()?.keys().filter(|k| !skip(k)).cloned().collect();
    names.sort();
    Ok(names)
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
    /// Settings not copied on purpose (system noise, anything secret-looking).
    pub skipped: Vec<String>,
    /// The old app's files brought over.
    pub files: Vec<String>,
}

/// Copies what is not here yet. Runs once: later calls do nothing unless `again`. The old app's data is only read.
pub fn run(again: bool) -> Result<Report> {
    if done() && !again {
        return Ok(Report::default());
    }
    let settings = legacy_settings()?;
    let mut report = Report::default();
    let mut keys: Vec<&String> = settings.keys().collect();
    keys.sort();
    for key in keys {
        if skip(key) {
            report.skipped.push(key.clone());
        } else if prefs::get(key).is_some() {
            report.kept.push(key.clone());
        } else {
            prefs::set(key, settings[key].clone());
            report.copied.push(key.clone());
        }
    }
    if let Some(dir) = paths::legacy_data() {
        for name in FILES {
            let from = dir.join(name);
            let to = paths::data().join(name);
            if from.is_file() && !to.exists() {
                match copy_file(&from, &to) {
                    Ok(()) => report.files.push(name.to_owned()),
                    Err(e) => tracing::warn!("cannot copy {}: {e}", from.display()),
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
                Err(e) => tracing::warn!("cannot save the AI colours: {e}"),
            }
        }
    }
    prefs::set(DONE_KEY, json!({"at": now_ms(), "from": if cfg!(target_os = "macos") { MAC_DOMAIN } else { "settings.json" }, "count": report.copied.len()}));
    Ok(report)
}

/// A copy of one file, 0600, whole or not at all. The source is only read.
fn copy_file(from: &Path, to: &Path) -> Result<()> {
    let bytes = std::fs::read(from)?;
    paths::write_private(to, &bytes)?;
    Ok(())
}
