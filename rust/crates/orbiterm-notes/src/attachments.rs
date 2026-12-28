//! Files in notes (Attachments.swift): kept encrypted in the notes' folder by their sha256; programs and installers are refused.

use crate::store::Store;
use crate::util::valid_sha;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const MAX_FILE: usize = 20 * 1024 * 1024;
/// Programs and installers: not added, to keep friends safe.
const BLOCKED: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "hta", "lnk", "cpl", "jar", "app", "pkg", "dmg", "command", "js", "jse", "wsf", "wsh", "vbe", "reg", "url", "msix", "msp", "appx", "appinstaller", "iso", "img", "vhd", "vhdx", "terminal", "webloc", "inetloc", "fileloc", "workflow", "action", "sh", "scpt",
];

pub fn hex(d: &[u8]) -> String {
    Sha256::digest(d).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn ext(name: &str) -> String {
    std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

pub fn is_blocked(name: &str) -> bool {
    BLOCKED.contains(&ext(name).as_str())
}

/// What the first bytes say: a Windows program (MZ), a Mac one (Mach-O, fat) or a script that asks to run (#!).
pub fn looks_like_program(d: &[u8]) -> bool {
    let b = &d[..d.len().min(4)];
    if b.len() >= 2 && ((b[0] == 0x4d && b[1] == 0x5a) || (b[0] == 0x23 && b[1] == 0x21)) {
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
    if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

/// A name safe to show and to save under (no control or direction characters, no / \ : * ? " < > |, no leading dot).
pub fn clean_name(raw: &str) -> String {
    let mut n: String = raw
        .chars()
        .filter(|c| {
            let v = *c as u32;
            !(v < 0x20 || (0x7f..=0x9f).contains(&v) || (0x200b..=0x200f).contains(&v) || (0x202a..=0x202e).contains(&v) || (0x2066..=0x2069).contains(&v) || v == 0xfeff)
        })
        .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    n = n.trim_matches(|c| c == ' ' || c == '\t').to_owned();
    n = n.trim_start_matches('.').to_owned();
    n = n.trim_end_matches(['.', ' ']).to_owned();
    if n.is_empty() {
        n = "file".into();
    }
    if n.chars().count() > 120 {
        let e = ext(&n);
        let tail = if e.is_empty() || e.chars().count() > 11 { String::new() } else { format!(".{e}") };
        let keep = 120 - tail.chars().count();
        n = n.chars().take(keep).collect::<String>() + &tail;
    }
    n
}

fn mime_of(name: &str) -> &'static str {
    match ext(name).as_str() {
        "txt" | "md" => "text/plain",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        "csv" => "text/csv",
        "zip" => "application/zip",
        "html" => "text/html",
        _ => "application/octet-stream",
    }
}

/// Keeps `data` (a file the user added) and says what it is: `{ sha, name, size, mime }`, or `{ error }` (empty, too_big,
/// blocked_type, disk).
pub fn add(data: &[u8], name: &str, mime: Option<&str>, store: &Store) -> Value {
    let name = clean_name(name);
    if data.is_empty() {
        return json!({ "error": "empty" });
    }
    if data.len() > MAX_FILE {
        return json!({ "error": "too_big" });
    }
    if is_blocked(&name) || looks_like_program(data) {
        return json!({ "error": "blocked_type" });
    }
    let mut m = mime.unwrap_or("").to_lowercase();
    if m.is_empty() || m == "application/octet-stream" {
        m = mime_of(&name).to_owned();
    }
    // A picture is drawn only when its bytes are one (a name or a type can say anything).
    if m.starts_with("image/") {
        m = picture_type(data).map_or_else(|| if m == "image/svg+xml" { m.clone() } else { "application/octet-stream".into() }, str::to_owned);
    }
    let sha = hex(data);
    if !store.put_file(data, &sha) {
        return json!({ "error": "disk" });
    }
    json!({ "sha": sha, "name": name, "size": data.len(), "mime": m })
}

/// A name to save a file under: a program's or script's name gets ".txt", so it can't be run by opening it.
pub fn save_name(raw: &str) -> String {
    let mut n = clean_name(raw);
    if is_blocked(&n) {
        n.push_str(".txt");
    }
    n
}

/// The shas the notes' blocks name (a file block's `f.sha`), for the sweep after a save.
pub fn referenced(notes: &[crate::note::Note]) -> std::collections::HashSet<String> {
    notes.iter().flat_map(crate::note::blocks_in).filter_map(|b| b.get("f")?.get("sha")?.as_str().filter(|s| valid_sha(s)).map(str::to_owned)).collect()
}
