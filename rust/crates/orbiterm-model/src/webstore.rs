//! One-time, read-only copy of what the old app's pages kept in the browser's local storage (the sound, the dashboard's layout,
//! the folded cards, the leaderboard's and Source Control's views, the tips already read ...) into this app's settings.
//!
//! Mac: WebKit keeps it in `~/Library/WebKit/<bundle id>/WebsiteData/Default/<hash>/<hash>/LocalStorage/localstorage.sqlite3` (the
//! values are UTF-16 blobs; the pages were `file://` pages). Windows: Electron's `Local Storage/leveldb` in the data folder. Both are
//! read from a copy, the old app may be running; nothing there is written. A setting this app already has is never overwritten, a
//! missing or broken file only means nothing comes over, and neither the keys nor the values are written to the log.

use crate::leveldb;
use anyhow::{Context, Result};
use orbiterm_base::{now_ms, paths, prefs};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The marker in the settings: when it was copied, how many settings.
const DONE_KEY: &str = "importedWebStorage";
/// The new files' text that was never saved: the file the editor keeps it in (orbiterm-git's editor).
const UNTITLED_FILE: &str = "untitled-files.json";

/// The local storage of the old app's pages: key to text.
pub type Store = BTreeMap<String, String>;

/// What a copy did, by the old names (never the values).
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Taken over.
    pub taken: Vec<String>,
    /// This app had it already: left as it was.
    pub kept: Vec<String>,
    /// Nothing of this app's matches it: a cache, a browser-only window place, a value that makes no sense here.
    pub left: Vec<String>,
}

/// Whether the copy was made already.
pub fn done() -> bool {
    prefs::get(DONE_KEY).is_some()
}

/// Copies what is not here yet, once. A storage that can't be read now is tried again at the next start. `same_server`: this app
/// talks to the server the old one did; on another one the account is another too, and what belongs to it stays behind.
pub fn run(same_server: bool) -> Result<Report> {
    if done() {
        return Ok(Report::default());
    }
    let Some(store) = read_legacy()? else {
        // The old app was never here: nothing to look for again.
        prefs::set(DONE_KEY, json!({"at": now_ms(), "count": 0}));
        return Ok(Report::default());
    };
    let report = apply(&store, same_server)?;
    tracing::info!("the old pages' storage: {} settings taken over, {} already set here", report.taken.len(), report.kept.len());
    Ok(report)
}

/// The old app's local storage, if it has one on this computer.
pub fn read_legacy() -> Result<Option<Store>> {
    #[cfg(target_os = "macos")]
    {
        let root = paths::home().join("Library/WebKit").join(crate::import::MAC_DOMAIN).join("WebsiteData");
        if !root.is_dir() {
            return Ok(None);
        }
        read_webkit(&root).map(Some)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let Some(data) = paths::legacy_data() else { return Ok(None) };
        let dir = |of: PathBuf| Some(of.join("Local Storage").join("leveldb")).filter(|d| d.is_dir());
        // Viktoria's page had a session of its own, for the greeting she is at.
        let hers = dir(data.join("Partitions").join("viktoria")).and_then(|d| read_chromium(&d).ok());
        let Some(dir) = dir(data) else { return Ok(hers) };
        let mut store = read_chromium(&dir)?;
        store.extend(hers.into_iter().flatten().filter(|(k, _)| k.starts_with("mascot_")));
        Ok(Some(store))
    }
}

/// A folder of copies, made in this app's own data folder and removed again.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Result<Scratch> {
        let dir = paths::data().join(format!(".{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------- the Mac: WebKit's local storage ----------

/// The `file://` pages' storage below WebKit's `WebsiteData` folder.
pub fn read_webkit(root: &Path) -> Result<Store> {
    let mut files = Vec::new();
    // macOS 14 and later: one folder per origin (hashed), in it one per page inside the page; its own has the same name.
    let origins = match std::fs::read_dir(root.join("Default")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).context("cannot read the local storage"),
        d => d.into_iter().flatten().flatten(),
    };
    for a in origins {
        let own = a.path().join(a.file_name());
        let db = own.join("LocalStorage").join("localstorage.sqlite3");
        if db.is_file() && origin_is_file(&own.join("origin")) {
            files.push(db);
        }
    }
    // Before that: one file per origin.
    let old = root.join("LocalStorage").join("file__0.localstorage");
    if old.is_file() {
        files.push(old);
    }
    // WebKit can have left an older one behind: the last written counts.
    let wal_of = |db: &Path| PathBuf::from(format!("{}-wal", db.display()));
    let written = |file: &Path| std::fs::metadata(file).and_then(|m| m.modified()).ok();
    files.sort_by_key(|db| std::cmp::Reverse(written(&wal_of(db)).max(written(db))));
    let scratch = Scratch::new("web-import")?;
    let mut out = Store::new();
    for (i, db) in files.iter().enumerate() {
        let copy = scratch.0.join(format!("{i}.sqlite3"));
        // The newest writes are in the write-ahead log beside it. It goes first: merged into the database meanwhile, what it
        // has is only written twice.
        let wal = wal_of(db);
        if wal.is_file() {
            std::fs::copy(&wal, wal_of(&copy)).context("cannot copy the local storage")?;
        }
        std::fs::copy(db, &copy).context("cannot copy the local storage")?;
        match read_sqlite(&copy) {
            Ok(store) => store.into_iter().for_each(|(k, v)| _ = out.entry(k).or_insert(v)),
            Err(e) if i == 0 => return Err(e),
            Err(e) => tracing::warn!("an older local storage of the old app can't be read: {e}"),
        }
    }
    Ok(out)
}

/// The first string of WebKit's origin record is the page's protocol: a length (4 bytes), whether it is 8-bit, the characters.
fn origin_is_file(path: &Path) -> bool {
    let Ok(b) = std::fs::read(path) else { return false };
    let Some(len) = b.get(..4).map(|l| u32::from_le_bytes([l[0], l[1], l[2], l[3]]) as usize) else { return false };
    b.get(4) == Some(&1) && b.get(5..5 + len.min(16)) == Some(b"file".as_slice())
}

fn read_sqlite(copy: &Path) -> Result<Store> {
    use rusqlite::types::ValueRef;
    let conn = rusqlite::Connection::open_with_flags(copy, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut stmt = conn.prepare("SELECT key, value FROM ItemTable")?;
    let mut rows = stmt.query([])?;
    let mut out = Store::new();
    while let Some(row) = rows.next()? {
        let key = match row.get_ref(0)? {
            ValueRef::Text(t) | ValueRef::Blob(t) => String::from_utf8_lossy(t).into_owned(),
            _ => continue,
        };
        // The values are kept as UTF-16 (little-endian).
        let value = match row.get_ref(1)? {
            ValueRef::Blob(b) => utf16(b),
            ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
            _ => continue,
        };
        out.insert(key, value);
    }
    Ok(out)
}

fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&units)
}

// ---------- Windows: Electron's local storage (Chromium's LevelDB) ----------

/// The `file://` pages' storage in a `Local Storage/leveldb` folder.
pub fn read_chromium(dir: &Path) -> Result<Store> {
    let scratch = Scratch::new("web-import")?;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        if !["LOCK", "LOG", "LOG.old"].iter().any(|n| name == *n) && entry.path().is_file() {
            // One that can't be read now (or went meanwhile) may be the newest: all of it again at the next start.
            std::fs::copy(entry.path(), scratch.0.join(&name)).context("cannot copy the local storage")?;
        }
    }
    let all = leveldb::read_all(&scratch.0)?;
    Ok(chromium_keys(&all, "file://"))
}

/// The items of one origin: the key is `_` and the origin, a 0 byte, a byte for how the name is written, the name; the value starts with
/// the same byte for itself.
pub fn chromium_keys(all: &BTreeMap<Vec<u8>, Vec<u8>>, origin: &str) -> Store {
    let prefix = [b"_", origin.as_bytes(), b"\0"].concat();
    let text = |format: u8, b: &[u8]| match format {
        0 => Some(utf16(b)),
        1 => Some(b.iter().map(|c| char::from(*c)).collect()),
        _ => None,
    };
    let mut out = Store::new();
    for (k, v) in all {
        let (Some(name), Some((vf, value))) = (k.strip_prefix(prefix.as_slice()), v.split_first()) else { continue };
        let Some((kf, name)) = name.split_first() else { continue };
        if let (Some(name), Some(value)) = (text(*kf, name), text(*vf, value)) {
            out.insert(name, value);
        }
    }
    out
}

// ---------- what each one is here ----------

/// The setting names this app keeps the old pages' keys under, with the value in the type this app reads: nothing for a key that
/// has no counterpart (or a value that makes no sense).
fn convert(key: &str, raw: &str) -> Vec<(String, Value)> {
    let json = || serde_json::from_str::<Value>(raw).ok();
    let object = || json().filter(Value::is_object);
    let array = || json().filter(Value::is_array);
    let text = |ok: &[&str]| Some(raw.to_owned()).filter(|r| ok.contains(&r.as_str()));
    let flag = || raw == "1";
    let number = || raw.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0);
    let one = |k: &str, v: Option<Value>| v.map(|v| vec![(k.to_owned(), v)]).unwrap_or_default();
    match key {
        "radar.layout" => one("layout.dashboard", object().filter(|v| v["v"] == 2)),
        "radar.sound" => one("soundOn", Some(json!(flag()))),
        "radar.collapsed" => one("cardsCollapsed", array().map(|a| Value::Array(a.as_array().into_iter().flatten().filter(|x| x.is_string()).cloned().collect()))),
        "radar.cleared" => one("radar.cleared", cleared(raw)),
        "spend.range" => one("spend.range", text(&["today", "7d", "30d", "12w", "12m"]).map(Value::from)),
        "lb-by" => one("lb-by", text(&["all", "week"]).map(Value::from)),
        "lb-who" => one("lb-who", text(&["friends", "everyone"]).map(Value::from)),
        "lb-metric" => one("lb-metric", text(&["tokens", "xp"]).map(Value::from)),
        "lb-goal-moment" => one("lb-goal-moment", Some(raw.to_owned()).filter(|r| !r.is_empty()).map(Value::from)),
        k if k.starts_with("lb-told-") => told(k),
        "git.sideWidth" => one("git.sideWidth", number().map(Value::from)),
        "git.graphHeight" => one("git.graphHeight", number().map(Value::from)),
        "git.shut.changes" | "git.shut.graph" | "git.ignoreTrim" | "git.collapse" | "git.inline" => one(key, Some(json!(flag()))),
        "git.smartCommit" => one("git.smartCommit", text(&["always", "never"]).map(Value::from)),
        "whatsnew.tips" | "notes.aiHint" | "notes.trustSaid" => one(key, object()),
        "roadmap.seen" => one("roadmap.seen", Some(raw.to_owned()).filter(|r| !r.is_empty()).map(Value::from)),
        "build.task" => one("build.task", number().map(Value::from)),
        "build.rewarded" => one("build.rewarded", Some(raw.to_owned()).filter(|r| !r.is_empty()).map(Value::from)),
        k if k.starts_with("build.done.") => one(k, array()),
        k if k.starts_with("build.draft.") => one(k, object()),
        "sanctionsSeen" => one("sanctionsSeen", array()),
        "xpLevel" | "fireDay" => one(key, Some(raw.to_owned()).filter(|r| !r.is_empty()).map(Value::from)),
        "chatWindowSize" => one("chatWindowSize", array().filter(|a| a.as_array().is_some_and(|a| a.len() == 2 && a.iter().all(|n| n.as_f64().is_some_and(|n| n > 0.0))))),
        "msgEmojiRecent" => one(
            "messages.recentEmoji",
            array().map(|a| Value::from(a.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))).filter(|v| v != ""),
        ),
        "chats.folded" => one("chatFolded", array().map(|a| Value::Array(a.as_array().into_iter().flatten().filter(|x| x.is_string()).cloned().collect()))),
        "settings.pane" => one("settings.pane", text(&["account", "appearance", "chats", "claude", "shortcuts", "privacy", "general"]).map(Value::from)),
        "kf-at" => one("feedPlayedAt", number().map(Value::from)),
        "nf.levels" | "nf.weeks" | "nf.friends" | "nf.feed" => one(key, array()),
        "nf.seenAt" => one("nf.seenAt", json().filter(Value::is_number)),
        "nf.weeksSkip" => one("nf.weeksSkip", json().filter(Value::is_string)),
        "sync.on" => one("sync.on", text(&["0"]).map(Value::from)),
        "sync.guestLang" => one("sync.guestLang", Some(raw.to_owned()).filter(|r| !r.is_empty()).map(Value::from)),
        // Without the revisions beside it (`sync.revs.*`) this computer meets the account as if for the first time: what the
        // account has newer comes here, and what differs is asked, never sent over it because it was read otherwise here.
        k if k.starts_with("sync.base.") => one(k, object()),
        "cinematic" => one("mapCinematic", Some(json!(raw != "off"))),
        "mascot_first_greet_idx" => one("mascotGreeting", raw.trim().parse::<u64>().ok().map(Value::from)),
        k if k.starts_with("orbited.opened.") || k.starts_with("wrapped.opened.") => one(k, flag().then(|| json!(true))),
        _ => Vec::new(),
    }
}

/// A leaderboard line told today ("lb-told-<which>-<day>": the position moved, said once a day): kept here under the board it was for.
fn told(key: &str) -> Vec<(String, Value)> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let Some(which) = key.strip_prefix("lb-told-").and_then(|k| k.strip_suffix(today.as_str())).and_then(|k| k.strip_suffix('-')) else { return Vec::new() };
    let board = match which {
        "week" => "xp-all",
        "week-friends" => "xp-friends",
        "tokens-week" => "tokens-all",
        "tokens-week-friends" => "tokens-friends",
        _ => return Vec::new(),
    };
    vec![(format!("lb-told-{board}"), json!(today))]
}

/// The panels cleared today: the page kept `{ day: "Tue Dec 29 2026", panels: { id: { t, <counters> } } }`; here each panel has its own record
/// with the day as the midnight it was cleared after. Another day's clearing is gone, as it was there.
fn cleared(raw: &str) -> Option<Value> {
    use chrono::{Local, TimeZone};
    let page: Value = serde_json::from_str(raw).ok()?;
    let now = Local::now();
    if page["day"].as_str()? != now.format("%a %b %d %Y").to_string() {
        return None;
    }
    let midnight = Local.from_local_datetime(&now.date_naive().and_hms_opt(0, 0, 0)?).earliest()?.timestamp_millis() as f64;
    let mut out = Map::new();
    for (id, c) in page["panels"].as_object()? {
        if !["p-research", "p-files", "p-mix", "p-log", "p-workers", "p-spend"].contains(&id.as_str()) {
            continue;
        }
        let mut one = Map::new();
        one.insert("at".into(), c["t"].clone());
        one.insert("day".into(), json!(midnight));
        for field in ["web", "tools", "cost", "saved", "out", "cr", "cw", "cats", "files", "models"] {
            if let Some(v) = c.get(field) {
                one.insert(field.into(), v.clone());
            }
        }
        out.insert(id.clone(), Value::Object(one));
    }
    Some(Value::Object(out)).filter(|o| o.as_object().is_some_and(|m| !m.is_empty()))
}

/// A new file's text that was never saved comes back as the editor keeps it. Whether there was one to take.
fn untitled(raw: &str) -> Result<bool> {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(raw) else { return Ok(false) };
    let kept: Vec<Value> = list
        .iter()
        .filter_map(|f| Some(json!({"n": f["n"].as_u64().filter(|n| *n > 0 && *n < 1_000_000)?, "text": f["text"].as_str().filter(|t| !t.is_empty())?})))
        .collect();
    let file = paths::data().join(UNTITLED_FILE);
    if kept.is_empty() || file.exists() {
        return Ok(false);
    }
    paths::write_private(&file, &serde_json::to_vec(&kept)?).context("cannot keep the new files' text")?;
    Ok(true)
}

/// The account's: the level and the places told already, the feed, the tasks, the settings as the server had them last.
fn of_account(key: &str) -> bool {
    ["xpLevel", "fireDay", "lb-goal-moment", "roadmap.seen", "sanctionsSeen"].contains(&key)
        || ["lb-told-", "nf.", "build.", "sync.base.", "orbited.opened.", "wrapped.opened."].iter().any(|p| key.starts_with(p))
}

/// Sets what this app doesn't have yet, together with the marker; reports it by the old names.
pub fn apply(store: &Store, same_server: bool) -> Result<Report> {
    let mut report = Report::default();
    let mut new: Vec<(String, Value)> = Vec::new();
    for (key, raw) in store {
        if key == "files.untitled" {
            if untitled(raw)? { report.taken.push(key.clone()) } else if raw.trim() == "[]" { report.left.push(key.clone()) } else { report.kept.push(key.clone()) }
            continue;
        }
        let set = if same_server || !of_account(key) { convert(key, raw) } else { Vec::new() };
        if set.is_empty() {
            report.left.push(key.clone());
            continue;
        }
        let had = new.len();
        new.extend(set.into_iter().filter(|(name, _)| prefs::get(name).is_none()));
        if new.len() > had { report.taken.push(key.clone()) } else { report.kept.push(key.clone()) }
    }
    new.push((DONE_KEY.into(), json!({"at": now_ms(), "count": report.taken.len()})));
    prefs::set_all(new);
    Ok(report)
}
