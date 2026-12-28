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
use std::time::{Duration, Instant, SystemTime};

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
/// How long a file no note names any more is kept (a block just added may not have been saved yet, one just deleted may come back).
const FILE_GRACE: Duration = Duration::from_secs(600);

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

/// What another app that has the same folder open did to it since it was last read here.
#[derive(Default)]
pub struct Outside {
    /// Notes that are new or read differently now.
    pub notes: Vec<Theirs>,
    /// Notes the other app deleted (its order doesn't name them any more).
    pub gone: Vec<String>,
}

/// A note as another app wrote it.
pub struct Theirs {
    pub note: Map<String, Value>,
    seen: Seen,
}

type Hash = [u8; 32];
type Stamp = (SystemTime, u64);

/// A note's file as it was when read or written here.
struct Seen {
    /// Of the file's bytes: whether another app wrote it since.
    disk: Hash,
    /// Of the note in it (keys sorted): whether it has to be written again.
    note: Hash,
    stamp: Option<Stamp>,
    hidden: bool,
}

#[derive(Default)]
struct Inner {
    key: Option<[u8; 32]>,
    /// A note is written again only when it changed, and only a file read or written here is ever deleted.
    known: HashMap<String, Seen>,
    /// Files that are there and couldn't be read: left as they are, and nothing the notes share is swept meanwhile.
    unread: HashMap<String, Option<Stamp>>,
    /// The index as read: the fields this version doesn't know of are written back.
    index: Map<String, Value>,
    /// Each shared document's file as read or written here.
    docs: HashMap<String, Hash>,
    /// Files no note names, since when (None: since before the notes were read, so nothing here can bring them back).
    unnamed: HashMap<String, Option<Instant>>,
    swept: bool,
}

pub struct Store {
    pub dir: PathBuf,
    keys: Box<dyn KeySource>,
    read_only: bool,
    inner: Mutex<Inner>,
}

fn sha(data: &[u8]) -> Hash {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).into()
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// A file's bytes, None when there is no such file.
fn read_opt(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// A file that doesn't open and whose name is needed: kept beside it under another name, never written over.
fn set_aside(path: &Path) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".unreadable-{}", orbiterm_base::now_ms() as u64));
    tracing::warn!("notes: {} can't be read, kept as {}", path.display(), name.to_string_lossy());
    std::fs::rename(path, path.with_file_name(name))
}

impl Store {
    /// A store over `dir`. `read_only` never writes anything (not a note, not a backup, not a key), for looking at notes
    /// that belong to another app.
    pub fn open(dir: impl Into<PathBuf>, keys: Box<dyn KeySource>, read_only: bool) -> Self {
        Self { dir: dir.into(), keys, read_only, inner: Mutex::new(Inner::default()) }
    }

    /// The Rust build's own folder (`ORBITERM_DATA_DIR`, else its own), Keys beside Notes.
    pub fn open_default() -> Self {
        let base = orbiterm_base::paths::data();
        Self::open(base.join("Notes"), Box::new(KeyFile { path: base.join("Keys").join("notes") }), false)
    }

    /// The installed app's notes, to read only: `<app folder>/Notes`, its key in `<app folder>/Keys/notes` (Mac) or sealed in
    /// `<app folder>/notes.key` (Windows).
    pub fn open_legacy_read_only() -> Option<Self> {
        let base = orbiterm_base::paths::legacy_data()?;
        #[cfg(windows)]
        let keys = Box::new(crate::unseal::SafeStorageKey { dir: base.clone() });
        #[cfg(not(windows))]
        let keys = Box::new(KeyFile { path: base.join("Keys").join("notes") });
        Some(Self::open(base.join("Notes"), keys, true))
    }

    pub fn read_only(&self) -> bool {
        self.read_only
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.note"))
    }

    /// The names of the notes' files; an error when the folder is there and can't be read (never "no notes" then).
    fn stored(&self) -> std::io::Result<Vec<String>> {
        let dir = match std::fs::read_dir(&self.dir) {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let mut out = vec![];
        for e in dir {
            if let Some(n) = e?.file_name().to_str().and_then(|n| n.strip_suffix(".note")) {
                out.push(n.to_owned());
            }
        }
        Ok(out)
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
                if !create || self.read_only || !self.stored()?.is_empty() {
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

    /// A note's (or the index's) file opened: the object in it and what is remembered of it. None when it isn't one this
    /// version can read.
    fn opened(&self, name: &str, file: &[u8], key: &[u8; 32]) -> Option<(Map<String, Value>, Seen)> {
        let plain = open_with(file, HEADER, name, key)?;
        let v = serde_json::from_slice::<Value>(&plain).ok()?;
        let note = sha(&swift_json(&v));
        let Value::Object(o) = v else { return None };
        if name != INDEX && o.get("id").and_then(Value::as_str) != Some(name) {
            return None;
        }
        let hidden = o.get("aiHidden").and_then(Value::as_bool) == Some(true);
        Some((o, Seen { disk: sha(file), note, stamp: None, hidden }))
    }

    /// Every note, in their order; `None` when there are none yet. An error when there are notes and not one opens (another key,
    /// a damaged folder): an empty notebook in their place would be saved over them.
    pub fn load(&self) -> Result<Option<Pad>, StoreError> {
        let names = self.stored()?;
        if names.is_empty() {
            return Ok(None);
        }
        let key = self.the_key(false)?;
        let mut notes: HashMap<String, Map<String, Value>> = HashMap::new();
        let mut inner = self.inner.lock();
        inner.known.clear();
        inner.unread.clear();
        inner.index.clear();
        for name in &names {
            let path = self.file(name);
            let at = stamp(&path);
            let got = (name == INDEX || valid_name(name)).then(|| std::fs::read(&path).ok()).flatten().and_then(|f| self.opened(name, &f, &key));
            match got {
                Some((o, seen)) => {
                    inner.known.insert(name.clone(), Seen { stamp: at, ..seen });
                    if name == INDEX {
                        inner.index = o;
                    } else {
                        notes.insert(name.clone(), o);
                    }
                }
                None => {
                    tracing::warn!("notes: {name}.note can't be read, left as it is");
                    inner.unread.insert(name.clone(), at);
                }
            }
        }
        if notes.is_empty() && inner.known.is_empty() {
            return Err(StoreError::NotANote(names.into_iter().find(|n| n != INDEX).unwrap_or_else(|| INDEX.to_owned())));
        }
        if notes.is_empty() && inner.unread.keys().any(|n| n != INDEX) {
            return Err(StoreError::NotANote(inner.unread.keys().find(|n| *n != INDEX).cloned().unwrap_or_default()));
        }
        let index = inner.index.clone();
        drop(inner);
        let order: Vec<String> = order_of(&index).into_iter().filter(|id| notes.contains_key(id)).collect();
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

    /// The notes' files that are there and couldn't be read (left alone; the screens may say so).
    pub fn unread(&self) -> Vec<String> {
        self.inner.lock().unread.keys().cloned().collect()
    }

    /// What another app did to the folder since it was read here (nothing is written). A note's file is opened again only when its
    /// time or size changed.
    pub fn look(&self) -> Result<Outside, StoreError> {
        let mut out = Outside::default();
        let names = self.stored()?;
        if names.is_empty() {
            return Ok(out);
        }
        let key = self.the_key(false)?;
        let mut inner = self.inner.lock();
        for name in names.iter().filter(|n| *n == INDEX || valid_name(n)) {
            let path = self.file(name);
            let at = stamp(&path);
            let same = match (inner.known.get(name), inner.unread.get(name)) {
                (Some(s), _) => s.stamp.is_some() && s.stamp == at,
                (None, Some(s)) => s.is_some() && *s == at,
                _ => false,
            };
            if same {
                continue;
            }
            let Ok(file) = std::fs::read(&path) else { continue };
            if let Some(s) = inner.known.get_mut(name).filter(|s| s.disk == sha(&file)) {
                s.stamp = at;
                continue;
            }
            match self.opened(name, &file, &key) {
                Some((o, seen)) if name == INDEX => {
                    inner.index = o;
                    inner.known.insert(name.clone(), Seen { stamp: at, ..seen });
                }
                Some((o, seen)) => {
                    // The same note in other words (another nonce, the keys in another order): nothing changed.
                    let same = inner.known.get(name).is_some_and(|s| s.note == seen.note);
                    if same {
                        inner.known.insert(name.clone(), Seen { stamp: at, ..seen });
                    } else {
                        out.notes.push(Theirs { note: o, seen: Seen { stamp: at, ..seen } });
                    }
                    inner.unread.remove(name);
                }
                None if !inner.known.contains_key(name) => {
                    inner.unread.insert(name.clone(), at);
                }
                None => {}
            }
        }
        // A note whose file is gone: deleted by the other app when its order says so too, else written again at the next save.
        let there: HashSet<&String> = names.iter().collect();
        let listed: HashSet<String> = order_of(&inner.index).into_iter().collect();
        let missing: Vec<String> = inner.known.keys().filter(|n| *n != INDEX && !there.contains(n)).cloned().collect();
        for name in missing {
            if there.contains(&INDEX.to_owned()) && !listed.contains(&name) {
                out.gone.push(name);
            } else {
                inner.known.remove(&name);
            }
        }
        Ok(out)
    }

    /// Whether this note is what its file held when last read or written here.
    pub fn is_kept(&self, name: &str, object: &Map<String, Value>) -> bool {
        self.inner.lock().known.get(name).is_some_and(|s| s.note == sha(&swift_json(&Value::Object(object.clone()))))
    }

    /// What `look` found was taken in: from here on that is what the file held.
    pub fn taken(&self, t: Theirs) {
        if let Some(id) = t.note.get("id").and_then(Value::as_str) {
            self.inner.lock().known.insert(id.to_owned(), t.seen);
        }
    }

    /// A note another app deleted was let go here too.
    pub fn let_go(&self, name: &str) {
        self.inner.lock().known.remove(name);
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
        let newest = self.stored().unwrap_or_default().iter().filter_map(|n| mtime(&self.file(n))).max();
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

    /// Writes one object as the file `name`.
    fn write(&self, name: &str, plain: &[u8], hidden: bool, key: &[u8; 32]) -> Result<(), StoreError> {
        let path = self.file(name);
        let sealed = seal_with(plain, HEADER, name, key)?;
        atomic_write(&path, &sealed)?;
        let seen = Seen { disk: sha(&sealed), note: sha(plain), stamp: stamp(&path), hidden };
        let mut inner = self.inner.lock();
        inner.known.insert(name.to_owned(), seen);
        inner.unread.remove(name);
        Ok(())
    }

    /// Keeps one object as a note's (or the index's) file when it differs from what is there. A file another app wrote since it was
    /// read here is not lost: a private note's version of it becomes a note of its own (returned), one that doesn't open is set aside.
    fn put(&self, object: &Map<String, Value>, name: &str, key: &[u8; 32]) -> Result<Option<Map<String, Value>>, StoreError> {
        let plain = swift_json(&Value::Object(object.clone()));
        let hash = sha(&plain);
        let have = self.inner.lock().known.get(name).map(|s| (s.disk, s.note));
        // What the Windows app wrote is the same notes in another key order: not written again for that alone.
        if have.is_some_and(|h| h.1 == hash) {
            return Ok(None);
        }
        let mut theirs = None;
        // A file that can't be read now isn't written over: the error goes back, and the save is tried again.
        if let Some(file) = read_opt(&self.file(name))?.filter(|f| have.is_none_or(|h| h.0 != sha(f))) {
            match self.opened(name, &file, key) {
                None => set_aside(&self.file(name))?,
                Some((o, _)) if name != INDEX && !object.contains_key("shared") && o.get("blocks") != object.get("blocks") => {
                    let mut o = o;
                    let id = crate::note::note_id();
                    o.insert("id".into(), id.clone().into());
                    o.remove("session");
                    o.remove("sessionLabel");
                    let hidden = o.get("aiHidden").and_then(Value::as_bool) == Some(true);
                    self.write(&id, &swift_json(&Value::Object(o.clone())), hidden, key)?;
                    theirs = Some(o);
                }
                Some(_) => {}
            }
        }
        let hidden = object.get("aiHidden").and_then(Value::as_bool) == Some(true);
        self.write(name, &plain, hidden, key)?;
        Ok(theirs)
    }

    /// The notes as the app has them now: each that changed written again, each no longer there deleted; the documents of notes
    /// that are gone, and the files no note names any more (after a grace), go too. `held`: files a note may still get back (an
    /// undo). Returns notes another app had written meanwhile in the place of one of these (kept as notes of their own).
    pub fn save(&self, pad: &Pad, held: &HashSet<String>) -> Result<Vec<Map<String, Value>>, StoreError> {
        self.writable()?;
        let key = self.the_key(true)?;
        orbiterm_base::paths::make_private(&self.dir);
        let mut order: Vec<String> = Vec::new();
        let mut theirs = vec![];
        let mut failed = None;
        for note in &pad.notes {
            let Some(id) = note.get("id").and_then(Value::as_str) else { continue };
            if !valid_name(id) || order.iter().any(|o| o == id) {
                continue;
            }
            order.push(id.to_owned());
            // One note that can't be written doesn't keep the others from it.
            match self.put(note, id, &key) {
                Ok(Some(o)) => {
                    order.push(o.get("id").and_then(Value::as_str).unwrap_or_default().to_owned());
                    theirs.push(o);
                }
                Ok(None) => {}
                Err(e) => failed = failed.or(Some(e)),
            }
        }
        let mut index = self.inner.lock().index.clone();
        // A note that is there and couldn't be read keeps its place.
        let mut all = order.clone();
        for id in order_of(&index) {
            if !all.contains(&id) && self.inner.lock().unread.contains_key(&id) {
                all.push(id);
            }
        }
        // A folder a newer version wrote stays that version's.
        let v = index.get("v").and_then(Value::as_i64).unwrap_or(0);
        index.insert("v".into(), if v > crate::note::VERSION { v } else { pad.v }.into());
        index.insert("ordered".into(), true.into());
        index.insert("order".into(), Value::Array(all.into_iter().map(Value::String).collect()));
        for (k, id) in [("pinned", &pad.pinned), ("current", &pad.current)] {
            match id {
                Some(p) => index.insert(k.into(), p.clone().into()),
                None => index.remove(k),
            };
        }
        self.put(&index, INDEX, &key)?;
        self.inner.lock().index = index;
        if let Some(e) = failed {
            return Err(e);
        }
        let keep: HashSet<&str> = order.iter().map(String::as_str).collect();
        let stale: Vec<(String, Hash)> = self.inner.lock().known.iter().filter(|(n, _)| *n != INDEX && !keep.contains(n.as_str())).map(|(n, s)| (n.clone(), s.disk)).collect();
        for (name, disk) in stale {
            // Only what was read or written here goes: one another app wrote since stays (and is read again).
            match read_opt(&self.file(&name)) {
                Ok(Some(f)) if sha(&f) == disk => {
                    std::fs::remove_file(self.file(&name))?;
                    let _ = std::fs::remove_file(self.y_file(&name));
                }
                Err(e) => return Err(e.into()),
                _ => {}
            }
            self.inner.lock().known.remove(&name);
        }
        self.sweep(&keep, pad, held);
        Ok(theirs)
    }

    /// The notes AI may not see, from the files' own content as read or written here (what was last saved): the tools ask this
    /// on every call and don't take anyone's word for it.
    pub fn hidden_ids(&self) -> HashSet<String> {
        self.inner.lock().known.iter().filter(|(n, s)| n.as_str() != INDEX && s.hidden).map(|(n, _)| n.clone()).collect()
    }

    // ---------- a shared note's document ----------

    fn y_file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.ydoc"))
    }

    /// A shared note's document; None when there is none. An error when it is there and doesn't open.
    pub fn load_y(&self, id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        if !valid_name(id) {
            return Ok(None);
        }
        let Some(file) = read_opt(&self.y_file(id))? else { return Ok(None) };
        let key = self.the_key(false)?;
        let doc = open_with(&file, Y_HEADER, &format!("{id}.ydoc"), &key).ok_or_else(|| StoreError::NotANote(format!("{id}.ydoc")))?;
        self.inner.lock().docs.insert(id.to_owned(), sha(&file));
        Ok(Some(doc))
    }

    /// `None` deletes it. What another app wrote there since is the same document with other changes in it: joined, not replaced.
    pub fn save_y(&self, id: &str, data: Option<&[u8]>) -> Result<(), StoreError> {
        self.writable()?;
        if !valid_name(id) || data.is_some_and(|d| d.len() > Y_MAX) {
            return Err(StoreError::BadRequest);
        }
        let path = self.y_file(id);
        let Some(data) = data else {
            self.inner.lock().docs.remove(id);
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        };
        let key = self.the_key(true)?;
        orbiterm_base::paths::make_private(&self.dir);
        let aad = format!("{id}.ydoc");
        let had = self.inner.lock().docs.get(id).copied();
        let mut joined = None;
        if let Some(file) = read_opt(&path)?.filter(|f| had != Some(sha(f))) {
            match open_with(&file, Y_HEADER, &aad, &key) {
                Some(old) => joined = yrs::merge_updates_v1([old.as_slice(), data]).ok(),
                None => set_aside(&path)?,
            }
        }
        let sealed = seal_with(joined.as_deref().unwrap_or(data), Y_HEADER, &aad, &key)?;
        atomic_write(&path, &sealed)?;
        self.inner.lock().docs.insert(id.to_owned(), sha(&sealed));
        Ok(())
    }

    /// Clears what no note needs any more: documents whose note is gone, files no block names. Nothing while a note's file can't be
    /// read or hasn't been read yet (another app's): what it names isn't known.
    fn sweep(&self, keep: &HashSet<&str>, pad: &Pad, held: &HashSet<String>) {
        let Ok(names) = self.stored() else { return };
        let mut inner = self.inner.lock();
        if names.iter().any(|n| !inner.known.contains_key(n)) {
            return;
        }
        let old = |e: &std::fs::DirEntry| e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d > FILE_GRACE);
        if let Ok(dir) = std::fs::read_dir(&self.dir) {
            for e in dir.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if let Some(id) = name.strip_suffix(".ydoc")
                    && !keep.contains(id) && old(&e) {
                        let _ = std::fs::remove_file(e.path());
                    }
            }
        }
        let used = referenced(&pad.notes);
        let first = !std::mem::replace(&mut inner.swept, true);
        let Ok(dir) = std::fs::read_dir(self.files_dir()) else { return };
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !valid_sha(&name) {
                continue;
            }
            if used.contains(&name) || held.contains(&name) {
                inner.unnamed.remove(&name);
                continue;
            }
            let since = *inner.unnamed.entry(name.clone()).or_insert_with(|| (!first).then(Instant::now));
            if since.is_none_or(|t| t.elapsed() > FILE_GRACE) && old(&e) && std::fs::remove_file(e.path()).is_ok() {
                inner.unnamed.remove(&name);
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
        // One that is there is touched, so the sweep sees it is wanted; a damaged one is written again.
        if self.get_file(sha).is_some() {
            if let Ok(f) = std::fs::File::options().write(true).open(self.blob(sha)) {
                let _ = f.set_modified(SystemTime::now());
            }
            return true;
        }
        let run = || -> Result<(), StoreError> {
            orbiterm_base::paths::make_private(&self.dir);
            orbiterm_base::paths::make_private(&self.files_dir());
            atomic_write(&self.blob(sha), &seal_with(data, FILE_HEADER, &format!("file:{sha}"), &key)?)?;
            Ok(())
        };
        run().inspect_err(|e| tracing::warn!("notes: a file wasn't kept: {e}")).is_ok()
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
        let _one = self.inner.lock();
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
}

fn order_of(index: &Map<String, Value>) -> Vec<String> {
    let mut seen = HashSet::new();
    index.get("order").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter(|s| seen.insert(s.to_owned())).map(str::to_owned).collect()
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
