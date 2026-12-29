//! The env panel's file side (mac `EnvFiles.swift`, windows `envfiles.js`): finds the env-style files under a folder, reads
//! and writes them, and parses them into lines. Nothing here logs, sends or stores what a file holds, and no error text
//! carries it. Every read and write checks the path again (`check`): inside the folder, no `..`, no link out, a regular
//! file, an env name, at most 1 MB.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The largest file read or written.
pub const MAX_SIZE: usize = 1 << 20;
pub const MAX_FILES: usize = 100;
pub const MAX_DEPTH: usize = 4;
const MAX_VISITED: usize = 20_000;
/// A quoted value may run over as many lines as it needs, up to this many characters; past that the line stands alone.
pub const MAX_VALUE_CHARS: usize = 64 << 10;
/// The most characters all the quoted values of a file may take to look for their ends (a file of unclosed quotes).
const QUOTE_BUDGET: i64 = 4 << 20;
const BUDGET: Duration = Duration::from_millis(1500);

/// Folders never entered (besides every hidden one: .git, .venv, .cache ...).
pub const SKIPPED: [&str; 20] = [
    "node_modules", "build", "dist", "out", "target", "vendor", "pods", "carthage", "deriveddata", "coverage", "venv",
    "__pycache__", "site-packages", "bower_components", "storybook-static", "library", "tmp", "temp", "bin", "obj",
];

fn skipped(dir: &str) -> bool {
    SKIPPED.contains(&dir.to_lowercase().as_str())
}

fn hidden_or_skipped(dir: &str) -> bool {
    dir.starts_with('.') || skipped(dir)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Env,
    Template,
    Envrc,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Path below the folder, "/"-separated.
    pub rel: String,
    pub name: String,
    /// The subproject's folder below the folder ("" for the folder itself).
    pub folder: String,
    pub kind: Kind,
    pub size: u64,
    pub mtime: f64,
    /// Enabled variables in it.
    pub keys: usize,
    /// Another name for the same file exists (a hard link, maybe from another worktree): shown, but only read.
    pub hard_linked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub files: Vec<Found>,
    /// More files than the limit, or a limit of time or depth stopped the walk.
    pub truncated: bool,
}

/// Why a file could not be read or written. Never carries a path or a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NotAllowed,
    NotText,
    Conflict,
    TooBig,
    ReadOnly,
    HardLinked,
    Failed,
    /// Windows: another program holds the file open without sharing.
    Busy,
    /// Windows: the account's permissions don't let it change the file.
    Denied,
}

impl Failure {
    /// The i18n key (env.json) of the words for it.
    pub fn key(self) -> &'static str {
        match self {
            Failure::NotAllowed => "notAllowed",
            Failure::NotText => "notText",
            Failure::Conflict => "conflict",
            Failure::TooBig => "tooBig",
            Failure::ReadOnly => "readOnly",
            Failure::HardLinked => "hardLinked",
            Failure::Failed => "failed",
            Failure::Busy => "busy",
            Failure::Denied => "denied",
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl std::error::Error for Failure {}

// MARK: names

const TEMPLATE_WORDS: [&str; 7] = ["example", "sample", "template", "dist", "tpl", "default", "defaults"];

/// What an env-style file is by its name, None for any other file: `.env`, `.env.<anything>` (.env.local, .env.production
/// ...), `<name>.env`, `.envrc`, and a template of them (`.env.example`, `app.env.sample`). A template word as the last part
/// marks it a template. The app's own copy of one being saved on Windows (`.env.orbiterm-1a2b3c4d`) is none.
pub fn kind_of(name: &str) -> Option<Kind> {
    let n = name.to_lowercase();
    if is_temp_name(&n) {
        return None;
    }
    if n == ".envrc" {
        return Some(Kind::Envrc);
    }
    let last = n.rsplit('.').find(|p| !p.is_empty()).unwrap_or("");
    let templated = TEMPLATE_WORDS.contains(&last);
    if n == ".env" {
        return Some(Kind::Env);
    }
    if n.starts_with(".env.") && n.chars().count() > 5 {
        return Some(if templated { Kind::Template } else { Kind::Env });
    }
    if n.ends_with(".env") && n.chars().count() > 4 {
        return Some(Kind::Env);
    }
    if templated && n.contains(".env.") && !n.starts_with('.') && !n.ends_with('.') {
        return Some(Kind::Template);
    }
    None
}

/// `<name>.orbiterm-<8 hex digits>`: the copy the Windows save makes beside a file.
fn is_temp_name(n: &str) -> bool {
    match n.rfind(".orbiterm-") {
        Some(i) => {
            let tail = &n[i + 10..];
            tail.len() == 8 && tail.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        None => false,
    }
}

fn home_string() -> String {
    real(&orbiterm_base::paths::home().to_string_lossy())
}

/// The path with every link resolved, as the system does it; the path tidied when it can't be resolved.
pub fn real(p: &str) -> String {
    match std::fs::canonicalize(p) {
        Ok(c) => strip_verbatim(&c.to_string_lossy()),
        Err(_) => tidy(p),
    }
}

/// Windows' `\\?\C:\x` spelling back to `C:\x`.
fn strip_verbatim(s: &str) -> String {
    if cfg!(windows) {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return rest.to_owned();
        }
    }
    s.to_owned()
}

/// `.` and `..` folded away without touching the disk (Foundation's `standardizedFileURL`).
fn tidy(p: &str) -> String {
    let path = Path::new(p);
    let abs: PathBuf = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().into_owned()
}

const SEP: char = std::path::MAIN_SEPARATOR;

/// A resolved path as two of them are compared: on Windows case doesn't matter.
pub(crate) fn fold(p: &str) -> String {
    if cfg!(windows) { p.to_lowercase() } else { p.to_owned() }
}

/// Where a folder lies below another, "/"-separated ("" when it is that folder); None when it lies elsewhere. Both resolved.
pub(crate) fn below(folder: &str, root: &str) -> Option<String> {
    let mut f = Path::new(folder).components();
    for r in Path::new(root).components() {
        let c = f.next()?;
        if fold(&c.as_os_str().to_string_lossy()) != fold(&r.as_os_str().to_string_lossy()) {
            return None;
        }
    }
    Some(f.map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
}

fn with_sep(dir: &str) -> String {
    if dir.ends_with(SEP) { dir.to_owned() } else { format!("{dir}{SEP}") }
}

/// The disk's root or the home folder: only its own files are looked at, never a walk of a whole disk or home.
fn is_shallow(real_root: &str) -> bool {
    let home = home_string();
    if with_sep(real_root) == with_sep(&home) {
        return true;
    }
    Path::new(real_root).parent().is_none()
}

// MARK: file facts

/// What the system says of a file, whole or not at all.
struct Stat {
    size: u64,
    mtime: f64,
    nlink: u64,
    ino: u64,
    is_file: bool,
}

impl Stat {
    /// What tells a file changed: "<mtime>-<size>-<id>".
    fn sig(&self) -> String {
        format!("{:.9}-{}-{}", self.mtime, self.size, self.ino)
    }
}

#[cfg(unix)]
fn stat_of(m: &std::fs::Metadata, _f: Option<&std::fs::File>) -> Stat {
    use std::os::unix::fs::MetadataExt;
    Stat { size: m.len(), mtime: m.mtime() as f64 + m.mtime_nsec() as f64 / 1e9, nlink: m.nlink(), ino: m.ino(), is_file: m.is_file() }
}

#[cfg(windows)]
fn stat_of(m: &std::fs::Metadata, f: Option<&std::fs::File>) -> Stat {
    use std::os::windows::fs::MetadataExt;
    // 100 ns ticks since 1601 to seconds since 1970.
    let mtime = m.last_write_time() as f64 / 1e7 - 11_644_473_600.0;
    let (ino, nlink) = f.and_then(win::file_id).unwrap_or((0, 1));
    Stat { size: m.len(), mtime, nlink: nlink as u64, ino, is_file: m.is_file() }
}

/// The file's id and link count by its path (Windows has to open it to ask).
#[cfg(windows)]
fn stat_path(path: &str) -> Option<Stat> {
    let f = std::fs::File::open(path).ok()?;
    let m = f.metadata().ok()?;
    Some(stat_of(&m, Some(&f)))
}

#[cfg(unix)]
fn stat_path(path: &str) -> Option<Stat> {
    std::fs::metadata(path).ok().map(|m| stat_of(&m, None))
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

    /// (file id, number of names) of an open file.
    pub fn file_id(f: &std::fs::File) -> Option<(u64, u32)> {
        use std::os::windows::io::AsRawHandle;
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle belongs to an open `File` and `info` is a plain struct the call fills.
        let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) };
        (ok != 0).then_some((((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64, info.nNumberOfLinks))
    }
}

// MARK: discovery

/// The env files under `root`, including subfolders: depth up to 4, 100 files, 1.5 seconds. Hidden and heavy folders aren't
/// entered; a linked folder isn't followed; a linked file counts only when it points inside `root`. When `root` is the home
/// folder or the disk's root, only its own files are looked at.
pub fn discover(root: &str) -> Listing {
    let real_root = real(root);
    let shallow = is_shallow(&real_root);
    let mut out = Listing::default();
    let start = Instant::now();
    let mut visited = 0usize;
    let mut queue = std::collections::VecDeque::from([(real_root.clone(), String::new(), 0usize)]);
    while let Some((dir, rel, depth)) = queue.pop_front() {
        if start.elapsed() > BUDGET {
            out.truncated = true;
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut names: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        let mut subdirs = Vec::new();
        for name in names {
            visited += 1;
            if visited > MAX_VISITED || start.elapsed() > BUDGET {
                out.truncated = true;
                break;
            }
            let path = format!("{dir}{SEP}{name}");
            let Ok(m) = std::fs::symlink_metadata(&path) else { continue };
            let ft = m.file_type();
            if ft.is_dir() {
                if shallow || depth >= MAX_DEPTH {
                    if depth >= MAX_DEPTH {
                        out.truncated = true;
                    }
                    continue;
                }
                if name.starts_with('.') || skipped(&name) {
                    continue;
                }
                // A Python virtualenv named env.
                if Path::new(&path).join("pyvenv.cfg").exists() {
                    continue;
                }
                subdirs.push(name);
            } else if ft.is_file() || ft.is_symlink() {
                let Some(k) = kind_of(&name) else { continue };
                let rel_path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
                let Some(info) = check_in(&rel_path, &real_root, Some(shallow)) else { continue };
                if out.files.len() >= MAX_FILES {
                    out.truncated = true;
                    continue;
                }
                let keys = read_file(&info.real).map(|c| parse(&c.text).iter().filter(|l| l.kind == LineKind::Pair && l.enabled).count()).unwrap_or(0);
                out.files.push(Found { rel: rel_path, name, folder: rel.clone(), kind: k, size: info.size, mtime: info.mtime, keys, hard_linked: info.nlink > 1 });
            }
        }
        for s in subdirs {
            queue.push_back((format!("{dir}{SEP}{s}"), if rel.is_empty() { s.clone() } else { format!("{rel}/{s}") }, depth + 1));
        }
        if out.truncated && visited > MAX_VISITED {
            break;
        }
    }
    out.files.sort_by(order);
    out
}

/// Numbers inside names count as numbers, case and accents don't matter (Foundation's `localizedStandardCompare`).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let mut n1 = String::new();
                let mut n2 = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    n1.push(c);
                    x.next();
                }
                while let Some(c) = y.peek().copied().filter(char::is_ascii_digit) {
                    n2.push(c);
                    y.next();
                }
                let (t1, t2) = (n1.trim_start_matches('0'), n2.trim_start_matches('0'));
                let o = t1.len().cmp(&t2.len()).then_with(|| t1.cmp(t2));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(p), Some(q)) => {
                if p != q {
                    return p.cmp(&q);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Folder groups, the folder itself first; in a group .env, .env.local, the rest, .envrc, the templates last.
pub fn order(a: &Found, b: &Found) -> std::cmp::Ordering {
    if a.folder != b.folder {
        if a.folder.is_empty() != b.folder.is_empty() {
            return if a.folder.is_empty() { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
        }
        return natural_cmp(&a.folder, &b.folder);
    }
    fn rank(f: &Found) -> u8 {
        match f.kind {
            Kind::Template => 4,
            Kind::Envrc => 3,
            Kind::Env => match f.name.to_lowercase().as_str() {
                ".env" => 0,
                ".env.local" => 1,
                _ => 2,
            },
        }
    }
    rank(a).cmp(&rank(b)).then_with(|| natural_cmp(&a.name, &b.name))
}

// MARK: the check every read and write goes through

#[derive(Clone, Debug)]
pub struct Info {
    pub real: String,
    pub size: u64,
    pub mtime: f64,
    pub nlink: u64,
}

/// A path as the API and the page hold it: "/"-separated parts, none empty, `.` or `..`. On Windows also no drive, stream,
/// wildcard or trailing dot or space.
fn rel_parts(rel: &str) -> Option<Vec<&str>> {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\0') {
        return None;
    }
    if cfg!(windows) && (rel.chars().count() > 1024 || rel.chars().any(|c| matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))) {
        return None;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return None;
    }
    if cfg!(windows) && parts.iter().any(|p| p.ends_with('.') || p.ends_with(' ')) {
        return None;
    }
    Some(parts)
}

/// The file `rel` below `root`, if it may be read or written: no `..` or absolute part, no hidden or skipped folder on the way,
/// an env name, and as the file it really is (links followed) a regular file inside `root`, at most 1 MB. The file a link
/// points at must itself have an env name and lie in no hidden or skipped folder.
pub fn check(rel: &str, root: &str) -> Option<Info> {
    check_in(rel, &real(root), None)
}

fn check_in(rel: &str, real_root: &str, shallow: Option<bool>) -> Option<Info> {
    let parts = rel_parts(rel)?;
    kind_of(parts[parts.len() - 1])?;
    let is_shallow = shallow.unwrap_or_else(|| is_shallow(real_root));
    if is_shallow && parts.len() > 1 {
        return None;
    }
    if parts.len() - 1 > MAX_DEPTH {
        return None;
    }
    if parts[..parts.len() - 1].iter().any(|d| hidden_or_skipped(d)) {
        return None;
    }
    let prefix = if Path::new(real_root).parent().is_none() { real_root.to_owned() } else { with_sep(real_root) };
    let joined = format!("{prefix}{}", parts.join(&SEP.to_string()));
    let resolved = real(&joined);
    if !resolved.starts_with(&prefix) {
        return None;
    }
    let inner: Vec<&str> = resolved[prefix.len()..].split(SEP).filter(|s| !s.is_empty()).collect();
    let name = inner.last()?;
    kind_of(name)?;
    if is_shallow && inner.len() > 1 {
        return None;
    }
    if inner[..inner.len() - 1].iter().any(|d| hidden_or_skipped(d)) {
        return None;
    }
    let st = stat_path(&resolved)?;
    if !st.is_file || st.size > MAX_SIZE as u64 {
        return None;
    }
    Some(Info { real: resolved, size: st.size, mtime: st.mtime, nlink: st.nlink })
}

// MARK: read and write

/// How a file begins: no mark, UTF-8's, or (Windows only) UTF-16's with its byte order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Bom {
    #[default]
    None,
    Utf8,
    U16le,
    U16be,
}

/// `ino`: the file's id; `ours`: it is the very file this app last wrote (an atomic write makes a new one each time).
#[derive(Clone)]
pub struct Content {
    pub text: String,
    pub bom: Bom,
    pub mtime: f64,
    pub ino: u64,
    pub ours: bool,
    /// The file's signature when this was read (`signature`).
    pub sig: String,
}

/// What a write left: the file's date, id and signature, asked of the very file that was written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub mtime: f64,
    pub ino: u64,
    pub sig: String,
}

fn wrote() -> &'static parking_lot::Mutex<std::collections::HashMap<String, u64>> {
    static W: OnceLock<parking_lot::Mutex<std::collections::HashMap<String, u64>>> = OnceLock::new();
    W.get_or_init(Default::default)
}

fn note_wrote(real: &str, ino: u64) {
    let mut w = wrote().lock();
    if w.len() > 500 {
        w.clear();
    }
    w.insert(real.to_owned(), ino);
}

pub fn read(rel: &str, root: &str) -> Result<Content, Failure> {
    let info = check(rel, root).ok_or(Failure::NotAllowed)?;
    read_file(&info.real)
}

/// Opens without following a link and without blocking (a FIFO swapped in is refused), looks at what it opened, and reads at
/// most 1 MB and a byte.
fn read_file(real_path: &str) -> Result<Content, Failure> {
    use std::io::Read;
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NONBLOCK | no_links());
    }
    let f = o.open(real_path).map_err(|_| Failure::Failed)?;
    let m = f.metadata().map_err(|_| Failure::Failed)?;
    let st = stat_of(&m, Some(&f));
    if !st.is_file {
        return Err(Failure::NotAllowed);
    }
    if st.size > MAX_SIZE as u64 {
        return Err(Failure::TooBig);
    }
    let mut data = Vec::new();
    f.take(MAX_SIZE as u64 + 1).read_to_end(&mut data).map_err(|_| Failure::Failed)?;
    if data.len() > MAX_SIZE {
        return Err(Failure::TooBig);
    }
    let (text, bom) = decode_bytes(&data)?;
    let ours = st.ino != 0 && wrote().lock().get(real_path) == Some(&st.ino);
    Ok(Content { text, bom, mtime: st.mtime, ino: st.ino, ours, sig: st.sig() })
}

#[cfg(unix)]
fn no_links() -> i32 {
    #[cfg(target_os = "macos")]
    {
        libc::O_NOFOLLOW_ANY
    }
    #[cfg(not(target_os = "macos"))]
    {
        libc::O_NOFOLLOW
    }
}

/// A file's bytes as text: UTF-8 with or without its mark. Windows also takes UTF-16 with a mark (what PowerShell 5.1's `>`
/// writes) and writes it back the way it came; elsewhere that is "not text", as on the Mac.
fn decode_bytes(data: &[u8]) -> Result<(String, Bom), Failure> {
    if cfg!(windows) {
        let le = data.len() >= 2 && data[0] == 0xff && data[1] == 0xfe;
        let be = data.len() >= 2 && data[0] == 0xfe && data[1] == 0xff;
        if le || be {
            // UTF-32 LE starts with the same two bytes and then two NULs: not text for this app.
            if le && data.len() >= 4 && data[2] == 0 && data[3] == 0 {
                return Err(Failure::NotText);
            }
            let body = &data[2..];
            if !body.len().is_multiple_of(2) {
                return Err(Failure::NotText);
            }
            let units: Vec<u16> = body.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
            let text = String::from_utf16(&units).map_err(|_| Failure::NotText)?;
            return Ok((text, if le { Bom::U16le } else { Bom::U16be }));
        }
    }
    if data[..data.len().min(8192)].contains(&0) {
        return Err(Failure::NotText);
    }
    let bom = data.starts_with(&[0xEF, 0xBB, 0xBF]);
    let text = std::str::from_utf8(if bom { &data[3..] } else { data }).map_err(|_| Failure::NotText)?;
    Ok((text.to_owned(), if bom { Bom::Utf8 } else { Bom::None }))
}

fn encode_text(text: &str, bom: Bom) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 3);
    match bom {
        Bom::U16le => {
            out.extend_from_slice(&[0xff, 0xfe]);
            text.encode_utf16().for_each(|u| out.extend_from_slice(&u.to_le_bytes()));
        }
        Bom::U16be => {
            out.extend_from_slice(&[0xfe, 0xff]);
            text.encode_utf16().for_each(|u| out.extend_from_slice(&u.to_be_bytes()));
        }
        Bom::Utf8 => {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(text.as_bytes());
        }
        Bom::None => out.extend_from_slice(text.as_bytes()),
    }
    out
}

/// When the file last changed (seconds); None when it is gone or not allowed any more.
pub fn modified(rel: &str, root: &str) -> Option<f64> {
    check(rel, root).map(|i| i.mtime)
}

/// What tells a file changed (its date, size and id); None when it is gone or not allowed.
pub fn signature(rel: &str, root: &str) -> Option<String> {
    let info = check(rel, root)?;
    Some(stat_path(&info.real)?.sig())
}

/// What to watch to hear of a change to a file: the file it really is (when it is there), and the folders its name and that
/// file are in. A folder that is gone gives way to the nearest one above it that is there.
pub fn watch_paths(rel: &str, root: &str) -> (Option<PathBuf>, Vec<PathBuf>) {
    let Some(parts) = rel_parts(rel) else { return (None, Vec::new()) };
    let named = parts.iter().fold(PathBuf::from(root), |p, s| p.join(s));
    let mut dirs = Vec::new();
    let mut dir = named.parent();
    while let Some(d) = dir {
        if d.is_dir() {
            dirs.push(d.to_path_buf());
            break;
        }
        dir = d.parent();
    }
    let file = check(rel, root).map(|i| PathBuf::from(i.real));
    if let Some(p) = file.as_deref().and_then(Path::parent)
        && !dirs.iter().any(|d| d == p) {
            dirs.push(p.to_path_buf());
        }
    (file, dirs)
}

/// A new, empty env file for sharing: the same name and place checks as `check`; the parent folder must already exist and be
/// no link (a missing folder is never made). Mode 0600, and an existing name is not touched.
pub fn create(rel: &str, root: &str) -> Result<(), Failure> {
    let real_root = real(root);
    let parts = rel_parts(rel).ok_or(Failure::NotAllowed)?;
    if kind_of(parts[parts.len() - 1]) != Some(Kind::Env) {
        return Err(Failure::NotAllowed);
    }
    if is_shallow(&real_root) && parts.len() > 1 {
        return Err(Failure::NotAllowed);
    }
    if parts.len() - 1 > MAX_DEPTH || parts[..parts.len() - 1].iter().any(|d| hidden_or_skipped(d)) {
        return Err(Failure::NotAllowed);
    }
    let prefix = if Path::new(&real_root).parent().is_none() { real_root.clone() } else { with_sep(&real_root) };
    let parent = if parts.len() == 1 { real_root.clone() } else { format!("{prefix}{}", parts[..parts.len() - 1].join(&SEP.to_string())) };
    let m = std::fs::symlink_metadata(&parent).map_err(|_| Failure::Failed)?;
    if !m.is_dir() || real(&parent) != parent {
        return Err(Failure::Failed);
    }
    let file = Path::new(&parent).join(parts[parts.len() - 1]);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    o.open(&file).map_err(|_| Failure::Failed)?;
    #[cfg(windows)]
    {
        let key = file.to_string_lossy().to_lowercase();
        let mut owned = owned().lock();
        if owned.len() > 500 {
            owned.clear();
        }
        owned.insert(key);
        drop(owned);
        owner_only(&file);
    }
    Ok(())
}

/// Whether the API takes this path in a share (its path rule: at most 5 parts, no hidden or skipped folder, an env name that is
/// no template; `.envrc` is not shared).
pub fn can_share(rel: &str) -> bool {
    if rel.chars().count() > 255 {
        return false;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if !(1..=5).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.chars().count() > 100 || p.contains('\\')) {
        return false;
    }
    if kind_of(parts[parts.len() - 1]) != Some(Kind::Env) {
        return false;
    }
    !parts[..parts.len() - 1].iter().any(|d| hidden_or_skipped(d))
}

// MARK: writing

#[cfg(unix)]
mod unix {
    use super::*;
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;

    fn cstr(s: &std::ffi::OsStr) -> Result<CString, Failure> {
        CString::new(s.as_bytes()).map_err(|_| Failure::Failed)
    }

    fn fd_mtime(st: &libc::stat) -> f64 {
        st.st_mtime as f64 + st.st_mtime_nsec as f64 / 1e9
    }

    pub fn write(text: &str, bom: Bom, rel: &str, root: &str, base: Option<f64>) -> Result<Written, Failure> {
        let info = check(rel, root).ok_or(Failure::NotAllowed)?;
        let data = encode_text(text, bom);
        if data.len() > MAX_SIZE {
            return Err(Failure::TooBig);
        }
        let real = Path::new(&info.real);
        let dir = real.parent().ok_or(Failure::Failed)?;
        let name = real.file_name().ok_or(Failure::Failed)?;
        let cdir = cstr(dir.as_os_str())?;
        let cname = cstr(name)?;
        // The folder's own descriptor: a folder swapped for a link meanwhile changes nothing.
        // SAFETY: plain system calls on C strings that live through the call; every descriptor is closed by its owner.
        let dfd = unsafe { libc::open(cdir.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | no_links()) };
        if dfd < 0 {
            return Err(Failure::Failed);
        }
        let dfd = unsafe { OwnedFd::from_raw_fd(dfd) };
        let d = dfd.as_raw_fd();
        let mut now: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstatat(d, cname.as_ptr(), &mut now, libc::AT_SYMLINK_NOFOLLOW) } != 0 || (now.st_mode & libc::S_IFMT) != libc::S_IFREG {
            return Err(Failure::NotAllowed);
        }
        // A hard-linked file is shared with another name: a write would replace this name only and cut the link.
        if now.st_nlink != 1 {
            return Err(Failure::HardLinked);
        }
        if unsafe { libc::faccessat(d, cname.as_ptr(), libc::W_OK, 0) } != 0 {
            return Err(Failure::ReadOnly);
        }
        if let Some(base) = base
            && (fd_mtime(&now) - base).abs() > 0.0005 {
                return Err(Failure::Conflict);
            }
        let tmp_name = format!(".orbiterm-env-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let ctmp = CString::new(tmp_name).map_err(|_| Failure::Failed)?;
        let fd = unsafe { libc::openat(d, ctmp.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o600 as libc::c_uint) };
        if fd < 0 {
            return Err(Failure::Failed);
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut done = false;
        let result = (|| {
            let src = unsafe { libc::openat(d, cname.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
            if src >= 0 {
                #[cfg(target_os = "macos")]
                // SAFETY: both descriptors are open; it copies extended attributes and the access list only.
                unsafe {
                    libc::fcopyfile(src, fd.as_raw_fd(), std::ptr::null_mut(), libc::COPYFILE_XATTR | libc::COPYFILE_ACL);
                }
                unsafe { libc::close(src) };
            }
            let raw = fd.as_raw_fd();
            unsafe { libc::fchown(raw, now.st_uid, now.st_gid) };
            if unsafe { libc::fchmod(raw, now.st_mode & 0o7777) } != 0 {
                return Err(Failure::Failed);
            }
            let mut offset = 0usize;
            while offset < data.len() {
                let n = unsafe { libc::write(raw, data[offset..].as_ptr().cast(), data.len() - offset) };
                if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                if n <= 0 {
                    return Err(Failure::Failed);
                }
                offset += n as usize;
            }
            if unsafe { libc::fsync(raw) } != 0 {
                return Err(Failure::Failed);
            }
            Ok(())
        })();
        // Looked at once more right before the swap: another program may have written the file while the copy was made. This
        // app's own writes (a save, a friend's change) go one at a time here.
        static GATE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
        let _gate = GATE.lock();
        let result = result.and_then(|()| {
            let mut again: libc::stat = unsafe { std::mem::zeroed() };
            if unsafe { libc::fstatat(d, cname.as_ptr(), &mut again, libc::AT_SYMLINK_NOFOLLOW) } != 0
                || again.st_ino != now.st_ino
                || again.st_size != now.st_size
                || fd_mtime(&again) != fd_mtime(&now)
            {
                return Err(Failure::Conflict);
            }
            Ok(())
        });
        let result = result.and_then(|()| {
            if unsafe { libc::renameat(d, ctmp.as_ptr(), d, cname.as_ptr()) } != 0 { Err(Failure::Failed) } else { Ok(()) }
        });
        if result.is_ok() {
            done = true;
        }
        if !done {
            unsafe { libc::unlinkat(d, ctmp.as_ptr(), 0) };
        }
        result?;
        // Asked of the file written here, not of the name: another program may have put its own there already.
        let file = std::fs::File::from(fd);
        let st = file.metadata().map(|m| stat_of(&m, None)).map_err(|_| Failure::Failed)?;
        note_wrote(&info.real, st.ino);
        Ok(Written { mtime: st.mtime, ino: st.ino, sig: st.sig() })
    }
}

#[cfg(windows)]
fn owned() -> &'static parking_lot::Mutex<HashSet<String>> {
    static O: OnceLock<parking_lot::Mutex<HashSet<String>>> = OnceLock::new();
    O.get_or_init(Default::default)
}

/// Windows' 0600: no inherited entries, full control for the account, SYSTEM and Administrators only (well-known SIDs, so any
/// language works). Best effort: a failure never fails the write and never says a path or a value.
#[cfg(windows)]
fn owner_only(file: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static SID: OnceLock<Option<String>> = OnceLock::new();
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let sys = |n: &str| Path::new(&root).join("System32").join(n);
    let sid = SID.get_or_init(|| {
        let out = Command::new(sys("whoami.exe")).args(["/user", "/fo", "csv", "/nh"]).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).into_owned();
        let start = s.find("S-1-5-")?;
        let end = s[start..].find('"').map_or(s.len(), |e| start + e);
        Some(s[start..end].to_owned())
    });
    let Some(sid) = sid else { return false };
    Command::new(sys("icacls.exe"))
        .arg(file)
        .args(["/inheritance:r", "/grant:r", &format!("*{sid}:F"), "*S-1-5-18:F", "*S-1-5-32-544:F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

/// Windows: the new text goes into a new file beside the file, flushed, and Windows' ReplaceFileW puts it in the file's place,
/// keeping the file's access list and attributes (the Mac's fcopyfile). A read-only or hard-linked file is refused, and so is
/// one the account's permissions don't let it change (`Denied`, told apart from a file another program holds: `Busy`).
#[cfg(windows)]
fn write_windows(text: &str, bom: Bom, rel: &str, root: &str, base: Option<f64>) -> Result<Written, Failure> {
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    // The saves go one at a time: the date check and the replace of one can't run between those of another (the Mac's
    // writes all run on its main thread).
    static GATE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _gate = GATE.lock();
    let info = check(rel, root).ok_or(Failure::NotAllowed)?;
    let key = info.real.to_lowercase();
    let data = encode_text(text, bom);
    if data.len() > MAX_SIZE {
        return Err(Failure::TooBig);
    }
    let m = std::fs::symlink_metadata(&info.real).map_err(|_| Failure::NotAllowed)?;
    if !m.is_file() {
        return Err(Failure::NotAllowed);
    }
    // A hard-linked file is shared with another name: a write would replace this name only and cut the link.
    if info.nlink > 1 {
        return Err(Failure::HardLinked);
    }
    if m.permissions().readonly() {
        return Err(Failure::ReadOnly);
    }
    // Opened for writing with every kind of sharing allowed: only the file's permissions can refuse it, or a program holding
    // it without sharing (a sharing violation). Nothing is written here.
    if let Err(e) = std::fs::OpenOptions::new().read(true).write(true).open(&info.real) {
        return Err(match e.raw_os_error() {
            Some(32) => Failure::Busy,
            Some(5) => Failure::Denied,
            _ => Failure::Failed,
        });
    }
    if base.is_some_and(|base| (info.mtime - base).abs() > 0.0005) {
        return Err(Failure::Conflict);
    }
    let real = Path::new(&info.real);
    let tmp = real.with_file_name(format!("{}.orbiterm-{}", real.file_name().unwrap_or_default().to_string_lossy(), &uuid::Uuid::new_v4().simple().to_string()[..8]));
    // A folder on the way swapped for a link or a junction since the check is refused right before the replace.
    let parent = real.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let still = || if self::real(&parent) == parent { Ok(()) } else { Err(Failure::NotAllowed) };
    still()?;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|_| Failure::Failed)?;
    let wrote_ok = f.write_all(&data).and_then(|()| f.sync_all());
    drop(f);
    if wrote_ok.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(Failure::Failed);
    }
    // Looked at once more right before the swap: another program may have written the file while the copy was made.
    let same = || match stat_path(&info.real) {
        Some(s) if s.size == info.size && s.mtime == info.mtime => Ok(()),
        _ => Err(Failure::Conflict),
    };
    if let Err(e) = still().and_then(|()| same()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(std::iter::once(0)).collect() };
    let (to, from) = (wide(real), wide(&tmp));
    // SAFETY: both are NUL-ended wide strings that live through the call; the other arguments are optional and null.
    let ok = unsafe { ReplaceFileW(to.as_ptr(), from.as_ptr(), std::ptr::null(), 0, std::ptr::null(), std::ptr::null()) };
    if ok == 0 {
        let code = std::io::Error::last_os_error().raw_os_error();
        let _ = std::fs::remove_file(&tmp);
        return Err(match code {
            Some(32) => Failure::Busy,
            Some(5) => Failure::Denied,
            _ => Failure::Failed,
        });
    }
    if owned().lock().contains(&key) {
        owner_only(real);
    }
    let Some(st) = stat_path(&info.real) else { return Ok(Written::default()) };
    note_wrote(&info.real, st.ino);
    Ok(Written { mtime: st.mtime, ino: st.ino, sig: st.sig() })
}

/// Writes the file whole and atomically: a new file next to it, the same permissions, owner, attributes and access list,
/// fsynced, then renamed over it. `base` is the mtime the text was read at: a file changed since is a conflict (None forces).
/// A link inside the folder is written through to the file it points at. A read-only file is refused.
pub fn write(text: &str, bom: Bom, rel: &str, root: &str, base: Option<f64>) -> Result<Written, Failure> {
    #[cfg(unix)]
    {
        unix::write(text, bom, rel, root, base)
    }
    #[cfg(windows)]
    {
        write_windows(text, bom, rel, root, base)
    }
}

// MARK: the text as lines

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Blank,
    Comment,
    Pair,
    Other,
}

#[derive(Clone, PartialEq)]
pub struct Line {
    pub id: u64,
    pub kind: LineKind,
    /// The text as it was read: written back as it is while the line isn't changed.
    pub raw: String,
    pub key: String,
    pub value: String,
    /// A `# KEY=value` line is a variable switched off.
    pub enabled: bool,
    pub export: bool,
    pub quote: Option<char>,
    /// What stands between the name and the value (`=`, ` = `, `: `).
    pub sep: String,
    /// What follows the value: a comment on the same line.
    pub trailing: String,
    /// This line's own end of line ("\n" or "\r\n"); "" for a line made here (the file's own is used).
    pub eol: String,
    pub changed: bool,
}

static LINE_IDS: AtomicU64 = AtomicU64::new(1);

impl Line {
    pub fn new(kind: LineKind, raw: &str, eol: &str) -> Line {
        Line {
            id: LINE_IDS.fetch_add(1, Ordering::Relaxed),
            kind,
            raw: raw.to_owned(),
            key: String::new(),
            value: String::new(),
            enabled: true,
            export: false,
            quote: None,
            sep: "=".into(),
            trailing: String::new(),
            eol: eol.to_owned(),
            changed: false,
        }
    }

    /// A variable line made here (written as `KEY=value` in the style the value needs).
    pub fn pair(key: &str) -> Line {
        let mut l = Line::new(LineKind::Pair, "", "");
        l.key = key.to_owned();
        l
    }
}

/// Swift's `CharacterSet.whitespaces`: a tab and the spaces of Unicode (not line ends).
fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

fn trim_blank(s: &str) -> &str {
    s.trim_matches(is_blank)
}

fn is_key(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(f) if f.is_ascii_alphabetic() || f == '_' => {}
        _ => return false,
    }
    it.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

pub fn valid_key(s: &str) -> bool {
    is_key(s)
}

/// Uppercase words that start a comment (`# TODO: ...`), never a switched-off variable.
const COMMENT_TAGS: [&str; 8] = ["TODO", "FIXME", "NOTE", "WARNING", "HACK", "XXX", "BUG", "OPTIMIZE"];

/// The text's lines. A quoted value of a variable may run over several lines: one line here. Every line is looked at once, so
/// the time is that of the text's size.
pub fn parse(text: &str) -> Vec<Line> {
    let mut raws: Vec<&str> = text.split('\n').collect();
    if raws.last() == Some(&"") {
        raws.pop();
    }
    let mut lines = Vec::new();
    let mut i = 0;
    let mut budget = QUOTE_BUDGET;
    let mut unclosed: HashSet<char> = HashSet::new();
    while i < raws.len() {
        let mut raw = raws[i].to_owned();
        i += 1;
        let mut eol = "\n";
        if raw.ends_with('\r') {
            raw.pop();
            eol = "\r\n";
        }
        let trimmed = trim_blank(&raw).to_owned();
        let plain = |r: &str| Line::new(if trimmed.starts_with('#') { LineKind::Comment } else { LineKind::Other }, r, eol);
        if trimmed.is_empty() {
            lines.push(Line::new(LineKind::Blank, &raw, eol));
            continue;
        }
        let mut body: &str = &trimmed;
        let mut enabled = true;
        if let Some(rest) = body.strip_prefix('#') {
            enabled = false;
            body = rest.trim_start_matches([' ', '\t']);
        }
        let mut export = false;
        if let Some(rest) = body.strip_prefix("export ") {
            body = rest.trim_start_matches([' ', '\t']);
            export = true;
        }
        // NAME, blanks, = (or : on a live line), blanks.
        let Some(sep_at) = body.find(['=', ':', ' ', '\t']) else {
            lines.push(plain(&raw));
            continue;
        };
        let name = &body[..sep_at];
        if !is_key(name) {
            lines.push(plain(&raw));
            continue;
        }
        // A commented `# KEY: v` is a switched-off variable only for a name written as env names are (not `# Note: ...`).
        if !enabled && COMMENT_TAGS.contains(&name) {
            lines.push(plain(&raw));
            continue;
        }
        let colon_ok = enabled || name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        let after_name = &body[sep_at..];
        let blanks = after_name.len() - after_name.trim_start_matches([' ', '\t']).len();
        let mut j = sep_at + blanks;
        let sep_char = body[j..].chars().next();
        if !(sep_char == Some('=') || (sep_char == Some(':') && colon_ok)) {
            lines.push(plain(&raw));
            continue;
        }
        j += 1;
        let rest_all = &body[j..];
        let skip = rest_all.len() - rest_all.trim_start_matches([' ', '\t']).len();
        j += skip;
        let sep = body[sep_at..j].to_owned();
        let rest = &body[j..];
        let (mut quote, mut trailing) = (None, String::new());
        let value: String;
        match rest.chars().next() {
            Some(q) if q == '"' || q == '\'' => {
                quote = Some(q);
                let closed = if unclosed.contains(&q) { None } else { quoted(q, &rest[1..], &raws, i, &mut budget, &mut unclosed) };
                let Some((inner, after, used)) = closed else {
                    lines.push(plain(&raw));
                    continue;
                };
                // A commented line is one line: other programs read the lines under it as live ones, so a switched-off quote
                // never takes them in (and never hides live variables under it).
                if !enabled && used > 0 {
                    lines.push(plain(&raw));
                    continue;
                }
                let after_trim = trim_blank(&after);
                if !(after_trim.is_empty() || after_trim.starts_with('#')) {
                    lines.push(plain(&raw));
                    continue;
                }
                for k in 0..used {
                    raw.push('\n');
                    raw.push_str(&raws[i + k].replace('\r', ""));
                }
                i += used;
                value = inner;
                trailing = if after_trim.is_empty() { String::new() } else { format!(" {after_trim}") };
            }
            _ => {
                let mut s = rest;
                // `\s#`: a blank (any Unicode white space) and a hash.
                let mut prev_ws: Option<usize> = None;
                let mut cut: Option<usize> = None;
                for (pos, c) in s.char_indices() {
                    if c == '#'
                        && let Some(p) = prev_ws {
                            cut = Some(p);
                            break;
                        }
                    prev_ws = if c.is_whitespace() { Some(pos) } else { None };
                }
                if let Some(p) = cut {
                    let ws_len = s[p..].chars().next().map_or(1, char::len_utf8);
                    trailing = format!(" {}", &s[p + ws_len..]);
                    s = &s[..p];
                }
                value = trim_blank(s).to_owned();
            }
        }
        let mut l = Line::new(LineKind::Pair, &raw, eol);
        l.key = name.to_owned();
        l.value = value;
        l.enabled = enabled;
        l.export = export;
        l.quote = quote.take();
        l.sep = sep;
        l.trailing = trailing;
        lines.push(l);
    }
    lines
}

/// A quoted value's end: on its first line (`first`, what follows the opening quote) or on a later one (`raws` from `from`),
/// however many, up to 64 KB. The value, what follows the closing quote, and how many more lines it took; None when it
/// doesn't close in time (`unclosed` then remembers a quote that reached the end of the text: no later one can close either).
/// Each character is looked at once; `budget` bounds all the looking in one text.
fn quoted(q: char, first: &str, raws: &[&str], from: usize, budget: &mut i64, unclosed: &mut HashSet<char>) -> Option<(String, String, usize)> {
    let mut value = String::new();
    let mut escaped = false;
    let mut used = 0usize;
    let mut line = first.to_owned();
    loop {
        for (i, c) in line.char_indices() {
            if escaped {
                escaped = false;
            } else if c == '\\' && q == '"' {
                escaped = true;
            } else if c == q {
                value.push_str(&line[..i]);
                return Some((value, line[i + c.len_utf8()..].to_owned(), used));
            }
        }
        *budget -= line.len() as i64 + 1;
        if *budget < 0 {
            unclosed.insert(q);
            return None;
        }
        if from + used >= raws.len() {
            unclosed.insert(q);
            return None;
        }
        value.push_str(&line);
        value.push('\n');
        if value.len() > MAX_VALUE_CHARS {
            return None;
        }
        escaped = false;
        line = raws[from + used].replace('\r', "");
        used += 1;
    }
}

fn secret_like() -> &'static regex::Regex {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"[A-Za-z_][A-Za-z0-9_.-]*\s*[=:]").expect("a fixed pattern"))
}

/// A comment or a plain line that has a NAME followed by = or : in it: may hold a value, so it is masked like one.
pub fn looks_secret(text: &str) -> bool {
    let mut text = text;
    // `# TODO: ...` and its kind only tag a comment.
    let t = text.trim_start_matches(['#', ' ', '\t']);
    if let Some(colon) = t.find(':')
        && COMMENT_TAGS.contains(&&t[..colon]) {
            text = &t[colon + 1..];
        }
    if secret_like().is_match(text) {
        return true;
    }
    // A run of 20 or more characters with no space, letters and digits mixed: a key, a token, a hash.
    text.split([' ', '\t']).any(|w| w.chars().count() >= 20 && w.chars().any(char::is_alphabetic) && w.chars().any(char::is_numeric))
}

/// The line as it is written: as read while unchanged, else `KEY=value` in the style it had.
pub fn serialize(l: &Line) -> String {
    if !(l.changed || (l.kind == LineKind::Pair && l.raw.is_empty())) {
        return l.raw.clone();
    }
    match l.kind {
        LineKind::Pair => {
            let mut q = l.quote;
            let mut v = l.value.clone();
            if q.is_none() && needs_quotes(&v) {
                q = Some('"');
            }
            if q == Some('\'') && v.contains('\'') {
                q = Some('"');
            }
            if q == Some('"') {
                v = escape_quotes(&v);
            }
            let value = match q {
                Some(c) => format!("{c}{v}{c}"),
                None => v,
            };
            let body = format!("{}{}{}{}{}", if l.export { "export " } else { "" }, l.key, l.sep, value, l.trailing);
            if l.enabled { body } else { format!("# {body}") }
        }
        _ => l.raw.clone(),
    }
}

/// A line's value as a program reads it, for syncing: inside double quotes a `\"` is a `"` and a `\\` is a `\`; every other text
/// is as written. (`Line.value` is the raw text between the quotes, kept so a line that isn't changed is written back as it was.)
pub fn canonical(l: &Line) -> String {
    if l.quote != Some('"') || !l.value.contains('\\') {
        return l.value.clone();
    }
    let mut out = String::new();
    let mut escaped = false;
    for c in l.value.chars() {
        if escaped {
            if c != '"' && c != '\\' {
                out.push('\\');
            }
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else {
            out.push(c);
        }
    }
    if escaped {
        out.push('\\');
    }
    out
}

/// Sets a line's value from a canonical one (what `canonical` gives back), in a style that holds the value exactly as a program
/// reads it (dotenv: single quotes are literal; double quotes expand `\n` and `\r` but never unescape `\"` or `\\`, so a `"` or
/// a doubled backslash can't live in them). The line's own style is kept when it holds the value; else plain, then single
/// quotes (a value with a `"` or a `\`), then double quotes. Real line breaks go only inside quotes; a bare CR never goes in.
/// Returns false, and leaves the line as it was, when no style holds the value (`'` and `"` together, a CR ...): the caller
/// raises a band instead of writing something else.
pub fn set_value(l: &mut Line, v: &str, enabled: bool) -> bool {
    let nl = v.contains('\n');
    // A switched-off value is written after `# `, which covers its first line only: a real line break would put the rest on
    // a live line of its own (dotenv reads it as a variable, `source` runs it). Never written; the caller raises a band.
    if !enabled && (nl || v.contains('\r')) {
        return false;
    }
    let dq = v.contains('"');
    let esc_seq = v.contains("\\n") || v.contains("\\r"); // a backslash and an n: a PEM key, a JSON string
    let mut cands: Vec<Option<char>> = vec![l.quote, None];
    if nl {
        cands.extend([Some('\''), Some('"')]);
    } else if esc_seq && !dq {
        cands.extend([Some('"'), Some('\'')]);
    } else if v.contains('\\') || dq {
        cands.extend([Some('\''), Some('"')]);
    } else {
        cands.extend([Some('"'), Some('\'')]);
    }
    // `K= # note` reads the note as the value.
    let noted = v.is_empty() && !l.trailing.is_empty();
    let Some(q) = cands.into_iter().find(|q| holds(*q, v) && !(noted && q.is_none())) else { return false };
    l.quote = q;
    l.value = if q == Some('"') { escape_all(v) } else { v.to_owned() };
    l.enabled = enabled;
    l.changed = true;
    true
}

/// Whether a line written in style `q` is read back as exactly `v`, by this parser and by dotenv.
fn holds(q: Option<char>, v: &str) -> bool {
    // `parse` drops blanks at the end of a quoted value's first line.
    if v.contains('\r') || v.split_once('\n').is_some_and(|(first, _)| first.ends_with(is_blank)) {
        return false;
    }
    let (nl, dq, sq) = (v.contains('\n'), v.contains('"'), v.contains('\''));
    match q {
        None => !nl && !needs_quotes(v),
        // A `\` right before the closing quote reads as an escaped quote to dotenv's pattern.
        Some('\'') => !sq && !v.ends_with('\\'),
        Some('"') => {
            if dq || escape_all(v) != v {
                return false;
            }
            // A real line break and a `\n` sequence both read as a line break: no telling them apart.
            !(nl && (v.contains("\\n") || v.contains("\\r")))
        }
        _ => false,
    }
}

/// A value that can't stand bare after the `=`.
fn needs_quotes(v: &str) -> bool {
    v.chars().any(|c| matches!(c, ' ' | '\t' | '#' | '\'' | '"' | '\n' | '\r')) || v.starts_with('`') || v.starts_with([' ', '\t']) || v.ends_with([' ', '\t'])
}

/// `"` always gets a backslash; a `\` only when it comes before `"`, `\` or the end (any other `\x` already reads as written).
fn escape_all(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, &c) in cs.iter().enumerate() {
        if c == '"' {
            out.push_str("\\\"");
        } else if c == '\\' {
            if i + 1 == cs.len() || cs[i + 1] == '"' || cs[i + 1] == '\\' {
                out.push_str("\\\\");
            } else {
                out.push(c);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A `"` that a backslash doesn't protect gets one.
fn escape_quotes(s: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            out.push(c);
            escaped = false;
            continue;
        }
        if c == '\\' {
            out.push(c);
            escaped = true;
            continue;
        }
        if c == '"' {
            out.push_str("\\\"");
        } else {
            out.push(c);
        }
    }
    out
}

/// The whole text, each line with its own end of line (`crlf`: the one for a line made here) and the final one the file had.
pub fn text_of(lines: &[Line], crlf: bool, final_newline: bool) -> String {
    let mut out = String::new();
    for (n, l) in lines.iter().enumerate() {
        let eol = if l.eol.is_empty() {
            if crlf { "\r\n" } else { "\n" }
        } else {
            l.eol.as_str()
        };
        out.push_str(&serialize(l).replace('\n', eol));
        if n + 1 < lines.len() || final_newline {
            out.push_str(eol);
        }
    }
    out
}

/// A line's text is a secret: Debug shows its kind and name only.
impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Line").field("kind", &self.kind).field("key", &self.key).finish()
    }
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Content").field("bytes", &self.text.len()).finish()
    }
}
