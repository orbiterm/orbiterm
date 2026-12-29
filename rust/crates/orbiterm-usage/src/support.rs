//! What the ledgers, the hooks and the savers share: numbers and times as the logs write them, and the AIs' own files read
//! and written with care.

use orbiterm_base::paths;
use serde_json::{Map, Value};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// A JSON number as an integer, 0 for anything else (a bool is 1 or 0, as Foundation's numbers are).
pub fn int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_u64().map(|u| u.min(i64::MAX as u64) as i64)).unwrap_or_else(|| n.as_f64().map_or(0, |f| f as i64)),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => 0,
    }
}

/// "2026-10-24T19:41:07.123Z" -> epoch milliseconds, without a date library's parser: 0 when it doesn't read. The time
/// zone is taken as UTC whatever follows the seconds, as the Swift app does. A fraction counts every digit it has.
pub fn parse_iso(s: Option<&str>) -> f64 {
    let Some(s) = s else { return 0.0 };
    let u = s.as_bytes();
    if u.len() < 20 {
        return 0.0;
    }
    let num = |a: usize, b: usize| -> Option<i64> {
        u[a..b].iter().try_fold(0i64, |v, &c| c.is_ascii_digit().then(|| v * 10 + i64::from(c - b'0')))
    };
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(sec)) = (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19))
    else {
        return 0.0;
    };
    let Some(date) = chrono::NaiveDate::from_ymd_opt(y as i32, mo as u32, d as u32) else { return 0.0 };
    let days = date.signed_duration_since(chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap_or_default()).num_days();
    let mut ms = 0.0;
    if u.len() > 20 && u[19] == b'.' {
        let mut scale = 100.0;
        for &c in &u[20..] {
            if !c.is_ascii_digit() {
                break;
            }
            ms += f64::from(c - b'0') * scale;
            scale /= 10.0;
        }
    }
    ((days * 86_400 + h * 3600 + mi * 60 + sec) as f64) * 1000.0 + ms
}

/// The first record's time in a piece of a transcript ("timestamp":"2026-10-24T19:41:07.123Z").
pub fn first_time(piece: &[u8]) -> Option<f64> {
    const KEY: &[u8] = b"\"timestamp\":\"";
    memchr::memmem::find_iter(piece, KEY).find_map(|at| {
        let rest = &piece[at + KEY.len()..];
        let text = std::str::from_utf8(&rest[..memchr::memchr(b'"', &rest[..rest.len().min(40)])?]).ok()?;
        (text.as_bytes().get(10) == Some(&b'T')).then(|| parse_iso(Some(text))).filter(|t| *t > 0.0)
    })
}

/// Binary search for the byte offset where records reach `since`, so huge transcripts load fast.
pub fn seek_time(path: &Path, size: u64, since: f64) -> u64 {
    let Ok(mut fh) = std::fs::File::open(path) else { return 0 };
    // The time of the first record that begins after `pos`: looked for 2 MB far at most (one line can hold a picture).
    const PIECE: usize = 128 << 10;
    let mut buf = vec![0u8; PIECE];
    let mut probe = |pos: u64| -> Option<f64> {
        fh.seek(SeekFrom::Start(pos)).ok()?;
        let (mut looked, mut kept, mut in_record) = (0usize, 0usize, false);
        while looked < 2 << 20 {
            let n = fh.read(&mut buf[kept..]).ok().filter(|n| *n > 0)?;
            looked += n;
            let mut piece = &buf[..kept + n];
            if !in_record {
                let Some(nl) = memchr::memchr(b'\n', piece) else { continue };
                in_record = true;
                piece = &piece[nl + 1..];
            }
            if let Some(t) = first_time(piece) {
                return Some(t);
            }
            // A time cut in two by the piece's end is whole in the next.
            let tail = piece.len().min(64);
            let from = kept + n - tail;
            buf.copy_within(from..kept + n, 0);
            kept = tail;
        }
        None
    };
    let (mut lo, mut hi) = (0u64, size);
    let mut i = 0;
    while i < 32 && hi - lo > 1 << 20 {
        let mid = (lo + hi) / 2;
        if probe(mid).is_some_and(|t| t < since) {
            lo = mid;
        } else {
            hi = mid;
        }
        i += 1;
    }
    lo
}

/// A `file:` URI for SQLite (read only, and `query` after its `?`): what the path has that a URI reads differently is
/// escaped, and a Windows path (`C:\a\b`) becomes `file:///C:/a/b`.
pub fn sqlite_uri(path: &Path, query: &str) -> String {
    let mut p = path.to_string_lossy().replace('\\', "/");
    if !p.starts_with('/') {
        p.insert(0, '/');
    }
    let escaped: String = p
        .chars()
        .flat_map(|c| match c {
            '%' => "%25".chars().collect::<Vec<_>>(),
            '?' => "%3f".chars().collect(),
            '#' => "%23".chars().collect(),
            c => vec![c],
        })
        .collect();
    format!("file://{escaped}?{query}")
}

// MARK: the tools' settings files

/// A JSON object file the way the tools' settings are read: a missing or blank file is an empty object, one that is no
/// JSON object (or can't be read) is None, and is then left alone: written over, the user's settings would be lost.
pub fn read_object(path: &Path) -> Option<Map<String, Value>> {
    match std::fs::read(path) {
        Ok(bytes) => parse_object(&bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => Some(Map::new()),
        Err(_) => None,
    }
}

fn parse_object(bytes: &[u8]) -> Option<Map<String, Value>> {
    // Not read as text with its odd bytes replaced: they would go back into the user's file replaced.
    let text = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Some(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

/// Changes a tool's settings file: `change` says whether it changed anything. The keys keep their order, the file its
/// permissions, a link stays one (its target changes), and a file that is no JSON object is an error and stays as it is.
/// The tools write these files too: one written meanwhile is read and changed again, so `change` may run more than once.
/// A missing file is made only with `create`. True when it was written.
pub fn edit_object(path: &Path, create: bool, mut change: impl FnMut(&mut Map<String, Value>) -> bool) -> std::io::Result<bool> {
    // The status line's, the hooks' and the savers' threads change the same files at a launch.
    static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _one = ONE.lock();
    for _ in 0..5 {
        let was = read_if_there(path)?;
        if was.is_none() && !create {
            return Ok(false);
        }
        let Some(mut object) = parse_object(was.as_deref().unwrap_or_default()) else {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "not a JSON object, left as it is"));
        };
        if !change(&mut object) {
            return Ok(false);
        }
        if replace(path, &pretty(&object)?, 0o600, true, Some(was.as_deref()))? {
            return Ok(true);
        }
    }
    Err(std::io::Error::other("another program keeps writing it"))
}

fn pretty(object: &Map<String, Value>) -> std::io::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(object).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn read_if_there(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// A JSON file of the app's own, or one only the app writes, whole or not at all.
pub fn write_object(path: &Path, object: &Map<String, Value>) -> std::io::Result<()> {
    write_text(path, &String::from_utf8(pretty(object)?).map_err(std::io::Error::other)?)
}

/// A text file written whole or not at all, through a link, with the permissions it had.
pub fn write_text(path: &Path, text: &str) -> std::io::Result<()> {
    replace(path, text.as_bytes(), 0o600, true, None).map(|_| ())
}

/// A script the tools run: a run that starts meanwhile gets the old one or the new one, never half of it.
pub fn write_script(path: &Path, text: &str) -> std::io::Result<()> {
    replace(path, text.as_bytes(), 0o755, false, None).map(|_| ())
}

/// The file a path leads to, through links; for a link to nothing, where the file would be.
fn target_of(path: &Path) -> std::io::Result<PathBuf> {
    match std::fs::canonicalize(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        found => return found,
    }
    let mut p = path.to_path_buf();
    for _ in 0..16 {
        match std::fs::read_link(&p) {
            Ok(to) => p = p.parent().unwrap_or(Path::new("")).join(to),
            Err(_) => return Ok(p),
        }
    }
    Err(std::io::Error::other("too many links"))
}

/// Puts `bytes` in a file's place in one step. Permissions: `mode`, or with `keep` those it had. `was`: what it must still
/// hold (None: not be there); false when another program has written it meanwhile, and nothing is changed.
fn replace(path: &Path, bytes: &[u8], mode: u32, keep: bool, was: Option<Option<&[u8]>>) -> std::io::Result<bool> {
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let target = target_of(path)?;
    if let Some(dir) = target.parent()
        && std::fs::symlink_metadata(path).is_err() {
            std::fs::create_dir_all(dir)?;
        }
    let had = std::fs::metadata(&target).ok().filter(|_| keep).map(|m| m.permissions());
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{}.tmp", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let tmp = target.with_file_name(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    // Only the user's until it has the file's own permissions: settings can hold keys.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let done = (|| {
        let mut f = options.open(&tmp)?;
        f.write_all(bytes)?;
        match had {
            Some(p) => f.set_permissions(p)?,
            #[cfg(unix)]
            None => f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(mode))?,
            #[cfg(not(unix))]
            None => {
                let _ = mode;
            }
        }
        f.sync_all()?;
        drop(f);
        if let Some(was) = was
            && read_if_there(&target)?.as_deref() != was {
                return Ok(false);
            }
        rename_over(&tmp, &target).map(|()| true)
    })();
    if !matches!(done, Ok(true)) {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// On Windows a file another program has open for a moment can't be replaced: tried again for a second.
fn rename_over(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = if cfg!(windows) { 20 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Err(e) if tries > 0 && e.kind() == ErrorKind::PermissionDenied => {
                tries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

/// The installed (Swift or Electron) app's data folder, only read. On Windows its ledgers, hooks and savers are under
/// `%LOCALAPPDATA%`, not beside its settings (`paths::legacy_data`). None when this copy's data folder is the same one.
pub fn installed_data() -> Option<PathBuf> {
    let dir = if cfg!(windows) {
        let local = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty());
        local.map_or_else(|| paths::home().join("AppData").join("Local"), PathBuf::from).join("atalay-terminal")
    } else {
        paths::legacy_data()?
    };
    (dir.is_dir() && dir != paths::data()).then_some(dir)
}

/// Makes the script executable (Unix).
pub fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// A file's text, None when it isn't there or isn't text.
pub fn read_text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// Runs this thread behind everything the user is doing: the ledgers read gigabytes, and may take their time.
pub fn low_priority() {
    #[cfg(target_os = "macos")]
    // SAFETY: it changes the calling thread's own class only.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    #[cfg(windows)]
    // SAFETY: the pseudo handle is the calling thread's own.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}
