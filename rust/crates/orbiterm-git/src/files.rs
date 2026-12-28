//! The file side of Source Control's editor (FileEditor.swift, windows/src/files.js): which files the editor may read and
//! write, their text (UTF-8, BOM kept aside), time stamps, writes in place, pictures for Markdown, and what a path a
//! terminal printed names.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use base64::Engine as _;
use regex::Regex;
use serde::Serialize;

use crate::fsx;

/// The largest file the editor opens; a bigger one opens in its app.
pub const LARGEST: u64 = 10 << 20;

/// The same file however it was written (Windows' names don't care about case or "/" against "\").
fn key_of(p: &str) -> String {
    let n = std::path::absolute(p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|_| p.to_string());
    if cfg!(windows) { n.to_lowercase().replace('/', "\\") } else { n }
}

/// \\host\share (or //host/share): on Windows merely looking one up is an SMB request that hands the host the user's NTLM
/// hash; a path a terminal printed or a page sent never gets that far.
pub fn is_unc(p: &str) -> bool {
    cfg!(windows) && (p.starts_with("\\\\") || p.starts_with("//") || p.starts_with("\\/") || p.starts_with("/\\"))
}

/// A file's text.
#[derive(Debug, Clone, Serialize)]
pub struct FileText {
    pub text: String,
    pub bom: bool,
}

/// A file's text when it's one the editor shows: UTF-8 (its BOM kept aside), no NUL byte in its first 8 KB (not a binary
/// file), at most 10 MB.
pub fn text_of(p: &str) -> Option<FileText> {
    let real = std::fs::canonicalize(p).ok()?;
    let md = std::fs::metadata(&real).ok()?;
    if !md.is_file() || md.len() > LARGEST {
        return None;
    }
    let data = std::fs::read(&real).ok()?;
    if data.iter().take(8192).any(|b| *b == 0) {
        return None;
    }
    let bom = data.starts_with(&[0xef, 0xbb, 0xbf]);
    let body = if bom { &data[3..] } else { &data[..] };
    Some(FileText { text: String::from_utf8(body.to_vec()).ok()?, bom })
}

pub fn can_open(p: &str) -> bool {
    text_of(p).is_some()
}

/// When the file last changed, in seconds (to the nanosecond), through a link; None when it's gone.
pub fn mtime(p: &str) -> Option<f64> {
    let d = std::fs::metadata(p).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(d.as_secs() as f64 + f64::from(d.subsec_nanos()) / 1e9)
}

/// Writes over the file where it is (its permissions and the links to it stay), or makes it when it isn't there. The old
/// text past the new end goes only once the new is written.
pub fn write(text: &str, bom: bool, p: &str) -> std::io::Result<()> {
    let mut data = if bom { vec![0xef, 0xbb, 0xbf] } else { vec![] };
    data.extend_from_slice(text.as_bytes());
    if !Path::new(p).exists() {
        return std::fs::write(p, data);
    }
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(p)?;
    f.seek(SeekFrom::Start(0))?;
    f.write_all(&data)?;
    f.set_len(data.len() as u64)?;
    f.flush()
}

fn image_type(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

/// A picture a Markdown file shows, as a data: address.
pub fn image(p: &str) -> Option<String> {
    let ext = Path::new(p).extension()?.to_string_lossy().to_lowercase();
    let kind = image_type(&ext)?;
    if std::fs::metadata(p).ok()?.len() > LARGEST {
        return None;
    }
    let mut buf = vec![];
    std::fs::File::open(p).ok()?.read_to_end(&mut buf).ok()?;
    Some(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(buf)))
}

/// A file the editor shows as Markdown, with its preview.
pub fn is_markdown(p: &str) -> bool {
    const MD: &[&str] = &["md", "mkd", "mkdn", "mdwn", "mdown", "markdown", "markdn", "mdtxt", "mdtext", "copilotmd", "litcoffee", "ron", "ronn", "workbook"];
    Path::new(p).extension().is_some_and(|e| MD.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Files Windows would run rather than show when opened in "their app": shown in the file manager instead, so a click on a
/// path in a terminal never starts a program.
pub fn runs(p: &str) -> bool {
    const RUNS: &[&str] = &[
        "exe", "com", "scr", "pif", "msi", "msp", "msix", "appx", "appxbundle", "lnk", "url", "cpl", "hta", "jar", "reg", "application", "gadget", "scf", "inf", "sys", "dll", "ocx", "appref-ms", "settingcontent-ms",
        "library-ms", "bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msc", "chm", "py", "rb", "sh",
    ];
    Path::new(p).extension().is_some_and(|e| RUNS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

fn fold(s: &str) -> String {
    if cfg!(windows) { s.to_lowercase() } else { s.to_string() }
}

fn real(p: &str) -> Option<String> {
    std::fs::canonicalize(p).ok().map(|x| x.to_string_lossy().into_owned())
}

fn under(target: &str, dir: &str) -> bool {
    let sep = std::path::MAIN_SEPARATOR;
    let d = if dir.ends_with(sep) { dir.to_string() } else { format!("{dir}{sep}") };
    fold(target).starts_with(&fold(&d))
}

/// Whether a link in the Markdown file `from` may open `p` in the editor, both as the files they really are: inside the
/// repository holding `from` (the folder with .git above it, not the home folder); outside any, below `from`'s folder and
/// in no hidden folder nor hidden file, only that folder itself when it's the home folder or a drive's root.
pub fn linkable(p: &str, from: &str, home: &str) -> bool {
    let (Some(target), Some(folder)) = (real(p), Path::new(from).parent().and_then(|d| real(&d.to_string_lossy()))) else { return false };
    let own = real(home).unwrap_or_else(|| home.to_string());
    let mut dir = PathBuf::from(&folder);
    loop {
        if fold(&dir.to_string_lossy()) != fold(&own) && dir.join(".git").exists() {
            return under(&target, &dir.to_string_lossy());
        }
        match dir.parent() {
            Some(up) if up != dir => dir = up.to_path_buf(),
            _ => break,
        }
    }
    if !under(&target, &folder) {
        return false;
    }
    let rel = Path::new(&target).strip_prefix(&folder).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
    let rest: Vec<&str> = rel.split(['/', '\\']).collect();
    if rest.iter().any(|part| part.starts_with('.')) {
        return false;
    }
    let is_root = Path::new(&folder).parent().is_none();
    (fold(&folder) != fold(&own) && !is_root) || rest.len() == 1
}

/// Whether `p` is inside one of `roots` (the repositories Source Control lists), as the file it really is: a link in a
/// repository to a file outside it isn't.
pub fn inside(p: &str, roots: &[String]) -> bool {
    let Some(target) = real(p) else { return false };
    roots.iter().any(|r| !r.is_empty() && !is_unc(r) && real(r).is_some_and(|d| under(&target, &d)))
}

// ---------- a path clicked in a terminal ----------

/// A file a piece of terminal text names, with the line and column it names with it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Target {
    pub path: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

/// The file `text` names (from the terminal's folder when relative), also as "file.js:12" or "file.js:12:4".
pub fn existing_file(text: &str, cwd: &str, home: &str) -> Option<Target> {
    let mut p = text.to_string();
    if p == "~" || p.starts_with("~/") || p.starts_with("~\\") {
        p = format!("{home}{}", &p[1..]);
    } else if cfg!(windows) && Regex::new(r"(?i)^/[a-z]/").expect("regex").is_match(&p) {
        // Git Bash's way of writing C:\...: /c/...
        p = format!("{}:{}", &p[1..2], &p[2..]);
    }
    if is_unc(&p) {
        return None;
    }
    if !Path::new(&p).is_absolute() {
        if cwd.is_empty() {
            return None;
        }
        p = Path::new(cwd).join(&p).to_string_lossy().into_owned();
    }
    let mut numbers: Vec<u32> = vec![];
    if let Some(m) = Regex::new(r":(\d+)(?::(\d+))?$").expect("regex").captures(&p).filter(|_| !Path::new(&p).exists()) {
        numbers = [m.get(1), m.get(2)].into_iter().flatten().filter_map(|x| x.as_str().parse().ok()).collect();
        let at = m.get(0).map_or(p.len(), |x| x.start());
        p.truncate(at);
    }
    if p.is_empty() || !Path::new(&p).exists() {
        return None;
    }
    let path = std::path::absolute(&p).map(|x| x.to_string_lossy().into_owned()).unwrap_or(p);
    Some(Target { path, line: numbers.first().copied(), column: numbers.get(1).copied() })
}

/// ...or followed by a sentence's full stop or a closing bracket (the link takes those in).
pub fn file_target(text: &str, cwd: &str, home: &str) -> Option<Target> {
    let trimmed = text.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"', '`']);
    existing_file(text, cwd, home).or_else(|| if trimmed == text || trimmed.is_empty() { None } else { existing_file(trimmed, cwd, home) })
}

/// What a piece of a terminal's text and the lines around it name. Claude wraps its own text, so a long path can sit on two
/// or three lines the terminal doesn't know belong together: a piece that isn't a file is joined with the path text ending
/// the line above or starting the line below, and the longest that's a file wins.
pub fn whole_path(piece: &str, start: usize, rows: &[String], at: usize, cwd: &str, home: &str) -> Option<Target> {
    let row = rows.get(at)?;
    let chars: Vec<char> = row.chars().collect();
    let n = piece.chars().count();
    if chars.get(start..start + n).map(|c| c.iter().collect::<String>()).as_deref() != Some(piece) {
        return None;
    }
    let tail = |s: &str| s.rsplit(char::is_whitespace).next().unwrap_or("").to_string();
    let head = |s: &str| s.trim_start().split(char::is_whitespace).next().unwrap_or("").to_string();
    let alone = |s: &str| !s.is_empty() && !s.trim().contains(' ');
    let mut above = vec![String::new()];
    let mut below = vec![String::new()];
    if chars[..start].iter().collect::<String>().trim().is_empty() && at > 0 {
        above.push(tail(&rows[at - 1]));
        if alone(&rows[at - 1]) && at > 1 {
            above.push(format!("{}{}", tail(&rows[at - 2]), head(&rows[at - 1])));
        }
    }
    if chars[(start + n).min(chars.len())..].iter().collect::<String>().trim().is_empty() && at + 1 < rows.len() {
        below.push(head(&rows[at + 1]));
        if alone(&rows[at + 1]) && at + 2 < rows.len() {
            below.push(format!("{}{}", head(&rows[at + 1]), head(&rows[at + 2])));
        }
    }
    let mut best: Option<Target> = None;
    for a in &above {
        for b in &below {
            if a.is_empty() && b.is_empty() {
                continue;
            }
            if let Some(t) = file_target(&format!("{a}{piece}{b}"), cwd, home)
                && t.path.len() > best.as_ref().map_or(0, |x| x.path.len())
            {
                best = Some(t);
            }
        }
    }
    best
}

/// A piece of a terminal's text, where it starts in its line, and the lines around it.
#[derive(Debug, Clone)]
pub struct LinkQuery {
    pub text: String,
    pub start: Option<usize>,
    pub rows: Vec<String>,
    pub at: Option<usize>,
}

/// What a piece of a terminal's text names, or None.
pub fn link_target(q: &LinkQuery, cwd: &str, home: &str) -> Option<Target> {
    if q.text.is_empty() || q.text.chars().count() > 1024 {
        return None;
    }
    let rows: Vec<String> = q.rows.iter().take(5).map(|r| r.chars().take(2000).collect()).collect();
    file_target(&q.text, cwd, home).or_else(|| match (q.at, q.start) {
        (Some(at), Some(start)) => whole_path(&q.text, start, &rows, at, cwd, home),
        _ => None,
    })
}

/// A file:// link a program printed (OSC 8) as the local file it names, if there is one; never a share's.
pub fn file_from_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://").or_else(|| url.strip_prefix("FILE://"))?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
        return None;
    }
    let decoded = percent_decode(path);
    let p = if cfg!(windows) { decoded.trim_start_matches('/').replace('/', "\\") } else { decoded };
    (!p.is_empty() && !is_unc(&p) && Path::new(&p).exists()).then(|| std::path::absolute(&p).map(|x| x.to_string_lossy().into_owned()).unwrap_or(p))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------- which files the page may read and write ----------

/// Why a request was refused.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Refused {
    /// Not a file opened here.
    NotOpened,
    /// Not a text the editor shows (the message names the file).
    NotText(String),
    /// A file asked for needs the user's yes before its first save (the message says where it was opened from).
    Unconfirmed(String),
    /// Changed on disk since it was read: the user picks.
    Conflict,
    Io(String),
}

/// What a read returns.
#[derive(Debug, Clone, Serialize)]
pub struct ReadResult {
    pub text: String,
    pub bom: bool,
    pub mtime: f64,
}

/// The files the page may read: those opened in it (a click, a link in a Markdown preview, Source Control's Open File, a
/// Save As). Those it may also write: the ones the app opened (a click, a Save As), and one the page asked for once the user
/// agreed to save it. The page alone never makes a file writable.
#[derive(Default)]
pub struct Gate {
    allowed: HashSet<String>,
    writable: HashSet<String>,
    asked_from: HashMap<String, String>,
}

impl Gate {
    pub fn new() -> Gate {
        Gate::default()
    }

    /// The app opened this file itself: readable and writable.
    pub fn allow(&mut self, p: &str) {
        self.allowed.insert(key_of(p));
        self.writable.insert(key_of(p));
    }

    /// A file the page asked for (a Markdown link, Open File): readable, writable only after `confirm`. `from` says where it
    /// was opened from.
    pub fn allow_read(&mut self, p: &str, from: &str) {
        let k = key_of(p);
        if !self.writable.contains(&k) {
            self.asked_from.insert(k.clone(), from.to_string());
        }
        self.allowed.insert(k);
    }

    pub fn mine(&self, p: &str) -> bool {
        !p.is_empty() && self.allowed.contains(&key_of(p))
    }

    pub fn is_writable(&self, p: &str) -> bool {
        self.writable.contains(&key_of(p))
    }

    /// Where a file the page asked for was opened from (for the question).
    pub fn from_of(&self, p: &str) -> Option<&String> {
        self.asked_from.get(&key_of(p))
    }

    /// The user agreed to save a file the page asked for.
    pub fn confirm(&mut self, p: &str) {
        self.writable.insert(key_of(p));
    }

    pub fn read(&self, p: &str) -> Result<ReadResult, Refused> {
        if is_unc(p) || !self.mine(p) {
            return Err(Refused::NotOpened);
        }
        let name = fsx::leaf(p);
        let f = text_of(p).ok_or(Refused::NotText(name))?;
        Ok(ReadResult { text: f.text, bom: f.bom, mtime: mtime(p).unwrap_or(0.0) })
    }

    /// Writes `text` over the file. `base` is the time stamp the page read it at: another change since is a conflict. A file
    /// the page asked for must have been confirmed (`confirm`) first. Returns the new time stamp.
    pub fn write(&self, p: &str, text: &str, bom: bool, base: Option<f64>) -> Result<f64, Refused> {
        if is_unc(p) || !self.mine(p) {
            return Err(Refused::NotOpened);
        }
        if !self.is_writable(p) {
            return Err(Refused::Unconfirmed(self.from_of(p).cloned().unwrap_or_default()));
        }
        if let (Some(base), Some(now)) = (base, mtime(p))
            && (now - base).abs() > 0.0005
        {
            return Err(Refused::Conflict);
        }
        write(text, bom, p).map_err(|e| Refused::Io(e.to_string()))?;
        Ok(mtime(p).unwrap_or(0.0))
    }

    /// The time stamps of the files that are the page's.
    pub fn stat(&self, paths: &[String]) -> HashMap<String, Option<f64>> {
        paths.iter().filter(|p| self.mine(p)).map(|p| (p.clone(), mtime(p))).collect()
    }

    /// A Save As: the file was written where the user chose (the caller asked where); it is the app's own from now on.
    pub fn save_as(&mut self, where_to: &str, text: &str) -> Result<f64, Refused> {
        write(text, false, where_to).map_err(|e| Refused::Io(e.to_string()))?;
        self.allow(where_to);
        Ok(mtime(where_to).unwrap_or(0.0))
    }

    /// A path to open in its app or show in the file manager: a program (`runs`) is shown, never started.
    pub fn outside_action(p: &str) -> Option<OutsideAction> {
        if !Path::new(p).exists() {
            None
        } else if cfg!(windows) && runs(p) {
            Some(OutsideAction::Reveal)
        } else {
            Some(OutsideAction::Open)
        }
    }
}

/// What to do with a file the editor doesn't show.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum OutsideAction {
    Open,
    Reveal,
}
