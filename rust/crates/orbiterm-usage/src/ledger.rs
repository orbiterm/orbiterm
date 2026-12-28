//! The spend ledger: what Claude Code cost (at API list prices, as the rest of the dashboard counts it) by day, project
//! and model, kept by the app. Claude Code deletes transcripts after 30 days (its `cleanupPeriodDays`), so anything older
//! lives only here. The days before today are read from the transcripts once and then frozen: never read again, so a
//! transcript Claude deletes later takes nothing away, and a day it has half deleted isn't counted short. Today comes
//! live from the engine. Kept on this computer only, in the Swift app's own layout (`ledger.json`).

use crate::support::{self, cost_of, int, parse_iso, seek_time, short_model, tildify, without_images};
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use orbiterm_base::{i18n, paths};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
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
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new()
    }
}

impl Ledger {
    /// The ledger in the app's data folder (`ledger.json`).
    pub fn new() -> Self {
        Self::open(paths::data().join("ledger.json"))
    }

    pub fn open(file: PathBuf) -> Self {
        let book = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Book>(&bytes).ok())
            .filter(|b| b.version == 1)
            .unwrap_or_default();
        Ledger { book, file, provisional: Days::new(), reading: false }
    }

    /// The transcripts are being read for the days not frozen yet.
    pub fn reading(&self) -> bool {
        self.reading
    }

    // MARK: freezing days

    /// Starts reading the days not frozen yet, up to today's start `day0` (ms): the time span to read from the transcripts
    /// (`scan`), then `freeze` what it found. None when every day before today is frozen, or a reading is under way.
    pub fn begin_reading(&mut self, day0: f64) -> Option<(f64, f64)> {
        if self.reading {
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
    /// resumed chats that copy the history), as the engine counts it. Takes no ledger: it runs on a thread of its own.
    pub fn scan(projects: &Path, from: f64, to: f64) -> Days {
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
        let mut seen: HashSet<String> = HashSet::new();
        let mut cwd_of: HashMap<String, String> = HashMap::new();
        let mut keys = DayKeys::default();
        const ASSISTANT: &[u8] = b"\"type\":\"assistant\"";
        for f in &files {
            let mut cwd: Option<String> = if f.agent { cwd_of.get(&f.sid).cloned() } else { None };
            for_each_line(&f.path, from, |line| {
                if !contains(line, ASSISTANT) {
                    return;
                }
                let Ok(rec) = serde_json::from_slice::<Value>(&without_images(line)) else { return };
                if rec.get("type").and_then(Value::as_str) != Some("assistant") {
                    return;
                }
                if cwd.is_none() {
                    cwd = rec.get("cwd").and_then(Value::as_str).map(str::to_owned);
                }
                let ts = parse_iso(rec.get("timestamp").and_then(Value::as_str));
                if ts < from || ts >= to || rec.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) {
                    return;
                }
                let Some(m) = rec.get("message") else { return };
                let (Some(u), Some(mid)) = (m.get("usage").filter(|u| u.is_object()), m.get("id").and_then(Value::as_str)) else { return };
                let model = m.get("model").and_then(Value::as_str);
                if model == Some("<synthetic>") || !seen.insert(mid.to_owned()) {
                    return;
                }
                let short = short_model(model);
                let mk = if short.is_empty() { "?".to_owned() } else { short };
                days.entry(keys.key(ts))
                    .or_default()
                    .entry(cwd.clone().unwrap_or_default())
                    .or_default()
                    .entry(mk)
                    .or_default()
                    .add_call(
                        cost_of(model, u),
                        int(u.get("input_tokens")),
                        int(u.get("output_tokens")),
                        int(u.get("cache_read_input_tokens")),
                        int(u.get("cache_creation_input_tokens")),
                    );
            });
            if !f.agent
                && let Some(c) = &cwd {
                    cwd_of.insert(f.sid.clone(), c.clone());
                }
        }
        days
    }

    // MARK: the dashboard's question

    /// The spend panel's history (web/app.js): the last 7 or 30 days, 12 weeks or 12 months up to today (today's figures
    /// live, `today`), by project: a project is a git repo (a chat in one of its folders or worktrees counts there), else
    /// the folder. The `top` projects that cost most, the rest as one. `range`: "7d", "30d", "12w" or "12m".
    pub fn summary(&self, range: &str, day0: f64, today: &Day, top: usize) -> Value {
        #[derive(Clone, Copy, PartialEq)]
        enum Unit {
            Day,
            Week,
            Month,
        }
        let (unit, count) = match range {
            "7d" => (Unit::Day, 7),
            "12w" => (Unit::Week, 12),
            "12m" => (Unit::Month, 12),
            _ => (Unit::Day, 30),
        };
        let today_date = date_of_ms(day0);
        let current = match unit {
            Unit::Day => today_date,
            Unit::Week => today_date - Duration::days(i64::from(today_date.weekday().num_days_from_monday())),
            Unit::Month => today_date.with_day(1).unwrap_or(today_date),
        };
        let back = |k: i32| -> NaiveDate {
            match unit {
                Unit::Day => current - Duration::days(i64::from(k)),
                Unit::Week => current - Duration::days(7 * i64::from(k)),
                Unit::Month => {
                    let months = current.year() * 12 + current.month0() as i32 - k;
                    NaiveDate::from_ymd_opt(months.div_euclid(12), months.rem_euclid(12) as u32 + 1, 1).unwrap_or(current)
                }
            }
        };
        let starts: Vec<NaiveDate> = (0..count).rev().map(back).collect();
        let Some(&first) = starts.first() else { return json!({}) };
        let today_key = key_of_date(today_date);

        // Today's figures are the live ones; a day the transcripts haven't been read for yet is the engine's own count.
        let day_of = |k: &str| -> Option<&Day> {
            if k == today_key {
                Some(today)
            } else {
                self.book.days.get(k).or_else(|| self.provisional.get(k))
            }
        };

        struct Project {
            cost: f64,
            by_model: HashMap<String, f64>,
            series: Vec<f64>,
        }
        let mut projects: HashMap<String, Project> = HashMap::new();
        let mut by_model: HashMap<String, Agg> = HashMap::new();
        let mut totals = vec![0.0; starts.len()];
        let mut roots: HashMap<String, String> = HashMap::new();
        let (mut day, mut b) = (first, 0usize);
        while day <= today_date {
            while b + 1 < starts.len() && day >= starts[b + 1] {
                b += 1;
            }
            if let Some(models_by_cwd) = day_of(&key_of_date(day)) {
                for (cwd, models) in models_by_cwd {
                    let root = roots.entry(cwd.clone()).or_insert_with(|| repo_root(cwd)).clone();
                    let p = projects.entry(root).or_insert_with(|| Project { cost: 0.0, by_model: HashMap::new(), series: vec![0.0; starts.len()] });
                    for (model, a) in models {
                        p.cost += a.cost;
                        *p.by_model.entry(model.clone()).or_default() += a.cost;
                        by_model.entry(model.clone()).or_default().add(a);
                        p.series[b] += a.cost;
                        totals[b] += a.cost;
                    }
                }
            }
            let Some(next) = day.succ_opt() else { break };
            day = next;
        }

        let total: f64 = totals.iter().sum();
        let mut ranked: Vec<(String, Project)> = projects.into_iter().filter(|(_, p)| p.cost > 0.0).collect();
        ranked.sort_by(|a, b| b.1.cost.total_cmp(&a.1.cost));
        let mut rest: Option<Project> = None;
        if ranked.len() > top + 1 {
            let mut other = Project { cost: 0.0, by_model: HashMap::new(), series: vec![0.0; starts.len()] };
            for (_, p) in &ranked[top..] {
                other.cost += p.cost;
                for (i, v) in p.series.iter().enumerate() {
                    other.series[i] += v;
                }
            }
            rest = Some(other);
            ranked.truncate(top);
        }
        let named: Vec<String> = ranked.iter().map(|(k, _)| k.clone()).filter(|k| !k.is_empty()).collect();
        let names = support::distinct_labels(&named, 1);
        let round = |v: f64| (v * 10_000.0).round() / 10_000.0;
        let share = |c: f64| if total > 0.0 { c / total } else { 0.0 };
        let mut list: Vec<Value> = ranked
            .iter()
            .map(|(root, p)| {
                let label = if root.is_empty() {
                    i18n::t("engine.ledger.unknownFolder")
                } else {
                    names.get(root).cloned().unwrap_or_else(|| support::project_label(root))
                };
                let model = p
                    .by_model
                    .iter()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(m, _)| m.clone())
                    .unwrap_or_default();
                json!({
                    "id": root, "label": label, "path": tildify(root), "cost": round(p.cost), "share": share(p.cost),
                    "model": model, "series": p.series.iter().map(|v| round(*v)).collect::<Vec<_>>(),
                })
            })
            .collect();
        if let Some(rest) = rest {
            list.push(json!({
                "id": "*", "label": i18n::t("engine.ledger.other"), "path": "", "cost": round(rest.cost), "share": share(rest.cost),
                "model": "", "series": rest.series.iter().map(|v| round(*v)).collect::<Vec<_>>(),
            }));
        }
        // Every model's total over the span, the costliest first (one without a list price costs 0 and says so).
        let mut model_totals: Vec<(&String, &Agg)> = by_model.iter().filter(|(_, a)| a.calls > 0).collect();
        model_totals.sort_by(|(_, x), (_, y)| if x.cost != y.cost { y.cost.total_cmp(&x.cost) } else { y.calls.cmp(&x.calls) });
        let models: Vec<Value> = model_totals
            .iter()
            .map(|(model, a)| json!({"model": model, "cost": round(a.cost), "share": share(a.cost), "calls": a.calls, "out": a.tok_out}))
            .collect();
        let spent = |d: &Day| d.values().any(|ms| ms.values().any(|a| a.cost > 0.0));
        let since = self
            .book
            .days
            .iter()
            .chain(self.provisional.iter().filter(|(k, _)| !self.book.days.contains_key(*k)))
            .filter(|(k, d)| k.as_str() != today_key && spent(d))
            .map(|(k, _)| k.clone())
            .chain(spent(today).then(|| today_key.clone()))
            .min();
        json!({
            "range": range,
            "unit": match unit { Unit::Day => "day", Unit::Month => "month", Unit::Week => "week" },
            "starts": starts.iter().map(|d| key_of_date(*d)).collect::<Vec<_>>(),
            "totals": totals.iter().map(|v| round(*v)).collect::<Vec<_>>(),
            "total": round(total),
            "projects": list, "models": models, "since": since, "reading": self.reading,
        })
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn system_ms(t: std::time::SystemTime) -> f64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Each line of a transcript, without copying it; a big one starts near `from` (found by its timestamps).
fn for_each_line(path: &Path, from: f64, mut body: impl FnMut(&[u8])) {
    let Ok(mut fh) = std::fs::File::open(path) else { return };
    let Ok(size) = fh.metadata().map(|m| m.len()) else { return };
    let mut pos = 0u64;
    let mut skip_line = false;
    if from > 0.0 && size > 8 << 20 {
        pos = seek_time(path, size, from - 10.0 * 60_000.0);
        skip_line = pos > 0;
    }
    if fh.seek(SeekFrom::Start(pos)).is_err() {
        return;
    }
    let mut rest: Vec<u8> = Vec::new();
    while pos < size {
        let mut chunk = Vec::new();
        match (&mut fh).take((4u64 << 20).min(size - pos)).read_to_end(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => pos += n as u64,
        }
        let mut data = std::mem::take(&mut rest);
        data.extend_from_slice(&chunk);
        let mut start = 0;
        if skip_line {
            let Some(nl) = data.iter().position(|&b| b == b'\n') else { continue };
            start = nl + 1;
            skip_line = false;
        }
        let Some(last) = data.iter().rposition(|&b| b == b'\n') else {
            rest = data.split_off(start);
            continue;
        };
        if last >= start {
            for line in data[start..last].split(|&b| b == b'\n') {
                if !line.is_empty() {
                    body(line);
                }
            }
        }
        rest = data.split_off(last + 1);
    }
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

/// The start (ms) of the local day a key names.
pub fn start_of_key(key: &str) -> Option<f64> {
    date_of_key(key).map(start_of_date)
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
