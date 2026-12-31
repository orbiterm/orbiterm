//! The editor's work on the disk, done outside the window's thread.
use super::*;

/// Work for a background thread; its answer goes to `Editor::finish`.
#[must_use]
#[derive(Debug)]
pub enum Job {
    Read { path: String },
    Reload { id: u64, path: String, forced: bool },
    Write { id: u64, path: String, text: Arc<str>, bom: bool, crlf: bool, base: Option<f64> },
    SaveAs { id: u64, path: String, text: Arc<str>, crlf: bool },
    Look { files: Vec<(u64, String)> },
    /// The new files' text, for the next start; `turn` keeps an older one from being written over a newer.
    Keep { turn: u64, new: Vec<Kept> },
}

#[derive(Debug)]
pub enum Done {
    Read { path: String, result: Result<ReadResult, Refused> },
    Reload { id: u64, forced: bool, result: Result<ReadResult, Refused> },
    Write { id: u64, result: Result<f64, Refused> },
    SaveAs { id: u64, path: String, text: Arc<str>, result: Result<f64, Refused> },
    Look { times: Vec<(u64, Option<f64>)> },
    Keep,
}

/// A file's text as the buffer holds it, and whether its lines end with CR LF: the kind most of them have (none: the
/// system's own). A file that mixes them is made one kind, on the disk only when it is saved.
pub(super) fn from_disk(text: &str) -> (Arc<str>, bool) {
    if !text.contains('\r') {
        return (text.into(), WIN && !text.contains('\n'));
    }
    let pairs = text.matches("\r\n").count();
    let (cr, lf) = (text.matches('\r').count(), text.matches('\n').count());
    let ends = cr + lf - pairs;
    (one_kind(text).into(), cr * 2 > ends)
}

pub(super) fn one_kind(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub(super) fn to_disk(text: &str, crlf: bool) -> String {
    if crlf { text.replace('\n', "\r\n") } else { text.to_string() }
}

impl Job {
    pub fn run(self) -> Done {
        match self {
            Job::Read { path } => Done::Read { result: files::read_file(&path), path },
            Job::Reload { id, path, forced } => Done::Reload { id, forced, result: files::read_file(&path) },
            Job::Write { id, path, text, bom, crlf, base } => Done::Write { id, result: files::write_file(&path, &to_disk(&text, crlf), bom, base) },
            Job::SaveAs { id, path, text, crlf } => Done::SaveAs { id, result: files::write_file(&path, &to_disk(&text, crlf), false, None), path, text },
            Job::Look { files } => Done::Look { times: files.into_iter().map(|(id, p)| (id, files::mtime(&p))).collect() },
            Job::Keep { turn, new } => {
                static LAST: Mutex<u64> = Mutex::new(0);
                let mut last = LAST.lock();
                if turn > *last {
                    *last = turn;
                    let file = kept_file();
                    let r = if new.is_empty() { std::fs::remove_file(&file) } else { paths::write_private(&file, &serde_json::to_vec(&new).unwrap_or_default()) };
                    if let Err(e) = r.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound && new.is_empty() { Ok(()) } else { Err(e) }) {
                        tracing::warn!("cannot keep the new files' text: {e}");
                    }
                }
                Done::Keep
            }
        }
    }
}
