//! Small helpers every part of the model shares: folders and files, and how a search compares texts.

use orbiterm_base::folders::{SEP, is_sep};
use std::path::Path;

/// The same folder however it's written (a trailing slash, `.`, `..`, a doubled slash): Swift's `standardizingPath` and the
/// list's folder key. On Windows in small letters, either slash, a drive's root without one, and `\\server\share` stays a share.
pub fn folder_key(cwd: &str) -> String {
    let win = cfg!(windows);
    let rooted = cwd.starts_with(is_sep);
    let share = win && rooted && cwd[1..].starts_with(is_sep);
    let (drive, rest) = if win && cwd.as_bytes().get(1) == Some(&b':') && cwd.is_char_boundary(2) { cwd.split_at(2) } else { ("", cwd) };
    let mut parts: Vec<&str> = Vec::with_capacity(12);
    for p in rest.split(is_sep) {
        match p {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|l| *l != "..") {
                    parts.pop();
                } else if !rooted && drive.is_empty() {
                    parts.push("..");
                }
            }
            _ => parts.push(p),
        }
    }
    // /private/var, /private/tmp and /private/etc are the system's links to /var, /tmp and /etc.
    if cfg!(target_os = "macos") && parts.first() == Some(&"private") && matches!(parts.get(1), Some(&"var" | &"tmp" | &"etc")) {
        parts.remove(0);
    }
    let mut out = String::with_capacity(cwd.len() + 1);
    if share {
        out.push_str(SEP);
    }
    out.push_str(drive);
    // The root alone stays "/"; any other path has no trailing slash.
    if rooted || (!drive.is_empty() && !parts.is_empty()) {
        out.push_str(SEP);
    }
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.push_str(SEP);
        }
        out.push_str(p);
    }
    if win { out.to_lowercase() } else { out }
}

/// A text as a search compares it: small letters, and one form for letters that are written in several. Small letters alone don't
/// do for Turkish: "İ" becomes an i and a loose dot, and "I" an i while the user types "ı".
pub fn search_fold(s: &str, out: &mut String) {
    use unicode_normalization::UnicodeNormalization;
    if s.is_ascii() {
        let at = out.len();
        out.push_str(s);
        out[at..].make_ascii_lowercase();
        return;
    }
    out.extend(s.nfc().flat_map(char::to_lowercase).filter(|c| *c != '\u{307}').map(|c| if c == 'ı' { 'i' } else { c }));
}

/// Whether one of these texts, or one after the other, has `query` in it (`query` folded already). `buf`: kept between calls.
pub fn search_hit(texts: &[&str], query: &str, buf: &mut String) -> bool {
    buf.clear();
    for t in texts {
        search_fold(t, buf);
        buf.push(' ');
    }
    buf.contains(query)
}

/// What the user typed in a search field, as `search_hit` takes it.
pub fn search_query(typed: &str) -> String {
    let mut q = String::new();
    search_fold(typed.trim(), &mut q);
    q
}

/// A path with this computer's own slash (git writes `/` on Windows too).
pub fn native(p: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(windows) && p.contains('/') { p.replace('/', "\\").into() } else { p.into() }
}

/// The last part of a path, whichever slash it uses.
pub fn last_part(s: &str) -> String {
    s.split(['/', '\\']).rfind(|p| !p.is_empty()).map_or_else(|| s.to_owned(), str::to_owned)
}

/// Whether anything is at `p`, a link counting too, where it points or not.
pub fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

pub fn is_dir(p: &str) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_dir())
}

/// A file of the app's that doesn't read as it should is kept beside itself (`x.json.broken`) before a new one is written: it may be
/// one bad edit away from what the user had. False when it couldn't be moved: then nothing should be written over it.
pub fn keep_aside(path: &Path) -> bool {
    if !exists(path) {
        return true;
    }
    let named = |tail: String| {
        let mut n = path.file_name().unwrap_or_default().to_os_string();
        n.push(tail);
        path.with_file_name(n)
    };
    let mut to = named(".broken".into());
    if exists(&to) {
        to = named(format!(".broken-{}", orbiterm_base::now_ms() as u64));
    }
    let moved = std::fs::rename(path, &to);
    if let Err(e) = &moved {
        tracing::warn!("cannot keep {} aside: {e}", path.display());
    }
    moved.is_ok()
}

/// A JSON object from a file: None when it can't be read or isn't one, an empty one when there is no file.
pub fn read_object(path: &Path) -> Option<serde_json::Map<String, serde_json::Value>> {
    match std::fs::read(path) {
        Ok(b) => match serde_json::from_slice(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)) {
            Ok(serde_json::Value::Object(m)) => Some(m),
            _ => None,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(serde_json::Map::new()),
        Err(_) => None,
    }
}

/// A file or folder deleted without following a link: a link is unlinked.
pub fn remove_item(p: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(p)?;
    if meta.file_type().is_symlink() {
        // On Windows a link to a folder goes by remove_dir.
        std::fs::remove_file(p).or_else(|_| std::fs::remove_dir(p))
    } else if meta.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

