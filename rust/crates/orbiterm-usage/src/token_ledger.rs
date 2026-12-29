//! Tokens burned on this computer, for the leaderboard's Tokens view (the API's src/usage.ts): every reply of Claude Code,
//! Codex, Antigravity and Cursor, read from their own records, by local day (the day the API counts active time on),
//! tool, model and effort: new input, output, cache reads, cache writes, the part of the output spent reasoning, and the
//! replies. Each file is read on from where it was left, a few minutes apart; the first time, everything the tools still
//! keep, so the API gets the history once. A reply counts once however many lines or files repeat it (Claude writes one
//! over several lines and copies history into forks and resumed chats); what was counted is kept as 64-bit hashes in a
//! file of its own beside the book.
//!
//! Kept on this computer, like the spend ledger, in the Swift app's own layout. Each day that changed goes to the API
//! whole, and the API keeps the larger of each number, so a day sent again never counts twice.

use crate::cursor_hooks;
use crate::ledger::{self, DayKeys};
use crate::support::{installed_data, int, low_priority, parse_iso, sqlite_uri};
use crate::transcript::{Lines, lines_with, reply};
use memchr::memmem::Finder;
use orbiterm_base::paths;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime};

/// New input (not read from a cache), output (reasoning included), cache reads, cache writes, reasoning, replies.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Counts {
    #[serde(default)]
    pub i: i64,
    #[serde(default)]
    pub o: i64,
    #[serde(default)]
    pub r: i64,
    #[serde(default)]
    pub w: i64,
    #[serde(default)]
    pub t: i64,
    #[serde(default)]
    pub n: i64,
}

impl Counts {
    pub fn is_empty(&self) -> bool {
        self.i == 0 && self.o == 0 && self.r == 0 && self.w == 0
    }

    fn add(&mut self, c: &Counts) {
        self.i += c.i;
        self.o += c.o;
        self.r += c.r;
        self.w += c.w;
        self.t += c.t;
        self.n += c.n;
    }
}

// A 64-bit number the file holds as a number (the Swift app's) or, on Windows, as a decimal string (the Electron app's:
// JavaScript's numbers can't hold it exactly). Read either way, written the way this platform's older app reads it.
fn ser_u64<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
    if cfg!(windows) { s.serialize_str(&v.to_string()) } else { s.serialize_u64(*v) }
}

fn ser_opt_u64<S: Serializer>(v: &Option<u64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(v) => ser_u64(v, s),
        None => s.serialize_none(),
    }
}

fn flex_u64(v: Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn de_u64<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(flex_u64(Value::deserialize(d)?).unwrap_or(0))
}

fn de_opt_u64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(flex_u64(Value::deserialize(d)?))
}

/// How far a file was read (by its inode: a file replaced under the same name is read again from its start), and what
/// reading on needs from before: Claude's last reply (its later lines add what they add to it), Codex's model, effort,
/// session and running total, Antigravity's replies so far.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Mark {
    #[serde(default, serialize_with = "ser_u64", deserialize_with = "de_u64")]
    ino: u64,
    #[serde(default, serialize_with = "ser_u64", deserialize_with = "de_u64")]
    off: u64,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "ser_opt_u64", deserialize_with = "de_opt_u64")]
    last: Option<u64>,
    #[serde(rename = "lastC", default, skip_serializing_if = "Option::is_none")]
    last_c: Option<Counts>,
    #[serde(rename = "lastKey", default, skip_serializing_if = "Option::is_none")]
    last_key: Option<String>,
    #[serde(rename = "lastDay", default, skip_serializing_if = "Option::is_none")]
    last_day: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rec: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    total: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    n: Option<i64>,
    /// The file's size and time when it was last read here: unchanged, it isn't opened.
    #[serde(skip)]
    looked: Option<(u64, SystemTime)>,
}

type DayCounts = BTreeMap<String, BTreeMap<String, Counts>>;

#[derive(Serialize, Deserialize)]
struct Book {
    version: i64,
    /// This book's own id: the API counts one computer's records once even when it shows up under two device rows.
    #[serde(default)]
    source: String,
    /// "2026-11-14" -> "tool|model|effort" -> that day's totals.
    #[serde(default)]
    days: DayCounts,
    #[serde(default)]
    files: BTreeMap<String, Mark>,
    /// Days changed since they last went out.
    #[serde(default)]
    dirty: BTreeSet<String>,
}

/// One row as the API takes it (a whole day of one tool, model and effort).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub day: String,
    pub tool: String,
    pub model: String,
    pub effort: String,
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub reasoning: i64,
    pub calls: i64,
}

/// What goes out in one call: up to a few hundred rows, each a whole day of one tool, model and effort.
pub struct Batch {
    pub source: String,
    pub rows: Vec<Row>,
    days: DayCounts,
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Claude,
    Codex,
    Agy,
    Cursor,
}

struct State {
    book: Book,
    seen: HashSet<u64>,
    unsaved: Vec<u64>,
    /// Antigravity's generations by conversation, for its older lines (read once a pass).
    labels: HashMap<String, Vec<String>>,
    /// When the book was last saved in this pass: a long one keeps what it has read so far.
    saved: Instant,
}

pub struct TokenLedger {
    projects: PathBuf,
    codex: PathBuf,
    agy: PathBuf,
    cursor: PathBuf,
    file: PathBuf,
    seen_file: PathBuf,
    state: parking_lot::Mutex<State>,
    started: AtomicBool,
}

const EVERY: Duration = Duration::from_secs(180);
/// How long a pass goes on before it saves what it has: the first one can take minutes, and the app may quit in it.
const SAVE_EVERY: Duration = Duration::from_secs(20);
/// How long the sender waits for a pass under way: they take some milliseconds, all but the first.
const PATIENCE: Duration = Duration::from_millis(500);
const TOOLS: [&str; 4] = ["claude", "codex", "antigravity", "cursor"];
const EFFORTS: [&str; 7] = ["minimal", "low", "medium", "high", "xhigh", "max", "ultra"];

impl TokenLedger {
    /// The ledger over the tools' own folders, kept in the app's data folder (`tokens.json`, `tokens.seen`). Before it has
    /// one, the installed app's is copied: nothing it counted is read again, and its `source` comes along, by which the API
    /// knows both copies' numbers as one computer's and counts them once. While that can't be done nothing is counted: a book of
    /// its own would tell the API everything a second time.
    pub fn new() -> Arc<Self> {
        let copied = installed_data().map_or(Ok(()), |from| take_over(&from.join("tokens.json"), &paths::data().join("tokens.json")));
        let ledger = Self::with_folders(
            paths::claude().join("projects"),
            paths::codex().to_path_buf(),
            paths::agy().to_path_buf(),
            cursor_hooks::dir(),
            paths::data().join("tokens.json"),
        );
        if let Err(e) = copied {
            tracing::error!("tokens: the installed app's can't be copied, nothing is counted until the next start: {e}");
            ledger.started.store(true, Ordering::SeqCst);
        }
        ledger
    }

    /// `store`: the book's file; the counted replies' hashes are beside it (`.seen`).
    pub fn with_folders(projects: PathBuf, codex: PathBuf, agy: PathBuf, cursor: PathBuf, store: PathBuf) -> Arc<Self> {
        let seen_file = store.with_extension("seen");
        if let Some(dir) = store.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut seen = HashSet::new();
        let mut book = None;
        if let Some(saved) = read_book(&store) {
            if let Ok(data) = std::fs::read(&seen_file) {
                seen.reserve(data.len() / 8);
                for c in data.chunks_exact(8) {
                    seen.insert(u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]));
                }
            }
            book = Some(saved);
        } else {
            // A new book (or one this build can't read) starts over, counted hashes too. The old ones stay aside.
            for f in [&store, &seen_file] {
                if f.exists() {
                    tracing::warn!("tokens: {} can't be read as a book, set aside", f.display());
                    let _ = std::fs::rename(f, format!("{}.broken", f.display()));
                }
            }
        }
        let mut book = book.unwrap_or(Book { version: 1, source: String::new(), days: DayCounts::new(), files: BTreeMap::new(), dirty: BTreeSet::new() });
        if book.source.is_empty() {
            book.source = uuid::Uuid::new_v4().simple().to_string();
        }
        Arc::new(TokenLedger {
            projects,
            codex,
            agy,
            cursor,
            file: store,
            seen_file,
            state: parking_lot::Mutex::new(State { book, seen, unsaved: Vec::new(), labels: HashMap::new(), saved: Instant::now() }),
            started: AtomicBool::new(false),
        })
    }

    /// Reads now, then every three minutes, on a thread of its own that stays behind everything else.
    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = Arc::clone(self);
        let spawned = std::thread::Builder::new().name("token-ledger".into()).spawn(move || {
            low_priority();
            loop {
                me.read();
                std::thread::sleep(EVERY);
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("tokens: cannot start the reader: {e}");
        }
    }

    /// One pass over every file of the four tools, read on; the book saved when anything changed.
    pub fn read(&self) {
        let t0 = Instant::now();
        let mut st = self.state.lock();
        let mut changed = false;
        let mut present: HashSet<String> = HashSet::new();
        let mut keys = DayKeys::default();
        let mut lines = Lines::default();
        st.saved = t0;
        let lists = [
            (Tool::Claude, self.claude_files()),
            (Tool::Codex, self.codex_files()),
            (Tool::Agy, self.agy_files()),
            (Tool::Cursor, self.cursor_files()),
        ];
        for (tool, paths) in lists {
            for p in paths {
                let key = p.to_string_lossy().into_owned();
                present.insert(key.clone());
                if self.pump(&mut st, &p, &key, tool, &mut keys, &mut lines) {
                    changed = true;
                    if st.saved.elapsed() >= SAVE_EVERY {
                        self.save(&mut st);
                        st.saved = Instant::now();
                    }
                }
            }
        }
        // Files their tool deleted: forgotten, so the book doesn't grow with them (what they added stays).
        let gone: Vec<String> = st.book.files.keys().filter(|p| !present.contains(*p)).cloned().collect();
        for p in gone {
            st.book.files.remove(&p);
            changed = true;
        }
        st.labels = HashMap::new();
        if changed {
            self.save(&mut st);
            tracing::info!("tokens read in {:.1}s, {} days to send", t0.elapsed().as_secs_f64(), st.book.dirty.len());
        }
    }

    /// The days that changed since they last went out, newest first, as the API takes them: at most `max` rows. None when
    /// nothing changed, or while the first pass still reads (it takes minutes: they go out with a later call). `from`: the
    /// first day that may go out (after "share my token counts" was off); the days before it are done at once, as if sent,
    /// and never go out.
    pub fn batch(&self, max: usize, from: Option<&str>) -> Option<Batch> {
        let mut st = self.state.try_lock_for(PATIENCE)?;
        // Days before `from` stay on this computer: "share my token counts" was off on them, or on part of them. Done
        // here, as a sent day is, so they never go out, even if they change again.
        if let Some(from) = from {
            let held: Vec<String> = st.book.dirty.iter().filter(|d| d.as_str() < from).cloned().collect();
            if !held.is_empty() {
                for d in &held {
                    st.book.dirty.remove(d);
                }
                self.save(&mut st);
            }
        }
        let mut rows: Vec<Row> = Vec::new();
        let mut days: DayCounts = BTreeMap::new();
        let dirty: Vec<String> = st.book.dirty.iter().rev().cloned().collect();
        for day in dirty {
            let kinds = st.book.days.get(&day).cloned().unwrap_or_default();
            let mut list: Vec<(&String, &Counts)> = kinds.iter().filter(|(_, c)| !c.is_empty()).collect();
            if !rows.is_empty() && rows.len() + list.len() > max {
                break;
            }
            list.sort_by_key(|(_, c)| std::cmp::Reverse(c.i + c.o + c.w));
            for (key, c) in list.iter().take(max) {
                let p: Vec<&str> = key.splitn(3, '|').collect();
                // Only rows the API takes (its usage.ts): a name it wouldn't is left out here, a number past its range
                // kept at its edge.
                if p.len() != 3 || !TOOLS.contains(&p[0]) || !fits(p[1], 48, false) || !fits(p[2], 16, true) {
                    continue;
                }
                let o = clamp(c.o, 1_000_000_000_000);
                rows.push(Row {
                    day: day.clone(),
                    tool: p[0].to_owned(),
                    model: p[1].to_owned(),
                    effort: p[2].to_owned(),
                    input: clamp(c.i, 1_000_000_000_000),
                    output: o,
                    cache_read: clamp(c.r, 1_000_000_000_000),
                    cache_write: clamp(c.w, 1_000_000_000_000),
                    reasoning: clamp(c.t, 1_000_000_000_000).min(o),
                    calls: clamp(c.n, 10_000_000),
                });
            }
            days.insert(day, kinds);
        }
        // Days with nothing to send (all their kinds empty) are done at once.
        if rows.is_empty() {
            if days.is_empty() {
                return None;
            }
            for day in days.keys() {
                st.book.dirty.remove(day);
            }
            self.save(&mut st);
            return None;
        }
        Some(Batch { source: st.book.source.clone(), rows, days })
    }

    /// A batch reached the API: its days are done, unless they changed since.
    pub fn sent(&self, batch: &Batch) {
        let mut st = self.state.lock();
        for (day, kinds) in &batch.days {
            if st.book.days.get(day) == Some(kinds) {
                st.book.dirty.remove(day);
            }
        }
        self.save(&mut st);
    }

    /// The days as counted so far (a probe's and a debugger's look).
    pub fn snapshot(&self) -> BTreeMap<String, BTreeMap<String, Counts>> {
        self.state.lock().book.days.clone()
    }

    /// The local day after today, as the days are keyed ("2026-11-22"): the first one that may go out once "share my token
    /// counts" is turned back on.
    pub fn day_after_today() -> String {
        let today = ledger::date_of_ms(orbiterm_base::now_ms());
        ledger::key_of_date(today.succ_opt().unwrap_or(today))
    }

    // MARK: the files

    fn claude_files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        // <project>/<session>.jsonl, and a subagent's under <project>/<session>/…, as the spend ledger walks them.
        fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for e in entries.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                let p = e.path();
                if n.ends_with(".jsonl") {
                    if depth >= 1 {
                        out.push(p);
                    }
                } else if depth < 6 && n != "memory" && !n.contains('.') && is_dir(&p) {
                    walk(&p, depth + 1, out);
                }
            }
        }
        walk(&self.projects, 0, &mut out);
        out
    }

    fn codex_files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        // Archived chats move to archived_sessions: read there again, every reply already counted.
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for e in entries.flatten() {
                let Ok(t) = e.file_type() else { continue };
                let p = e.path();
                // No links: one could lead the reader round in a circle.
                if t.is_symlink() {
                    continue;
                }
                if t.is_dir() {
                    walk(&p, out);
                } else if e.file_name().to_string_lossy().starts_with("rollout-") && p.extension().is_some_and(|x| x == "jsonl") {
                    out.push(p);
                }
            }
        }
        for sub in ["sessions", "archived_sessions"] {
            walk(&self.codex.join(sub), &mut out);
        }
        out
    }

    /// Cursor keeps no token counts on disk, but its hooks hand every turn's to the app's hook script: the `stop` events
    /// in its event files, from when the hooks were put in.
    fn cursor_files(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(&self.cursor) else { return Vec::new() };
        entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl") && p.is_file()).collect()
    }

    fn agy_files(&self) -> Vec<PathBuf> {
        let brain = self.agy.join("brain");
        let Ok(entries) = std::fs::read_dir(&brain) else { return Vec::new() };
        entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| is_dir(p) && is_dir(&p.join(".system_generated")) && is_dir(&p.join(".system_generated").join("logs")))
            .map(|p| p.join(".system_generated").join("logs").join("transcript.jsonl"))
            .filter(|p| p.exists())
            .collect()
    }

    /// Reads a file on from its mark, whole lines only (a line being written waits for the next pass). True when its mark
    /// moved. A file only, not a link to one.
    fn pump(&self, st: &mut State, path: &Path, key: &str, tool: Tool, keys: &mut DayKeys, lines: &mut Lines) -> bool {
        let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
        if !meta.is_file() {
            return false;
        }
        let size = meta.len();
        let mut looked = meta.modified().ok().map(|t| (size, t));
        let known = st.book.files.get_mut(key);
        if looked.is_some() && known.as_ref().is_some_and(|m| m.looked == looked) {
            return false;
        }
        let Some(ino) = inode(path, &meta) else { return false };
        let mut mark = match known {
            Some(m) if m.ino == ino && size == m.off => {
                m.looked = looked;
                return false;
            }
            Some(m) if m.ino == ino && size > m.off => m.clone(),
            _ => Mark { ino, ..Mark::default() },
        };
        if size > mark.off {
            let Ok(fh) = std::fs::File::open(path) else { return false };
            let had = mark.off;
            mark.off = lines.read(&fh, had, size, false, |block| match tool {
                Tool::Claude => lines_with(block, |b| ASSISTANT.find(b), |line| claude_line(st, line, &mut mark, keys)),
                Tool::Codex => lines_with(block, |b| CODEX_KEYS.find(b).map(|m| m.start()), |line| codex_line(st, line, &mut mark, path, keys)),
                Tool::Agy => lines_with(block, |b| PLANNER.find(b), |line| self.agy_line(st, line, &mut mark, path, keys)),
                Tool::Cursor => lines_with(block, |b| STOP.find(b), |line| cursor_line(st, line, keys)),
            });
            if !lines.whole {
                looked = None;
            }
            // Only a line still being written came since: nothing to save, and nothing to read until it changes again.
            if mark.off == had
                && let Some(m) = st.book.files.get_mut(key).filter(|m| m.ino == ino && m.off == had) {
                    m.looked = looked;
                    return false;
                }
        }
        mark.looked = looked;
        st.book.files.insert(key.to_owned(), mark);
        true
    }

    /// Antigravity: a reply of its planner. Newer lines name the model with its effort ("gemini-4-argon-medium"); older
    /// ones don't, and then it's its conversation's generation of the same number (conversations/<id>.db).
    fn agy_line(&self, st: &mut State, line: &[u8], mark: &mut Mark, path: &Path, keys: &mut DayKeys) {
        let Some(j) = parse(line) else { return };
        if j.get("type").and_then(Value::as_str) != Some("PLANNER_RESPONSE") {
            return;
        }
        let nth = mark.n.unwrap_or(0);
        mark.n = Some(nth + 1);
        let c = Counts { i: int(j.get("input_tokens")), o: int(j.get("output_tokens")), r: int(j.get("cache_read_tokens")), w: 0, t: 0, n: 1 };
        let ts = parse_iso(j.get("created_at").and_then(Value::as_str));
        if c.is_empty() || ts <= 0.0 {
            return;
        }
        // brain/<conversation>/.system_generated/logs/transcript.jsonl
        let full = path.to_string_lossy();
        static BRAIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\\/]brain[\\/]").expect("a fixed pattern"));
        let tail = BRAIN.split(&full).last().unwrap_or("");
        let cid = tail.split(['/', '\\']).next().unwrap_or("").to_owned();
        let h = hash(&format!("a:{cid}:{}", int(j.get("step_index"))));
        if st.seen.contains(&h) {
            return;
        }
        st.remember(h);
        let (mut m, mut e) = (String::new(), String::new());
        if let Some(name) = j.get("model").and_then(Value::as_str).filter(|n| !n.is_empty()) {
            (m, e) = split_effort(name);
        } else {
            if !st.labels.contains_key(&cid) {
                let list = generations(&self.agy.join("conversations").join(format!("{cid}.db")));
                st.labels.insert(cid.clone(), list);
            }
            let list = &st.labels[&cid];
            if let Some(label) = list.get(nth.max(0) as usize).or_else(|| list.last()).filter(|l| !l.is_empty()) {
                (m, e) = from_label(label);
            }
        }
        st.add(&keys.key(ts), &key_name("antigravity", &model(Some(&m)), Some(&e)), &c);
    }

    // MARK: the book

    /// The replies it counted first, then the book: a crash in between leaves the old book, whose marks read those replies
    /// again, and they're skipped as counted (a few left out), never counted twice. When they can't be written, neither is
    /// the book (both are tried again at the next save).
    fn save(&self, st: &mut State) {
        if !st.unsaved.is_empty() {
            let mut bytes = Vec::with_capacity(st.unsaved.len() * 8);
            for h in &st.unsaved {
                bytes.extend_from_slice(&h.to_le_bytes());
            }
            let mut options = std::fs::OpenOptions::new();
            options.create(true).append(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            if let Err(e) = options.open(&self.seen_file).and_then(|mut f| f.write_all(&bytes)) {
                tracing::warn!("tokens: cannot write {}: {e}", self.seen_file.display());
                return;
            }
            st.unsaved.clear();
        }
        match serde_json::to_vec(&st.book) {
            Ok(data) => {
                if let Err(e) = paths::write_private(&self.file, &data) {
                    tracing::warn!("tokens: cannot save {}: {e}", self.file.display());
                }
            }
            Err(e) => tracing::warn!("tokens: cannot encode the book: {e}"),
        }
    }
}

fn read_book(file: &Path) -> Option<Book> {
    book_in(&std::fs::read(file).ok()?)
}

fn book_in(bytes: &[u8]) -> Option<Book> {
    serde_json::from_slice::<Book>(bytes).ok().filter(|b| b.version == 1)
}

/// Copies the installed app's book and hashes (`from`, only read) to `to`, where this copy has none yet. That app writes the
/// hashes first, then the book, so they are read the other way round: a hash whose reply the book doesn't have yet is a few
/// left out, never counted twice. Both are read again when it saved in between. One that isn't a book is none, as in that app.
fn take_over(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        return Ok(());
    }
    let there = |r: std::io::Result<Vec<u8>>| match r {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        r => r,
    };
    for _ in 0..5 {
        let book = there(std::fs::read(from))?;
        if book_in(&book).is_none() {
            return Ok(());
        }
        let seen = there(std::fs::read(from.with_extension("seen")))?;
        if std::fs::read(from)? != book {
            continue;
        }
        paths::write_private(&to.with_extension("seen"), &seen)?;
        paths::write_private(to, &book)?;
        tracing::info!("tokens: going on from the installed app's, {} replies counted", seen.len() / 8);
        return Ok(());
    }
    Err(std::io::ErrorKind::ResourceBusy.into())
}

impl State {
    fn add(&mut self, day: &str, key: &str, c: &Counts) {
        self.book.days.entry(day.to_owned()).or_default().entry(key.to_owned()).or_default().add(c);
        self.book.dirty.insert(day.to_owned());
    }

    fn remember(&mut self, h: u64) {
        self.seen.insert(h);
        self.unsaved.push(h);
    }
}

// MARK: the tools' lines

/// A Claude reply: counted the first time its id comes; a later line of the same reply (the one just counted) adds
/// what it has more of.
fn claude_line(st: &mut State, line: &[u8], mark: &mut Mark, keys: &mut DayKeys) {
    let Some(rec) = reply(line).filter(|r| r.kind.get() == Some("assistant") && r.api_error != Some(true)) else { return };
    let Some(m) = &rec.message else { return };
    let (Some(u), Some(mid)) = (&m.usage, m.id.get()) else { return };
    if m.model.get() == Some("<synthetic>") {
        return;
    }
    let c = Counts {
        i: u.input_tokens.0,
        o: u.output_tokens.0,
        r: u.cache_read_input_tokens.0,
        w: u.cache_creation_input_tokens.0,
        t: u.output_tokens_details.as_ref().map_or(0, |d| d.thinking_tokens.0),
        n: 1,
    };
    let h = hash(&format!("c:{mid}"));
    if mark.last == Some(h)
        && let (Some(had), Some(key), Some(day)) = (mark.last_c.clone(), mark.last_key.clone(), mark.last_day.clone()) {
            let more = Counts {
                i: (c.i - had.i).max(0),
                o: (c.o - had.o).max(0),
                r: (c.r - had.r).max(0),
                w: (c.w - had.w).max(0),
                t: (c.t - had.t).max(0),
                n: 0,
            };
            if more.is_empty() && more.t <= 0 {
                return;
            }
            st.add(&day, &key, &more);
            mark.last_c = Some(Counts { i: c.i.max(had.i), o: c.o.max(had.o), r: c.r.max(had.r), w: c.w.max(had.w), t: c.t.max(had.t), n: 1 });
            return;
        }
    if st.seen.contains(&h) {
        return;
    }
    let ts = parse_iso(rec.timestamp.get());
    if ts <= 0.0 {
        return;
    }
    st.remember(h);
    let day = keys.key(ts);
    let key = key_name("claude", &model(m.model.get()), rec.turn_effort.get().or(rec.effort.get()));
    st.add(&day, &key, &c);
    mark.last = Some(h);
    mark.last_c = Some(c);
    mark.last_key = Some(key);
    mark.last_day = Some(day);
}

/// Codex: each response's own record where its version writes them; before that, its running total's steps.
fn codex_line(st: &mut State, line: &[u8], mark: &mut Mark, path: &Path, keys: &mut DayKeys) {
    let Some(j) = parse(line) else { return };
    let empty = Value::Null;
    let p = j.get("payload").filter(|p| p.is_object()).unwrap_or(&empty);
    let ts = parse_iso(j.get("timestamp").and_then(Value::as_str));
    let mut count = |st: &mut State, mark: &Mark, u: &Value| {
        let cached = int(u.get("cached_input_tokens"));
        let c = Counts {
            i: (int(u.get("input_tokens")) - cached).max(0),
            o: int(u.get("output_tokens")),
            r: cached,
            w: int(u.get("cache_write_input_tokens")),
            t: int(u.get("reasoning_output_tokens")),
            n: 1,
        };
        if ts <= 0.0 || c.is_empty() {
            return;
        }
        st.add(&keys.key(ts), &key_name("codex", &model(mark.model.as_deref()), mark.effort.as_deref()), &c);
    };
    fn s(v: Option<&Value>) -> Option<&str> {
        v.and_then(Value::as_str)
    }
    match (s(j.get("type")), s(p.get("type"))) {
        (Some("session_meta"), _) => {
            if let Some(id) = s(p.get("id")) {
                mark.sid = Some(id.to_owned());
            }
        }
        (Some("turn_context"), _) => {
            if let Some(m) = s(p.get("model")).filter(|m| !m.is_empty()) {
                mark.model = Some(m.to_owned());
            }
            let settings = p.get("collaboration_mode").and_then(|c| c.get("settings"));
            let e = s(p.get("effort")).or_else(|| s(settings.and_then(|x| x.get("reasoning_effort")))).or_else(|| s(p.get("reasoning_effort")));
            if let Some(e) = e {
                mark.effort = Some(e.to_owned());
            }
        }
        (Some("event_msg"), Some("thread_settings_applied")) => {
            let settings = p.get("thread_settings");
            if let Some(m) = s(settings.and_then(|x| x.get("model"))).filter(|m| !m.is_empty()) {
                mark.model = Some(m.to_owned());
            }
            if let Some(e) = s(settings.and_then(|x| x.get("reasoning_effort"))) {
                mark.effort = Some(e.to_owned());
            }
        }
        (Some("token_usage_record"), _) => {
            mark.rec = Some(true);
            let (Some(rid), Some(u)) = (s(p.get("response_id")), p.get("usage").filter(|u| u.is_object())) else { return };
            let h = hash(&format!("x:{rid}"));
            if st.seen.contains(&h) {
                return;
            }
            st.remember(h);
            count(st, mark, u);
        }
        (Some("event_msg"), Some("token_count")) => {
            // A log that has records counts them instead.
            if mark.rec == Some(true) {
                return;
            }
            let Some(info) = p.get("info").filter(|i| i.is_object()) else { return };
            let Some(last) = info.get("last_token_usage").filter(|l| l.is_object()) else { return };
            let totals = info.get("total_token_usage").and_then(Value::as_object);
            let total = totals.map(|t| {
                let mut names: Vec<&String> = t.keys().collect();
                names.sort();
                names.iter().map(|k| format!("{k}={}", int(t.get(*k)))).collect::<Vec<_>>().join(";")
            });
            if total.is_some() && total == mark.total {
                return;
            }
            mark.total = total;
            let sid = mark.sid.clone().unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            let stamp = s(j.get("timestamp")).unwrap_or("");
            let all = int(info.get("total_token_usage").and_then(|t| t.get("total_tokens")));
            let h = hash(&format!("x:{sid}:{stamp}:{all}"));
            if st.seen.contains(&h) {
                return;
            }
            st.remember(h);
            count(st, mark, last);
        }
        _ => {}
    }
}

/// Cursor: a turn's `stop` event, its input (cache writes apart), output and cache reads; once per generation.
fn cursor_line(st: &mut State, line: &[u8], keys: &mut DayKeys) {
    let Some(j) = parse(line) else { return };
    if j.get("e").and_then(Value::as_str) != Some("stop") {
        return;
    }
    let (Some(p), Some(at)) = (j.get("p").filter(|p| p.is_object()), j.get("t").and_then(Value::as_f64).filter(|t| *t > 0.0)) else { return };
    // Its input counts the cache reads and writes too (its own price list takes them off): the rest is what was new.
    let cr = int(p.get("cache_read_tokens"));
    let cw = int(p.get("cache_write_tokens"));
    let c = Counts { i: (int(p.get("input_tokens")) - cr - cw).max(0), o: int(p.get("output_tokens")), r: cr, w: cw, t: 0, n: 1 };
    if c.is_empty() {
        return;
    }
    let id = match p.get("generation_id").and_then(Value::as_str).filter(|g| !g.is_empty()) {
        Some(g) => g.to_owned(),
        None => format!("{}:{}", p.get("conversation_id").and_then(Value::as_str).unwrap_or(""), at as i64),
    };
    let h = hash(&format!("u:{id}"));
    if st.seen.contains(&h) {
        return;
    }
    st.remember(h);
    let m = p.get("model").and_then(Value::as_str);
    let m = if m == Some("default") { Some("auto") } else { m };
    st.add(&keys.key(at), &key_name("cursor", &model(m), None), &c);
}

// What a line that counts has in it: the others aren't parsed.
static ASSISTANT: LazyLock<Finder> = LazyLock::new(|| Finder::new(b"\"type\":\"assistant\""));
static PLANNER: LazyLock<Finder> = LazyLock::new(|| Finder::new(b"\"PLANNER_RESPONSE\""));
static STOP: LazyLock<Finder> = LazyLock::new(|| Finder::new(b"\"e\":\"stop\""));
static CODEX_KEYS: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
    regex::bytes::Regex::new(r#""(?:token_usage_record|token_count|turn_context|thread_settings_applied|session_meta)""#).expect("a fixed pattern")
});

static LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:Gemini|Claude|GPT|Gemma)[A-Za-z0-9 .\-]{0,40}\([A-Za-z ]{2,20}\)").expect("a fixed pattern"));

/// Each generation's model as Antigravity shows it ("Gemini 4 Argon (Medium)"), in order, from the conversation's own
/// database (read as it is on disk: these are the older, finished ones).
pub fn generations(db: &Path) -> Vec<String> {
    if !db.exists() {
        return Vec::new();
    }
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI;
    let Ok(conn) = rusqlite::Connection::open_with_flags(sqlite_uri(db, "immutable=1"), flags) else { return Vec::new() };
    let Ok(mut stmt) = conn.prepare("select data from gen_metadata order by idx") else { return Vec::new() };
    let Ok(rows) = stmt.query_map([], |row| {
        let bytes: Vec<u8> = match row.get_ref(0)? {
            rusqlite::types::ValueRef::Blob(b) => b.to_vec(),
            rusqlite::types::ValueRef::Text(t) => t.to_vec(),
            _ => Vec::new(),
        };
        Ok(bytes)
    }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for bytes in rows.flatten() {
        if bytes.is_empty() {
            out.push(String::new());
            continue;
        }
        // The label is plain ASCII inside the record: other bytes become a character no label has.
        let text: String = bytes.iter().map(|&b| if b < 0x80 { b as char } else { '\u{1}' }).collect();
        out.push(LABEL.find(&text).map_or_else(String::new, |m| m.as_str().to_owned()));
    }
    out
}

// MARK: names

static DATE_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-\d{8}$").expect("a fixed pattern"));
static ODD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9._-]+").expect("a fixed pattern"));
static ODD_LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9.]+").expect("a fixed pattern"));

fn trim_start_odd(s: &str) -> &str {
    s.trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
}

/// A model as the API keeps it: lower case, Claude's without "claude-" and a date ("opus-5-5"), only the characters it
/// takes.
pub fn model(s: Option<&str>) -> String {
    let lower = s.unwrap_or("").to_lowercase();
    let m = lower.trim_matches(|c: char| c.is_whitespace() && (c == ' ' || c == '\t' || c == '\u{a0}'));
    let m = m.strip_prefix("claude-").unwrap_or(m);
    let m = DATE_TAIL.replace(m, "");
    let m = ODD.replace_all(&m, "-");
    let m = trim_start_odd(&m);
    let m: String = m.chars().take(48).collect();
    if m.is_empty() { "unknown".into() } else { m }
}

pub fn effort(s: Option<&str>) -> String {
    let e = ODD.replace_all(&s.unwrap_or("").to_lowercase(), "-").into_owned();
    trim_start_odd(&e).chars().take(16).collect()
}

fn key_name(tool: &str, model: &str, effort_name: Option<&str>) -> String {
    format!("{tool}|{model}|{}", effort(effort_name))
}

/// "gemini-4-argon-medium" -> ("gemini-4-argon", "medium"); a name without an effort at its end stays whole.
pub fn split_effort(s: &str) -> (String, String) {
    let m = model(Some(s));
    match m.rfind('-') {
        Some(dash) if EFFORTS.contains(&&m[dash + 1..]) => (m[..dash].to_owned(), m[dash + 1..].to_owned()),
        _ => (m, String::new()),
    }
}

/// "Gemini 4 Argon (Medium)" -> ("gemini-4-argon", "medium"); "Claude Opus 5.5 (High)" -> ("opus-5-5", "high"), as Claude
/// names its models.
pub fn from_label(label: &str) -> (String, String) {
    let (mut name, mut effort) = (label, String::new());
    if let (Some(open), Some(close)) = (label.rfind('('), label.rfind(')'))
        && open < close {
            name = &label[..open];
            effort = label[open + 1..close].trim().to_lowercase();
        }
    let lower = name.to_lowercase();
    let mut m = ODD_LABEL.replace_all(&lower, "-").trim_matches('-').to_owned();
    if let Some(rest) = m.strip_prefix("claude-") {
        m = rest.replace('.', "-");
    }
    let known = EFFORTS.contains(&effort.as_str());
    (m, if known { effort } else { String::new() })
}

/// FNV-1a: the same on every run.
pub fn hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// A name as the API keeps one: lower-case letters, digits, ".", "_" and "-", a letter or digit first, `max` long at most.
fn fits(s: &str, max: usize, empty: bool) -> bool {
    let b = s.as_bytes();
    let Some(&f) = b.first() else { return empty };
    let alnum = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    b.len() <= max && alnum(f) && b.iter().all(|&c| alnum(c) || c == b'.' || c == b'_' || c == b'-')
}

/// A count within what the API takes.
fn clamp(n: i64, top: i64) -> i64 {
    n.clamp(0, top)
}

fn parse(line: &[u8]) -> Option<Value> {
    serde_json::from_slice(line).ok().filter(Value::is_object)
}

/// A folder itself, not a link to one: inside the tools' folders the reader follows no links (one could lead it over the
/// whole disk, or round in a circle). The tools' own folders may be links (a moved ~/.claude).
fn is_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

#[cfg(unix)]
fn inode(_path: &Path, meta: &std::fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.ino())
}

/// The file's index, as the Electron app's `ino` is.
#[cfg(windows)]
fn inode(path: &Path, _meta: &std::fs::Metadata) -> Option<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let f = std::fs::File::open(path).ok()?;
    // SAFETY: the handle is the open file's own, and the structure is plain numbers a call fills.
    let info = unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) == 0 {
            return None;
        }
        info
    };
    Some((u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
}
