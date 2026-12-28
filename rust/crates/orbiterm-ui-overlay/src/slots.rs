//! The saved folders (ShortcutStore in Overlay.swift): the Ring's 5 slices in shortcuts.json and the 14 places around the
//! new-terminal picker in picker-shortcuts.json, in the app's data folder, a list of `{name, dir}` or null.

use anyhow::{Result, bail};
use orbiterm_base::paths;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Set {
    /// The Ring's slices.
    Ring,
    /// The places around the folder picker.
    Around,
}

impl Set {
    pub fn count(self) -> usize {
        match self {
            Set::Ring => 5,
            Set::Around => 14,
        }
    }

    fn file(self) -> &'static str {
        match self {
            Set::Ring => "shortcuts.json",
            Set::Around => "picker-shortcuts.json",
        }
    }
}

/// A saved folder. Its identity (`ino` and `dev`, as the Windows app writes them) is in `rest`: the slot follows a renamed folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub name: String,
    pub dir: String,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

/// What a folder keeps through a rename: its file number and its volume's, as text (64-bit numbers don't fit JSON's).
#[derive(Clone, PartialEq)]
struct Identity {
    ino: String,
    dev: String,
}

impl Identity {
    /// None when it isn't a folder; `ino` "0" where the disk has no such numbers.
    #[cfg(unix)]
    fn of(dir: &Path) -> Option<Identity> {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(dir).ok().filter(|m| m.is_dir())?;
        Some(Identity { ino: m.ino().to_string(), dev: m.dev().to_string() })
    }

    #[cfg(windows)]
    fn of(dir: &Path) -> Option<Identity> {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, GetFileInformationByHandle};
        if !dir.is_dir() {
            return None;
        }
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // A folder opens only with this flag, and no access asked for is enough to be told who it is.
        let known = std::fs::OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(dir).is_ok_and(|f| unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) } != 0);
        let ino = if known { u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow) } else { 0 };
        Some(Identity { ino: ino.to_string(), dev: info.dwVolumeSerialNumber.to_string() })
    }

    /// A Mac numbers its volumes anew at every start; beside each other in one folder the file number alone tells two apart.
    fn is(&self, other: &Identity) -> bool {
        self.ino == other.ino && (cfg!(unix) || self.dev == other.dev)
    }
}

/// A slot against the disk, and whether it changed. Its folder is there: its identity is noted. It is gone: the folder beside it with
/// that identity is it, renamed, and the slot goes along (its name too, unless it was given another). Not found (deleted, moved
/// elsewhere, a drive that is out): it stays as it was, shown as missing.
fn follow(slot: &mut Slot) -> bool {
    let text = |k: &str| slot.rest.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let known = Identity { ino: text("ino"), dev: text("dev") };
    let at = Path::new(&slot.dir);
    if let Some(now) = Identity::of(at) {
        if now.ino == "0" || now.is(&known) {
            return false;
        }
        slot.rest.insert("ino".into(), now.ino.into());
        slot.rest.insert("dev".into(), now.dev.into());
        return true;
    }
    if known.ino.is_empty() || known.ino == "0" {
        return false;
    }
    let beside = at.parent().and_then(|p| std::fs::read_dir(p).ok());
    let folders = beside.into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path());
    let Some(moved) = folders.into_iter().find(|p| Identity::of(p).is_some_and(|i| i.is(&known))) else { return false };
    let moved = moved.to_string_lossy().into_owned();
    if slot.name == base_name(&slot.dir) {
        slot.name = base_name(&moved);
    }
    slot.dir = moved;
    true
}

/// Windows doesn't tell upper case from lower case in a path.
fn same(a: &str, b: &str) -> bool {
    a == b || cfg!(windows) && a.to_lowercase() == b.to_lowercase()
}

impl Slot {
    pub fn new(dir: &str) -> Slot {
        Slot { name: base_name(dir), dir: dir.to_owned(), rest: Map::new() }
    }
}

/// A slot against the disk, as the screens draw it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub name: String,
    pub dir: String,
    /// The folder with `~` for the home folder.
    pub display: String,
    pub missing: bool,
    /// A repo's folder: the Ring's right-click offers a worktree there.
    pub git: bool,
}

pub fn base_name(dir: &str) -> String {
    let trimmed = dir.trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(dir);
    name.chars().take(40).collect()
}

static LOCK: Mutex<()> = Mutex::new(());

fn file(set: Set) -> std::path::PathBuf {
    paths::data().join(set.file())
}

/// A saved entry: `{name, dir}`, a bare path (older files) or nothing.
fn entry(v: &Value) -> Option<Slot> {
    match v {
        Value::String(s) if !s.is_empty() => Some(Slot::new(s)),
        Value::Object(_) => {
            let mut slot: Slot = serde_json::from_value(v.clone()).ok().or_else(|| Some(Slot::new(v.get("dir")?.as_str()?)))?;
            if slot.dir.is_empty() {
                return None;
            }
            if slot.name.is_empty() {
                slot.name = base_name(&slot.dir);
            }
            Some(slot)
        }
        _ => None,
    }
}

fn read(set: Set) -> Vec<Option<Slot>> {
    let saved = std::fs::read(file(set)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let list = match &saved {
        Some(Value::Array(a)) => a.as_slice(),
        Some(Value::Object(o)) => o.get("slots").and_then(Value::as_array).map_or(&[][..], Vec::as_slice),
        _ => &[],
    };
    let mut out: Vec<Option<Slot>> = list.iter().take(set.count()).map(entry).collect();
    out.resize(set.count(), None);
    out
}

fn is_dir(p: &str) -> bool {
    Path::new(p).is_dir()
}

fn shown(slots: Vec<Option<Slot>>) -> Vec<Option<Shown>> {
    slots
        .into_iter()
        .map(|s| {
            let s = s?;
            let missing = !is_dir(&s.dir);
            let git = !missing && orbiterm_git::worktrees::info(&s.dir).is_some();
            Some(Shown { display: paths::tilde(Path::new(&s.dir)), name: s.name, dir: s.dir, missing, git })
        })
        .collect()
}

/// The saved folders and what the disk says of each (reads files: call it off the main thread).
pub fn load(set: Set) -> Vec<Option<Shown>> {
    let _g = LOCK.lock();
    let mut all = read(set);
    let changed = all.iter_mut().flatten().fold(false, |any, s| follow(s) | any);
    if changed && let Err(e) = write(set, &all) {
        tracing::warn!("{}: {e:#}", set.file());
    }
    shown(all)
}

fn write(set: Set, all: &[Option<Slot>]) -> Result<()> {
    paths::write_private(&file(set), &serde_json::to_vec(all)?)?;
    Ok(())
}

/// Puts `slot` at place `i` (None empties it). A folder that is saved already stays as it is, even if it is gone; a new one has
/// to be a folder, so a missing one never blocks changing or clearing the others.
pub fn save(set: Set, i: usize, slot: Option<Slot>) -> Result<Vec<Option<Shown>>> {
    let _g = LOCK.lock();
    let mut all = read(set);
    if i >= all.len() {
        bail!("no such place: {i}");
    }
    all[i] = match slot {
        None => None,
        Some(mut s) => {
            s.dir = crate::places::expand(&s.dir);
            if let Some(kept) = all.iter().flatten().find(|k| same(&k.dir, &s.dir)) {
                Some(kept.clone())
            } else if is_dir(&s.dir) {
                s.name = if s.name.is_empty() { base_name(&s.dir) } else { s.name.chars().take(40).collect() };
                follow(&mut s);
                Some(s)
            } else {
                bail!("not a folder: {}", s.dir)
            }
        }
    };
    write(set, &all)?;
    Ok(shown(all))
}
