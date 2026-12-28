//! The notes' files: the same folder, names and encryption the Swift and Electron apps use, so the notes a user has are
//! opened unchanged by either app. A file for each note ("<id>.note") and one for their order and the pinned note
//! ("_index.note"), each AES-256-GCM sealed and bound to its name; a shared note's Yjs document ("<id>.ydoc") and the files
//! the notes hold ("files/<sha256>") beside them, sealed with the same key. Every write is whole or not at all.

use crate::util::{self, swift_json, valid_name, valid_sha};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::Result;
use orbiterm_base::t;
use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What a note's file starts with: that it's a note, and the version of how it's laid out.
pub const HEADER: &[u8] = b"note\x01";
/// A shared note's document ("ydoc" + 1) and a note's file ("file" + 1).
pub const Y_HEADER: &[u8] = b"ydoc\x01";
pub const FILE_HEADER: &[u8] = b"file\x01";
/// The file of the notes' order and the pinned one: a name no note has (theirs are letters, digits and dashes).
pub const INDEX: &str = "_index";
/// A document bigger than this isn't kept.
pub const Y_MAX: usize = 4_000_000;
const OVERHEAD: usize = 12 + 16;

#[derive(Debug)]
pub enum StoreError {
    /// There are notes, and no key to read them.
    KeyMissing,
    /// The key's file isn't a key, or a new one couldn't be written.
    KeyFile,
    NotANote(String),
    BadRequest,
    /// Windows could not seal or open the key for this user.
    KeyProtect,
    KeyDamaged,
    /// The store was opened to read only (a try on the user's own notes).
    ReadOnly,
    Io(std::io::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::KeyMissing => f.write_str(&t("notewin.err.keyMissing")),
            Self::KeyFile => f.write_str(&t("notewin.err.keyFile")),
            Self::NotANote(name) => f.write_str(&orbiterm_base::tp("notewin.err.notANote", &[("name", name)])),
            Self::BadRequest => f.write_str(&t("notewin.err.badRequest")),
            Self::KeyProtect => f.write_str(&t("notewin.err.keyProtect")),
            Self::KeyDamaged => f.write_str(&t("notewin.err.keyDamaged")),
            Self::ReadOnly => f.write_str("the notes are open read-only"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for StoreError {}
impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Where the notes' key lives. The Mac keeps 32 random bytes in a file of the app's own (`KeyFile`); the Windows app seals
/// them with the system for this user, so the app that runs there supplies its own source.
pub trait KeySource: Send + Sync {
    /// The key, `None` when there is none yet.
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError>;
    /// Keeps a new key, only if there is none yet (two copies of the app starting at once keep one key, not two). False when
    /// another one was there first.
    fn create(&self, key: &[u8; 32]) -> Result<bool, StoreError>;
}

/// The key as the Mac keeps it: a file of 32 bytes that only this user can read.
pub struct KeyFile {
    pub path: PathBuf,
}

impl KeySource for KeyFile {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        match std::fs::read(&self.path) {
            Ok(b) => {
                // A file that isn't a key is left as it is: a new key in its place would open none of the notes.
                <[u8; 32]>::try_from(b.as_slice()).map(Some).map_err(|_| StoreError::KeyFile)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn create(&self, key: &[u8; 32]) -> Result<bool, StoreError> {
        let dir = self.path.parent().ok_or(StoreError::KeyFile)?;
        orbiterm_base::paths::make_private(dir);
        let part = dir.join(format!(".{}.{}.part", self.path.file_name().and_then(|n| n.to_str()).unwrap_or("key"), util::new_id()));
        orbiterm_base::paths::write_private(&part, key)?;
        // A link gives the file its name only while the name is free; a rename would take the other one's place.
        let made = std::fs::hard_link(&part, &self.path);
        let _ = std::fs::remove_file(&part);
        match made {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

/// A file written whole or not at all, a few tries when another program (an antivirus) holds it a moment.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match orbiterm_base::paths::write_private(path, bytes) {
            Err(e) if tries < 4 && matches!(e.kind(), std::io::ErrorKind::PermissionDenied) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            r => return r,
        }
    }
}

fn seal_with(plain: &[u8], header: &[u8], aad_tail: &str, key: &[u8; 32]) -> Result<Vec<u8>, StoreError> {
    let cipher = Aes256Gcm::new(key.into());
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|_| StoreError::KeyFile)?;
    let aad = [header, aad_tail.as_bytes()].concat();
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: &aad }).map_err(|_| StoreError::BadRequest)?;
    Ok([header, &nonce, &sealed].concat())
}

fn open_with(file: &[u8], header: &[u8], aad_tail: &str, key: &[u8; 32]) -> Option<Vec<u8>> {
    if file.len() < header.len() + OVERHEAD || !file.starts_with(header) {
        return None;
    }
    let cipher = Aes256Gcm::new(key.into());
    let aad = [header, aad_tail.as_bytes()].concat();
    let body = &file[header.len()..];
    cipher.decrypt(Nonce::from_slice(&body[..12]), Payload { msg: &body[12..], aad: &aad }).ok()
}

/// The notes as the app keeps them: `{ v, ordered, pinned, current, notes }`.
#[derive(Debug, Clone, Default)]
pub struct Pad {
    pub v: i64,
    pub ordered: bool,
    pub pinned: Option<String>,
    pub current: Option<String>,
    /// The folder was copied before the first note is changed to v4 (Swift's `backedUp`).
    pub backed_up: bool,
    pub notes: Vec<Map<String, Value>>,
}

struct Inner {
    key: Option<[u8; 32]>,
    /// Each file's content as read or written here: a note is written again only when it changed, and only a file read or
    /// written here is ever deleted (one that couldn't be read stays as it is).
    known: HashMap<String, Vec<u8>>,
}

pub struct Store {
    pub dir: PathBuf,
    keys: Box<dyn KeySource>,
    read_only: bool,
    inner: Mutex<Inner>,
}

impl Store {
    /// A store over `dir`. `read_only` never writes anything (not a note, not a backup, not a key), for looking at notes
    /// that belong to another app.
    pub fn open(dir: impl Into<PathBuf>, keys: Box<dyn KeySource>, read_only: bool) -> Self {
        Self { dir: dir.into(), keys, read_only, inner: Mutex::new(Inner { key: None, known: HashMap::new() }) }
    }

    /// The Rust build's own folder (`ORBITERM_DATA_DIR`, else its own), Keys beside Notes.
    pub fn open_default() -> Self {
        let base = orbiterm_base::paths::data();
        Self::open(base.join("Notes"), Box::new(KeyFile { path: base.join("Keys").join("notes") }), false)
    }

    /// The Swift app's notes, to read only: `<app folder>/Notes`, its key in `<app folder>/Keys/notes`.
    pub fn open_legacy_read_only() -> Option<Self> {
        let base = orbiterm_base::paths::legacy_data()?;
        Some(Self::open(base.join("Notes"), Box::new(KeyFile { path: base.join("Keys").join("notes") }), true))
    }

    pub fn read_only(&self) -> bool {
        self.read_only
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.note"))
    }

    fn stored(&self) -> Vec<String> {
        std::fs::read_dir(&self.dir)
            .map(|d| d.flatten().filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".note")).map(str::to_owned)).collect())
            .unwrap_or_default()
    }

    fn writable(&self) -> Result<(), StoreError> {
        if self.read_only { Err(StoreError::ReadOnly) } else { Ok(()) }
    }

    /// The key, made the first time only while there's no note it would have to read.
    fn the_key(&self, create: bool) -> Result<[u8; 32], StoreError> {
        if let Some(k) = self.inner.lock().key {
            return Ok(k);
        }
        let key = match self.keys.load()? {
            Some(k) => k,
            None => {
                if !(create && !self.read_only && self.stored().is_empty()) {
                    return Err(StoreError::KeyMissing);
                }
                let mut k = [0u8; 32];
                getrandom::fill(&mut k).map_err(|_| StoreError::KeyFile)?;
                if self.keys.create(&k)? { k } else { self.keys.load()?.ok_or(StoreError::KeyFile)? }
            }
        };
        self.inner.lock().key = Some(key);
        Ok(key)
    }

    pub fn seal(&self, plain: &[u8], name: &str, key: &[u8; 32]) -> Result<Vec<u8>, StoreError> {
        seal_with(plain, HEADER, name, key)
    }

    pub fn open_note(&self, file: &[u8], name: &str, key: &[u8; 32]) -> Result<Vec<u8>, StoreError> {
        open_with(file, HEADER, name, key).ok_or_else(|| StoreError::NotANote(name.to_owned()))
    }

    /// Every note, in their order; `None` when there are none yet.
    pub fn load(&self) -> Result<Option<Pad>, StoreError> {
        let names = self.stored();
        if names.is_empty() {
            return Ok(None);
        }
        let key = self.the_key(false)?;
        let mut index = Map::new();
        let mut notes: HashMap<String, Map<String, Value>> = HashMap::new();
        for name in names {
            if name != INDEX && !valid_name(&name) {
                continue;
            }
            let Ok(file) = std::fs::read(self.file(&name)) else { continue };
            let Ok(plain) = self.open_note(&file, &name, &key) else { continue };
            let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(&plain) else { continue };
            self.inner.lock().known.insert(name.clone(), plain);
            if name == INDEX {
                index = object;
            } else if object.get("id").and_then(Value::as_str) == Some(name.as_str()) {
                notes.insert(name, object);
            }
        }
        let order: Vec<String> = index
            .get("order")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).filter(|id| notes.contains_key(id)).collect())
            .unwrap_or_default();
        let mut rest: Vec<String> = notes.keys().filter(|k| !order.contains(k)).cloned().collect();
        let changed = |id: &String| notes[id].get("at").map_or(0.0, util::num);
        rest.sort_by(|a, b| changed(b).partial_cmp(&changed(a)).unwrap_or(std::cmp::Ordering::Equal));
        let version = index.get("v").and_then(Value::as_i64).unwrap_or(3);
        let list = order.iter().chain(rest.iter()).filter_map(|id| notes.get(id).cloned()).collect();
        Ok(Some(Pad {
            v: version,
            ordered: index.get("ordered").and_then(Value::as_bool).unwrap_or(false),
            pinned: index.get("pinned").and_then(Value::as_str).map(str::to_owned),
            current: index.get("current").and_then(Value::as_str).map(str::to_owned),
            // Not for a read-only store: it changes nothing, so nothing is copied and no note may be changed to v4.
            backed_up: version >= 4 || (!self.read_only && self.back_up_v3()),
            notes: list,
        }))
    }

    /// Where the backups of the notes go: next to their folder, "Notes backups" (the staging build's "Notes (staging) backups").
    pub fn backups(&self) -> PathBuf {
        let name = self.dir.file_name().and_then(|n| n.to_str()).unwrap_or("Notes");
        self.dir.with_file_name(format!("{name} backups"))
    }

    /// The folder of notes copied as it is, files still encrypted and opened by the same key, to "<backups>/<date time> v3":
    /// putting it back in place is all it takes to go back. Done again whenever the notes are still v3 and one changed since
    /// the last copy; nothing is written to the notes themselves. False when no copy is there.
    fn back_up_v3(&self) -> bool {
        let mtime = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let newest = self.stored().iter().filter_map(|n| mtime(&self.file(n))).max();
        let backups = self.backups();
        if let Ok(have) = std::fs::read_dir(&backups) {
            let last = have.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(" v3")).filter_map(|e| mtime(&e.path())).max();
            if let (Some(last), Some(newest)) = (last, newest) {
                if newest <= last {
                    return true;
                }
            } else if last.is_some() {
                return true;
            }
        }
        let partial = backups.join(format!(".partial-{}", util::new_id()));
        let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S").to_string();
        let done = (|| -> std::io::Result<()> {
            orbiterm_base::paths::make_private(&backups);
            // Copied under another name and renamed when whole: a copy cut short isn't taken for the backup.
            copy_dir(&self.dir, &partial)?;
            std::fs::rename(&partial, backups.join(format!("{stamp} v3")))
        })();
        if let Err(e) = done {
            tracing::warn!("notes: the v3 backup failed: {e}");
            let _ = std::fs::remove_dir_all(&partial);
            return false;
        }
        true
    }

    /// Keeps one object as a note's (or the index's) file when it differs from what is there.
    fn put(&self, object: &Value, name: &str, key: &[u8; 32]) -> Result<(), StoreError> {
        let plain = swift_json(object);
        {
            let inner = self.inner.lock();
            if let Some(have) = inner.known.get(name) {
                // What the Windows app wrote is the same notes in another key order: not written again for that alone.
                if *have == plain || serde_json::from_slice::<Value>(have).is_ok_and(|v| v == *object) {
                    return Ok(());
                }
            }
        }
        std::fs::create_dir_all(&self.dir)?;
        atomic_write(&self.file(name), &self.seal(&plain, name, key)?)?;
        self.inner.lock().known.insert(name.to_owned(), plain);
        Ok(())
    }

    /// The notes as the app has them now: each that changed written again, each no longer there deleted; the documents of notes
    /// that are gone, and the files no note names any more (after a grace), go too.
    pub fn save(&self, pad: &Pad) -> Result<(), StoreError> {
        self.writable()?;
        let key = self.the_key(true)?;
        orbiterm_base::paths::make_private(&self.dir);
        let mut order: Vec<String> = Vec::new();
        for note in &pad.notes {
            let Some(id) = note.get("id").and_then(Value::as_str) else { continue };
            if !valid_name(id) || order.iter().any(|o| o == id) {
                continue;
            }
            order.push(id.to_owned());
            self.put(&Value::Object(note.clone()), id, &key)?;
        }
        let mut index = Map::new();
        index.insert("v".into(), pad.v.into());
        index.insert("ordered".into(), true.into());
        index.insert("order".into(), Value::Array(order.iter().cloned().map(Value::String).collect()));
        if let Some(p) = &pad.pinned {
            index.insert("pinned".into(), p.clone().into());
        }
        if let Some(c) = &pad.current {
            index.insert("current".into(), c.clone().into());
        }
        self.put(&Value::Object(index), INDEX, &key)?;
        let keep: HashSet<&str> = order.iter().map(String::as_str).collect();
        self.sweep_y(&keep);
        if !order.is_empty() {
            self.sweep_files(&referenced(&pad.notes));
        }
        let stale: Vec<String> = self.inner.lock().known.keys().filter(|n| *n != INDEX && !keep.contains(n.as_str())).cloned().collect();
        for name in stale {
            let _ = std::fs::remove_file(self.file(&name));
            self.inner.lock().known.remove(&name);
        }
        Ok(())
    }

    /// The notes AI may not see, from the files' own content as read or written here (what was last saved): the tools ask this
    /// on every call and don't take anyone's word for it. `user` are the notes the user hid (the eye).
    pub fn hidden_ids(&self) -> HashSet<String> {
        let inner = self.inner.lock();
        inner
            .known
            .iter()
            .filter(|(name, plain)| name.as_str() != INDEX && contains(plain, b"\"aiHidden\":true"))
            .filter(|(_, plain)| serde_json::from_slice::<Value>(plain).ok().and_then(|o| o.get("aiHidden").and_then(Value::as_bool)) == Some(true))
            .map(|(name, _)| name.clone())
            .collect()
    }

    // ---------- a shared note's document ----------

    fn y_file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.ydoc"))
    }

    pub fn load_y(&self, id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        if !valid_name(id) {
            return Ok(None);
        }
        let Ok(file) = std::fs::read(self.y_file(id)) else { return Ok(None) };
        let key = self.the_key(false)?;
        Ok(open_with(&file, Y_HEADER, &format!("{id}.ydoc"), &key))
    }

    /// `None` deletes it.
    pub fn save_y(&self, id: &str, data: Option<&[u8]>) -> Result<(), StoreError> {
        self.writable()?;
        if !valid_name(id) {
            return Err(StoreError::BadRequest);
        }
        let Some(data) = data else {
            let _ = std::fs::remove_file(self.y_file(id));
            return Ok(());
        };
        let key = self.the_key(true)?;
        std::fs::create_dir_all(&self.dir)?;
        atomic_write(&self.y_file(id), &seal_with(data, Y_HEADER, &format!("{id}.ydoc"), &key)?)?;
        Ok(())
    }

    /// The documents of notes that are gone (removed from the shared note, deleted): nothing of them stays.
    fn sweep_y(&self, keep: &HashSet<&str>) {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return };
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(id) = name.strip_suffix(".ydoc")
                && !keep.contains(id) {
                    let _ = std::fs::remove_file(e.path());
                }
        }
    }

    // ---------- the folder of files ----------

    fn files_dir(&self) -> PathBuf {
        self.dir.join("files")
    }

    fn blob(&self, sha: &str) -> PathBuf {
        self.files_dir().join(sha)
    }

    pub fn has_file(&self, sha: &str) -> bool {
        valid_sha(sha) && self.blob(sha).exists()
    }

    /// Keeps a file, encrypted, under its SHA-256. False when it couldn't be kept.
    pub fn put_file(&self, data: &[u8], sha: &str) -> bool {
        if !valid_sha(sha) || self.read_only {
            return false;
        }
        let Ok(key) = self.the_key(true) else { return false };
        if self.has_file(sha) {
            // Touched, so the sweep sees it is wanted.
            if let Ok(f) = std::fs::File::options().write(true).open(self.blob(sha)) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
            return true;
        }
        let run = || -> Result<(), StoreError> {
            orbiterm_base::paths::make_private(&self.files_dir());
            atomic_write(&self.blob(sha), &seal_with(data, FILE_HEADER, &format!("file:{sha}"), &key)?)?;
            Ok(())
        };
        run().is_ok()
    }

    /// A file's bytes; `None` when it isn't here, doesn't open, or isn't what its name says.
    pub fn get_file(&self, sha: &str) -> Option<Vec<u8>> {
        if !valid_sha(sha) {
            return None;
        }
        let file = std::fs::read(self.blob(sha)).ok()?;
        let key = self.the_key(false).ok()?;
        let plain = open_with(&file, FILE_HEADER, &format!("file:{sha}"), &key)?;
        (hex(&plain) == sha).then_some(plain)
    }

    /// The ids of file blocks added here and not yet uploaded, in the order added (newest last, 2000 at most), changed by `add`
    /// and `remove` and returned.
    pub fn pending_adds(&self, add: &[String], remove: &[String]) -> Vec<String> {
        let file = self.files_dir().join("_adds.json");
        let mut ids: Vec<String> = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
            .map(|v| v.into_iter().filter_map(|x| x.as_str().map(str::to_owned)).filter(|x| util::valid_id(x)).collect())
            .unwrap_or_default();
        if add.is_empty() && remove.is_empty() || self.read_only {
            return ids;
        }
        ids.retain(|x| !remove.contains(x) && !add.contains(x));
        ids.extend(add.iter().cloned());
        if ids.len() > 2000 {
            ids.drain(..ids.len() - 2000);
        }
        orbiterm_base::paths::make_private(&self.files_dir());
        if let Err(e) = atomic_write(&file, &serde_json::to_vec(&ids).unwrap_or_default()) {
            tracing::warn!("notes: the list of files to upload wasn't kept: {e}");
        }
        ids
    }

    pub fn remove_files(&self, shas: &[String]) {
        if self.read_only {
            return;
        }
        for s in shas.iter().filter(|s| valid_sha(s)) {
            let _ = std::fs::remove_file(self.blob(s));
        }
    }

    /// Files no block names go, once they are 10 minutes old (a block just added may not have been saved yet).
    fn sweep_files(&self, keep: &HashSet<String>) {
        let Ok(dir) = std::fs::read_dir(self.files_dir()) else { return };
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !valid_sha(&name) || keep.contains(&name) {
                continue;
            }
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 600);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

pub fn hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// The shas the notes' blocks name (a file block's `f.sha`), for the sweep after a save.
pub fn referenced(notes: &[Map<String, Value>]) -> HashSet<String> {
    let mut out = HashSet::new();
    for n in notes {
        for b in n.get("blocks").and_then(Value::as_array).into_iter().flatten() {
            if let Some(s) = b.get("f").and_then(|f| f.get("sha")).and_then(Value::as_str) {
                out.insert(s.to_owned());
            }
        }
    }
    out
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

impl Store {
    /// The decrypted bytes of a note file as last read or written (for the byte-for-byte round trip check).
    pub fn known_plain(&self, name: &str) -> Option<Vec<u8>> {
        self.inner.lock().known.get(name).cloned()
    }
}
