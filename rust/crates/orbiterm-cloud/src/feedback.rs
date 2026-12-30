//! Feedback with pictures and a video: the checks on each file, then the text and the file list go to the API, each file goes
//! to the storage address the API signed, and each is told done. Ports FeedbackFiles.swift's server side and feedbackfiles.js.

use crate::client::{ApiError, Client};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const TEXT_MAX: usize = 4000;
pub const IMAGE_MAX: u64 = 10 << 20;
pub const VIDEO_MAX: u64 = 50 << 20;
pub const MAX_FILES: usize = 4;
pub const MAX_VIDEOS: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Video,
}

impl Kind {
    pub fn limit(self) -> u64 {
        match self {
            Kind::Image => IMAGE_MAX,
            Kind::Video => VIDEO_MAX,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Video => "video",
        }
    }
}

/// Why a file was turned away.
#[derive(Debug, Clone, PartialEq)]
pub enum FileError {
    BadType,
    Empty,
    TooBig { kind: Kind, limit: u64 },
    TooManyFiles,
    SameFile,
    Read,
}

impl FileError {
    /// The code the page gets (`errors.<code>`).
    pub fn code(&self) -> &'static str {
        match self {
            FileError::BadType => "bad_type",
            FileError::Empty => "empty",
            FileError::TooBig { .. } => "too_big",
            FileError::TooManyFiles => "too_many_files",
            FileError::SameFile => "same_file",
            FileError::Read => "read",
        }
    }
}

/// A checked file: its type and its size.
#[derive(Debug, Clone)]
pub struct Checked {
    pub kind: Kind,
    pub mime: &'static str,
    pub size: u64,
}

/// The type a file's name allows, with the first bytes that must match it.
fn by_extension(name: &str) -> Option<(Kind, &'static str)> {
    let ext = Path::new(name).extension()?.to_str()?.to_lowercase();
    Some(match ext.as_str() {
        "png" => (Kind::Image, "image/png"),
        "jpg" | "jpeg" => (Kind::Image, "image/jpeg"),
        "webp" => (Kind::Image, "image/webp"),
        "gif" => (Kind::Image, "image/gif"),
        "mp4" => (Kind::Video, "video/mp4"),
        "mov" => (Kind::Video, "video/quicktime"),
        "webm" => (Kind::Video, "video/webm"),
        _ => return None,
    })
}

fn magic_ok(mime: &str, head: &[u8]) -> bool {
    let at = |i: usize, s: &[u8]| head.get(i..i + s.len()) == Some(s);
    match mime {
        "image/png" => at(0, &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
        "image/jpeg" => at(0, &[0xff, 0xd8, 0xff]),
        "image/webp" => at(0, b"RIFF") && at(8, b"WEBP"),
        "image/gif" => at(0, b"GIF87a") || at(0, b"GIF89a"),
        "video/mp4" => at(4, b"ftyp"),
        "video/quicktime" => ["ftyp", "moov", "mdat", "wide", "free"].iter().any(|t| at(4, t.as_bytes())),
        "video/webm" => at(0, &[0x1a, 0x45, 0xdf, 0xa3]),
        _ => false,
    }
}

/// Looks at one file: a picture or a video the API takes, not empty, not over its limit, and what its first bytes say it is.
pub fn check(path: &Path, name: &str) -> Result<Checked, FileError> {
    let (kind, mime) = by_extension(name).ok_or(FileError::BadType)?;
    let meta = std::fs::metadata(path).map_err(|_| FileError::Read)?;
    if !meta.is_file() {
        return Err(FileError::Read);
    }
    if meta.len() == 0 {
        return Err(FileError::Empty);
    }
    if meta.len() > kind.limit() {
        return Err(FileError::TooBig { kind, limit: kind.limit() });
    }
    let mut head = [0u8; 16];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).map_err(|_| FileError::Read)?;
    if !magic_ok(mime, &head[..n]) {
        return Err(FileError::BadType);
    }
    Ok(Checked { kind, mime, size: meta.len() })
}

/// Whether another file of `kind` fits next to the ones taken.
pub fn fits(taken: &[Kind], kind: Kind) -> bool {
    taken.len() < MAX_FILES && (kind != Kind::Video || taken.iter().filter(|k| **k == Kind::Video).count() < MAX_VIDEOS)
}

/// SHA-256 and size of a file, read in chunks; None when it is unreadable or past `limit` while read.
pub fn hash_file(path: &Path, limit: u64) -> Option<(String, u64)> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > limit {
            return None;
        }
        h.update(&buf[..n]);
    }
    Some((h.finalize().iter().map(|b| format!("{b:02x}")).collect(), total))
}

/// What `send` says: the feedback was taken and how many files didn't make it, or why not.
#[derive(Debug, Clone)]
pub enum Sent {
    Ok { failed: usize },
    File { name: String, error: FileError },
    Api(ApiError),
}

/// How far a file's upload is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Going {
    /// So many bytes of it have gone.
    Sent(u64),
    /// It is over; whether the file got there.
    Ended(bool),
}

/// Sends feedback: the text (1 to `TEXT_MAX`) and up to four files `(path, name)`. `progress(index, going)` goes with each
/// file's upload.
pub fn send(c: &Client, body: &str, files: &[(PathBuf, String)], progress: &mut dyn FnMut(usize, Going)) -> Sent {
    let text = body.trim();
    if text.is_empty() || text.chars().count() > TEXT_MAX {
        return Sent::Api(ApiError::new("bad_request"));
    }
    let mut kinds: Vec<Kind> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<(PathBuf, String, u64, &'static str, String)> = Vec::new();
    for (path, name) in files {
        let checked = match check(path, name) {
            Ok(c) => c,
            Err(e) => return Sent::File { name: name.clone(), error: e },
        };
        if !fits(&kinds, checked.kind) {
            return Sent::File { name: name.clone(), error: FileError::TooManyFiles };
        }
        let Some((sha, size)) = hash_file(path, checked.kind.limit()) else {
            return Sent::File { name: name.clone(), error: FileError::TooBig { kind: checked.kind, limit: checked.kind.limit() } };
        };
        if seen.contains(&sha) {
            return Sent::File { name: name.clone(), error: FileError::SameFile };
        }
        seen.push(sha.clone());
        kinds.push(checked.kind);
        out.push((path.clone(), name.clone(), size, checked.mime, sha));
    }
    let meta: Vec<Value> = out.iter().map(|(_, n, s, m, h)| json!({ "name": n, "size": s, "mime": m, "sha256": h })).collect();
    let made = match c.call("POST", "v1/feedback", Some(&json!({ "body": text, "files": meta }))) {
        Ok(v) => v,
        Err(e) => return Sent::Api(e),
    };
    let signed = made.get("files").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut failed = 0;
    for (i, (path, _, size, _, _)) in out.iter().enumerate() {
        progress(i, Going::Sent(0));
        let ok = signed.get(i).is_some_and(|s| upload(c, s, path, *size, &mut |sent| progress(i, Going::Sent(sent))));
        progress(i, Going::Ended(ok));
        if !ok {
            failed += 1;
        }
    }
    Sent::Ok { failed }
}

/// One file to the storage at the address the API signed, straight from disk, then done.
fn upload(c: &Client, s: &Value, file: &Path, size: u64, progress: &mut dyn FnMut(u64)) -> bool {
    let (Some(id), Some(url), Some(headers)) = (s.get("id").and_then(Value::as_str), s.get("url").and_then(Value::as_str), s.get("headers").and_then(Value::as_object)) else {
        return false;
    };
    if !orbiterm_base::text::is_uuid(&id.to_lowercase()) || !(url.starts_with("https://") || url.starts_with("http://")) {
        return false;
    }
    if std::fs::metadata(file).map(|m| m.len()).ok() != Some(size) {
        return false;
    }
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(300)).redirects(0).try_proxy_from_env(true).build();
    let mut req = agent.put(url);
    for (k, v) in headers {
        if k.to_lowercase() != "content-length"
            && let Some(v) = v.as_str() {
                req = req.set(k, v);
            }
    }
    let Ok(f) = std::fs::File::open(file) else { return false };
    struct Counting<'a, R: Read>(R, u64, &'a mut dyn FnMut(u64));
    impl<R: Read> Read for Counting<'_, R> {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(b)?;
            self.1 += n as u64;
            (self.2)(self.1);
            Ok(n)
        }
    }
    let ok = req.set("content-length", &size.to_string()).send(Counting(f, 0, progress)).is_ok_and(|r| (200..300).contains(&r.status()));
    ok && c.call("POST", &format!("v1/feedback/files/{}/done", id.to_lowercase()), Some(&json!({}))).is_ok()
}
