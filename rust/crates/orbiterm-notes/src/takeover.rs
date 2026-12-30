//! The notes of the app this one takes the place of, brought into this app's own folder once. Both apps keep them alike, so the sealed
//! files and their key are copied as they are: nothing is opened, and what is in a note (the pin, the order, the project, hidden from
//! AI, what a shared one hasn't sent yet) can't change on the way. The copy gets its name only when it is whole.
//! The old folder is only read, and from then on each app has its own notes: what is written in one of them afterwards shows in the
//! other only for a shared note, which both get from the server.

use crate::key::KeySource;
use crate::note::{self, Note};
use crate::store::{HEADER, INDEX, Pad, Store, StoreError, open_with, seal_with};
use crate::util::{swift_json, valid_name, valid_sha};
use anyhow::{Context, Result};
use orbiterm_base::{now_ms, paths, prefs};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::Path;

/// Set once the old notes are all here: when, how many.
const DONE: &str = "notesTookOver";
/// The notes and files that couldn't be read then: the next start tries them again.
const LEFT: &str = "_left.json";

static FAILED: Mutex<Option<String>> = Mutex::new(None);

/// Why the older app's notes aren't here: no new notebook is started in their place.
pub fn failed() -> Option<String> {
    FAILED.lock().clone()
}

pub fn done() -> bool {
    prefs::get(DONE).is_some()
}

/// Brings the old app's notes over, once. After a failure the next start tries again.
/// `same_server`: the old app talked to the same API; else a shared note is nobody's here and comes as a private one.
/// `page`: what the old app's page kept itself (`notes_of_page`).
pub fn run(own: &Store, same_server: bool, page: impl FnOnce() -> Result<Option<String>>) {
    if done() {
        return;
    }
    let taken = match Store::open_legacy_read_only() {
        Some(old) => bring(own, &old, same_server, page),
        None => Ok((0, 0)),
    };
    *FAILED.lock() = taken.as_ref().err().map(|e| e.root_cause().to_string());
    match taken {
        Ok((n, 0)) => {
            prefs::set(DONE, json!({ "at": now_ms(), "count": n }));
            tracing::info!("notes: {n} taken over from the older Orbiterm");
        }
        Ok((n, left)) => tracing::error!("notes: {n} taken over from the older Orbiterm; {left} files can't be read, the next start tries them again"),
        Err(e) => tracing::error!("notes: those of the older Orbiterm were not taken over, the next start tries again: {e:#}"),
    }
}

/// How many notes came, and how many files couldn't be read.
fn bring(own: &Store, old: &Store, same_server: bool, page: impl FnOnce() -> Result<Option<String>>) -> Result<(usize, usize)> {
    if !own.stored()?.is_empty() {
        return again(own, old, same_server);
    }
    let part = own.dir.with_file_name("Notes.part");
    remove(&part)?;
    let mut names = old.stored()?;
    names.retain(|n| valid_name(n));
    let came = if names.is_empty() { from_page(own, &part, page) } else { whole(own, old, &part, &names, same_server) };
    if !matches!(came, Ok(Some(_))) {
        let _ = remove(&part);
        return came.map(|_| (0, 0));
    }
    // (There are no notes in it.)
    if own.dir.exists() {
        std::fs::rename(&own.dir, own.dir.with_file_name(format!("Notes.before-{}", now_ms() as u64)))?;
    }
    std::fs::rename(&part, &own.dir)?;
    Ok(came?.unwrap_or_default())
}

/// They came at an earlier start: only what couldn't be read then is tried, so a note deleted here since doesn't come back.
fn again(own: &Store, old: &Store, same_server: bool) -> Result<(usize, usize)> {
    let file = own.dir.join(LEFT);
    let Ok(list) = std::fs::read(&file) else { return Ok((0, 0)) };
    let had: Vec<String> = serde_json::from_slice(&list).unwrap_or_default();
    let left = copy(old, &own.dir, &had, (!same_server).then(|| old.key()).transpose()?)?;
    if left.is_empty() {
        std::fs::remove_file(&file)?;
    } else {
        paths::write_private(&file, &serde_json::to_vec(&left)?)?;
    }
    Ok((had.len().saturating_sub(left.len()), left.len()))
}

/// The old app takes what its page kept only while it has no notes itself, and so does this one.
fn from_page(own: &Store, part: &Path, page: impl FnOnce() -> Result<Option<String>>) -> Result<Option<(usize, usize)>> {
    let text = page().unwrap_or_else(|e| {
        tracing::warn!("notes: what the older Orbiterm's page kept can't be read: {e:#}");
        None
    });
    let Some(pad) = text.and_then(|t| notes_of_page(&t)) else { return Ok(None) };
    Store::open(part, Box::new(Given(own.key_or_new()?)), false).save(&pad, &HashSet::new())?;
    Ok(Some((pad.notes.len(), 0)))
}

struct Given([u8; 32]);

impl KeySource for Given {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        Ok(Some(self.0))
    }
}

/// The whole notebook, in `part`.
fn whole(own: &Store, old: &Store, part: &Path, names: &[String], same_server: bool) -> Result<Option<(usize, usize)>> {
    let key = old.key()?;
    paths::make_private(part);
    // The order first: a note the old app writes meanwhile is there without its place, never the other way round.
    let index = format!("{INDEX}.note");
    bring_file(&old.dir.join(&index), &part.join(&index)).context("the notes' order")?;
    let left = copy(old, part, names, (!same_server).then_some(key))?;
    let missing = left.iter().filter(|n| names.contains(n)).count();
    if missing == names.len() {
        std::fs::read(old.dir.join(format!("{}.note", names[0]))).context("not one note can be read")?;
    }
    if !left.is_empty() {
        paths::write_private(&part.join(LEFT), &serde_json::to_vec(&left)?)?;
    }
    own.keys.replace(&key)?;
    // Everything on the disk before the folder gets its name (the Mac's fsync leaves it in the disk's own memory).
    #[cfg(unix)]
    std::fs::File::open(part)?.sync_all()?;
    Ok(Some((names.len() - missing, left.len())))
}

/// Copies these notes, then all files the notes hold. `private`: with this key a shared note is made one of this computer's own.
/// Gives back the names of what is there and can't be read; one that can't be written ends it.
fn copy(old: &Store, to: &Path, names: &[String], private: Option<[u8; 32]>) -> Result<Vec<String>> {
    let mut left = vec![];
    let mut bring = |from: &Path, to: &Path, name: &str| -> Result<bool> {
        let Err(e) = bring_file(from, to) else { return Ok(true) };
        if std::fs::read(from).is_ok() {
            return Err(e).with_context(|| format!("{} can't be written", to.display()));
        }
        tracing::error!("notes: {} can't be read: {e}", from.display());
        left.push(name.to_owned());
        Ok(false)
    };
    for name in names.iter().filter(|n| !valid_sha(n)) {
        let (note, doc) = (format!("{name}.note"), format!("{name}.ydoc"));
        if to.join(&note).exists() {
            continue;
        }
        let made = private.as_ref().and_then(|key| as_private(&std::fs::read(old.dir.join(&note)).ok()?, name, key));
        match made {
            Some(file) => paths::write_private(&to.join(&note), &file)?,
            // What a shared note hasn't sent yet is in its document. The note comes last: it says that both are here.
            None => {
                let _ = (private.is_some() || bring(&old.dir.join(&doc), &to.join(&doc), name)?) && bring(&old.dir.join(&note), &to.join(&note), name)?;
            }
        }
    }
    let from = old.files_dir();
    let files = match std::fs::read_dir(&from) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(left),
        d => d.context("the notes' files")?,
    };
    let to = to.join("files");
    paths::make_private(&to);
    for f in files {
        let f = f?.file_name();
        // (The list of what is still to be sent goes to the notes' own server only.)
        if let Some(name) = f.to_str().filter(|n| (valid_sha(n) || *n == "_adds.json" && private.is_none()) && !to.join(n).exists()) {
            bring(&from.join(name), &to.join(name), name)?;
        }
    }
    Ok(left)
}

/// The sealed file of a shared note as a private one's. None: it isn't shared, or doesn't open and comes as it is.
fn as_private(file: &[u8], name: &str, key: &[u8; 32]) -> Option<Vec<u8>> {
    let mut n: Note = serde_json::from_slice(&open_with(file, HEADER, name, key)?).ok()?;
    n.remove("shared")?;
    if let Some(b) = n.get_mut("blocks").and_then(Value::as_array_mut) {
        note::local_files(b);
    }
    seal_with(&swift_json(&Value::Object(n)), HEADER, name, key).ok()
}

/// One file, whole or not at all. One that is gone by now is no error: the old app may still run.
fn bring_file(from: &Path, to: &Path) -> io::Result<()> {
    // A note's file never changes under its name, so on Windows both folders share it: no second copy of gigabytes. (The Mac's
    // file system does that itself in a copy.)
    if cfg!(windows) && to.file_name().and_then(|n| n.to_str()).is_some_and(valid_sha) && std::fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    let part = to.with_extension("part");
    let done = std::fs::copy(from, &part).and_then(|_| on_disk(&part)).and_then(|()| std::fs::rename(&part, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    match done {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

#[cfg(unix)]
fn on_disk(file: &Path) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let f = std::fs::File::open(file)?;
    // SAFETY: the descriptor is open for the call.
    if unsafe { libc::fsync(f.as_raw_fd()) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(windows)]
fn on_disk(file: &Path) -> io::Result<()> {
    std::fs::File::options().write(true).open(file)?.sync_all()
}

fn remove(dir: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// What the page kept in its own storage before the app kept the notes (`notes.pad`): the notes, or the one page there was before them.
fn notes_of_page(text: &str) -> Option<Pad> {
    let v: Value = serde_json::from_str(text).ok()?;
    let word = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let notes: Vec<Note> = match v.get("notes").and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(Value::as_object).filter(|n| n.get("id").is_some_and(Value::is_string)).cloned().collect(),
        None => {
            let blocks = match v.get("blocks") {
                Some(Value::Array(b)) => b.clone(),
                _ => crate::markdown::from_text(&word("text").filter(|t| !t.is_empty())?).iter().map(|b| b.plain()).collect(),
            };
            let mut n = note::blank("note1");
            let at = v.get("at").cloned().filter(|a| a.as_f64().is_some_and(|a| a > 0.0));
            if let Some(at) = at {
                n.insert("created".into(), at.clone());
                n.insert("at".into(), at);
            }
            n.insert("v".into(), 3.into());
            n.insert("blocks".into(), Value::Array(blocks));
            vec![n]
        }
    };
    let ordered = v.get("ordered") == Some(&Value::Bool(true));
    (!notes.is_empty()).then(|| Pad { v: 3, ordered, pinned: word("pinned").or_else(|| word("current")), current: word("current"), backed_up: false, notes })
}
