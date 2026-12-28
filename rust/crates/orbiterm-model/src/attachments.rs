//! Files in notes: the rules of what may be added and under which name (the same as the server's), what the first bytes say, and
//! saving a file out to Downloads. Keeping the bytes (encrypted, by their SHA-256) and the server's storage belong to the notes
//! and the cloud; here are only the decisions.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::PathBuf;
use unicode_normalization::UnicodeNormalization;

pub const MAX_FILE: usize = 20 * 1024 * 1024;

/// Programs and installers: not added, to keep friends safe (the server checks the name, this the first bytes too).
pub const BLOCKED: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "hta", "lnk", "cpl", "jar", "app", "pkg", "dmg", "command", "js", "jse", "wsf", "wsh", "vbe", "reg", "url", "msix", "msp", "appx",
    "appinstaller", "iso", "img", "vhd", "vhdx", "terminal", "webloc", "inetloc", "fileloc", "workflow", "action", "sh", "scpt",
];

/// Pictures a note draws in place; everything else is a card (SVG and HTML never run).
pub const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Why a file was refused; the page's error words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    TooBig,
    BlockedType,
    Read,
    Disk,
}

impl Refused {
    pub fn code(self) -> &'static str {
        match self {
            Refused::Empty => "empty",
            Refused::TooBig => "too_big",
            Refused::BlockedType => "blocked_type",
            Refused::Read => "read",
            Refused::Disk => "disk",
        }
    }
}

pub fn hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn valid_block_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// 64 lowercase hex digits.
pub fn valid_sha(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// What the first bytes say: a Windows program (MZ), a Mac one (Mach-O, fat) or a script that asks to run (#!).
pub fn looks_like_program(d: &[u8]) -> bool {
    let b = &d[..d.len().min(4)];
    if b.len() >= 2 && b[0] == 0x4d && b[1] == 0x5a {
        return true;
    }
    // "#!": a script that asks to run.
    if b.len() >= 2 && b[0] == 0x23 && b[1] == 0x21 {
        return true;
    }
    if b.len() == 4 {
        let w = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        return [0xfeed_face, 0xfeed_facf, 0xcefa_edfe, 0xcffa_edfe, 0xcafe_babe, 0xbeba_feca].contains(&w);
    }
    false
}

/// The picture type the bytes are, None for anything else.
pub fn picture_type(d: &[u8]) -> Option<&'static str> {
    let b = &d[..d.len().min(12)];
    if b.len() >= 8 && b[..4] == [0x89, 0x50, 0x4e, 0x47] {
        return Some("image/png");
    }
    if b.len() >= 3 && b[..3] == [0xff, 0xd8, 0xff] {
        return Some("image/jpeg");
    }
    if b.len() >= 4 && b[..4] == [0x47, 0x49, 0x46, 0x38] {
        return Some("image/gif");
    }
    if b.len() >= 12 && b[..4] == [0x52, 0x49, 0x46, 0x46] && b[8..12] == [0x57, 0x45, 0x42, 0x50] {
        return Some("image/webp");
    }
    None
}

fn ext_of(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => &name[i + 1..],
        _ => "",
    }
}

/// The lowercase extension of a name.
pub fn ext(name: &str) -> String {
    ext_of(name).to_lowercase()
}

/// A name safe to show and to save under (the server's rules: NFC, no control or direction characters, no / \ : * ? " < > |, no
/// leading dot, at most 120 characters keeping a short extension).
pub fn clean_name(raw: &str) -> String {
    let n: String = raw
        .nfc()
        .filter(|c| {
            let v = *c as u32;
            !(v < 0x20 || (0x7f..=0x9f).contains(&v) || (0x200b..=0x200f).contains(&v) || (0x202a..=0x202e).contains(&v) || (0x2066..=0x2069).contains(&v) || v == 0xfeff)
        })
        .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let mut n = n.trim_matches([' ', '\t']).trim_start_matches('.').to_owned();
    while n.ends_with('.') || n.ends_with(' ') {
        n.pop();
    }
    if n.is_empty() {
        n = "file".into();
    }
    if n.chars().count() > 120 {
        let e = ext_of(&n).to_owned();
        let tail = if e.is_empty() || e.chars().count() > 11 { String::new() } else { format!(".{e}") };
        let keep = 120 - tail.chars().count();
        n = n.chars().take(keep).collect::<String>() + &tail;
    }
    n
}

/// A type from the extension, for a file added without one. `application/octet-stream` when it isn't known.
pub fn mime_of_extension(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

/// What a file the user added is, once it passes the rules: `{ sha, name, size, mime }`.
#[derive(Clone, Debug, PartialEq)]
pub struct Added {
    pub sha: String,
    pub name: String,
    pub size: usize,
    pub mime: String,
}

impl Added {
    pub fn json(&self) -> Value {
        serde_json::json!({"sha": self.sha, "name": self.name, "size": self.size, "mime": self.mime})
    }
}

/// The rules for a file to add: not empty, not over 20 MiB, not a program by name or by its first bytes; its type from the given
/// one or its extension, and a picture only when its bytes are one (a name or a type can say anything). Keeping the bytes is the
/// caller's (by `sha`).
pub fn check_add(data: &[u8], raw_name: &str, given_mime: Option<&str>) -> Result<Added, Refused> {
    let name = clean_name(raw_name);
    if data.is_empty() {
        return Err(Refused::Empty);
    }
    if data.len() > MAX_FILE {
        return Err(Refused::TooBig);
    }
    if BLOCKED.contains(&ext(&name).as_str()) || looks_like_program(data) {
        return Err(Refused::BlockedType);
    }
    let mut mime = given_mime.unwrap_or("").to_lowercase();
    if mime.is_empty() || mime == "application/octet-stream" {
        mime = mime_of_extension(&ext(&name)).to_owned();
    }
    if PICTURES.contains(&mime.as_str()) || mime.starts_with("image/") {
        mime = match picture_type(data) {
            Some(p) => p.to_owned(),
            None if mime == "image/svg+xml" => mime,
            None => "application/octet-stream".to_owned(),
        };
    }
    Ok(Added { sha: hex(data), name, size: data.len(), mime })
}

/// What the cloud's file answer must match before its bytes are kept: the sha and size its headers name, and no program.
pub fn check_downloaded(data: &[u8], sha: &str, size: usize) -> Result<(), &'static str> {
    if !valid_sha(sha) || size > MAX_FILE {
        return Err("bad_answer");
    }
    if data.len() != size || hex(data) != sha {
        return Err("damaged");
    }
    if looks_like_program(data) {
        return Err("blocked_type");
    }
    Ok(())
}

/// The shas the notes' blocks name (a file block's `f.sha`), for the sweep after a save.
pub fn referenced(notes: &[Value]) -> HashSet<String> {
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

// ---------- saving a file out ----------

/// The Downloads folder.
pub fn downloads_dir() -> Option<PathBuf> {
    orbiterm_base::paths::home().join("Downloads").into()
}

/// The path a file is saved under: its name, or `name 2.ext`, `name 3.ext` (never over another file).
pub fn free_name(dir: &std::path::Path, name: &str) -> PathBuf {
    let (base, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i + 1..]),
        _ => (name, ""),
    };
    let mut target = dir.join(name);
    let mut n = 1;
    while std::fs::symlink_metadata(&target).is_ok() {
        n += 1;
        target = dir.join(if ext.is_empty() { format!("{base} {n}") } else { format!("{base} {n}.{ext}") });
    }
    target
}

/// Writes the file to Downloads under its name (never over another file) with the system's download mark on the Mac, so the system
/// warns before it is opened. Nothing is opened. A program type (a blocked extension) that got here is saved with ".txt" added, so
/// it can't be run by a double click. Returns the name it was saved under.
pub fn save(data: &[u8], name: &str) -> Result<String, Refused> {
    let Some(dir) = downloads_dir() else { return Err(Refused::Disk) };
    let mut name = clean_name(name);
    if BLOCKED.contains(&ext(&name).as_str()) {
        name.push_str(".txt");
    }
    let target = free_name(&dir, &name);
    let write = || -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(&dir)?;
        // create_new: never over another file, even one made since the name was chosen.
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&target)?;
        f.write_all(data)
    };
    if let Err(e) = write() {
        tracing::warn!("cannot save {}: {e}", target.display());
        return Err(Refused::Disk);
    }
    mark_downloaded(&target);
    Ok(target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name))
}

/// The system's download mark: Gatekeeper asks before a marked file is opened.
#[cfg(target_os = "macos")]
fn mark_downloaded(path: &std::path::Path) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(p) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return };
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let value = format!("0081;{when:x};Orbiterm;");
    // SAFETY: both strings are NUL-terminated and live through the call; the value's length is given.
    let rc = unsafe { libc::setxattr(p.as_ptr(), c"com.apple.quarantine".as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) };
    if rc != 0 {
        tracing::warn!("cannot mark {} as downloaded: {}", path.display(), std::io::Error::last_os_error());
    }
}

/// Windows' mark is an alternate data stream ("Zone.Identifier", zone 3: the internet).
#[cfg(windows)]
fn mark_downloaded(path: &std::path::Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    if let Err(e) = std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        tracing::warn!("cannot mark {} as downloaded: {e}", path.display());
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn mark_downloaded(_path: &std::path::Path) {}
