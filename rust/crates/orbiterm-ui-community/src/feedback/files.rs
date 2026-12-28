//! The files that go with a feedback: each looked at against the API's rules and the ones already in (type, first bytes, size,
//! count, the same picture twice by its SHA-256), a small picture of it, and pasted pictures. Ports FeedbackFiles.swift's
//! `take` and feedbackfiles.js.

use super::parts::{size_text, type_of};
use gpui::{App, ClipboardEntry, ImageFormat, RenderImage};
use orbiterm_base::{t, tp};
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

/// Picked, pasted or dropped files looked at (blocks: run it in the background). `paths`: the file and whether it is a pasted
/// picture written here. `first_id`: the id of the first file taken.
pub fn take(paths: Vec<(PathBuf, bool)>, mut have: Have, mut next_id: u64) -> Outcome {
    let mut out = Outcome::default();
    for (i, (path, temp)) in paths.into_iter().enumerate() {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut drop_temp = || {
            if temp {
                remove_temp(&path);
            }
        };
        if i >= LOOK_AT {
            drop_temp();
            continue;
        }
        let checked = match feedback::check(&path, &name) {
            Ok(c) => c,
            Err(e) => {
                let size = std::fs::metadata(&path).map(|m| m.len()).ok();
                out.notes.push(Note { name, why: why_of(&e, size), same: None });
                drop_temp();
                continue;
            }
        };
        if !feedback::fits(&have.kinds, checked.kind) {
            out.notes.push(Note { name, why: t(if checked.kind == Kind::Video && have.kinds.contains(&Kind::Video) { "cloud.feedback.why.oneVideo" } else { "cloud.feedback.why.fourFiles" }), same: None });
            drop_temp();
            continue;
        }
        let Some((sha, size)) = feedback::hash_file(&path, checked.kind.limit()) else {
            out.notes.push(Note { name, why: t("cloud.feedback.err.read"), same: None });
            drop_temp();
            continue;
        };
        if let Some((_, id, other)) = have.seen.iter().find(|(s, _, _)| *s == sha) {
            out.notes.push(Note { name, why: tp("cloud.feedback.why.same", &[("other", other)]), same: Some(*id) });
            drop_temp();
            continue;
        }
        let (thumb, dim) = look(&path, checked.kind);
        let id = next_id;
        next_id += 1;
        have.kinds.push(checked.kind);
        have.seen.push((sha.clone(), id, name.clone()));
        out.files.push(Taken { id, path, name, size, kind: checked.kind, sha, temp, thumb, dim });
    }
    out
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
    let key = match e {
        FileError::TooBig { kind: Kind::Video, .. } => "videoBig",
        FileError::TooBig { .. } => "imageBig",
        FileError::BadType | FileError::Empty => "badType",
        FileError::TooManyFiles => "tooMany",
        FileError::SameFile => "badType",
        FileError::Read => "read",
    };
    format!("{} · {name}", t(&format!("cloud.feedback.err.{key}")))
}

/// A small picture and the size in pixels of a photo. A video has no picture (nothing here reads a frame out of one): its
/// tile shows its type, as today's does for a file the system can't read.
fn look(path: &Path, kind: Kind) -> (Option<Arc<RenderImage>>, Option<(u32, u32)>) {
    if kind != Kind::Image {
        return (None, None);
    }
    let dim = image::ImageReader::open(path).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.into_dimensions().ok());
    if dim.is_some_and(|(w, h)| u64::from(w) * u64::from(h) > THUMB_PIXELS) {
        return (None, dim);
    }
    let thumb = std::fs::read(path).ok().and_then(|b| orbiterm_ui::pictures::decode(&b, THUMB).ok()).map(Arc::new);
    (thumb, dim)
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

/// What the clipboard holds that can go: files (as Finder copies them) and pictures (written to a file of this run's own).
/// Empty when it has neither. Reads the clipboard: call it on the window's thread, then `take` in the background.
pub fn from_clipboard(cx: &App) -> Vec<(PathBuf, bool)> {
    let Some(item) = cx.read_from_clipboard() else { return Vec::new() };
    let mut out = Vec::new();
    for entry in item.entries() {
        match entry {
            ClipboardEntry::ExternalPaths(p) => out.extend(p.paths().iter().map(|p| (p.clone(), false))),
            ClipboardEntry::Image(img) => {
                if let Some(path) = write_pasted(img.format, &img.bytes) {
                    out.push((path, true));
                }
            }
            ClipboardEntry::String(_) => {}
        }
    }
    out
}

fn write_pasted(format: ImageFormat, bytes: &[u8]) -> Option<PathBuf> {
    let (ext, data): (&str, Vec<u8>) = match format {
        ImageFormat::Png => ("png", bytes.to_vec()),
        ImageFormat::Jpeg => ("jpg", bytes.to_vec()),
        ImageFormat::Webp => ("webp", bytes.to_vec()),
        ImageFormat::Gif => ("gif", bytes.to_vec()),
        _ => {
            let img = image::load_from_memory(bytes).ok()?;
            let mut buf = std::io::Cursor::new(Vec::new());
            img.write_to(&mut buf, image::ImageFormat::Png).ok()?;
            ("png", buf.into_inner())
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
