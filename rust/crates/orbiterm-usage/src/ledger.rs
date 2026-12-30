//! The spend ledger: what Claude Code cost (at API list prices, as the rest of the dashboard counts it) by day, project
//! and model, kept by the app. Claude Code deletes transcripts after 30 days (its `cleanupPeriodDays`), so anything older
//! lives only here. The days before today are read from the transcripts once and then frozen: never read again, so a
//! transcript Claude deletes later takes nothing away, and a day it has half deleted isn't counted short. Today comes
//! live from the engine. Kept on this computer only, in the Swift app's own layout (`ledger.json`).

mod summary;

use crate::prices::{self, short_model};
use crate::support::{self, low_priority, parse_iso, seek_time};
use orbiterm_base::folders::{distinct_labels, project_label, tildify};
use crate::transcript::{Lines, lines_with, reply};
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use orbiterm_base::text::fnv;
use orbiterm_base::{i18n, paths};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A model's totals for a day and project; the file's short names are the Swift app's.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Agg {
    #[serde(rename = "c", default)]
    pub cost: f64,
    #[serde(rename = "i", default)]
    pub tok_in: i64,
    #[serde(rename = "o", default)]
    pub tok_out: i64,
    #[serde(rename = "r", default)]
    pub cr: i64,
    #[serde(rename = "w", default)]
    pub cw: i64,
    #[serde(rename = "n", default)]
    pub calls: i64,
}

impl Agg {
    pub fn add_call(&mut self, cost: f64, i: i64, o: i64, r: i64, w: i64) {
        self.cost += cost;
        self.tok_in += i;
        self.tok_out += o;
        self.cr += r;
        self.cw += w;
        self.calls += 1;
    }

    pub fn add(&mut self, o: &Agg) {
        self.cost += o.cost;
        self.tok_in += o.tok_in;
        self.tok_out += o.tok_out;
        self.cr += o.cr;
        self.cw += o.cw;
        self.calls += o.calls;
    }
}

/// Project folder (where the chat started) -> model -> totals.
pub type Day = BTreeMap<String, BTreeMap<String, Agg>>;
/// "2026-11-05" (the local day) -> that day's spend.
pub type Days = BTreeMap<String, Day>;

#[derive(Serialize, Deserialize)]
struct Book {
    version: i64,
    /// The last day read and frozen ("2026-11-05").
    #[serde(rename = "frozenThrough", default, skip_serializing_if = "Option::is_none")]
    frozen_through: Option<String>,
    #[serde(default)]
    days: Days,
}

impl Default for Book {
    fn default() -> Self {
        Book { version: 1, frozen_through: None, days: Days::new() }
    }
}

pub struct Ledger {
    book: Book,
    file: PathBuf,
    /// The day that just ended, from the engine's own counters, until the transcripts are read for it a few minutes later.
    provisional: Days,
    /// The transcripts are being read for the days not frozen yet (the first time: all of them).
    reading: bool,
    /// The book is there and can't be read now: nothing is frozen in this run, a new one would take its place.
    held: bool,
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new()
    }
}

impl Ledger {
    /// The ledger in the app's data folder (`ledger.json`). Before it has one, it goes on from the installed app's: the days
    /// frozen there aren't read again (and Claude has deleted some of their transcripts by now). That file is only read, at
    /// every start until this copy freezes a day of its own.
    pub fn new() -> Self {
        let file = paths::data().join("ledger.json");
        let mut ledger = Self::open(file.clone());
        if !file.exists() && let Some(old) = support::installed_data() {
            ledger = Ledger { file, ..Self::open(old.join("ledger.json")) };
            tracing::info!("ledger: going on from the installed app's, {} days", ledger.book.days.len());
        }
        ledger
    }

    fn open(file: PathBuf) -> Self {
        let bytes = std::fs::read(&file);
        let held = bytes.as_ref().is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound);
        if held {
            tracing::error!("ledger: {} can't be read, no day is frozen until the next start", file.display());
        }
        let book = bytes.ok().and_then(|b| serde_json::from_slice::<Book>(&b).ok()).filter(|b| b.version == 1).unwrap_or_default();
        Ledger { book, file, provisional: Days::new(), reading: false, held }
    }

    /// The transcripts are being read for the days not frozen yet.
    pub fn reading(&self) -> bool {
        self.reading
    }

    // MARK: freezing days

    /// Starts reading the days not frozen yet, up to today's start `day0` (ms): the time span to read from the transcripts
    /// (`scan`), then `freeze` what it found. None when every day before today is frozen, or a reading is under way.
    pub fn begin_reading(&mut self, day0: f64) -> Option<(f64, f64)> {
        if self.reading || self.held {
            return None;
        }
        // The first time, everything the transcripts still have.
        let from = self
            .book
            .frozen_through
            .as_deref()
            .and_then(date_of_key)
            .and_then(|d| d.succ_opt())
            .map_or(0.0, start_of_date);
        if from >= day0 {
            return None;
        }
        self.reading = true;
        Some((from, day0))
    }

    /// The days read for `begin_reading`'s span, frozen: a day frozen already stays as it was.
    pub fn freeze(&mut self, days: Days, to: f64) {
        self.reading = false;
        for (key, day) in days {
            self.book.days.entry(key).or_insert(day);
        }
        let last = key(to - 1.0);
        if self.book.frozen_through.as_deref().unwrap_or("") < last.as_str() {
            self.book.frozen_through = Some(last.clone());
        }
        self.provisional.retain(|k, _| k.as_str() > last.as_str());
        self.save();
    }

    /// The day that just ended, as the engine counted it, shown until the transcripts are read for it.
    pub fn hold_provisional(&mut self, day: &Day, day_start: f64) {
        if day.is_empty() {
            return;
        }
        self.provisional.insert(key(day_start), day.clone());
    }

    fn save(&self) {
        let bytes = match serde_json::to_vec(&self.book) {
            Ok(b) => b,
            Err(e) => return tracing::warn!("ledger: cannot encode: {e}"),
        };
        if let Err(e) = paths::write_private(&self.file, &bytes) {
            tracing::warn!("ledger: cannot save {}: {e}", self.file.display());
        }
    }

    // MARK: reading the transcripts

    /// Spend in [from, to) from every transcript in `projects` changed since `from`, by day, project and model. Each API
    /// reply counts once, however many records or transcripts repeat it (a reply streamed over several records, forks and
    /// resumed chats that copy the history), as the engine counts it. Takes no ledger: call it off the engine's thread, it
    /// returns when the files are read, by a thread that stays behind everything else.
    pub fn scan(projects: &Path, from: f64, to: f64) -> Days {
        std::thread::scope(|s| {
            let read = std::thread::Builder::new().name("spend-ledger".into()).spawn_scoped(s, || {
                low_priority();
                Self::scan_here(projects, from, to)
            });
            match read.map(std::thread::ScopedJoinHandle::join) {
                Ok(Ok(days)) => days,
                // Not an empty result: it would be frozen as days nothing was spent on.
                Ok(Err(panic)) => std::panic::resume_unwind(panic),
                Err(e) => {
                    tracing::warn!("ledger: no thread of its own: {e}");
                    Self::scan_here(projects, from, to)
                }
            }
        })
    }

    fn scan_here(projects: &Path, from: f64, to: f64) -> Days {
        struct File {
            path: PathBuf,
            sid: String,
            agent: bool,
            born: f64,
        }
        let mut files: Vec<File> = Vec::new();
        fn walk(dir: &Path, rel: &[String], from: f64, files: &mut Vec<File>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let n = entry.file_name().to_string_lossy().into_owned();
                let p = entry.path();
                if n.ends_with(".jsonl") {
                    let Ok(meta) = std::fs::metadata(&p) else { continue };
                    let mtime = meta.modified().ok().map_or(0.0, system_ms);
                    if mtime < from - 1000.0 {
                        continue;
                    }
                    let born = meta.created().or_else(|_| meta.modified()).ok().map_or(0.0, system_ms);
                    // <project>/<session>.jsonl, or a subagent's under <project>/<session>/…
                    if rel.len() == 1 {
                        files.push(File { path: p, sid: n.trim_end_matches(".jsonl").to_owned(), agent: false, born });
                    } else if rel.len() >= 2 {
                        files.push(File { path: p, sid: rel[1].clone(), agent: true, born });
                    }
                } else if rel.len() < 6 && n != "memory" && !n.contains('.') && p.is_dir() {
                    let mut next = rel.to_vec();
                    next.push(n);
                    walk(&p, &next, from, files);
                }
            }
        }
        walk(projects, &[], from, &mut files);
        // The chats before their subagents (whose project is their chat's), each oldest first, so copied history is
        // credited where it was made.
        files.sort_by(|a, b| a.agent.cmp(&b.agent).then(a.born.total_cmp(&b.born)));

        let mut days = Days::new();
        // The replies counted, by their ids' hashes.
        let mut seen: HashSet<u64> = HashSet::new();
        let mut cwd_of: HashMap<&str, String> = HashMap::new();
        let mut shorts: HashMap<String, String> = HashMap::new();
        let mut keys = DayKeys::default();
        let mut lines = Lines::default();
        let assistant = memchr::memmem::Finder::new(b"\"type\":\"assistant\"");
        for f in &files {
            let mut cwd: Option<String> = if f.agent { cwd_of.get(f.sid.as_str()).cloned() } else { None };
            for_each_block(&mut lines, &f.path, from, |block| {
                lines_with(block, |b| assistant.find(b), |line| {
                    let Some(rec) = reply(line).filter(|r| r.kind.get() == Some("assistant")) else { return };
                    if cwd.is_none() {
                        cwd = rec.cwd.get().map(str::to_owned);
                    }
                    let ts = parse_iso(rec.timestamp.get());
                    if ts < from || ts >= to || rec.api_error == Some(true) {
                        return;
                    }
                    let Some(m) = &rec.message else { return };
                    let (Some(u), Some(mid), model) = (&m.usage, m.id.get(), m.model.get()) else { return };
                    if model == Some("<synthetic>") || !seen.insert(fnv(mid)) {
                        return;
                    }
                    let name = model.unwrap_or("");
                    if !shorts.contains_key(name) {
                        let short = short_model(model);
                        shorts.insert(name.to_owned(), if short.is_empty() { "?".to_owned() } else { short });
                    }
                    days.entry(keys.key(ts))
                        .or_default()
                        .entry(cwd.clone().unwrap_or_default())
                        .or_default()
                        .entry(shorts[name].clone())
                        .or_default()
                        .add_call(
                            prices::cost(model, &u.spent()),
                            u.input_tokens.0,
                            u.output_tokens.0,
                            u.cache_read_input_tokens.0,
                            u.cache_creation_input_tokens.0,
                        );
                });
            });
            if !f.agent
                && let Some(c) = cwd {
                    cwd_of.insert(&f.sid, c);
                }
        }
        days
    }
}

fn system_ms(t: std::time::SystemTime) -> f64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// A transcript's whole lines, block by block; a big one starts near `from` (found by its timestamps).
fn for_each_block(lines: &mut Lines, path: &Path, from: f64, body: impl FnMut(&[u8])) {
    let Ok(fh) = std::fs::File::open(path) else { return };
    let Ok(size) = fh.metadata().map(|m| m.len()) else { return };
    let start = if from > 0.0 && size > 8 << 20 { seek_time(path, size, from - 10.0 * 60_000.0) } else { 0 };
    lines.read(&fh, start, size, start > 0, body);
}

// MARK: days

/// A timestamp's day key, the last day remembered (records come in order, so it rarely changes).
#[derive(Default)]
pub struct DayKeys {
    lo: f64,
    hi: f64,
    last: String,
}

impl DayKeys {
    pub fn key(&mut self, ms: f64) -> String {
        if ms >= self.lo && ms < self.hi {
            return self.last.clone();
        }
        let date = date_of_ms(ms);
        self.lo = start_of_date(date);
        self.hi = date.succ_opt().map_or(self.lo + 86_400_000.0, start_of_date);
        self.last = key_of_date(date);
        self.last.clone()
    }
}

/// The local date of a time in ms.
pub fn date_of_ms(ms: f64) -> NaiveDate {
    match Local.timestamp_millis_opt(ms.floor() as i64) {
        chrono::LocalResult::Single(d) => d.date_naive(),
        chrono::LocalResult::Ambiguous(d, _) => d.date_naive(),
        chrono::LocalResult::None => chrono::DateTime::from_timestamp_millis(ms as i64).map_or_else(NaiveDate::default, |d| d.date_naive()),
    }
}

/// When a local day starts (ms); a midnight a clock change skipped is the first hour that exists.
pub fn start_of_date(date: NaiveDate) -> f64 {
    for hour in 0..4 {
        let Some(t) = date.and_hms_opt(hour, 0, 0) else { continue };
        if let Some(d) = Local.from_local_datetime(&t).earliest() {
            return d.timestamp_millis() as f64;
        }
    }
    0.0
}

pub fn key_of_date(d: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

/// "2026-11-05", the local day of a time in ms.
pub fn key(ms: f64) -> String {
    key_of_date(date_of_ms(ms))
}

pub fn date_of_key(key: &str) -> Option<NaiveDate> {
    let p: Vec<i32> = key.split('-').filter_map(|s| s.parse().ok()).collect();
    if p.len() != 3 {
        return None;
    }
    NaiveDate::from_ymd_opt(p[0], u32::try_from(p[1]).ok()?, u32::try_from(p[2]).ok()?)
}

/// The git repo a folder is in, by its `.git`; a worktree's is its main repo's (Claude's own worktrees too), a submodule
/// is a project of its own. Not the home folder (a dotfiles repo there would swallow every folder), else the folder itself.
/// No git process: only a few file checks per folder.
pub fn repo_root(cwd: &str) -> String {
    if !Path::new(cwd).is_absolute() {
        return cwd.to_owned();
    }
    let home = paths::home();
    let same = |a: &Path, b: &Path| if cfg!(windows) { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) } else { a == b };
    let mut dir = PathBuf::from(cwd);
    loop {
        if same(&dir, home) || dir.as_os_str().is_empty() || dir.parent().is_none() {
            break;
        }
        let git = dir.join(".git");
        if let Ok(meta) = std::fs::metadata(&git) {
            if meta.is_dir() {
                return dir.to_string_lossy().into_owned();
            }
            // "gitdir: /path/repo/.git/worktrees/name"
            if let Ok(text) = std::fs::read_to_string(&git)
                && let Some(at) = text.find("gitdir: ") {
                    let gitdir = text[at + 8..].trim();
                    let slashed = gitdir.replace('\\', "/");
                    if let Some(w) = slashed.to_ascii_lowercase().find("/.git/worktrees/") {
                        let main = &slashed[..w];
                        return if cfg!(windows) { main.replace('/', "\\") } else { main.to_owned() };
                    }
                }
            return dir.to_string_lossy().into_owned();
        }
        match dir.parent() {
            Some(p) if p != dir => dir = p.to_path_buf(),
            _ => break,
        }
    }
    cwd.to_owned()
}
