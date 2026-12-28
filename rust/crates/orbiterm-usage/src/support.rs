//! What the ledgers share with the engine's Support.swift: list prices, model names, ISO times, project labels.

use orbiterm_base::paths;
use crate::transcript::Usage;
use regex::bytes::Regex as BytesRegex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// List price, $ per million tokens. Cache writes bill 1.25x input (5m TTL) or 2x input (1h TTL); cache reads bill `cr`.
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cr: f64,
    /// The model's context window in tokens (0: unknown).
    pub ctx: f64,
    /// Past this many tokens in one request the `long_*` prices apply.
    pub long_at: Option<i64>,
    pub long_in: f64,
    pub long_out: f64,
    pub long_cr: f64,
}

const fn price(input: f64, output: f64, cr: f64, ctx: f64) -> Price {
    Price { input, output, cr, ctx, long_at: None, long_in: 0.0, long_out: 0.0, long_cr: 0.0 }
}

/// In order: the first whose name the model starts with wins, so a longer name goes before its shorter one.
static PRICES: [(&str, Price); 11] = [
    ("claude-fable-5-1", price(10.0, 50.0, 0.25, 1e6)),
    ("claude-mythos-5-1", price(10.0, 50.0, 0.25, 1e6)),
    ("claude-fable-5", price(10.0, 50.0, 1.0, 1e6)),
    ("claude-mythos-5", price(10.0, 50.0, 1.0, 1e6)),
    ("claude-opus-5-5", price(4.0, 20.0, 0.2, 1e6)),
    ("claude-opus-5", price(5.0, 25.0, 0.5, 1e6)),
    ("claude-opus-4", price(5.0, 25.0, 0.5, 1e6)),
    ("claude-sonnet-5", price(2.0, 10.0, 0.2, 1e6)),
    ("claude-sonnet-4", price(3.0, 15.0, 0.3, 1e6)),
    ("claude-haiku-5-5", Price { long_at: Some(100_000), long_in: 0.5, long_out: 2.5, long_cr: 0.05, ..price(0.1, 0.5, 0.01, 0.0) }),
    ("claude-haiku-4-5", price(1.0, 5.0, 0.1, 2e5)),
];

pub fn price_for(model: Option<&str>) -> Option<&'static Price> {
    let model = model.filter(|m| !m.is_empty())?;
    PRICES.iter().find(|(name, _)| model.starts_with(name)).map(|(_, p)| p)
}

/// A JSON number as an integer, 0 for anything else (a bool is 1 or 0, as Foundation's numbers are).
pub fn int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_u64().map(|u| u.min(i64::MAX as u64) as i64)).unwrap_or_else(|| n.as_f64().map_or(0, |f| f as i64)),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => 0,
    }
}

/// What a reply cost at list price, from its `usage` object.
pub fn cost_of(model: Option<&str>, usage: &Value) -> f64 {
    cost_of_usage(model, &Usage::from_value(usage))
}

pub fn cost_of_usage(model: Option<&str>, usage: &Usage) -> f64 {
    let Some(p) = price_for(model) else { return 0.0 };
    let inp = usage.input_tokens.0 as f64;
    let out = usage.output_tokens.0 as f64;
    let cr = usage.cache_read_input_tokens.0 as f64;
    let cw = usage.cache_creation_input_tokens.0 as f64;
    let w1h = usage.cache_creation.as_ref().map_or(0, |c| c.ephemeral_1h_input_tokens.0) as f64;
    let w5m = (cw - w1h).max(0.0);
    let (mut pin, mut pout, mut pcr) = (p.input, p.output, p.cr);
    if let Some(at) = p.long_at
        && inp + cr + cw > at as f64 {
            (pin, pout, pcr) = (p.long_in, p.long_out, p.long_cr);
        }
    let speed = if usage.speed.get() == Some("fast") { 2.0 } else { 1.0 };
    speed * (inp * pin + out * pout + cr * pcr + w5m * pin * 1.25 + w1h * pin * 2.0) / 1e6
}

/// What the cache reads saved against the input price.
pub fn saved_of(model: Option<&str>, usage: &Value) -> f64 {
    let Some(p) = price_for(model) else { return 0.0 };
    int(usage.get("cache_read_input_tokens")) as f64 * (p.input - p.cr) / 1e6
}

static DATE_TAIL: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"-\d{8}$").expect("a fixed pattern"));
static NAME_TWO: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^([a-z]+)-(\d+)-(\d+)$").expect("a fixed pattern"));
static NAME_ONE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^([a-z]+)-(\d+)$").expect("a fixed pattern"));

/// "claude-opus-5-5-20260101" -> "opus 5.5"; "claude-fable-5" -> "fable 5".
pub fn short_model(model: Option<&str>) -> String {
    let Some(m) = model.filter(|m| !m.is_empty()) else { return String::new() };
    let s = m.strip_prefix("claude-").unwrap_or(m);
    let s = DATE_TAIL.replace(s, "");
    let s = NAME_TWO.replace(&s, "$1 $2.$3");
    NAME_ONE.replace(&s, "$1 $2").into_owned()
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

static TIMESTAMP: LazyLock<BytesRegex> =
    LazyLock::new(|| BytesRegex::new(r#""timestamp":"(\d{4}-\d\d-\d\dT[^"]+)""#).expect("a fixed pattern"));

/// Binary search for the byte offset where records reach `since` (ms), so huge transcripts load fast.
pub fn seek_time(path: &Path, size: u64, since: f64) -> u64 {
    let Ok(file) = std::fs::File::open(path) else { return 0 };
    let mut data = Vec::new();
    let mut probe = |pos: u64| -> Option<f64> {
        (&file).seek(SeekFrom::Start(pos)).ok()?;
        data.clear();
        // Up to the first line break and a little past it: rarely more than the first piece, never more than 2 MB.
        let mut nl = None;
        while data.len() < 2 << 20 {
            let had = data.len();
            let want = (256u64 << 10).min(size.saturating_sub(pos + had as u64));
            if want == 0 || (&file).take(want).read_to_end(&mut data).ok()? == 0 {
                break;
            }
            nl = nl.or_else(|| memchr::memchr(b'\n', &data[had..]).map(|p| had + p));
            if nl.is_some_and(|nl| data.len() - nl > 256 << 10) {
                break;
            }
        }
        let nl = nl?;
        let rest = &data[nl + 1..];
        let rest = &rest[..rest.len().min(256 << 10)];
        let m = TIMESTAMP.captures(rest)?;
        Some(parse_iso(std::str::from_utf8(m.get(1)?.as_bytes()).ok()))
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

const SEP: &str = if cfg!(windows) { "\\" } else { "/" };

/// `~/x` for a path under the home folder (Windows' paths take any case).
pub fn tildify(p: &str) -> String {
    if p.is_empty() {
        return String::new();
    }
    let home = paths::home().to_string_lossy().into_owned();
    let same = if cfg!(windows) { p.get(..home.len()).is_some_and(|h| h.eq_ignore_ascii_case(&home)) } else { p.starts_with(&home) };
    if !home.is_empty() && same { format!("~{}", &p[home.len()..]) } else { p.to_owned() }
}

fn parts_of(cwd: &str) -> Vec<String> {
    tildify(cwd).split(['/', '\\']).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// The last two parts of a folder's path ("orbiterm/mac").
pub fn project_label(cwd: &str) -> String {
    let parts = parts_of(cwd);
    parts[parts.len().saturating_sub(2)..].join(SEP)
}

/// The shortest end of each path that tells them apart, at least `least` parts ("05_AI" twice becomes
/// "0019_F1Reels/…/05_AI" and "0020_SecondReels/…/05_AI").
pub fn distinct_labels(cwds: &[String], least: usize) -> HashMap<String, String> {
    let parts: HashMap<&str, Vec<String>> = cwds.iter().map(|c| (c.as_str(), parts_of(c))).collect();
    let mut out = HashMap::new();
    let mut pending: HashSet<&str> = cwds.iter().map(String::as_str).collect();
    let mut k = least.max(1);
    while !pending.is_empty() {
        let mut seen: HashMap<String, Vec<&str>> = HashMap::new();
        for cwd in &pending {
            let p = &parts[cwd];
            let tail = &p[p.len().saturating_sub(k)..];
            let label = if tail.len() <= 2 { tail.join(SEP) } else { format!("{}{SEP}…{SEP}{}", tail[0], tail[tail.len() - 1]) };
            seen.entry(label).or_default().push(cwd);
        }
        for (label, owners) in seen {
            if owners.len() == 1 || owners.iter().all(|o| parts[o].len() <= k) {
                for cwd in &owners {
                    out.insert((*cwd).to_owned(), if owners.len() == 1 { label.clone() } else { tildify(cwd) });
                    pending.remove(cwd);
                }
            }
        }
        k += 1;
    }
    out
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

/// A file's modification time in ms.
pub fn mtime_ms(path: &Path) -> Option<f64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64() * 1000.0)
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

/// A program that runs with no window of its own, on Windows (a no-op elsewhere).
pub fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

// MARK: child programs

/// What a short-lived program printed, or None when it didn't start, failed to finish within `limit` or its output isn't
/// text. It is ended (and waited for) when the time is up.
pub fn run_for_output(mut cmd: std::process::Command, limit: std::time::Duration) -> Option<(std::process::ExitStatus, Vec<u8>)> {
    use std::process::Stdio;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    hidden(&mut cmd);
    let started = std::time::Instant::now();
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut data = Vec::new();
        let _ = out.by_ref().take(8 << 20).read_to_end(&mut data);
        let _ = tx.send(data);
    });
    match rx.recv_timeout(limit) {
        Ok(data) => {
            // Its output ended; it may still take a moment to go, or never go.
            let ends = started + limit;
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => return Some((status, data)),
                    Ok(None) if std::time::Instant::now() < ends => std::thread::sleep(std::time::Duration::from_millis(10)),
                    _ => break,
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            None
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

/// The first of `names` found in the PATH's folders (and `extra` first).
pub fn find_program(names: &[&str], extra: &[PathBuf]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = extra.to_vec();
    folders.extend(std::env::split_paths(&path));
    for folder in folders {
        for name in names {
            let candidate = folder.join(name);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Whitespace folded to single spaces; longer text ends in "…" (counted in characters).
pub fn clip(s: &str, n: usize) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n { format!("{}…", t.chars().take(n.saturating_sub(1)).collect::<String>()) } else { t }
}

/// A word for `sh`: in single quotes, a quote in it closed and escaped.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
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
