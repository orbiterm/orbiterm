//! Antigravity (agy): its own records, read as the engine's session of it.
//!
//! Its conversation in the session's folder, newest first, from conversation_summaries.db (its title and its run status:
//! RUNNING or BUSY while it works, IDLE once it's the user's turn); that conversation's transcript.jsonl for the prompt,
//! the context and its last reply's tool calls; and its own database (conversations/<id>.db) for the steps not over yet,
//! which the transcript only gets once they're done: the tool call that runs, or one WAITING for the user's permission.
//! Its subagents (the conversation's children) show as Claude's do. Its screen redrawing while the user types is no work.

mod agents;
mod conversation;
mod log;
mod steps;

pub(crate) use log::{log_of, sent_to};
use conversation::*;
use log::*;
use steps::*;

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::sync::LazyLock;

use orbiterm_base::{paths, proc, t};
use regex::Regex;
use rusqlite::Connection;
use serde_json::Value;

use crate::claude::file_stat;
use crate::lines::LineReader;
use crate::model::{AgyCall, AgyLog, AgyPlan, AgyResult, AgyUsageRow, OtherAI, Pending, id_key};
use crate::sqlite::{agy_open, agy_rows};
use crate::state::{Job, MIN, State};
use crate::shellfiles::command_files;
use crate::support::{clip, standardize};
use orbiterm_base::now_ms;
use orbiterm_base::text::clip as clips;
use orbiterm_usage::support::int;
use orbiterm_usage::support::parse_iso;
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
    /// When the log of one was last looked for in vain, by its id.
    pub log_looked: HashMap<String, f64>,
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

static MODEL_EFFORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*\((low|medium|high|xhigh|max|thinking)\)\s*$").unwrap());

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
        if !keys.iter().any(|k| self.other_calls.get(&id_key(k)).is_some_and(|c| !c.1)) {
            return;
        }
        let Some(db) = agy_open(&format!("{root}/conversations/{id}.db")) else { return };
        let mut ended: HashMap<i64, String> = HashMap::new();
        agy_rows(&db, &format!("SELECT idx, status FROM steps WHERE idx > {} AND status NOT IN (0, 1, 2, 8, 9, 11)", plan.idx), &[], |col| {
            ended.insert(col(0).parse().unwrap_or(-1), col(1));
            true
        });
        for (k, key) in keys.iter().enumerate() {
            if self.other_calls.get(&id_key(key)).is_none_or(|c| c.1) {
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
            // Each look reads the head of every log there is: one not found in its first minute is looked for less often.
            let now = now_ms();
            if now - o.t.first_ts > MIN && self.agy.log_looked.get(&o.id).is_some_and(|at| now - at < 30_000.0) {
                return;
            }
            self.agy.log_looked.insert(o.id.clone(), now);
            let Some(log) = log_of(root, o.pid, o.t.first_ts) else { return };
            self.agy.confirms.insert(o.id.clone(), AgyConfirm { log, offset: 0, pending: None });
            self.agy.turns.insert(o.id.clone(), AgyTurn::default());
        }
        let Some(mut c) = self.agy.confirms.remove(&o.id) else { return };
        let mut turn = self.agy.turns.get(&o.id).cloned().unwrap_or_default();
        let was = c.pending.as_ref().map(|p| format!("{}:{}", p.0, p.1));
        let was_turn = turn.working;
        let log = c.log.clone();
        let read = self.new_lines(&log, c.offset, |_, raw| {
            let line = String::from_utf8_lossy(raw);
            let line = line.trim_end_matches('\r');
            let at = glog_time(line).unwrap_or_else(now_ms);
            if let Some(conv) = sent_to(line) {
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
        });
        let Some(offset) = read else {
            self.agy.confirms.insert(o.id.clone(), c);
            return;
        };
        c.offset = offset;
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
        let read = self.new_lines(&path, o.log_offset, |st, raw| st.agy_transcript_line(o, id, raw));
        let Some(offset) = read else { return };
        o.log_offset = offset;
        self.state_dirty = true;
    }

    /// One line of it.
    fn agy_transcript_line(&mut self, o: &mut OtherAI, id: &str, raw: &[u8]) {
        let Ok(j) = serde_json::from_slice::<Value>(raw) else { return };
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
                let Some(plan) = &o.plan else { return };
                let Some(call) = agy_planned(plan, idx).filter(|c| c.get("name").and_then(Value::as_str) == Some("invoke_subagent")) else { return };
                let Some(text) = content else { return };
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
}
