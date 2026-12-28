//! The files that go with a feedback: each looked at against the API's rules and the ones already in (type, first bytes, size,
//! count, the same picture twice by its SHA-256), a small picture of it, and pasted pictures. Ports FeedbackFiles.swift's
//! `take` and feedbackfiles.js.

use super::parts::{size_text, type_of};
use gpui::{App, ClipboardEntry, Image, ImageFormat, RenderImage};
use orbiterm_base::{t, tp};
use orbiterm_cloud::ApiError;
use orbiterm_cloud::feedback::{self, FileError, Kind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// At most this many files are looked at from one pick, paste or drop.
const LOOK_AT: usize = 20;
/// The side of the small pictures (a tile is 6.5rem; this is a sharp picture on a big screen).
const THUMB: u32 = 400;
/// Above this many pixels a photo gets no small picture.
const THUMB_PIXELS: u64 = 60_000_000;

/// A file in the window.
#[derive(Clone)]
pub struct Taken {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub kind: Kind,
    pub sha: String,
    /// A pasted picture written here: it is deleted with the file.
    pub temp: bool,
    pub thumb: Option<Arc<RenderImage>>,
    pub dim: Option<(u32, u32)>,
    /// A video's length in seconds.
    pub secs: Option<f64>,
}

impl Taken {
    /// "0:12 · 4.2 MB", or only the size.
    pub fn meta(&self) -> String {
        self.length().into_iter().chain([size_text(self.size)]).collect::<Vec<_>>().join(" · ")
    }

    /// A video's length, "1:05".
    pub fn length(&self) -> Option<String> {
        let n = self.secs?.round() as u64;
        Some(format!("{}:{:02}", n / 60, n % 60))
    }
}

/// What was picked, dropped or pasted.
pub enum Source {
    File(PathBuf),
    Picture(Arc<Image>),
}

/// A file that wasn't added, said under the box.
#[derive(Clone)]
pub struct Note {
    pub name: String,
    pub why: String,
    /// The file already in that this one repeats: its tile gets an amber ring.
    pub same: Option<u64>,
}

/// What the window already holds, for the count and the same-picture check.
#[derive(Default, Clone)]
pub struct Have {
    pub kinds: Vec<Kind>,
    /// sha, id, name
    pub seen: Vec<(String, u64, String)>,
}

impl Have {
    pub fn of(files: &[Taken]) -> Have {
        Have { kinds: files.iter().map(|f| f.kind).collect(), seen: files.iter().map(|f| (f.sha.clone(), f.id, f.name.clone())).collect() }
    }
}

#[derive(Default)]
pub struct Outcome {
    pub files: Vec<Taken>,
    pub notes: Vec<Note>,
}

/// Picked, pasted or dropped files looked at (blocks: run it in the background). `first_id`: the id of the first file taken.
pub fn take(from: Vec<Source>, mut have: Have, first_id: u64) -> Outcome {
    let mut out = Outcome::default();
    for source in from.into_iter().take(LOOK_AT) {
        let (path, temp) = match source {
            Source::File(path) => (path, false),
            Source::Picture(image) => match write_pasted(&image) {
                Some(path) => (path, true),
                None => continue,
            },
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match take_one(&path, &name, &have) {
            Ok((kind, sha, size)) => {
                let id = first_id + out.files.len() as u64;
                have.kinds.push(kind);
                have.seen.push((sha.clone(), id, name.clone()));
                let secs = if kind == Kind::Video { seconds(&path) } else { None };
                let (thumb, dim) = match kind {
                    Kind::Image => look(&path),
                    // Quick Look gets stuck on a video it can't read.
                    Kind::Video => (secs.and_then(|_| still(&path)), None),
                };
                out.files.push(Taken { id, path, name, size, kind, sha, temp, thumb, dim, secs });
            }
            Err((why, same)) => {
                out.notes.push(Note { name, why, same });
                if temp {
                    remove_temp(&path);
                }
            }
        }
    }
    out
}

/// One file against the rules and the ones already in: its kind, SHA-256 and size, or why not and the file it repeats.
fn take_one(path: &Path, name: &str, have: &Have) -> Result<(Kind, String, u64), (String, Option<u64>)> {
    let kind = feedback::check(path, name).map_err(|e| (why_of(&e, std::fs::metadata(path).map(|m| m.len()).ok()), None))?.kind;
    if !feedback::fits(&have.kinds, kind) {
        let videos = kind == Kind::Video && have.kinds.contains(&Kind::Video);
        return Err((t(if videos { "cloud.feedback.why.oneVideo" } else { "cloud.feedback.why.fourFiles" }), None));
    }
    let (sha, size) = feedback::hash_file(path, kind.limit()).ok_or_else(|| (t("cloud.feedback.err.read"), None))?;
    if let Some((_, id, other)) = have.seen.iter().find(|(s, _, _)| *s == sha) {
        return Err((tp("cloud.feedback.why.same", &[("other", other)]), Some(*id)));
    }
    Ok((kind, sha, size))
}

/// Why a file wasn't added, in words that name the limit (cloud.js `fbkNote`).
fn why_of(e: &FileError, size: Option<u64>) -> String {
    match e {
        FileError::TooBig { kind, .. } => {
            let video = *kind == Kind::Video;
            match size {
                Some(s) => tp(if video { "cloud.feedback.why.videoBig" } else { "cloud.feedback.why.imageBig" }, &[("size", &size_text(s))]),
                None => t(if video { "cloud.feedback.err.videoBig" } else { "cloud.feedback.err.imageBig" }),
            }
        }
        FileError::BadType => t("cloud.feedback.why.badType"),
        FileError::TooManyFiles => t("cloud.feedback.why.fourFiles"),
        FileError::Read | FileError::Empty => t("cloud.feedback.err.read"),
        FileError::SameFile => String::new(),
    }
}

/// A file's refusal at send time, in a line that names the limit (cloud.js `fbkErr`).
pub fn file_error(e: &FileError, name: &str) -> String {
    let words = match e {
        FileError::SameFile => tp("cloud.feedback.why.same", &[("other", "")]),
        FileError::TooBig { kind, .. } => refusal("too_big", *kind == Kind::Video).unwrap_or_default(),
        e => refusal(e.code(), false).unwrap_or_default(),
    };
    format!("{words} · {name}")
}

/// The API's refusal, the same way.
pub fn api_error(e: &ApiError) -> String {
    refusal(&e.code, e.kind.as_deref() == Some("video")).unwrap_or_else(|| super::parts::error_text(&e.code, e.until.as_deref()))
}

fn refusal(code: &str, video: bool) -> Option<String> {
    let key = match code {
        "too_big" if video => "videoBig",
        "too_big" => "imageBig",
        "bad_type" | "empty" => "badType",
        "too_many_files" => "tooMany",
        "day_limit" => "dayLimit",
        "read" => "read",
        _ => return None,
    };
    Some(t(&format!("cloud.feedback.err.{key}")))
}

/// A small picture, and a photo's size in pixels.
fn look(path: &Path) -> (Option<Arc<RenderImage>>, Option<(u32, u32)>) {
    let dim = image::ImageReader::open(path).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.into_dimensions().ok());
    if dim.is_some_and(|(w, h)| u64::from(w) * u64::from(h) > THUMB_PIXELS) {
        return (None, dim);
    }
    (small(path), dim)
}

fn small(path: &Path) -> Option<Arc<RenderImage>> {
    orbiterm_ui::pictures::decode(&std::fs::read(path).ok()?, THUMB).ok().map(Arc::new)
}

/// A video's still picture, from the Mac's Quick Look. Nothing on Windows gives one without another library: the tile shows the
/// file's type there.
fn still(path: &Path) -> Option<Arc<RenderImage>> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let dir = temp_dir().join("stills");
    std::fs::create_dir_all(&dir).ok()?;
    let quiet = std::process::Stdio::null;
    let mut look = std::process::Command::new("/usr/bin/qlmanage").args(["-t", "-s", &THUMB.to_string(), "-o"]).arg(&dir).arg(path).stdout(quiet()).stderr(quiet()).spawn().ok()?;
    // It takes a fifth of a second.
    let start = std::time::Instant::now();
    while look.try_wait().ok()?.is_none() {
        if start.elapsed().as_secs() >= 3 {
            let _ = look.kill();
            let _ = look.wait();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let made = dir.join(format!("{}.png", path.file_name()?.to_string_lossy()));
    let picture = small(&made);
    let _ = std::fs::remove_file(made);
    picture
}

/// An MP4's or MOV's length: the time scale and the duration in its `moov` › `mvhd` box.
fn seconds(path: &Path) -> Option<f64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut at = 0u64;
    loop {
        let mut head = [0u8; 16];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut head).ok()?;
        let small = u64::from(u32::from_be_bytes(head[..4].try_into().ok()?));
        let (size, from) = if small == 1 { (u64::from_be_bytes(head[8..].try_into().ok()?), 16) } else { (small, 8) };
        match &head[4..8] {
            // `mvhd` is the first box inside.
            b"moov" => at += from,
            b"mvhd" => {
                let mut b = [0u8; 32];
                f.seek(SeekFrom::Start(at + from)).ok()?;
                f.read_exact(&mut b).ok()?;
                let int = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
                let (scale, long) = if b[0] == 1 { (int(20), u64::from(int(24)) << 32 | u64::from(int(28))) } else { (int(12), u64::from(int(16))) };
                return (scale > 0 && long > 0).then(|| long as f64 / f64::from(scale));
            }
            _ if size < from => return None,
            _ => at += size,
        }
    }
}

fn temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!("orbiterm-fbk-{}", std::process::id()))
}

/// Deletes a pasted picture's file.
pub fn remove_temp(path: &Path) {
    if path.starts_with(temp_dir()) {
        let _ = std::fs::remove_file(path);
    }
}

/// What the clipboard holds that can go: files (as Finder copies them) and pictures. Empty when it has neither.
pub fn from_clipboard(cx: &App) -> Vec<Source> {
    let Some(item) = cx.read_from_clipboard() else { return Vec::new() };
    let mut out = Vec::new();
    for entry in item.entries() {
        match entry {
            ClipboardEntry::ExternalPaths(p) => out.extend(p.paths().iter().cloned().map(Source::File)),
            ClipboardEntry::Image(image) => out.push(Source::Picture(Arc::new(image.clone()))),
            ClipboardEntry::String(_) => {}
        }
    }
    out
}

/// A pasted picture as a file of this run's own.
fn write_pasted(image: &Image) -> Option<PathBuf> {
    let mut png = std::io::Cursor::new(Vec::new());
    let (ext, data) = match image.format {
        ImageFormat::Png => ("png", image.bytes.as_slice()),
        ImageFormat::Jpeg => ("jpg", image.bytes.as_slice()),
        ImageFormat::Webp => ("webp", image.bytes.as_slice()),
        ImageFormat::Gif => ("gif", image.bytes.as_slice()),
        _ => {
            image::load_from_memory(&image.bytes).ok()?.write_to(&mut png, image::ImageFormat::Png).ok()?;
            ("png", png.get_ref().as_slice())
        }
    };
    let dir = temp_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let now = chrono::Local::now();
    let stamp = now.format("%H.%M.%S").to_string();
    let name = format!("{}.{ext}", tp("cloud.feedback.pastedName", &[("time", &stamp)]));
    // Two in one second keep both.
    let mut path = dir.join(&name);
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{} {n}.{ext}", name.trim_end_matches(&format!(".{ext}"))));
    }
    std::fs::write(&path, data).ok()?;
    Some(path)
}

/// The kind's file type for a tile with no picture.
pub fn doc_label(f: &Taken) -> String {
    type_of(&f.name)
}
