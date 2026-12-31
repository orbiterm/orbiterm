//! Codex: its rollout log (~/.codex/sessions/<date>/rollout-....jsonl) and its approval requests.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::LazyLock;

use orbiterm_base::{t, tp};
use orbiterm_usage::codex_hooks;
use regex::Regex;
use serde_json::Value;

use crate::claude::file_stat;
use crate::model::{OtherAI, Pending, id_key};
use crate::state::State;
use crate::shellfiles::command_files;
use crate::support::{clip, home_str, is_abs, standardize};
use crate::whose::{own_rollout, resumed_rollout};
use orbiterm_base::text::{clip as clips, fnv};
use orbiterm_usage::support::int;
use orbiterm_usage::support::parse_iso;

#[derive(Default)]
pub struct CodexState {
    /// Approvals the user hasn't answered yet (Codex's hooks), by Codex session id: the command and since when (ms).
    pub waits: HashMap<String, (String, f64)>,
    /// When each Codex last logged a tool's output (an answer to them), by its id.
    pub output_at: HashMap<String, f64>,
    pub wait_pending: bool,
}

pub(crate) fn codex_sessions_root() -> String {
    format!("{}/sessions", orbiterm_base::paths::codex().to_string_lossy())
}

/// A path as Codex keeps it on Windows (its database and its logs' session_meta), without the `\\?\` it puts before a
/// folder's (not a log's).
fn plain_path(p: &str) -> String {
    if cfg!(windows) {
        if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        return p.strip_prefix(r"\\?\").unwrap_or(p).to_owned();
    }
    p.to_owned()
}

/// Whether two folders are the same one: on Windows without regard to case or the `\\?\` prefix.
pub(crate) fn same_folder(a: &str, b: &str) -> bool {
    let (x, y) = (plain_path(a), plain_path(b));
    if x.is_empty() || y.is_empty() {
        return false;
    }
    if cfg!(windows) { standardize(&x).to_lowercase() == standardize(&y).to_lowercase() } else { x == y }
}

/// A JSON string's text as it was meant, else as it stands.
fn unescape(raw: &str) -> String {
    serde_json::from_str::<String>(&format!("\"{raw}\"")).unwrap_or_else(|_| raw.to_owned())
}

static CMD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""cmd"\s*:\s*"((?:[^"\\]|\\.)*)""#).unwrap());
static SCRIPT_CMD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""?cmd"?\s*:\s*"((?:[^"\\]|\\.)*)""#).unwrap());
static SCRIPT_WORKDIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""?workdir"?\s*:\s*"((?:[^"\\]|\\.)*)""#).unwrap());
static PATCH_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\*\*\* (?:(?:Add|Update|Delete) File|Move to): ([^\n\\"]+)"#).unwrap());
/// Windows names have backslashes: only a line end or a quote ends the name.
static PATCH_LINE_WIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\*\*\* (?:(?:Add|Update|Delete) File|Move to): ([^\n"]+)"#).unwrap());
static SCRIPT_BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\n(?:\*\*\*|@@|[+\- ]|$)").unwrap());
static EXIT_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)exit[ _]code"?:?\s*(-?\d+)"#).unwrap());
static SHELL_FLAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^-(?:[a-z]*c|command)$").unwrap());

/// The text of a call's input: `input`, else `arguments`.
fn call_input(p: &Value) -> &str {
    p.get("input").and_then(Value::as_str).or_else(|| p.get("arguments").and_then(Value::as_str)).unwrap_or("")
}

/// A Codex tool call as a pending tool: its shell command, the files it patches, or what it looks up on the web.
fn codex_call(name: &str, p: &Value, at: f64) -> Pending {
    if name.contains("patch") {
        return Pending::new("Edit", "edit", t("engine.pending.patch"), at);
    }
    if name.contains("web_search") {
        let action = p.get("action");
        let what = ["query", "url"].iter().find_map(|k| action.and_then(|a| a.get(*k)).and_then(Value::as_str).filter(|s| !s.is_empty()));
        return Pending::new("WebSearch", "web", clip(Some(&what.map_or_else(|| tp("engine.pending.webSearch", &[]), str::to_owned)), 120), at);
    }
    let input = call_input(p);
    // `tools.exec_command({"cmd":"..."})`, or the older shell call's {"command":["bash","-lc","..."]}.
    let mut command = String::new();
    if let Some(m) = CMD_RE.captures(input) {
        command = unescape(&m[1]);
    } else if let Ok(j) = serde_json::from_str::<Value>(input) {
        match j.get("command") {
            Some(Value::Array(parts)) => command = parts.last().and_then(Value::as_str).unwrap_or("").to_owned(),
            // Codex on Windows (shell_command) gives it as it's typed: {"command":"Get-ChildItem"}.
            Some(Value::String(s)) => command = s.clone(),
            _ => {}
        }
    }
    Pending::new("Bash", "bash", clips(if command.is_empty() { name } else { &command }, 120), at)
}

/// Whether a Codex call went well: its shell's output says "Exit code: N" or "exit_code":N (0: it did); a patch's or
/// another's says nothing of the kind and counts as done. Newer Codex gives the output as parts of text.
fn codex_ok(output: Option<&Value>) -> bool {
    let s = match output {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts.iter().filter_map(|x| x.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"),
        Some(v @ Value::Object(_)) => v.to_string(),
        _ => String::new(),
    };
    let head: String = s.chars().take(400).collect();
    EXIT_CODE.captures(&head).and_then(|m| m[1].parse::<i64>().ok()).is_none_or(|n| n == 0)
}

/// What a Codex call changes: the files its patches add, change, move or delete ("*** Update File: ...", relative ones
/// from the turn's folder), for files.heat, and what its shell commands write or delete (commandFiles). A call is a
/// JSON object (`{"cmd": ..., "workdir": ...}`, older `{"command": [...]}`), a bare patch, or a script that calls
/// `tools.apply_patch(...)` and `tools.exec_command({cmd: ..., workdir: ...})`.
fn codex_changes(p: &Value, base: &str) -> (Vec<String>, Vec<String>) {
    let text = call_input(p);
    if text.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let absolute = |f: &str, dir: &str| -> String {
        let f = f.trim();
        let path = if f == "~" || f.starts_with("~/") || f.starts_with("~\\") {
            format!("{}{}", home_str(), &f[1..])
        } else if is_abs(f) || dir.is_empty() {
            f.to_owned()
        } else {
            format!("{dir}/{f}")
        };
        if is_abs(&path) { standardize(&path) } else { path }
    };
    let mut files = Vec::new();
    // In a script the patch is a string: its line ends are `\n` there, and it ends at the closing quote. Only in a
    // patch: a command that merely searches for "*** Update File: x" changes nothing.
    if text.contains("*** Begin Patch") {
        let bare = text.trim_start().starts_with("*** Begin Patch");
        let re: &Regex = if cfg!(windows) { &PATCH_LINE_WIN } else { &PATCH_LINE };
        for m in re.captures_iter(text) {
            let raw = &m[1];
            let name = if cfg!(windows) && !bare {
                let cut = SCRIPT_BREAK.find(raw).map_or(raw, |b| &raw[..b.start()]);
                cut.replace("\\\\", "\\")
            } else {
                raw.to_owned()
            };
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            // A relative name with no folder to start from is left out (it would be taken from the app's own folder).
            let file = absolute(name, base);
            if is_abs(&file) {
                files.push(file);
            }
        }
    }
    let mut shell = Vec::new();
    if let Some(j) = serde_json::from_str::<Value>(text).ok().filter(Value::is_object) {
        let mut command = j.get("cmd").and_then(Value::as_str).or_else(|| j.get("command").and_then(Value::as_str)).unwrap_or("").to_owned();
        if let Some(parts) = j.get("command").and_then(Value::as_array).filter(|a| !a.is_empty() && a.iter().all(Value::is_string)) {
            // `["bash", "-lc", "..."]` runs a script; anything else is one command and its words (quoted: a patch's
            // lines are no commands).
            let words: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
            let flag = if words.len() >= 3 { words[words.len() - 2] } else { "" };
            command = if SHELL_FLAG.is_match(flag) {
                words[words.len() - 1].to_owned()
            } else {
                words.iter().map(|w| format!("'{}'", w.replace('\'', r"'\''"))).collect::<Vec<_>>().join(" ")
            };
        }
        let dir = j.get("workdir").and_then(Value::as_str).filter(|w| !w.is_empty()).map_or_else(|| base.to_owned(), |w| absolute(w, base));
        if !command.is_empty() {
            shell.extend(command_files(&command, &dir));
        }
    } else {
        for chunk in text.split("exec_command(").skip(1) {
            let Some(c) = SCRIPT_CMD.captures(chunk) else { continue };
            let command = unescape(&c[1]);
            let dir = SCRIPT_WORKDIR.captures(chunk).map(|w| unescape(&w[1])).filter(|w| !w.is_empty()).map_or_else(|| base.to_owned(), |w| absolute(&w, base));
            shell.extend(command_files(&command, &dir));
        }
    }
    (files, shell)
}

/// The newest unclaimed Codex log of the last week begun in `cwd` and written since `since` (seconds). A log belongs to
/// one live process: without `excluding`, two Codex chats in the same folder both followed whichever wrote last.
fn codex_log(cwd: &str, since: f64, excluding: &HashSet<String>, saved: &[String]) -> Option<String> {
    use chrono::{Duration, Local};
    let root = codex_sessions_root();
    let mut paths: Vec<String> = Vec::new();
    for back in 0..7 {
        let day = Local::now() - Duration::days(back);
        let dir = format!("{root}/{}", day.format("%Y/%m/%d"));
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".jsonl") {
                paths.push(format!("{dir}/{name}"));
            }
        }
    }
    // The folder's saved conversations too: `codex resume` of an older one writes on in its log of that day.
    for s in saved {
        if !paths.contains(s) {
            paths.push(s.clone());
        }
    }
    let mut found: Option<(String, f64, f64)> = None;
    for path in paths {
        if excluding.contains(&path) {
            continue;
        }
        let Some((_, mtime_ms)) = file_stat(&path) else { continue };
        let mtime = mtime_ms / 1000.0;
        if mtime < since - 5.0 {
            continue;
        }
        let Ok(mut fh) = std::fs::File::open(&path) else { continue };
        let mut head = vec![0u8; 64 << 10];
        let n = fh.read(&mut head).unwrap_or(0);
        head.truncate(n);
        let Some(first) = head.split(|b| *b == b'\n').next() else { continue };
        let Ok(j) = serde_json::from_slice::<Value>(first) else { continue };
        let Some(c) = j.get("payload").and_then(|p| p.get("cwd")).and_then(Value::as_str) else { continue };
        if !same_folder(c, cwd) {
            continue;
        }
        // When the chat began. The line's own time is when the log was first written: with the first message, which may be long after,
        // and then two Codex chats in one folder took each other's logs.
        let began = j.get("payload").and_then(|p| p.get("timestamp")).or_else(|| j.get("timestamp"));
        let created = parse_iso(began.and_then(Value::as_str));
        let score = if created > 0.0 { (created / 1000.0 - since).abs() } else { (mtime - since).abs() };
        if found.as_ref().is_none_or(|(_, s, m)| score < *s || (score == *s && mtime > *m)) {
            found = Some((path, score, mtime));
        }
    }
    found.map(|f| f.0)
}

impl State {
    /// Codex's own log: its turn open or over, the tool call it's on, the prompt, the context and the model. Matched to
    /// the process by its folder and start, looked for again every 30 s until found; read on from where it was.
    pub(crate) fn read_codex_log(&mut self, o: &mut OtherAI, cwd: &str, since: f64, now: f64) {
        if o.codex_alone {
            self.follow_own_codex_log(o, since, now);
        } else if o.log.is_none() && now - o.log_checked > 30_000.0 {
            o.log_checked = now;
            let claimed: HashSet<String> = self.others.values().filter(|x| x.id != o.id && x.ended_at == 0.0).filter_map(|x| x.log.clone()).collect();
            // A saved conversation resumed here keeps writing its old log, which may sit in a day older than a week.
            let folder = standardize(cwd);
            let saved: Vec<String> = self.history.values().filter(|h| h.tool == "codex" && h.cwd == folder).map(|h| h.path.clone()).collect();
            if let Some(path) = resumed_rollout(o.pid).or_else(|| codex_log(cwd, since, &claimed, &saved)) {
                o.log = Some(path);
                o.log_offset = 0;
            }
        }
        let Some(path) = o.log.clone() else { return };
        // A long log: its last 2 MB tell enough.
        let mut newest: f64 = 0.0;
        let read = self.new_lines(&path, o.log_offset, |st, line| newest = newest.max(st.codex_log_line(o, &path, line)));
        let Some(offset) = read else { return };
        o.log_offset = offset;
        // A turn cut off by the end of an earlier Codex (a restart) isn't running in this one, which only opened its conversation.
        if o.turn_open == Some(true) && newest > 0.0 && newest < o.t.first_ts {
            o.turn_open = Some(false);
            o.call = None;
        }
        self.state_dirty = true;
    }

    /// One without the background service writes its log itself: no guess, and another conversation begun in it (/new) is followed.
    fn follow_own_codex_log(&mut self, o: &mut OtherAI, since: f64, now: f64) {
        if now - o.log_checked <= if o.log.is_none() { 900.0 } else { 5_000.0 } {
            return;
        }
        o.log_checked = now;
        let Some(path) = own_rollout(o.pid, since * 1000.0, o.log.as_deref()) else { return };
        if o.log.as_ref() == Some(&path) {
            return;
        }
        if o.log.is_some() {
            (o.turn_open, o.call, o.codex_token_total) = (None, None, None);
            o.prompt.clear();
        }
        o.log = Some(path);
        o.log_offset = 0;
        self.state_dirty = true;
    }

    /// One line of it, and when it was written (0: it doesn't say).
    fn codex_log_line(&mut self, o: &mut OtherAI, path: &str, line: &[u8]) -> f64 {
        let Ok(j) = serde_json::from_slice::<Value>(line) else { return 0.0 };
        let Some(p) = j.get("payload").filter(|p| p.is_object()) else { return 0.0 };
        let ts = parse_iso(j.get("timestamp").and_then(Value::as_str));
        self.codex_log_entry(o, path, &j, p, ts);
        ts
    }

    fn codex_log_entry(&mut self, o: &mut OtherAI, path: &str, j: &Value, p: &Value, ts: f64) {
        // A line's own name for the day's counts: its log, and when in it. A turn's prompt and answers are named by
        // the turn and what they say: Codex writes each as an event, as an item, or (some versions) both.
        let at = format!("codex:{path}:{}", j.get("timestamp").and_then(Value::as_str).unwrap_or(""));
        let turn = format!("codex:{path}:turn{}", o.turns);
        let outer = j.get("type").and_then(Value::as_str).unwrap_or("");
        let inner = p.get("type").and_then(Value::as_str);
        match (outer, inner) {
            ("event_msg", Some("task_started")) => {
                o.turn_open = Some(true);
                o.turn_start = ts;
                o.call = None;
                o.turns += 1;
            }
            ("event_msg", Some("task_complete" | "turn_aborted")) => {
                o.turn_open = Some(false);
                o.call = None;
            }
            ("event_msg", Some("item_completed")) => {
                let item = p.get("item");
                let Some(text) = item.and_then(|i| i.get("content")).and_then(Value::as_array).and_then(|c| c.iter().find_map(|x| x.get("text").and_then(Value::as_str))) else { return };
                match item.and_then(|i| i.get("type")).and_then(Value::as_str) {
                    Some("UserMessage") => {
                        o.prompt = clips(text, 200);
                        self.other_text(o, &format!("{turn}:in"), "prompt", text, ts);
                    }
                    Some("AgentMessage") => self.other_text(o, &format!("{turn}:say:{}", fnv(text)), "say", text, ts),
                    _ => {}
                }
            }
            ("event_msg", Some("user_message")) => {
                // Older Codex logs write the prompt this way.
                let Some(text) = p.get("message").and_then(Value::as_str).filter(|m| !m.trim().is_empty()) else { return };
                o.prompt = clips(text.trim(), 200);
                self.other_text(o, &format!("{turn}:in"), "prompt", text, ts);
            }
            ("event_msg", Some("agent_message")) => {
                if let Some(text) = p.get("message").and_then(Value::as_str) {
                    self.other_text(o, &format!("{turn}:say:{}", fnv(text)), "say", text, ts);
                }
            }
            ("event_msg", Some("token_count")) => {
                let info = p.get("info");
                if let Some(last) = info.and_then(|i| i.get("last_token_usage")).filter(|l| l.is_object()) {
                    o.ctx = int(last.get("input_tokens"));
                    // Its input counts the cached part too: the rest is what was new.
                    let cached = int(last.get("cached_input_tokens"));
                    let total: Option<HashMap<String, i64>> = info
                        .and_then(|i| i.get("total_token_usage"))
                        .and_then(Value::as_object)
                        .and_then(|m| m.iter().map(|(k, v)| v.as_i64().map(|n| (k.clone(), n))).collect());
                    if total.is_none() || total != o.codex_token_total {
                        self.other_tokens(o, &format!("{at}:tok"), ts, (int(last.get("input_tokens")) - cached).max(0), int(last.get("output_tokens")), cached);
                    }
                    o.codex_token_total = total;
                }
                if let Some(window) = info.and_then(|i| i.get("model_context_window")).and_then(Value::as_f64) {
                    o.ctx_max = window;
                }
            }
            ("event_msg", Some("thread_settings_applied")) => {
                if let Some(m) = p.get("thread_settings").and_then(|s| s.get("model")).and_then(Value::as_str) {
                    o.t.model = m.to_owned();
                }
            }
            ("session_meta", _) => {
                if let Some(c) = p.get("cwd").and_then(Value::as_str).filter(|c| !c.is_empty()) {
                    o.codex_cwd = c.to_owned();
                }
            }
            ("turn_context", _) => {
                if let Some(c) = p.get("cwd").and_then(Value::as_str).filter(|c| !c.is_empty()) {
                    o.codex_cwd = c.to_owned();
                }
                // Older Codex logs give the model with every turn instead.
                if let Some(m) = p.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()) {
                    o.t.model = m.to_owned();
                }
            }
            ("response_item", Some(kind)) if kind.ends_with("_call_output") => {
                let call_id = p.get("call_id").and_then(Value::as_str);
                let key = format!("codex:{}", call_id.unwrap_or(&at));
                if call_id.is_some() && o.call.as_ref().map(|c| c.0.as_str()) == call_id {
                    o.call = None;
                }
                let e = self.codex.output_at.entry(o.id.clone()).or_insert(0.0);
                *e = e.max(ts);
                let d = self.other_calls.get(&id_key(&key)).map(|c| (ts - c.0.t).max(0.0));
                self.other_result(o, &key, codex_ok(p.get("output")), ts, d, None);
            }
            ("response_item", Some("web_search_call")) => {
                // Logged once the search is over, with no output line to end it: nothing left running.
                let call_id = p.get("call_id").and_then(Value::as_str);
                let key = format!("codex:{}", call_id.unwrap_or(&at));
                let call = codex_call("web_search_call", p, ts);
                self.other_tool(o, &key, &call, &[], Vec::new, None);
                if p.get("status").and_then(Value::as_str) != Some("completed") {
                    o.call = Some((call_id.unwrap_or("").to_owned(), call));
                } else {
                    self.other_result(o, &key, true, ts, None, None);
                }
            }
            ("response_item", Some(kind)) if kind.ends_with("_call") => {
                let call_id = p.get("call_id").and_then(Value::as_str);
                let key = format!("codex:{}", call_id.unwrap_or(&at));
                let call = codex_call(p.get("name").and_then(Value::as_str).unwrap_or(kind), p, ts);
                o.call = Some((call_id.unwrap_or("").to_owned(), call.clone()));
                // Today's Codex runs its tools inside an `exec` script (tools.apply_patch, tools.exec_command): a
                // patch or a command is looked for in any call, not only in one named for it.
                let base = if o.codex_cwd.is_empty() { o.cwd.clone() } else { o.codex_cwd.clone() };
                let (patched, shell) = codex_changes(p, &base);
                self.other_tool(o, &key, &call, &patched, || shell, None);
            }
            _ => {}
        }
    }

    /// Codex's approval requests still waiting for the user: its hook's, less those its own log says were answered.
    pub(crate) fn refresh_codex_waits(&mut self) {
        let mut waits: HashMap<String, (String, f64)> = codex_hooks::waiting().into_iter().map(|(k, w)| (k, (w.command, w.since))).collect();
        let answered: Vec<(String, f64)> = waits.iter().filter(|(s, w)| codex_hooks::answered(s, w.1)).map(|(s, w)| (s.clone(), w.1)).collect();
        for (session, since) in answered {
            waits.remove(&session);
            codex_hooks::drop_request(&session, since);
        }
        if waits != self.codex.waits {
            self.state_dirty = true;
        }
        self.codex.waits = waits;
    }

    /// What a Codex waits for the user to approve: its session's request, until it's answered. Codex's own hooks drop it
    /// once the tool ran, the turn stopped or was interrupted, or a new prompt came; before those, a command it started
    /// after the request (allowed: a long one would keep the request on screen until it ends), a tool's output in its log
    /// after it (allowed and done, or denied), or a new turn answer it too.
    pub(crate) fn codex_wait(&self, o: &OtherAI) -> Option<String> {
        let session = codex_hooks::session_of_log(o.log.as_deref()?)?;
        let (command, since) = self.codex.waits.get(&session)?;
        if o.command_started > *since || self.codex.output_at.get(&o.id).copied().unwrap_or(0.0) > *since || o.turn_start > *since {
            return None;
        }
        Some(command.clone())
    }
}
