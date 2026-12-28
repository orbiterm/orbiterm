//! Antigravity (agy): its own records, read as the engine's session of it.
//!
//! Its conversation in the session's folder, newest first, from conversation_summaries.db (its title and its run status:
//! RUNNING or BUSY while it works, IDLE once it's the user's turn); that conversation's transcript.jsonl for the prompt,
//! the context and its last reply's tool calls; and its own database (conversations/<id>.db) for the steps not over yet,
//! which the transcript only gets once they're done: the tool call that runs, or one WAITING for the user's permission.
//! Its subagents (the conversation's children) show as Claude's do. Its screen redrawing while the user types is no work.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::sync::LazyLock;

use orbiterm_base::{paths, proc, t};
use regex::Regex;
use rusqlite::Connection;
use serde_json::Value;

use crate::claude::file_stat;
use crate::model::{AgyCall, AgyLog, AgyPlan, AgyResult, AgyUsageRow, OtherAI, Pending};
use crate::sqlite::{agy_open, agy_rows};
use crate::state::{Job, MIN, State};
use crate::support::{clip, clips, command_files, int, now_ms, parse_iso, standardize};
use crate::view::AgentView;

/// An Antigravity CLI's own log, read on: the confirmation or question it shows right now.
#[derive(Clone, Debug, Default)]
pub struct AgyConfirm {
    pub log: String,
    pub offset: u64,
    /// The step it asks about, the tool, since when.
    pub pending: Option<(i64, String, f64)>,
}

/// Its turn as the CLI's log tells it (working, or idle since when) with the conversation it sent the user's message to.
#[derive(Clone, Debug, Default)]
pub struct AgyTurn {
    pub working: Option<bool>,
    pub since: f64,
    pub conversation: Option<String>,
    pub wake: bool,
}

#[derive(Default)]
pub struct AgyState {
    pub confirms: HashMap<String, AgyConfirm>,
    pub turns: HashMap<String, AgyTurn>,
}

/// One row of conversation_summaries.
#[derive(Clone, Debug)]
struct Row {
    id: String,
    title: String,
    status: String,
    modified: String,
}

/// What the steps of a conversation's database say.
struct Steps {
    active: bool,
    open: Option<i64>,
    waiting: Option<i64>,
    canceled: bool,
}

pub(crate) fn agy_root() -> String {
    paths::agy().to_string_lossy().into_owned()
}

/// A folder as the file system has it, its links resolved.
pub(crate) fn real_folder(path: &str) -> String {
    match std::fs::canonicalize(path) {
        Ok(p) => {
            let s = p.to_string_lossy().into_owned();
            // Windows writes \\?\ before a resolved path; the process's own folder has none.
            s.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{r}")).or_else(|| s.strip_prefix(r"\\?\").map(str::to_owned)).unwrap_or(s)
        }
        Err(_) => standardize(path),
    }
}

/// The key two folders are the same by (Windows folders differ by case only).
fn folder_key(path: &str) -> String {
    let r = real_folder(path);
    if cfg!(windows) { r.to_lowercase() } else { r }
}

/// A `file://` address as a path.
fn file_uri_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 3 <= bytes.len()
            && let Some(v) = rest.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    let path = String::from_utf8_lossy(&out).into_owned();
    // `/C:/x` is `C:\x` on Windows.
    if cfg!(windows) && path.as_bytes().get(2) == Some(&b':') && path.starts_with('/') {
        return Some(path[1..].replace('/', "\\"));
    }
    Some(path)
}

/// A glog line's time ("I1111 00:00:39.359043 ...", local, without a year), in ms.
fn glog_time(line: &str) -> Option<f64> {
    use chrono::{Datelike, Duration, Local, TimeZone};
    let mut parts = line.split(' ').filter(|p| !p.is_empty());
    let (first, second) = (parts.next()?, parts.next()?);
    if first.chars().count() != 5 {
        return None;
    }
    let month: u32 = first.get(1..3)?.parse().ok()?;
    let day: u32 = first.get(3..5)?.parse().ok()?;
    let hms: Vec<&str> = second.split(':').collect();
    if hms.len() != 3 {
        return None;
    }
    let (h, m): (u32, u32) = (hms[0].parse().ok()?, hms[1].parse().ok()?);
    let sec: f64 = hms[2].parse().ok()?;
    let now = Local::now();
    let at = |year: i32| Local.with_ymd_and_hms(year, month, day, h, m, sec as u32).earliest();
    let mut date = at(now.year())?;
    if date > now + Duration::seconds(86_400) {
        date = at(now.year() - 1)?;
    }
    Some(date.timestamp() as f64 * 1000.0 + (sec % 1.0) * 1000.0)
}

/// What the user asked in an Antigravity step: the request, without what Antigravity adds to it (the time...).
pub(crate) fn agy_request(v: Option<&Value>) -> String {
    agy_request_str(v.and_then(Value::as_str).unwrap_or(""))
}

pub(crate) fn agy_request_str(s: &str) -> String {
    if let Some(a) = s.find("<USER_REQUEST>") {
        let from = a + "<USER_REQUEST>".len();
        if let Some(b) = s[from..].find("</USER_REQUEST>") {
            return s[from..from + b].trim().to_owned();
        }
    }
    s.trim().to_owned()
}

/// An Antigravity tool call's argument as it was meant: its transcript writes each as JSON (a string in quotes, a list...).
fn agy_value(v: Option<&Value>) -> Option<Value> {
    match v {
        Some(Value::String(s)) => Some(serde_json::from_str::<Value>(s).unwrap_or_else(|_| Value::String(s.clone()))),
        Some(other) => Some(other.clone()),
        None => None,
    }
}

fn agy_arg(v: Option<&Value>) -> Option<String> {
    match agy_value(v)? {
        Value::String(s) => Some(s),
        Value::Array(list) => Some(list.iter().filter_map(|x| agy_arg(Some(x))).collect::<Vec<_>>().join(", ")),
        Value::Null => None,
        other => Some(other.to_string()),
    }
}

/// An Antigravity tool call as Claude's tools are shown: its kind (a shell, the web, a file...) and what it's on.
pub(crate) fn agy_tool(call: &Value, at: f64) -> Pending {
    let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
    let args = call.get("args").unwrap_or(&Value::Null);
    const KEYS: [&str; 22] = [
        "CommandLine", "Command", "command", "Query", "query", "queries", "Url", "url", "Uri", "AbsolutePath", "TargetFile", "File", "FilePath", "Path",
        "path", "SearchPath", "DirectoryPath", "Pattern", "Role", "ServerName", "toolSummary", "Prompt",
    ];
    let what = KEYS.iter().filter_map(|k| agy_arg(args.get(k))).find(|s| !s.is_empty()).unwrap_or_else(|| name.to_owned());
    let (n, c) = match name {
        "run_command" | "read_terminal" | "send_command_input" | "command_status" => ("Bash", "bash"),
        "search_web" => ("WebSearch", "web"),
        "read_url_content" | "view_content_chunk" => ("WebFetch", "web"),
        x if x.starts_with("browser_") || x.ends_with("_browser_url") || x.ends_with("_browser_page") || x == "capture_browser_screenshot" => ("Browser", "browser"),
        // read_file is the CLI's (1.5); view_file the desktop app's.
        "view_file" | "view_file_outline" | "view_code_item" | "list_dir" | "read_file" | "list_directory" => ("Read", "read"),
        "grep_search" | "find_by_name" | "codebase_search" | "search_files" | "grep" | "glob" => ("Grep", "search"),
        x if x.contains("write") || x.contains("replace") || x.contains("edit") || x.contains("create_file") || x.contains("delete_file") => ("Edit", "edit"),
        "invoke_subagent" => ("Agent", "agent"),
        // Messaging, listing or killing its subagents, as Claude's SendMessage, ListAgents and TaskStop are.
        "manage_subagents" => (name, "agent"),
        x if x.starts_with("mcp") => ("MCP", "mcp"),
        _ => (name, "plan"),
    };
    Pending::new(n, c, clips(&what, 120), at)
}

/// The file an Antigravity call reads or edits, for files.heat.
fn agy_file(call: &Value, kind: &str) -> Option<String> {
    if kind != "read" && kind != "edit" {
        return None;
    }
    let args = call.get("args").unwrap_or(&Value::Null);
    ["AbsolutePath", "TargetFile", "File", "FilePath", "Path", "path"]
        .iter()
        .filter_map(|k| agy_value(args.get(k)).and_then(|v| v.as_str().map(str::to_owned)))
        .find(|s| !s.is_empty())
}

/// The shell command of an Antigravity call, for the files it writes or deletes (command_files).
fn agy_command(call: &Value, kind: &str) -> Option<String> {
    if kind != "bash" || call.get("name").and_then(Value::as_str) != Some("run_command") {
        return None;
    }
    agy_arg(call.get("args").and_then(|a| a.get("CommandLine")))
}

static DURATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Created At:\s*\S+\s+Completed At:\s*\S+").unwrap());
static TASK_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"task-\d+").unwrap());
static MODEL_EFFORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*\((low|medium|high|xhigh|max|thinking)\)\s*$").unwrap());

/// How long an Antigravity tool step took: its result starts "Created At: ...\nCompleted At: ...".
fn agy_duration(content: Option<&Value>) -> Option<f64> {
    let s = content?.as_str()?;
    let m = DURATION.find(s)?;
    let words: Vec<&str> = m.as_str().split_whitespace().collect();
    if words.len() != 6 {
        return None;
    }
    let (from, to) = (parse_iso(Some(words[2])), parse_iso(Some(words[5])));
    (from > 0.0 && to >= from).then_some(to - from)
}

/// The tool call a step runs: the reply's calls run in order, a step each, right after it.
fn agy_planned(plan: &AgyPlan, step: i64) -> Option<&Value> {
    let k = step - plan.idx - 1;
    if k < 0 { None } else { plan.calls.get(k as usize) }
}

fn agy_call(plan: &AgyPlan, step: i64) -> Option<Pending> {
    agy_planned(plan, step).map(|c| agy_tool(c, plan.ts))
}

fn run_status(status: &str) -> bool {
    status.ends_with("_RUNNING") || status.ends_with("_BUSY") || status.ends_with("_CANCELING")
}

/// A conversation's steps not over yet, from its own database: whether any step in the current turn is still active
/// (1 pending, 2 running, 8 model generating reply, 9 waiting, 11 queued), the first tool step that runs, and the first
/// WAITING for the user's permission. None: it can't be read.
fn agy_steps(root: &str, id: &str, since_step: i64, plan_idx: Option<i64>) -> Option<Steps> {
    let db = agy_open(&format!("{root}/conversations/{id}.db"))?;
    let (mut active, mut open, mut waiting, mut last_status) = (false, None, None, 0i64);
    let min_plan = plan_idx.unwrap_or(since_step);
    let read = agy_rows(&db, &format!("SELECT idx, status FROM steps WHERE idx >= {} ORDER BY idx", since_step.max(0)), &[], |col| {
        let idx: i64 = col(0).parse().unwrap_or(0);
        let st: i64 = col(1).parse().unwrap_or(0);
        last_status = st;
        if [1, 2, 8, 9, 11].contains(&st) {
            active = true;
        }
        if idx > min_plan {
            if [1, 2, 9, 11].contains(&st) && open.is_none() {
                open = Some(idx);
            }
            if st == 9 {
                waiting = Some(idx);
            } else if st == 2 || st == 3 || st == 8 {
                waiting = None;
            }
        }
        true
    });
    read.then_some(Steps { active, open, waiting, canceled: !active && last_status == 6 })
}

/// What an Antigravity conversation goes on with by itself once its turn is over, from its steps not over yet: a
/// `schedule` timer until it fires (its task's start plus the call's DurationSeconds), a background task while it's at
/// work (its output, tasks/task-<step>.log, written, or a command it started using the CPU, `cpu_at`, in the last minute,
/// or started less than a minute ago). A server it leaves running isn't work once it listens on a port (its processes:
/// Antigravity's own that started with the task), and a watcher goes quiet once it's up: the user's turn then. Any other
/// step still open (pending, being written, waiting, queued) counts while the conversation wrote in the last half hour.
fn agy_pending_work(root: &str, id: &str, pid: i32, now: f64, cpu_at: f64) -> bool {
    let Some(db) = agy_open(&format!("{root}/conversations/{id}.db")) else { return false };
    let dir = format!("{root}/brain/{id}/.system_generated");
    let wrote = file_stat(&format!("{dir}/logs/transcript.jsonl")).map_or(0.0, |s| s.1);
    let key = "CAST('\"DurationSeconds\":' AS BLOB)";
    let sql = format!(
        "SELECT idx, status, instr(metadata, CAST('schedule' AS BLOB)) > 0 AND instr(metadata, {key}) > 0, \
         CAST(substr(metadata, instr(metadata, {key}) + 18, 12) AS TEXT) FROM steps WHERE status IN (1, 2, 8, 9, 11)"
    );
    let mut pending = false;
    agy_rows(&db, &sql, &[], |col| {
        if col(1) != "2" {
            pending = now - wrote < 30.0 * MIN;
            return !pending;
        }
        let log = format!("{dir}/tasks/task-{}.log", col(0));
        let created = std::fs::metadata(&log).ok().and_then(|m| m.created().ok()).and_then(|c| c.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64() * 1000.0);
        let start = created.unwrap_or(wrote);
        let seconds: Option<f64> = col(3).chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok();
        if let (true, Some(seconds)) = (col(2) == "1", seconds) {
            pending = now < start + seconds * 1000.0 + 60_000.0;
        } else if created.is_some() && proc::started_around(start, pid).into_iter().any(proc::listens) {
            pending = false;
        } else {
            pending = now - start < 60_000.0 || now - file_stat(&log).map_or(0.0, |s| s.1) < 60_000.0 || now - cpu_at < 60_000.0;
        }
        !pending
    });
    pending
}

/// The lines of a file past `offset` (a long file's last 2 MB), and where the last whole line ends.
fn read_lines(path: &str, offset: u64) -> Option<(u64, Vec<Vec<u8>>)> {
    let (size, _) = file_stat(path)?;
    if size <= offset {
        return None;
    }
    let mut fh = std::fs::File::open(path).ok()?;
    let from = offset.max(size.saturating_sub(2 << 20));
    fh.seek(SeekFrom::Start(from)).ok()?;
    let mut data = Vec::new();
    fh.read_to_end(&mut data).ok()?;
    let last = data.iter().rposition(|b| *b == b'\n')?;
    let lines = data[..last].split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(<[u8]>::to_vec).collect();
    Some((from + last as u64 + 1, lines))
}

/// A subagent's whole transcript (it's short): when it started and last moved, what it was asked, its last reply's tool
/// calls, and its counts (tools, errors, web, tokens), as Claude's subagents have them; and each call, its result and each
/// reply's tokens, named by `id` (the subagent's conversation), for the day's counts.
fn agy_log(path: &str, mtime: f64, id: &str) -> AgyLog {
    let mut log = AgyLog { mtime, ..Default::default() };
    let Ok(data) = std::fs::read(path) else { return log };
    for line in data.split(|b| *b == b'\n') {
        let Ok(j) = serde_json::from_slice::<Value>(line) else { continue };
        let ts = parse_iso(j.get("created_at").and_then(Value::as_str));
        let idx = int(j.get("step_index"));
        let step = j.get("status").and_then(Value::as_str).unwrap_or("");
        if log.first_ts == 0.0 {
            log.first_ts = ts;
        }
        log.last_ts = log.last_ts.max(ts);
        if step == "ERROR" {
            log.errors += 1;
        }
        let kind = j.get("type").and_then(Value::as_str);
        match kind {
            Some("SYSTEM_MESSAGE") if log.prompt.is_empty() => {
                // The session's message to it: what it was asked.
                let text = j.get("content").and_then(Value::as_str).unwrap_or("");
                if let Some(r) = text.find(" content=") {
                    log.prompt = text[r + " content=".len()..].replace("</SYSTEM_MESSAGE>", "").trim().to_owned();
                }
            }
            Some("USER_INPUT") if log.prompt.is_empty() => log.prompt = agy_request(j.get("content")),
            Some("PLANNER_RESPONSE") => {
                let calls: Vec<Value> = j.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default();
                log.tools += calls.len() as i64;
                log.web += calls.iter().filter(|c| matches!(agy_tool(c, ts).c.as_str(), "web" | "browser")).count() as i64;
                log.tok_in += int(j.get("input_tokens"));
                log.tok_out += int(j.get("output_tokens"));
                log.tok_cache += int(j.get("cache_read_tokens"));
                log.usage.push(AgyUsageRow {
                    key: format!("agy:{id}:{idx}:tok"),
                    ts,
                    i: int(j.get("input_tokens")),
                    o: int(j.get("output_tokens")),
                    r: int(j.get("cache_read_tokens")),
                });
                for (k, call) in calls.iter().enumerate() {
                    let p = agy_tool(call, ts);
                    log.calls.push(AgyCall { key: format!("agy:{id}:{idx}:{k}"), file: agy_file(call, &p.c), command: agy_command(call, &p.c), p });
                }
                log.plan = (!calls.is_empty()).then_some(AgyPlan { idx, calls, ts });
            }
            Some(k) if k != "USER_INPUT" && k != "SYSTEM_MESSAGE" => {
                // A tool's own step, right after the reply that called it.
                let Some(plan) = &log.plan else { continue };
                let n = idx - plan.idx - 1;
                if !["DONE", "ERROR", "CANCELED"].contains(&step) || n < 0 || n as usize >= plan.calls.len() {
                    continue;
                }
                let key = format!("agy:{id}:{}:{n}", plan.idx);
                log.results.push(AgyResult { key, ok: step == "DONE", ts, d: agy_duration(j.get("content")) });
            }
            _ => {}
        }
    }
    log
}

/// A row of conversation_summaries by its id.
fn row_by_id(db: &Connection, cid: &str) -> Option<Row> {
    let mut row = None;
    agy_rows(db, "SELECT conversation_id, title, status, workspace_uris, last_modified_time FROM conversation_summaries WHERE conversation_id = ?", &[cid], |col| {
        row = Some(Row { id: col(0), title: col(1), status: col(2), modified: col(4) });
        false
    });
    row
}

/// The best conversation of a folder so far: one that runs beats one that doesn't, then the newer.
struct Pick<'a> {
    root: &'a str,
    since: f64,
    continued: bool,
    best: Option<(Row, bool, f64)>,
    seen: HashSet<String>,
}

impl Pick<'_> {
    /// Its time ("2026-11-04 20:08:07.021044+00:00") or the live mtime of its transcript / WAL (since a background
    /// `agy -p /usage` call can checkpoint and unlink conversation_summaries.db-wal while a TUI session runs).
    fn live_time(&self, cid: &str, iso: &str) -> f64 {
        let root = self.root;
        let m = |p: String| file_stat(&p).map_or(0.0, |s| s.1);
        parse_iso(Some(iso)).max(m(format!("{root}/brain/{cid}/.system_generated/logs/transcript.jsonl"))).max(m(format!("{root}/conversations/{cid}.db-wal"))).max(m(format!("{root}/conversations/{cid}.db")))
    }

    fn consider(&mut self, row: Row) {
        if !self.seen.insert(row.id.clone()) {
            return;
        }
        let t = self.live_time(&row.id, &row.modified);
        // One nothing has touched since the CLI's start is an earlier run's.
        if !(self.continued || t == 0.0 || t >= self.since) {
            return;
        }
        let run = run_status(&row.status);
        let better = match &self.best {
            Some((_, brun, bt)) => {
                if run != *brun {
                    run
                } else {
                    t > *bt
                }
            }
            None => true,
        };
        if better {
            self.best = Some((row, run, t));
        }
    }
}

/// Antigravity's conversation in `cwd`: the one its CLI says it's in there (cache/last_conversations.json, by folder),
/// else its newest there (a folder as a file:// address, as it writes it). The desktop Antigravity's conversations share
/// the list (app_data_dir "antigravity"): one of those, months old, is no CLI's. Folders compare with their links
/// resolved: the CLI may write the one it was started in, the process has the real one. One nothing has touched since
/// `since` (the CLI's start) is an earlier run's: a CLI starts a new conversation, so it has sent nothing yet, unless it
/// was started with `--conversation <id>` or `-c` / `--continue`.
fn agy_conversation(db: &Connection, pid: i32, cwd: &str, root: &str, since: f64, claimed: &HashSet<String>, sticky: Option<&str>) -> Option<Row> {
    let here = folder_key(cwd);
    let args = proc::arguments(pid).unwrap_or_default();
    let mut explicit: Option<String> = sticky.map(str::to_owned);
    let mut continued = false;
    for (i, a) in args.iter().enumerate() {
        if (a == "--conversation" || a == "-r" || a == "--resume") && i + 1 < args.len() {
            explicit = Some(args[i + 1].clone());
        } else if let Some(v) = a.strip_prefix("--conversation=") {
            explicit = Some(v.to_owned());
        } else if a == "-c" || a == "--continue" {
            continued = true;
        }
    }
    if let Some(cid) = explicit.filter(|c| !c.is_empty() && !claimed.contains(c))
        && let Some(row) = row_by_id(db, &cid)
    {
        return Some(row);
    }
    let mut last_ids: HashSet<String> = HashSet::new();
    if let Some(Value::Object(last)) = std::fs::read(format!("{root}/cache/last_conversations.json")).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) {
        for (dir, id) in &last {
            if let Some(id) = id.as_str().filter(|id| folder_key(dir) == here && !claimed.contains(*id)) {
                last_ids.insert(id.to_owned());
            }
        }
    }
    let mut pick = Pick { root, since, continued, best: None, seen: HashSet::new() };
    let cols = "conversation_id, title, status, workspace_uris, last_modified_time";
    // Older CLIs' lists have no app_data_dir.
    for filter in ["nesting_depth = 0 AND IFNULL(app_data_dir, '') != 'antigravity'", "nesting_depth = 0"] {
        let read = agy_rows(db, &format!("SELECT {cols} FROM conversation_summaries WHERE {filter} ORDER BY last_modified_time DESC LIMIT 40"), &[], |col| {
            let cid = col(0);
            if claimed.contains(&cid) {
                return true;
            }
            let uris: Vec<String> = serde_json::from_str(&col(3)).unwrap_or_default();
            if !(last_ids.contains(&cid) || uris.iter().any(|u| file_uri_path(u).is_some_and(|p| folder_key(&p) == here))) {
                return true;
            }
            pick.consider(Row { id: cid, title: col(1), status: col(2), modified: col(4) });
            true
        });
        if read {
            break;
        }
    }
    for id in &last_ids {
        if !pick.seen.contains(id)
            && let Some(row) = row_by_id(db, id)
        {
            pick.consider(row);
        }
    }
    pick.best.map(|b| b.0)
}

impl State {
    /// Antigravity's own records for one session of it (see the module's text).
    pub(crate) fn read_antigravity(&mut self, o: &mut OtherAI, cwd: &str) {
        let root = agy_root();
        self.read_agy_model(o, &root);
        self.read_agy_confirmations(o, &root);
        let Some(db) = agy_open(&format!("{root}/conversation_summaries.db")) else { return };
        let here = folder_key(cwd);
        let claimed: HashSet<String> = self.others.values().filter(|x| x.tool == "Antigravity" && x.ended_at == 0.0).filter_map(|x| x.conv_id.clone()).collect();
        let shared_folder = self.others.values().any(|x| x.tool == "Antigravity" && x.ended_at == 0.0 && folder_key(&x.cwd) == here);
        let mut sticky: Option<String> = None;
        if shared_folder && o.turn_open == Some(true) {
            sticky = o.conv_id.clone().filter(|c| !claimed.contains(c));
        }
        if let Some(logged) = self.agy.turns.get(&o.id).and_then(|t| t.conversation.clone()).filter(|c| !claimed.contains(c)) {
            sticky = Some(logged);
        }
        let Some(row) = agy_conversation(&db, o.pid, cwd, &root, o.t.first_ts - 2000.0, &claimed, sticky.as_deref()) else {
            // Nothing sent from this folder yet: the user's turn (its screen redrawing is no work, as its CPU said).
            if o.turn_open != Some(false) || o.conv_id.is_some() {
                o.turn_open = Some(false);
                o.transcript_open = false;
                o.running_bg_tasks.clear();
                o.conv_id = None;
                self.state_dirty = true;
            }
            return;
        };
        let Row { id, title, status, modified } = row;
        self.read_agy_transcript(o, &root, &id);
        let steps = agy_steps(&root, &id, o.user_step_idx, o.plan.as_ref().map(|p| p.idx));
        if steps.as_ref().is_some_and(|s| s.canceled) {
            o.transcript_open = false;
            o.running_bg_tasks.clear();
        }
        let summary_open = run_status(&status);
        let steps_active = steps.as_ref().is_some_and(|s| s.active);
        let mut open = summary_open || steps_active || o.transcript_open || !o.running_bg_tasks.is_empty();
        // Antigravity 1.5.26 logs nothing when a turn ends (no doRefreshQuota): the turn its log began is over once its
        // summary went back to IDLE after the message was sent, and the transcript has that message and nothing open after
        // it. An IDLE written before the send (its CLI ignores that one too) or a transcript without the message yet ends
        // nothing. A turn it woke up for by itself (`[Sonar]`, a background task done) has no message of the user's: there
        // the transcript's SYSTEM_MESSAGE the wake-up brings stands for it. As on Windows (engine.js readAntigravity).
        if let Some(logged) = self.agy.turns.get(&o.id).cloned()
            && logged.working == Some(true)
            && status.ends_with("_IDLE")
            && !open
            && (if logged.wake { o.wake_at } else { o.turn_start }) >= logged.since - 2000.0
        {
            let idle_at = parse_iso(Some(&modified));
            if idle_at > logged.since {
                self.agy.turns.insert(o.id.clone(), AgyTurn { working: Some(false), since: idle_at, conversation: logged.conversation, wake: false });
            }
        }
        if let Some(logged) = self.agy.turns.get(&o.id).cloned()
            && let Some(working) = logged.working
        {
            {
                if working {
                    open = true;
                } else if now_ms() - logged.since >= 700.0 {
                    // Its CLI is back at its prompt (a declined tool's ERROR or a background step's RUNNING in the transcript
                    // say nothing then): it still works on what it goes on with by itself, a timer it set or a background
                    // task at work ("I'll share the plan once that's done"), as its database tells (agy_pending_work).
                    open = agy_pending_work(&root, &id, o.pid, now_ms(), o.child_cpu_at);
                    o.transcript_open = false;
                    o.running_bg_tasks.clear();
                }
            }
        }
        if o.turn_open != Some(open) || o.title != title || o.conv_id.as_deref() != Some(&id) {
            o.turn_open = Some(open);
            o.title = title;
            o.conv_id = Some(id.clone());
            self.state_dirty = true;
        }
        if !open && let Some(plan) = o.plan.clone() {
            self.close_agy_calls(o, &id, &plan, &root, None);
        }
        // What runs, or waits for the user, right now: its steps not over yet.
        let was = (o.call.as_ref().map(|c| c.1.l.clone()), o.waits_for_user);
        let shown = self.agy.confirms.get(&o.id).and_then(|c| c.pending.clone());
        if !open {
            o.call = None;
            o.waits_for_user = false;
            // A turn over asks nothing any more.
            if let Some(c) = self.agy.confirms.get_mut(&o.id) {
                c.pending = None;
            }
        } else if let Some(steps) = &steps {
            o.steps_known = true;
            let step_call = o.plan.as_ref().and_then(|plan| steps.waiting.or(steps.open).and_then(|s| agy_call(plan, s)));
            if let Some(call) = step_call {
                o.call = Some((String::new(), call));
            }
            // The CLI's own log says when it shows a confirmation, for any tool (writing a file outside the workspace asks
            // too); without it, a waiting step of a tool that isn't a read, a search or an edit.
            let can_wait = o.call.as_ref().is_none_or(|c| !["read", "search", "edit"].contains(&c.1.c.as_str()));
            o.waits_for_user = shown.is_some() || (steps.waiting.is_some() && can_wait);
            if let (Some(shown), Some(plan)) = (&shown, &o.plan)
                && let Some(call) = agy_call(plan, shown.0)
            {
                o.call = Some((String::new(), call));
            }
        } else {
            o.steps_known = false;
            o.waits_for_user = shown.is_some();
        }
        if was.0 != o.call.as_ref().map(|c| c.1.l.clone()) || was.1 != o.waits_for_user {
            self.state_dirty = true;
        }
        self.read_antigravity_agents(o, &db, &id, &root);
    }

    /// The calls of a conversation's last reply still open once it has stopped (its turn over, or a subagent the session
    /// killed): their steps never reached its transcript, so its own database says how they ended (3 done, 6 canceled;
    /// 1, 2, 8, 9 and 11 haven't yet).
    fn close_agy_calls(&mut self, o: &mut OtherAI, id: &str, plan: &AgyPlan, root: &str, aid: Option<&str>) {
        let keys: Vec<String> = (0..plan.calls.len()).map(|k| format!("agy:{id}:{}:{k}", plan.idx)).collect();
        if !keys.iter().any(|k| self.other_calls.get(k).is_some_and(|c| !c.1)) {
            return;
        }
        let Some(db) = agy_open(&format!("{root}/conversations/{id}.db")) else { return };
        let mut ended: HashMap<i64, String> = HashMap::new();
        agy_rows(&db, &format!("SELECT idx, status FROM steps WHERE idx > {} AND status NOT IN (0, 1, 2, 8, 9, 11)", plan.idx), &[], |col| {
            ended.insert(col(0).parse().unwrap_or(-1), col(1));
            true
        });
        for (k, key) in keys.iter().enumerate() {
            if self.other_calls.get(key).is_none_or(|c| c.1) {
                continue;
            }
            let Some(status) = ended.get(&(plan.idx + 1 + k as i64)) else { continue };
            self.other_result(o, key, status == "3", now_ms(), None, aid);
        }
    }

    /// What an Antigravity CLI's own log says, as it writes it the moment it happens: its turn (`Sending user message to
    /// conversation <id>` starts one, as a background task's wake-up `[Sonar] Resolved active tags` does; the first
    /// `doRefreshQuota:` after it, not a forced one, ends it, as `Cancelling ...` does: true of every turn end across 13
    /// logs, a declined tool's too, and never mid-turn; 1.5.26 no longer writes it, read_antigravity ends its turns from
    /// the summary and the transcript), and the confirmation or question it shows (`Surfacing tool confirmation:
    /// "WriteFile" at step 4`, `Surfacing ask_question at step 7`) until the user answers. Its log is the one whose first
    /// line names its pid ("Starting language server process with pid 94106"), read from the start once.
    fn read_agy_confirmations(&mut self, o: &mut OtherAI, root: &str) {
        if !self.agy.confirms.contains_key(&o.id) {
            let dir = format!("{root}/log");
            let tag = format!("with pid {}", o.pid);
            let mut names: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("cli-") && n.ends_with(".log")).collect()).unwrap_or_default();
            names.sort();
            names.reverse();
            let found = names.into_iter().find(|name| {
                // Windows: one named for a time before the CLI started (cli-20261111_015629.log) is an earlier run's.
                if cfg!(windows) && log_born(name).is_some_and(|b| b < o.t.first_ts - 120_000.0) {
                    return false;
                }
                let Ok(mut fh) = std::fs::File::open(format!("{dir}/{name}")) else { return false };
                let mut head = vec![0u8; 4096];
                let n = fh.read(&mut head).unwrap_or(0);
                head.truncate(n);
                // The line that starts its language server names it: the first one, unless something came before it
                // (`--model` with a model its config doesn't list writes two lines first).
                String::from_utf8_lossy(&head)
                    .split('\n')
                    .take(12)
                    .map(|l| l.trim_end_matches('\r'))
                    .any(|l| l.contains("Starting language server process") && (l.ends_with(&tag) || l.contains(&format!("{tag} "))))
            });
            let Some(name) = found else { return };
            self.agy.confirms.insert(o.id.clone(), AgyConfirm { log: format!("{dir}/{name}"), offset: 0, pending: None });
            self.agy.turns.insert(o.id.clone(), AgyTurn::default());
        }
        let Some(mut c) = self.agy.confirms.remove(&o.id) else { return };
        let Some((offset, lines)) = read_lines(&c.log, c.offset) else {
            self.agy.confirms.insert(o.id.clone(), c);
            return;
        };
        c.offset = offset;
        let mut turn = self.agy.turns.get(&o.id).cloned().unwrap_or_default();
        let was = c.pending.as_ref().map(|p| format!("{}:{}", p.0, p.1));
        let was_turn = turn.working;
        for raw in lines {
            let line = String::from_utf8_lossy(&raw);
            let line = line.trim_end_matches('\r');
            let at = glog_time(line).unwrap_or_else(now_ms);
            if let Some(r) = line.find("Sending user message to conversation ") {
                let conv: String = line[r + "Sending user message to conversation ".len()..].chars().take_while(|ch| !ch.is_whitespace() && *ch != '(').collect();
                turn = AgyTurn { working: Some(true), since: at, conversation: Some(conv), wake: false };
            } else if line.contains("[Sonar] Resolved active tags") && turn.working != Some(true) {
                turn = AgyTurn { working: Some(true), since: at, conversation: turn.conversation.clone(), wake: true };
            } else if let Some(r) = line.find("Surfacing tool confirmation: \"") {
                let rest = &line[r + "Surfacing tool confirmation: \"".len()..];
                let tool: String = rest.chars().take_while(|ch| *ch != '"').collect();
                let step = rest.find(" at step ").and_then(|i| rest[i + " at step ".len()..].chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()).unwrap_or(-1);
                c.pending = Some((step, tool, at));
            } else if let Some(r) = line.find("Surfacing ask_question at step ") {
                let step = line[r + "Surfacing ask_question at step ".len()..].chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(-1);
                c.pending = Some((step, "a question".into(), at));
            } else if line.contains("Responding to tool confirmation")
                || line.contains("] Tool confirmation for conversation")
                || line.contains("cleared pending tool confirmation")
                || line.contains("Responding to pending ask_question")
                || line.contains("AskQuestion response for conversation")
                || line.contains("cancelled ask_question")
                || line.contains("AskQuestion cancelled")
            {
                c.pending = None;
            } else if turn.working == Some(true)
                && ((line.contains("] doRefreshQuota:") && !line.contains("force=true") && !line.contains("not logged in"))
                    || line.contains("Cancelling in-progress response")
                    || line.contains("] Cancelling conversation "))
            {
                turn = AgyTurn { working: Some(false), since: at, conversation: turn.conversation.clone(), wake: false };
                c.pending = None;
            }
        }
        if was != c.pending.as_ref().map(|p| format!("{}:{}", p.0, p.1)) || was_turn != turn.working {
            self.state_dirty = true;
        }
        // Queued input goes out a moment after a turn ends: an idle that short is no turn of the user's. Look again then.
        if turn.working == Some(false) && now_ms() - turn.since < 700.0 {
            self.after(0.75, Job::AgyChanged);
        }
        self.agy.confirms.insert(o.id.clone(), c);
        self.agy.turns.insert(o.id.clone(), turn);
    }

    /// The model Antigravity's CLI runs on, as its log names it at the start and on each change ("Propagating selected
    /// model override to backend: label="Gemini 3.8 Flash (High)""): the card's model and effort, and its context window for
    /// the gauge (Gemini's 1M tokens, Claude's 200k), which its records don't give. Read again only when the log changes,
    /// its last 256 KB (cli.log is the newest run's).
    fn read_agy_model(&mut self, o: &mut OtherAI, root: &str) {
        let path = format!("{root}/cli.log");
        let Some((size, mtime)) = file_stat(&path) else { return };
        let mark = format!("{size}:{mtime}");
        if mark == o.model_mark {
            return;
        }
        let Ok(mut fh) = std::fs::File::open(&path) else { return };
        o.model_mark = mark;
        if fh.seek(SeekFrom::Start(size.saturating_sub(256 << 10))).is_err() {
            return;
        }
        let mut data = Vec::new();
        if fh.read_to_end(&mut data).is_err() {
            return;
        }
        let text = String::from_utf8_lossy(&data);
        const KEY: &str = "selected model override to backend: label=\"";
        let Some(r) = text.rfind(KEY) else { return };
        let rest = &text[r + KEY.len()..];
        let Some(end) = rest.find('"') else { return };
        let label = &rest[..end];
        let (mut model, mut effort) = (label.to_owned(), String::new());
        if let Some(m) = MODEL_EFFORT.find(label) {
            model = label[..m.start()].to_owned();
            effort = m.as_str().trim_matches(|c: char| c == '(' || c == ')' || c == ' ' || c.is_whitespace()).to_lowercase();
        }
        let lower = model.to_lowercase();
        let window = if lower.contains("gemini") || lower.contains("argon") { 1_048_576.0 } else { 200_000.0 };
        if model != o.t.model || effort != o.effort || window != o.ctx_max {
            o.t.model = model;
            o.effort = effort;
            o.ctx_max = window;
            self.state_dirty = true;
        }
    }

    /// The conversation's transcript, read on from where it was (a new conversation: from the start): the prompt, the
    /// context, its last reply's tool calls (the last of them runs until a step is over, when its steps can't be read), and
    /// the subagents it started.
    fn read_agy_transcript(&mut self, o: &mut OtherAI, root: &str, id: &str) {
        let path = format!("{root}/brain/{id}/.system_generated/logs/transcript.jsonl");
        if o.log.as_deref() != Some(&path) {
            o.log = Some(path.clone());
            o.log_offset = 0;
            o.plan = None;
            o.transcript_open = false;
            o.user_step_idx = 0;
            o.wake_at = 0.0;
            o.running_bg_tasks.clear();
        }
        let Some((offset, lines)) = read_lines(&path, o.log_offset) else { return };
        o.log_offset = offset;
        for raw in lines {
            let Ok(j) = serde_json::from_slice::<Value>(&raw) else { continue };
            let kind = j.get("type").and_then(Value::as_str).unwrap_or("");
            let step = j.get("status").and_then(Value::as_str).unwrap_or("");
            let ts = parse_iso(j.get("created_at").and_then(Value::as_str));
            let idx = int(j.get("step_index"));
            match kind {
                "USER_INPUT" => {
                    o.turn_start = ts;
                    o.user_step_idx = idx;
                    o.transcript_open = true;
                    o.running_bg_tasks.clear();
                    let asked = agy_request(j.get("content"));
                    o.prompt = clips(&asked, 200);
                    self.other_text(o, &format!("agy:{id}:{idx}:in"), "prompt", &asked, ts);
                    o.call = None;
                    o.plan = None;
                }
                "PLANNER_RESPONSE" => {
                    if let Some(n) = j.get("input_tokens").and_then(Value::as_i64) {
                        o.ctx = n + int(j.get("cache_read_tokens"));
                    }
                    self.other_tokens(o, &format!("agy:{id}:{idx}:tok"), ts, int(j.get("input_tokens")), int(j.get("output_tokens")), int(j.get("cache_read_tokens")));
                    if let Some(text) = j.get("content").and_then(Value::as_str) {
                        self.other_text(o, &format!("agy:{id}:{idx}:say"), "say", text, ts);
                    }
                    // A reply that calls tools: they run (or wait) next, a step each.
                    let calls: Vec<Value> = j.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default();
                    o.call = calls.last().map(|c| (String::new(), agy_tool(c, ts)));
                    o.transcript_open = !calls.is_empty() || !o.running_bg_tasks.is_empty();
                    let cwd = o.cwd.clone();
                    for (k, call) in calls.iter().enumerate() {
                        let p = agy_tool(call, ts);
                        let files: Vec<String> = agy_file(call, &p.c).into_iter().collect();
                        let command = agy_command(call, &p.c);
                        self.other_tool(o, &format!("agy:{id}:{idx}:{k}"), &p, &files, || command.map(|c| command_files(&c, &cwd)).unwrap_or_default(), None);
                    }
                    o.plan = (!calls.is_empty()).then_some(AgyPlan { idx, calls, ts });
                }
                _ => {
                    let content = j.get("content").and_then(Value::as_str);
                    if kind == "SYSTEM_MESSAGE" && content.is_some() {
                        if let Some(m) = content.and_then(|t| TASK_ID.find(t)) {
                            o.running_bg_tasks.remove(m.as_str());
                        }
                        o.transcript_open = true;
                        // What a turn it wakes up for by itself begins with (read_agy_confirmations).
                        o.wake_at = ts;
                    } else {
                        if step == "RUNNING"
                            && let Some(m) = content.and_then(|t| TASK_ID.find(t))
                        {
                            o.running_bg_tasks.insert(m.as_str().to_owned());
                        }
                        // A tool the user declined ends the turn there, with no reply after it.
                        o.transcript_open = step != "CANCELED" && !(step == "ERROR" && content.unwrap_or("").contains("user denied permission"));
                    }
                    // A tool's own step: done, it no longer waits; still running or waiting, it does. Its call's result counts.
                    if step == "DONE" || step == "ERROR" || step == "CANCELED" {
                        o.call = None;
                        if let Some(plan) = o.plan.clone() {
                            let n = idx - plan.idx - 1;
                            if kind != "SYSTEM_MESSAGE" && n >= 0 && (n as usize) < plan.calls.len() {
                                self.other_result(o, &format!("agy:{id}:{}:{n}", plan.idx), step == "DONE", ts, agy_duration(j.get("content")), None);
                            }
                        }
                    }
                    // One that started subagents says which, in the order the call asked for them (their roles, prompts).
                    let Some(plan) = &o.plan else { continue };
                    let Some(call) = agy_planned(plan, idx).filter(|c| c.get("name").and_then(Value::as_str) == Some("invoke_subagent")) else { continue };
                    let Some(text) = content else { continue };
                    let args = call.get("args").cloned().unwrap_or(Value::Null);
                    let asked: Vec<Value> = match agy_value(args.get("Subagents")) {
                        Some(Value::Array(list)) if list.iter().all(Value::is_object) && !list.is_empty() => list,
                        _ => vec![args.clone()],
                    };
                    let children: Vec<String> = text.split("\"conversationId\"").skip(1).filter_map(|c| c.split('"').filter(|p| !p.is_empty()).nth(1).map(str::to_owned)).collect();
                    for (k, child) in children.into_iter().enumerate() {
                        let spec = &asked[k.min(asked.len() - 1)];
                        o.agent_roles.insert(child, (agy_arg(spec.get("Role")).unwrap_or_default(), agy_arg(spec.get("Prompt")).unwrap_or_default()));
                    }
                }
            }
        }
        self.state_dirty = true;
    }

    /// Antigravity's subagents: its conversation's children in conversation_summaries.db, each running or done, with its
    /// role, what it was asked and the tool it's on (its steps; its transcript, read again when it changes), as Claude's
    /// subagents are shown. One waiting for the user's permission is the session's wait.
    fn read_antigravity_agents(&mut self, o: &mut OtherAI, db: &Connection, parent: &str, root: &str) {
        let now = now_ms();
        let mut views: Vec<AgentView> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut waiting: Option<Pending> = None;
        agy_rows(
            db,
            "SELECT conversation_id, title, status, agent_name, killed FROM conversation_summaries WHERE parent_conversation_id = ? ORDER BY last_modified_time DESC LIMIT 12",
            &[parent],
            |col| {
                let (id, title, status, agent, killed) = (col(0), col(1), col(2), col(3), col(4) == "1");
                seen.insert(id.clone());
                let path = format!("{root}/brain/{id}/.system_generated/logs/transcript.jsonl");
                let mtime = file_stat(&path).map_or(0.0, |s| s.1);
                // Running: its summary says so, or it goes on by itself though its turn is over (its summary says IDLE then),
                // as a subagent that set a `schedule` timer or waits on a background task does (agy_pending_work): its
                // parent's planet must not park meanwhile. One that hasn't written for six hours isn't looked into.
                let mut running = (status.ends_with("_RUNNING") || status.ends_with("_BUSY")) && !killed;
                if !running && !killed && now - mtime < 360.0 * MIN {
                    running = agy_pending_work(root, &id, o.pid, now, o.child_cpu_at);
                }
                if o.agent_logs.get(&id).is_none_or(|l| l.mtime != mtime) {
                    let log = agy_log(&path, mtime, &id);
                    self.state_dirty = true;
                    // Its calls and tokens count as the session's, as a Claude subagent's do.
                    let cwd = o.cwd.clone();
                    for u in &log.usage {
                        self.other_tokens(o, &u.key, u.ts, u.i, u.o, u.r);
                    }
                    for c in &log.calls {
                        let files: Vec<String> = c.file.iter().cloned().collect();
                        self.other_tool(o, &c.key, &c.p, &files, || c.command.as_deref().map(|x| command_files(x, &cwd)).unwrap_or_default(), Some(&id));
                    }
                    for r in &log.results {
                        self.other_result(o, &r.key, r.ok, r.ts, r.d, Some(&id));
                    }
                    o.agent_logs.insert(id.clone(), log);
                }
                if !running && let Some(plan) = o.agent_logs.get(&id).and_then(|l| l.plan.clone()) {
                    self.close_agy_calls(o, &id, &plan, root, Some(&id));
                }
                // Done more than 15 minutes ago: off the list, as Claude's.
                if !(running || now - mtime < 15.0 * MIN) {
                    return true;
                }
                let Some(log) = o.agent_logs.get(&id) else { return true };
                let mut call: Option<Pending> = None;
                let mut waits = false;
                if running && let Some(plan) = &log.plan {
                    {
                        if let Some(steps) = agy_steps(root, &id, plan.idx, Some(plan.idx)) {
                            call = steps.waiting.or(steps.open).and_then(|s| agy_call(plan, s));
                            let can_wait = call.as_ref().is_none_or(|c| !["read", "search", "edit"].contains(&c.c.as_str()));
                            waits = steps.waiting.is_some() && can_wait;
                        } else {
                            call = plan.calls.last().map(|c| agy_tool(c, plan.ts));
                        }
                    }
                }
                if waits && waiting.is_none() {
                    waiting = Some(call.clone().unwrap_or_else(|| Pending::new("Agent", "agent", t("engine.pending.step"), now)));
                }
                let asked = o.agent_roles.get(&id);
                let prompt_src = match asked {
                    Some(a) if !a.1.is_empty() => a.1.as_str(),
                    _ => log.prompt.as_str(),
                };
                let first_line = prompt_src.lines().next().map(str::to_owned);
                let desc = [asked.map(|a| a.0.clone()), Some(title.clone()), first_line, Some(agent.clone())].into_iter().flatten().find(|s| !s.is_empty()).unwrap_or_else(|| "subagent".into());
                views.push(AgentView {
                    id: id.clone(),
                    sid: o.id.clone(),
                    desc: clip(Some(&desc), 90),
                    kind: if agent == "self" { String::new() } else { agent.clone() },
                    model: o.t.model.clone(),
                    bg: true,
                    running,
                    parked: None,
                    ended: None,
                    first_ts: if log.first_ts > 0.0 { log.first_ts } else { mtime },
                    last_ts: log.last_ts.max(mtime),
                    tools: log.tools,
                    errors: log.errors,
                    web: log.web,
                    cost: 0.0,
                    tok: crate::model::Tokens { input: log.tok_in, out: log.tok_out, cr: log.tok_cache, cw: 0 },
                    pending: call.iter().cloned().collect(),
                    is_loop: false,
                    last: call,
                });
                true
            },
        );
        o.agent_logs.retain(|k, _| seen.contains(k));
        let key = |list: &[AgentView]| -> Vec<String> { list.iter().map(|a| format!("{}{}{}", a.id, a.running, a.last.as_ref().map_or("", |l| l.l.as_str()))).collect() };
        if key(&views) != key(&o.agents) || waiting.as_ref().map(|w| &w.l) != o.agent_waiting.as_ref().map(|w| &w.l) {
            self.state_dirty = true;
        }
        o.agents = views;
        o.agent_waiting = waiting;
    }
}

/// When a CLI log was started, from its name (cli-20261111_015629.log), in ms: Windows tells earlier runs' logs by it.
fn log_born(name: &str) -> Option<f64> {
    use chrono::{Local, TimeZone};
    let d = name.strip_prefix("cli-")?;
    let n = |a: usize, b: usize| d.get(a..b)?.parse::<u32>().ok();
    let date = Local.with_ymd_and_hms(d.get(0..4)?.parse().ok()?, n(4, 6)?, n(6, 8)?, n(9, 11)?, n(11, 13)?, n(13, 15)?).earliest()?;
    Some(date.timestamp() as f64 * 1000.0)
}
