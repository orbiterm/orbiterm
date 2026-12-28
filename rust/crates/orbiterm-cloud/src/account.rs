//! The account: signing in (GitHub or an e-mailed code), merging, terms, devices, the settings that follow the account,
//! sanctions and appeals. Ports account.js's calls and its settings sync engine.

use crate::client::{ApiResult, Client, enc};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// `GET v1/account`: who is signed in on this computer; `account` is null for a guest.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AccountInfo {
    pub account: Option<Value>,
    pub devices: Vec<Value>,
    pub terms: Option<Value>,
    pub hint: Option<Value>,
    pub pending_merge: Option<Value>,
}

pub fn get(c: &Client) -> ApiResult<AccountInfo> {
    c.get("v1/account")
}

/// Limits the pages enforce before sending (account.js).
pub const EMAIL_MAX: usize = 254;
pub const NAME_MAX: usize = 16;

/// Whether `s` is shaped like an address: one "@", something on each side, a dot in the domain.
pub fn email_ok(s: &str) -> bool {
    let s = s.trim();
    s.len() <= EMAIL_MAX && s.split_once('@').is_some_and(|(a, d)| !a.is_empty() && !a.contains(['@', ' ']) && d.contains('.') && !d.contains(['@', ' ']) && !d.starts_with('.') && !d.ends_with('.'))
}

/// A code is six digits (spaces and dashes the user typed are dropped).
pub fn clean_code(s: &str) -> Option<String> {
    let d: String = s.chars().filter(char::is_ascii_digit).collect();
    (d.len() == 6).then_some(d)
}

/// `POST v1/auth/github`: the address to open in the browser; the sign-in is then polled (`POLL_EVERY`, up to `POLL_FOR`).
pub fn github_start(c: &Client) -> ApiResult<String> {
    let v: Value = c.post("v1/auth/github", &json!({}))?;
    Ok(v.get("url").and_then(Value::as_str).unwrap_or_default().to_owned())
}

pub const POLL_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
pub const POLL_FOR: std::time::Duration = std::time::Duration::from_secs(600);

/// `POST v1/auth/email`: sends the code.
pub fn email_start(c: &Client, email: &str) -> ApiResult<Value> {
    c.post("v1/auth/email", &json!({ "email": email.trim() }))
}

/// `POST v1/auth/email/verify`: `{account, result}`; `result` says whether a merge is needed.
pub fn email_verify(c: &Client, email: &str, code: &str) -> ApiResult<Value> {
    c.post("v1/auth/email/verify", &json!({ "email": email.trim(), "code": code }))
}

/// Another account is in the way (this computer's data and the account's): keep one. `keep` is "device" or "account".
pub fn merge(c: &Client, id: &str, keep: &str) -> ApiResult<Value> {
    c.post("v1/account/merge", &json!({ "id": id, "keep": keep }))
}

pub fn merge_cancel(c: &Client, id: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/account/merge/{}", enc(id)))
}

pub fn accept_terms(c: &Client, version: &str) -> ApiResult<Value> {
    c.post("v1/account/terms", &json!({ "version": version }))
}

/// Takes another computer off the account.
pub fn remove_device(c: &Client, id: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/account/devices/{}", enc(id)))
}

pub fn clear_hint(c: &Client) -> ApiResult<Value> {
    c.delete("v1/account/hint")
}

/// The reasons offered when someone leaves.
pub fn leave_reasons(c: &Client) -> ApiResult<Value> {
    c.get("v1/account/leave-reasons")
}

// ----- sanctions -----

/// `GET v1/me/sanctions`: the user's bans and warnings; the app asks every 15 minutes.
pub const SANCTIONS_EVERY: std::time::Duration = std::time::Duration::from_secs(900);

pub fn sanctions(c: &Client) -> ApiResult<Value> {
    c.get("v1/me/sanctions")
}

pub const APPEAL_MAX: usize = 2000;

pub fn appeal(c: &Client, sanction_id: &str, text: &str) -> ApiResult<Value> {
    c.post("v1/appeals", &json!({ "sanction_id": sanction_id, "text": text.chars().take(APPEAL_MAX).collect::<String>() }))
}

// ----- the settings that follow the account -----

/// One setting that follows the account: its key, its category (conflicts are decided by category), its default and whether
/// the account's value wins over this computer's the first time.
#[derive(Debug, Clone)]
pub struct SyncItem {
    pub key: String,
    pub cat: String,
    pub default: Value,
    pub account_wins: bool,
    /// Taken only after the rest (a setting that depends on another).
    pub late: bool,
}

/// What the app does for the engine: read and write its own settings.
pub trait SyncHost {
    fn read(&self, key: &str) -> Option<Value>;
    fn write(&self, key: &str, value: &Value);
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SettingsReply {
    pub settings: Map<String, Value>,
    pub revs: HashMap<String, i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PutReply {
    pub revs: HashMap<String, i64>,
    pub conflicts: Vec<String>,
}

pub fn settings_get(c: &Client) -> ApiResult<SettingsReply> {
    c.get("v1/settings")
}

/// `PUT v1/settings {set, base}`: `base` is the revision each key was last taken at, so a change made elsewhere meanwhile
/// comes back as a conflict instead of being overwritten.
pub fn settings_put(c: &Client, set: &Map<String, Value>, base: &HashMap<String, i64>) -> ApiResult<PutReply> {
    c.put("v1/settings", &json!({ "set": set, "base": base }))
}

/// A guest's language is kept on the device record: `PUT v1/settings {set:{language}}`.
pub fn put_language(c: &Client, language: &str) -> ApiResult<PutReply> {
    c.put("v1/settings", &json!({ "set": { "language": language } }))
}

/// The sync engine: `first` on sign-in (the account's values come in, or this computer's go up), `tick` every 5 s sends what
/// changed, `pull` takes what changed elsewhere.
pub struct Sync {
    items: Vec<SyncItem>,
    revs: HashMap<String, i64>,
    sent: HashMap<String, Value>,
}

pub const SYNC_TICK: std::time::Duration = std::time::Duration::from_secs(5);

impl Sync {
    pub fn new(items: Vec<SyncItem>) -> Self {
        Self { items, revs: HashMap::new(), sent: HashMap::new() }
    }

    fn apply(&mut self, host: &dyn SyncHost, reply: &SettingsReply, only_missing: bool) {
        let mut order: Vec<&SyncItem> = self.items.iter().collect();
        order.sort_by_key(|i| i.late);
        for it in order {
            let Some(v) = reply.settings.get(&it.key) else { continue };
            let have = host.read(&it.key);
            if only_missing && have.is_some() && !it.account_wins {
                continue;
            }
            if have.as_ref() != Some(v) {
                host.write(&it.key, v);
            }
            self.sent.insert(it.key.clone(), v.clone());
        }
        self.revs.extend(reply.revs.clone());
    }

    /// On sign-in: take the account's settings, and send up the ones the account doesn't have.
    pub fn first(&mut self, c: &Client, host: &dyn SyncHost) -> ApiResult<()> {
        let r = settings_get(c)?;
        self.apply(host, &r, true);
        self.tick(c, host)
    }

    /// Takes what changed on the account since (another computer's change).
    pub fn pull(&mut self, c: &Client, host: &dyn SyncHost) -> ApiResult<()> {
        let r = settings_get(c)?;
        self.apply(host, &r, false);
        Ok(())
    }

    /// Sends what changed here since the last send. A conflict (the account's copy is newer) is taken from the account.
    pub fn tick(&mut self, c: &Client, host: &dyn SyncHost) -> ApiResult<()> {
        let mut set = Map::new();
        for it in &self.items {
            let now = host.read(&it.key).unwrap_or_else(|| it.default.clone());
            if self.sent.get(&it.key) != Some(&now) {
                set.insert(it.key.clone(), now);
            }
        }
        if set.is_empty() {
            return Ok(());
        }
        let r = settings_put(c, &set, &self.revs)?;
        self.revs.extend(r.revs);
        for (k, v) in set {
            if !r.conflicts.contains(&k) {
                self.sent.insert(k, v);
            }
        }
        if !r.conflicts.is_empty() {
            self.pull(c, host)?;
        }
        Ok(())
    }

    /// Sign-out or another account: forget what was sent.
    pub fn reset(&mut self) {
        self.revs.clear();
        self.sent.clear();
    }
}
