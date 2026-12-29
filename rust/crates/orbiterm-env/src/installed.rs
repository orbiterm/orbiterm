//! The installed Orbiterm (the Swift or the Electron app) on the same computer, while this copy is tried beside it. Both hold
//! what they decided about a variable ("Only me", a conflict's answer, "Stop syncing here") in a state file of their own, so two
//! of them on one env file undo each other: a name kept "Only me" in one would be sent by the other. So a folder the installed
//! app has linked is its folder: this copy never links or syncs it. Its state files are only read: for the folders, and to go on
//! from them once this app takes its place.

use crate::files;
use parking_lot::Mutex;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The little that is read of a state file: which folders are linked.
#[derive(Deserialize)]
struct Store {
    #[serde(default)]
    shares: HashMap<String, Share>,
}
#[derive(Deserialize)]
struct Share {
    #[serde(default)]
    links: Vec<Link>,
}
#[derive(Deserialize)]
struct Link {
    root: String,
}

type Stamp = (Option<SystemTime>, u64);

#[derive(Default)]
pub(crate) struct Installed {
    read: Mutex<HashMap<PathBuf, (Stamp, Vec<String>)>>,
}

impl Installed {
    /// Where the installed app keeps its state files; None when there is none, or when this app has taken its place.
    fn folder() -> Option<PathBuf> {
        let dir = orbiterm_base::paths::legacy_data()?;
        let same = |a: &Path, b: &Path| std::fs::canonicalize(a).ok().is_some_and(|a| std::fs::canonicalize(b).ok() == Some(a));
        (!same(&dir, orbiterm_base::paths::data())).then(|| dir.join("EnvSync"))
    }

    /// The folders it has linked, whatever the account and the server: a file two apps sync into two shares carries one share's
    /// values to the other's people. None when a state file is there and can't be read: then nothing is known to be free.
    pub fn roots(&self) -> Option<HashSet<String>> {
        let mut out = HashSet::new();
        let Some(dir) = Self::folder() else { return Some(out) };
        let mut read = self.read.lock();
        let mut there = HashSet::new();
        for host in list(&dir)? {
            for file in list(&host)? {
                if file.extension().is_none_or(|e| e != "json") || file.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
                    continue;
                }
                let Ok(m) = std::fs::metadata(&file) else { continue };
                let stamp = (m.modified().ok(), m.len());
                there.insert(file.clone());
                if read.get(&file).is_none_or(|r| r.0 != stamp) {
                    let bytes = std::fs::read(&file).ok()?;
                    // A file that doesn't parse is one the installed app doesn't read either: it starts from nothing.
                    let roots = serde_json::from_slice::<Store>(&bytes).map(|s| s.shares.into_values().flat_map(|s| s.links).map(|l| files::fold(&files::real(&l.root))).collect());
                    read.insert(file.clone(), (stamp, roots.unwrap_or_default()));
                }
                if let Some(r) = read.get(&file) {
                    out.extend(r.1.iter().cloned());
                }
            }
        }
        read.retain(|f, _| there.contains(f));
        Some(out)
    }

    /// The folders to watch to hear of a link it makes or ends.
    pub fn watched(&self) -> Vec<PathBuf> {
        let Some(dir) = Self::folder() else { return Vec::new() };
        let mut out: Vec<PathBuf> = list(&dir).unwrap_or_default();
        if dir.is_dir() {
            out.push(dir);
        }
        out
    }
}

/// Every account's state on every server, and the key behind its hashes, into this app's own folder. The key comes last: a server
/// that has one here is done.
pub(crate) fn take_over() -> std::io::Result<()> {
    let (Some(from), Some(old)) = (Installed::folder(), orbiterm_base::paths::legacy_data()) else { return Ok(()) };
    let own = orbiterm_base::paths::data();
    let unread = || std::io::Error::other("a folder can't be read");
    for host in list(&from).ok_or_else(unread)? {
        let name = host.file_name().unwrap_or_default();
        let salt = format!("env-sync-salt-{}", name.to_string_lossy());
        if own.join("Keys").join(&salt).exists() {
            continue;
        }
        let to = own.join("EnvSync").join(name);
        orbiterm_base::paths::make_private(&to);
        for file in list(&host).ok_or_else(unread)? {
            let name = file.file_name().unwrap_or_default();
            if file.extension().is_some_and(|e| e == "json") && !name.to_string_lossy().starts_with('.') {
                orbiterm_base::paths::write_private(&to.join(name), &std::fs::read(&file)?)?;
            }
        }
        match std::fs::read(old.join("Keys").join(&salt)) {
            Ok(key) => {
                orbiterm_base::paths::make_private(&own.join("Keys"));
                orbiterm_base::paths::write_private(&own.join("Keys").join(&salt), &key)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// What is in a folder; empty when there is no such folder (or it is a file), None when it can't be read.
fn list(dir: &Path) -> Option<Vec<PathBuf>> {
    match std::fs::read_dir(dir) {
        Ok(d) => Some(d.filter_map(|e| e.ok().map(|e| e.path())).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || e.kind() == std::io::ErrorKind::NotADirectory => Some(Vec::new()),
        Err(_) => None,
    }
}

/// Whether a folder is one of `taken`, holds one, or lies in one: in all three the same env file could be in both apps' shares.
pub(crate) fn takes(taken: &HashSet<String>, root: &str) -> bool {
    !taken.is_empty() && taken.iter().any(|t| files::below(root, t).is_some() || files::below(t, root).is_some())
}
