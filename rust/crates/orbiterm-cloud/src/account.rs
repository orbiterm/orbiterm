//! The account: signing in (GitHub or an e-mailed code), merging, terms, devices, the settings that follow the account,
//! sanctions and appeals. Ports account.js's calls and its settings sync engine.

use crate::client::{ApiResult, Client, enc};
use orbiterm_base::prefs;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// `GET v1/account`: this computer's account. A guest has one too, with `signed_in` false.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AccountInfo {
    pub id: String,
    pub name: Option<String>,
    pub tag: Option<i64>,
    pub signed_in: bool,
    /// The GitHub login and the address it is signed in with.
    pub github: Option<String>,
    pub email: Option<String>,
    /// Why this computer's last GitHub sign-in came back without signing in (an `errors.` code): the app stops waiting.
    pub github_failed: Option<String>,
    pub avatar: Option<String>,
    /// Their own picture, not GitHub's.
    pub avatar_custom: bool,
    pub links: Map<String, Value>,
    pub github_calendar: bool,
    pub terms: Terms,
    pub devices: Vec<Device>,
    /// Another account of theirs has this address: a code to it would join the two.
    pub email_hint: Option<String>,
    pub pending: Option<Pending>,
    pub methods: Methods,
}

/// Which Terms of Use they agreed to and which is current: the app asks once when `accepted` is behind.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Terms {
    pub current: i64,
    pub accepted: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub os: Option<String>,
    pub app: Option<String>,
    pub last_seen: Option<String>,
    pub current: bool,
}

/// A sign-in that met another account: `merge` keeps the hours and the name of `mine` or `theirs`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Pending {
    pub id: String,
    /// "github" or "email".
    pub kind: String,
    pub mine: Value,
    pub theirs: Value,
}

/// What this API can sign in with.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Methods {
    pub github: bool,
    pub email: bool,
    pub profile: bool,
    pub github_calendar: bool,
}

pub fn get(c: &Client) -> ApiResult<AccountInfo> {
    c.get("v1/account")
}

/// The answers that carry the account as it is now.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct WithAccount {
    result: String,
    account: AccountInfo,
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

pub const POLL_EVERY: Duration = Duration::from_secs(2);
pub const POLL_FOR: Duration = Duration::from_secs(600);

/// `POST v1/auth/email`: sends the code.
pub fn email_start(c: &Client, email: &str) -> ApiResult<()> {
    c.post::<Value>("v1/auth/email", &json!({ "email": email.trim() })).map(drop)
}

/// `POST v1/auth/email/verify`, with the code as `clean_code` gives it: what happened ("linked", or "merge" when `pending` asks
/// which account to keep) and the account.
pub fn email_verify(c: &Client, email: &str, code: &str) -> ApiResult<(String, AccountInfo)> {
    let r: WithAccount = c.post("v1/auth/email/verify", &json!({ "email": email.trim(), "code": code }))?;
    Ok((r.result, r.account))
}

/// The two accounts of a `Pending` become one: the name and settings of `mine` (this computer's) or `theirs` stay.
pub fn merge(c: &Client, id: &str, keep_mine: bool) -> ApiResult<AccountInfo> {
    c.post::<WithAccount>("v1/account/merge", &json!({ "id": id, "keep": if keep_mine { "mine" } else { "theirs" } })).map(|r| r.account)
}

pub fn merge_cancel(c: &Client, id: &str) -> ApiResult<AccountInfo> {
    c.delete::<WithAccount>(&format!("v1/account/merge/{}", enc(id))).map(|r| r.account)
}

pub fn accept_terms(c: &Client, version: i64) -> ApiResult<AccountInfo> {
    c.post("v1/account/terms", &json!({ "version": version }))
}

/// Takes another computer off the account (never this one: `this_device`).
pub fn remove_device(c: &Client, id: &str) -> ApiResult<AccountInfo> {
    c.delete::<WithAccount>(&format!("v1/account/devices/{}", enc(id))).map(|r| r.account)
}

pub fn clear_hint(c: &Client) -> ApiResult<AccountInfo> {
    c.delete::<WithAccount>("v1/account/hint").map(|r| r.account)
}

/// The reasons offered when someone leaves.
pub fn leave_reasons(c: &Client) -> ApiResult<Value> {
    c.get("v1/account/leave-reasons")
}

// ----- sanctions -----

/// `GET v1/me/sanctions`: the user's bans and warnings in force; the app asks every 15 minutes.
pub const SANCTIONS_EVERY: Duration = Duration::from_secs(900);

pub fn sanctions(c: &Client) -> ApiResult<Vec<Value>> {
    list(c, "v1/me/sanctions", "sanctions")
}

/// Your appeals, the newest first.
pub fn appeals(c: &Client) -> ApiResult<Vec<Value>> {
    list(c, "v1/appeals", "appeals")
}

fn list(c: &Client, path: &str, name: &str) -> ApiResult<Vec<Value>> {
    let mut v: Value = c.get(path)?;
    Ok(match v.get_mut(name).map(Value::take) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    })
}

pub const APPEAL_MAX: usize = 2000;

pub fn appeal(c: &Client, sanction_id: &str, text: &str) -> ApiResult<Value> {
    c.post("v1/appeals", &json!({ "sanction_id": sanction_id, "text": crate::messages::cut(text.trim(), APPEAL_MAX) }))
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
    /// Taken only after the rest and with the state saved (the language, which changes every text).
    pub late: bool,
}

/// What the app does for the engine: read and write its own settings.
pub trait SyncHost {
    /// None: this computer has nothing of its own for it.
    fn read(&self, key: &str) -> Option<Value>;
    /// False: this computer kept its own (a value it can't use).
    fn write(&self, key: &str, value: &Value) -> bool;
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SettingsReply {
    pub settings: Map<String, Value>,
    /// The revision of each key, raised by every write.
    pub revs: HashMap<String, i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PutReply {
    /// Every key's revision now, not only the written ones'.
    pub revs: HashMap<String, i64>,
    /// The keys not written, for the account has a newer value: that value.
    pub conflicts: HashMap<String, Newer>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Newer {
    pub value: Value,
    pub rev: i64,
}

pub fn settings_get(c: &Client) -> ApiResult<SettingsReply> {
    c.get("v1/settings")
}

/// `PUT v1/settings {set, base}` (64 keys at most): `base` is the revision each key was last taken at, so a change made
/// elsewhere meanwhile comes back in `conflicts` instead of being overwritten.
pub fn settings_put(c: &Client, set: &Map<String, Value>, base: &HashMap<String, i64>) -> ApiResult<PutReply> {
    let mut body = json!({ "set": set });
    if !base.is_empty() {
        body["base"] = json!(base);
    }
    c.put("v1/settings", &body)
}

/// A guest has no settings to follow, but the API writes its notices in its language: `PUT v1/settings {set:{language}}`.
pub fn put_language(c: &Client, language: &str) -> ApiResult<()> {
    settings_put(c, &Map::from_iter([("language".to_owned(), json!(language))]), &HashMap::new()).map(drop)
}

/// A setting that differs between this computer and the account the first time the two meet.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub key: String,
    pub cat: String,
    pub here: Value,
    pub account: Value,
}

/// The first meeting, waiting for the user's answer to the conflicts.
struct Asking {
    conflicts: Vec<Conflict>,
    remote: SettingsReply,
    /// The account's values to take and this computer's to send, once answered.
    take: Vec<String>,
    up: Map<String, Value>,
}

/// The settings sync (account.js `Sync`): `start` when the account is known and signed in, `tick` a moment after a setting
/// changed here, `resync` when the line or the network is back, `event` for every live event, `stop` on signing out. One
/// thread calls it; every call may take as long as the API does.
pub struct Sync {
    items: Vec<SyncItem>,
    account: Option<String>,
    /// What was last in step with the account, by key; None until the first meeting is through.
    base: Option<Map<String, Value>>,
    /// The revision of each key as last seen here.
    revs: HashMap<String, i64>,
    /// Kept in step by a build before the revisions: the first meeting once more.
    older: Option<Map<String, Value>>,
    asking: Option<Asking>,
    /// A value just taken from the account isn't read back as this computer's change.
    quiet: HashMap<String, Instant>,
    /// What the API doesn't take (too long, a value it refuses): not sent again until it changes.
    refused: HashMap<String, Value>,
    /// After a call that failed.
    hold: Option<Instant>,
    read_at: Option<Instant>,
}

/// How long after the last change here to call `tick`.
pub const SYNC_AFTER: Duration = Duration::from_millis(450);
const QUIET: Duration = Duration::from_secs(4);
/// After an `Err` nothing is sent for this long: call `tick` again then.
pub const SYNC_RETRY: Duration = Duration::from_secs(30);
const RESYNC_EVERY: Duration = Duration::from_secs(8);
const VALUE_MAX: usize = 16_000;

/// The same JSON as JavaScript has it: 1 and 1.0 are one number, the order of keys doesn't matter.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| same(p, q))),
        _ => a == b,
    }
}

impl Sync {
    pub fn new(items: Vec<SyncItem>) -> Self {
        Self { items, account: None, base: None, revs: HashMap::new(), older: None, asking: None, quiet: HashMap::new(), refused: HashMap::new(), hold: None, read_at: None }
    }

    /// The signed-in account (its id): the account's settings first, then this computer's changes.
    pub fn start(&mut self, c: &Client, host: &dyn SyncHost, account: &str) -> ApiResult<()> {
        if self.account.as_deref() == Some(account) {
            return Ok(());
        }
        self.stop();
        self.account = Some(account.to_owned());
        let base = prefs::get(&format!("sync.base.{account}")).and_then(|v| v.as_object().cloned());
        match prefs::get(&format!("sync.revs.{account}")).and_then(|v| serde_json::from_value(v).ok()) {
            Some(revs) if base.is_some() => {
                self.revs = revs;
                self.base = base;
                self.pull(c, host)?;
            }
            _ => self.older = base,
        }
        self.tick(c, host).map(drop)
    }

    pub fn stop(&mut self) {
        *self = Self::new(std::mem::take(&mut self.items));
    }

    /// What the user is to decide, by category, with `settle`; nothing is sent or taken until then.
    pub fn conflicts(&self) -> &[Conflict] {
        self.asking.as_ref().map_or(&[], |a| &a.conflicts)
    }

    fn save(&self) {
        if let (Some(id), Some(base)) = (&self.account, &self.base) {
            prefs::set(&format!("sync.base.{id}"), Value::Object(base.clone()));
            prefs::set(&format!("sync.revs.{id}"), json!(self.revs));
        }
    }

    fn call<T>(&mut self, r: ApiResult<T>) -> ApiResult<T> {
        self.hold = r.is_err().then(|| Instant::now() + SYNC_RETRY);
        r
    }

    /// One value from the account, set here.
    fn take(&mut self, host: &dyn SyncHost, key: &str, value: &Value, rev: Option<i64>) {
        self.quiet.insert(key.to_owned(), Instant::now() + QUIET);
        if let Some(r) = rev {
            self.revs.insert(key.to_owned(), r);
        }
        let kept = if host.write(key, value) { Some(value.clone()) } else { host.read(key) };
        let base = self.base.get_or_insert_default();
        match kept {
            Some(v) => _ = base.insert(key.to_owned(), v),
            None => _ = base.remove(key),
        }
    }

    /// `take` for many: the late ones after the rest is saved.
    fn take_all(&mut self, host: &dyn SyncHost, keys: &[String], values: &Map<String, Value>, revs: &HashMap<String, i64>) {
        for late in [false, true] {
            let some: Vec<String> = self.items.iter().filter(|i| i.late == late && keys.contains(&i.key)).map(|i| i.key.clone()).collect();
            for k in some {
                if let Some(v) = values.get(&k) {
                    self.take(host, &k, v, revs.get(&k).copied());
                }
            }
            self.save();
        }
    }

    /// The first time on this computer: a setting on one side only goes to the other; one never changed here takes the
    /// account's; one that differs is asked once, by category.
    fn first(&mut self, c: &Client, host: &dyn SyncHost) -> ApiResult<()> {
        let got = settings_get(c);
        let remote = self.call(got)?;
        let mut a = Asking { conflicts: Vec::new(), take: Vec::new(), up: Map::new(), remote };
        for it in &self.items {
            let here = host.read(&it.key).filter(|v| !v.is_null());
            let before = self.older.as_ref().and_then(|o| o.get(&it.key));
            let unset = here.as_ref().is_none_or(|h| same(h, &it.default) || before.is_some_and(|b| same(h, b)));
            match (here, a.remote.settings.get(&it.key)) {
                (Some(h), None) if !unset => _ = a.up.insert(it.key.clone(), h),
                (_, None) => {}
                (Some(h), Some(r)) if same(&h, r) => {}
                (Some(h), Some(r)) if !unset && !it.account_wins => a.conflicts.push(Conflict { key: it.key.clone(), cat: it.cat.clone(), here: h, account: r.clone() }),
                _ => a.take.push(it.key.clone()),
            }
        }
        if a.conflicts.is_empty() {
            return self.meet(c, host, a);
        }
        self.asking = Some(a);
        Ok(())
    }

    /// The user's answer: the categories that take the account's values; the others keep this computer's.
    pub fn settle(&mut self, c: &Client, host: &dyn SyncHost, from_account: &[String]) -> ApiResult<()> {
        let Some(mut a) = self.asking.take() else { return Ok(()) };
        for x in std::mem::take(&mut a.conflicts) {
            if from_account.contains(&x.cat) {
                a.take.push(x.key);
            } else {
                a.up.insert(x.key, x.here);
            }
        }
        self.meet(c, host, a)
    }

    fn meet(&mut self, c: &Client, host: &dyn SyncHost, a: Asking) -> ApiResult<()> {
        self.older = None;
        self.revs = a.remote.revs.clone();
        // What goes up isn't in step until the API has it: a call that fails leaves it for the next `tick`.
        self.base = Some(a.remote.settings.iter().filter(|(k, _)| !a.take.contains(k)).map(|(k, v)| (k.clone(), v.clone())).collect());
        self.take_all(host, &a.take, &a.remote.settings, &a.remote.revs);
        self.put(c, host, a.up)
    }

    /// Whatever the account has that is newer than what this computer last saw.
    fn pull(&mut self, c: &Client, host: &dyn SyncHost) -> ApiResult<()> {
        let got = settings_get(c);
        let r = self.call(got)?;
        self.read_at = Some(Instant::now());
        self.newer(host, &r.settings, &r.revs);
        Ok(())
    }

    fn newer(&mut self, host: &dyn SyncHost, values: &Map<String, Value>, revs: &HashMap<String, i64>) {
        let Some(base) = self.base.as_mut() else { return };
        let mut take = Vec::new();
        for it in &self.items {
            let Some(v) = values.get(&it.key) else { continue };
            let here = host.read(&it.key);
            let rev = revs.get(&it.key).copied();
            let is_new = match rev {
                Some(r) => self.revs.get(&it.key).is_none_or(|k| r > *k),
                None => base.get(&it.key).is_none_or(|b| !same(b, v)),
            };
            if !is_new {
                continue;
            }
            if here.as_ref().is_some_and(|h| same(h, v)) {
                base.insert(it.key.clone(), v.clone());
                if let Some(r) = rev {
                    self.revs.insert(it.key.clone(), r);
                }
            } else {
                take.push(it.key.clone());
            }
        }
        self.take_all(host, &take, values, revs);
    }

    /// What changed here goes to the account; a key the account holds newer comes back and applies here.
    fn put(&mut self, c: &Client, host: &dyn SyncHost, set: Map<String, Value>) -> ApiResult<()> {
        let all: Vec<(String, Value)> = set.into_iter().collect();
        for some in all.chunks(64) {
            let set: Map<String, Value> = some.iter().cloned().collect();
            let known = self.revs.iter().filter(|(k, _)| set.contains_key(*k)).map(|(k, r)| (k.clone(), *r)).collect();
            let r = match settings_put(c, &set, &known) {
                Err(e) if e.code == "bad_setting" => {
                    // One value it doesn't take, named, and nothing was written: the others go without it.
                    if let Some((k, v)) = e.body.get("key").and_then(Value::as_str).and_then(|k| set.get_key_value(k)) {
                        tracing::warn!("settings sync: the API doesn't take {k}");
                        self.refused.insert(k.clone(), v.clone());
                    }
                    return self.call(Err(e));
                }
                r => self.call(r)?,
            };
            let base = self.base.get_or_insert_default();
            for (k, v) in &set {
                if r.conflicts.contains_key(k) {
                    continue;
                }
                base.insert(k.clone(), v.clone());
                // Only the keys written here: a newer one this computer hasn't applied yet would be hidden from `pull`.
                if let Some(n) = r.revs.get(k) {
                    self.revs.insert(k.clone(), *n);
                }
            }
            let lost: Vec<String> = r.conflicts.keys().cloned().collect();
            let values = r.conflicts.iter().map(|(k, n)| (k.clone(), n.value.clone())).collect();
            let revs = r.conflicts.iter().map(|(k, n)| (k.clone(), n.rev)).collect();
            self.take_all(host, &lost, &values, &revs);
        }
        Ok(())
    }

    /// Sends what changed here. The answer is when to call it again though nothing changes (a try that failed, a value taken
    /// a moment ago); None: at the next change.
    pub fn tick(&mut self, c: &Client, host: &dyn SyncHost) -> ApiResult<Option<Duration>> {
        let now = Instant::now();
        if self.account.is_none() || self.asking.is_some() {
            return Ok(None);
        }
        if let Some(until) = self.hold.filter(|h| *h > now) {
            return Ok(Some(until - now));
        }
        if self.base.is_none() {
            self.first(c, host)?;
        }
        self.quiet.retain(|_, until| *until > now);
        let Some(base) = &self.base else { return Ok(None) };
        let mut set = Map::new();
        let mut again: Option<Duration> = None;
        for it in &self.items {
            // Null is "nothing of its own": the API can't keep one and refuses the whole call with it.
            let Some(v) = host.read(&it.key).filter(|v| !v.is_null()) else { continue };
            if base.get(&it.key).is_some_and(|b| same(b, &v)) || self.refused.get(&it.key).is_some_and(|r| same(r, &v)) {
                continue;
            }
            if let Some(until) = self.quiet.get(&it.key) {
                let left = *until - now;
                again = Some(again.map_or(left, |a| a.min(left)));
                continue;
            }
            if v.to_string().encode_utf16().count() > VALUE_MAX {
                tracing::warn!("settings sync: {} is too long to send", it.key);
                self.refused.insert(it.key.clone(), v);
                continue;
            }
            set.insert(it.key.clone(), v);
        }
        if !set.is_empty() {
            self.put(c, host, set)?;
        }
        Ok(again)
    }

    /// The line or the network came back: the account is read first, then this computer's changes go out.
    pub fn resync(&mut self, c: &Client, host: &dyn SyncHost) -> ApiResult<Option<Duration>> {
        self.hold = None;
        if self.base.is_some() && self.asking.is_none() && self.read_at.is_none_or(|t| t.elapsed() >= RESYNC_EVERY) {
            self.pull(c, host)?;
        }
        self.tick(c, host)
    }

    /// The live `settings` event: another computer changed some. `device` is this computer's id (`AccountInfo::devices`).
    pub fn event(&mut self, host: &dyn SyncHost, ev: &Value, device: Option<&str>) {
        if ev.get("type").and_then(Value::as_str) != Some("settings") || self.base.is_none() || self.asking.is_some() {
            return;
        }
        if device.is_some() && ev.get("from").and_then(Value::as_str) == device {
            return;
        }
        if let Some(set) = ev.get("set").and_then(Value::as_object) {
            let revs = ev.get("revs").and_then(|r| serde_json::from_value(r.clone()).ok()).unwrap_or_default();
            self.newer(host, set, &revs);
        }
    }
}
