//! Two Orbiterms on one computer: a trial copy beside the installed app, or two builds with data folders of their own. Each
//! AI has one settings file for all of them. Were every copy to put its own script in, two status line scripts would each
//! hand Claude's JSON on to the other without end, Cursor would wait for two hooks before every tool call, and deleting one
//! copy's folder would leave dead commands behind. So the first copy whose script is in a tool's settings serves them all:
//! the others change nothing there and read what it keeps, from its folder. Once its script is gone, the next copy to
//! start puts its own in the same place.

use parking_lot::RwLock;
use std::path::{Path, PathBuf};

/// Whose a command in a tool's settings is.
pub enum Owner {
    /// This copy's.
    Ours,
    /// Another Orbiterm's, by its data folder.
    Other(PathBuf),
    /// Another Orbiterm's whose folder was deleted: it runs nothing any more.
    Gone,
    User,
}

/// Whose `cmd` is. `script`: this copy's script for that tool; `mark`: what every Orbiterm's script of that kind has in it.
pub fn owner(cmd: &str, script: &Path, mark: &str) -> Owner {
    let name = script.file_name().unwrap_or_default().to_string_lossy();
    let Some(path) = path_in(cmd, &name) else { return Owner::User };
    if same_path(&path, script) {
        return Owner::Ours;
    }
    let Some(dir) = path.parent() else { return Owner::User };
    if path.exists() {
        // Windows' Cursor hook is a program, built from the source kept beside it.
        let is_ours = std::fs::read(&path).is_ok_and(|b| memchr::memmem::find(&b, mark.as_bytes()).is_some()) || path.with_extension("cs").exists();
        return if is_ours { Owner::Other(dir.to_path_buf()) } else { Owner::User };
    }
    if is_data_folder(dir) { Owner::Gone } else { Owner::User }
}

/// Whether a folder, there or not, is an Orbiterm's data folder by its name.
pub fn is_data_folder(dir: &Path) -> bool {
    let name = dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    name.contains("atalay-terminal") || name.contains("orbiterm")
}

/// The path ending in `name` that a command runs, out of the quotes every copy puts it in.
pub fn path_in(cmd: &str, name: &str) -> Option<PathBuf> {
    let at = if cfg!(windows) { cmd.to_ascii_lowercase().rfind(&name.to_ascii_lowercase())? } else { cmd.rfind(name)? };
    let head = cmd.get(..at + name.len())?;
    let path = match (head.rfind('"'), head.find('\'')) {
        (Some(q), _) => head[q + 1..].to_owned(),
        (None, Some(q)) => head[q + 1..].replace("'\\''", "'"),
        (None, None) => return None,
    };
    let path = PathBuf::from(path);
    path.is_absolute().then_some(path)
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        let flat = |p: &Path| p.to_string_lossy().replace('\\', "/").to_lowercase();
        flat(a) == flat(b)
    } else {
        a == b
    }
}

/// The data folder a tool's scripts write to, kept once looked up: the engine asks for it at every file event.
pub struct Folder(RwLock<Option<PathBuf>>);

impl Folder {
    pub const fn new() -> Self {
        Folder(RwLock::new(None))
    }

    /// `other`: another copy's folder, when that one serves the tool.
    pub fn get(&self, other: impl FnOnce() -> Option<PathBuf>) -> PathBuf {
        if let Some(p) = self.0.read().as_ref() {
            return p.clone();
        }
        self.set(other())
    }

    pub fn set(&self, other: Option<PathBuf>) -> PathBuf {
        let dir = other.unwrap_or_else(|| orbiterm_base::paths::data().to_path_buf());
        *self.0.write() = Some(dir.clone());
        dir
    }
}
