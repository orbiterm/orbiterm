//! The files the savers touch: other tools' settings, programs put in place.
use super::*;

pub(super) fn is_obj(v: &Value) -> bool {
    v.is_object()
}

/// Every hook object (one with a `command`) in a settings file: Claude Code's, Codex's hooks.json or Antigravity's
/// hooks.json under `key`.
pub(super) fn hooks_of(file: &Path, key: &str) -> Vec<Value> {
    let Some(root) = read_object(file) else { return Vec::new() };
    let Some(hooks) = root.get(key).and_then(Value::as_object) else { return Vec::new() };
    hooks
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|entry| entry.get("hooks").and_then(Value::as_array))
        .flatten()
        .filter(|h| h.get("command").is_some_and(Value::is_string))
        .cloned()
        .collect()
}

pub(super) fn command_of(h: &Value) -> &str {
    h.get("command").and_then(Value::as_str).unwrap_or("")
}

/// A JSON settings file as `change` leaves it, written only when it says it changed something and it did
/// (`support::edit_object`: `change` may run more than once). A missing one is made only with `create`.
pub(super) fn edit_json(file: &Path, create: bool, mut change: impl FnMut(&mut Map<String, Value>) -> bool) {
    let done = edit_object(file, create, |json| {
        let before = json.clone();
        change(json) && *json != before
    });
    if let Err(e) = done {
        tracing::warn!("savers: cannot write {}: {e}", file.display());
    }
}

pub(super) fn file_hash(p: &Path) -> Option<[u8; 32]> {
    Some(Sha256::digest(std::fs::read(p).ok()?).into())
}

pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) if x.len() == y.len() => file_hash(a).is_some() && file_hash(a) == file_hash(b),
        _ => false,
    }
}

pub(super) fn exists(p: &Path) -> bool {
    p.exists()
}

pub(super) fn write_text(path: &Path, text: &str) {
    if let Err(e) = support::write_text(path, text) {
        tracing::warn!("savers: cannot write {}: {e}", path.display());
    }
}

/// A program put in another's place in one step: a hook running now finishes on the old one, and one that starts meanwhile
/// finds a whole program. Windows won't replace a running program, but lets it be moved aside.
pub(super) fn place(src: &Path, to: &Path) -> std::io::Result<()> {
    let next = PathBuf::from(format!("{}.atalay-terminal", to.display()));
    let _ = std::fs::remove_file(&next);
    let done = std::fs::copy(src, &next).and_then(|_| {
        make_executable(&next);
        // A downloaded app's files are quarantined; this one is the app's own and runs from the tools' hooks.
        clear_quarantine(&next);
        std::fs::rename(&next, to).or_else(|e| {
            if !cfg!(windows) {
                return Err(e);
            }
            std::fs::rename(to, format!("{}.old-{}", to.display(), orbiterm_base::now_ms() as u64))?;
            std::fs::rename(&next, to)
        })
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&next);
    }
    done
}

/// `rtk --version`'s numbers ("rtk 1.1.0").
pub(super) fn parse_version(text: &str) -> Option<Vec<u64>> {
    let number = text.trim().strip_prefix("rtk ")?.split_whitespace().next()?;
    number.split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()).collect()
}

pub(super) fn older(a: &[u64], b: &[u64]) -> bool {
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x < y;
        }
    }
    false
}

#[cfg(target_os = "macos")]
pub(super) fn clear_quarantine(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    if let Ok(p) = std::ffi::CString::new(path.as_os_str().as_bytes()) {
        // SAFETY: both strings are NUL-ended and live through the call.
        unsafe { libc::removexattr(p.as_ptr(), c"com.apple.quarantine".as_ptr(), 0) };
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn clear_quarantine(_path: &Path) {}

pub(super) fn make_executable(p: &Path) {
    support::make_executable(p);
}

#[cfg(unix)]
pub(super) fn dir_writable(dir: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(dir.as_os_str().as_bytes())
        // SAFETY: the string is NUL-ended and lives through the call.
        .is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK) } == 0)
}

#[cfg(not(unix))]
pub(super) fn dir_writable(_dir: &Path) -> bool {
    true
}
