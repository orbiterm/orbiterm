//! What the engine sends out.

use std::collections::HashMap;

use serde_json::Value;

use crate::WorktreeInfo;
use crate::model::{Pending, Tokens};

/// One live-feed record (the page's `session.log`, the ticker's events): `k` is the kind (tool, result, prompt, say, sys,
/// usage, think, turn), `t` when, `s` the session, `a` the subagent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub k: String,
    pub t: f64,
    pub s: String,
    pub a: Option<String>,
    pub id: Option<String>,
    pub n: Option<String>,
    /// A tool's category, or a usage record's cost.
    pub c: Option<EventC>,
    pub l: Option<String>,
    pub err: Option<bool>,
    pub cmd: Option<bool>,
    pub ok: Option<bool>,
    pub d: Option<f64>,
    pub m: Option<String>,
    pub out: Option<i64>,
    pub cr: Option<i64>,
    pub cw: Option<i64>,
    pub input: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EventC {
    Cat(String),
    Cost(f64),
}

impl Event {
    pub fn new(k: &str, t: f64, s: &str, a: Option<&str>) -> Self {
        Event { k: k.into(), t, s: s.into(), a: a.map(str::to_owned), ..Default::default() }
    }

    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.l = Some(l.into());
        self
    }

    pub fn is_logged(&self) -> bool {
        matches!(self.k.as_str(), "tool" | "prompt" | "say" | "sys")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LastCall {
    pub l: String,
    pub t: f64,
    pub s: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Research {
    pub id: String,
    pub t: f64,
    pub s: String,
    pub a: Option<String>,
    pub kind: String,
    pub l: String,
    pub m: String,
    pub ok: Option<bool>,
    pub d: Option<f64>,
    pub hosts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShellCall {
    pub id: String,
    pub t: f64,
    pub s: String,
    pub a: Option<String>,
    pub l: String,
    pub cmd: String,
    pub ok: Option<bool>,
    pub d: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TickerItem {
    pub id: String,
    pub t: f64,
    pub c: String,
    pub st: String,
    pub n: String,
}

/// A subagent as the page shows it (Claude's, Antigravity's and Cursor's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentView {
    pub id: String,
    pub sid: String,
    pub desc: String,
    pub kind: String,
    pub model: String,
    pub bg: bool,
    pub running: bool,
    pub parked: Option<bool>,
    pub ended: Option<bool>,
    pub first_ts: f64,
    pub last_ts: f64,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub cost: f64,
    pub tok: Tokens,
    pub pending: Vec<Pending>,
    pub is_loop: bool,
    pub last: Option<Pending>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileView {
    pub p: String,
    pub short: String,
    pub r: i64,
    pub w: i64,
    pub last: f64,
    pub collision: bool,
    pub clash: Vec<String>,
    pub editors: Vec<EditorView>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorView {
    pub s: String,
    pub a: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionView {
    pub id: String,
    pub name: String,
    pub tool: String,
    pub title: String,
    pub last_prompt: String,
    pub cwd: String,
    pub branch: String,
    /// The linked worktree it runs in, its folders with `~`.
    pub wt: Option<WorktreeInfo>,
    pub model: String,
    pub effort: String,
    pub status: String,
    pub live: bool,
    pub status_since: f64,
    pub cpu: f64,
    pub mem: i64,
    pub kind: String,
    pub entry: String,
    pub first_ts: f64,
    pub last_ts: f64,
    pub ctx: i64,
    pub ctx_max: f64,
    pub turn_ms: f64,
    pub tok: Tokens,
    pub cost: f64,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub prompts: i64,
    pub by_cat: HashMap<String, i64>,
    pub pending: Vec<Pending>,
    pub spark: Vec<i64>,
    pub flags: Vec<String>,
    pub agents: Vec<AgentView>,
    pub agents_running: i64,
    pub waiting_for: Option<String>,
    pub tty: Option<String>,
    pub pid: Option<i64>,
    pub mem_tree: Option<u64>,
    /// The biggest processes under it: [name, bytes].
    pub mem_top: Option<Vec<(String, u64)>>,
    pub host: Option<String>,
    pub tab: Option<String>,
    pub last: Option<Pending>,
    pub conv_id: Option<Option<String>>,
    /// The session that gave this one its work.
    pub helper_of: Option<String>,
    /// It has its prompt and wasn't seen at work on it yet; and the same for a helper of this one's.
    pub helper_start: bool,
    pub helping: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Totals {
    pub live: i64,
    /// Why no chat is live, on Windows: "noFolder", "noEntries", "notInteractive" or "notRunning".
    pub live_hint: Option<&'static str>,
    pub sessions_today: i64,
    pub agents_today: i64,
    pub running_agents: i64,
    pub cost: f64,
    pub saved: f64,
    pub tok: Tokens,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub prompts: i64,
    pub cache_hit: f64,
    pub ok_rate: f64,
    pub avg_turn: f64,
    pub turns: i64,
    pub tools_per_min: f64,
    pub tok_per_min: f64,
    pub cost_per_hour: f64,
    pub agent_share: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelView {
    pub model: String,
    pub tool: String,
    pub priced: bool,
    pub cost: f64,
    pub calls: i64,
    pub tok: Tokens,
}

/// The whole picture the orbit map's page reads.
#[derive(Clone, Debug, PartialEq)]
pub struct StateView {
    pub day0: f64,
    pub booted: bool,
    pub app: bool,
    pub sessions: Vec<SessionView>,
    pub totals: Totals,
    pub by_cat: HashMap<String, i64>,
    pub last_by_cat: HashMap<String, LastCall>,
    pub pending_by_cat: HashMap<String, i64>,
    pub cat_spark: HashMap<String, Vec<i64>>,
    pub tool_spark: Vec<i64>,
    pub tok_spark: Vec<i64>,
    pub cost_spark: Vec<f64>,
    pub by_model: Vec<ModelView>,
    pub research: Vec<Research>,
    pub shells: Vec<ShellCall>,
    pub ticker: Vec<TickerItem>,
    pub files: Vec<FileView>,
    pub limits: Option<Value>,
    pub limits_by_ai: Vec<Value>,
}

/// What the native UI (chat windows, dock badge, sidebar) needs about a session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionBrief {
    pub id: String,
    pub name: String,
    pub title: String,
    pub status: String,
    pub waiting_for: Option<String>,
    pub cwd: String,
    pub live: bool,
    pub pid: Option<i32>,
    pub host: Option<String>,
    /// Id of the in-app terminal running this session, if any.
    pub tab: Option<String>,
    /// Antigravity's or Codex's saved conversation id, when this live session is one of their chats.
    pub conv_id: Option<String>,
    pub model: String,
    pub effort: String,
    /// No prompt sent yet: only then can it be moved to a worktree for nothing.
    pub fresh: bool,
    /// Another AI's status is only a guess from its CPU, its records not found yet: a change in it is no news.
    pub guessed: bool,
    /// The session that gave this one its work.
    pub helper_of: Option<String>,
    pub ctx: i64,
    pub ctx_max: f64,
    pub cost: f64,
    pub tools: i64,
    pub web: i64,
    pub errors: i64,
    pub status_since: f64,
    pub turn_ms: f64,
    pub spark: Vec<i64>,
    pub agents_running: i64,
    /// Tool running right now: name, category, label, start (ms).
    pub action_name: String,
    pub action_cat: String,
    pub action_label: String,
    pub action_since: f64,
    /// The Claude account it runs under, and whether its last reply was a rate-limit error.
    pub account: String,
    pub limit_hit: bool,
}

/// Live event for the native chat windows (tool calls, results, prompts, replies).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeEvent {
    pub sid: String,
    pub id: Option<String>,
    pub kind: String,
    pub cat: Option<String>,
    pub name: Option<String>,
    pub label: String,
    pub ok: Option<bool>,
    pub dur: Option<f64>,
    pub meta: String,
}

/// One saved conversation on disk, for the sidebar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatItem {
    pub id: String,
    pub path: String,
    pub cwd: String,
    pub mtime: f64,
    pub size: u64,
    pub title: String,
    /// The chat's own title, kept when a name given in the sidebar takes its place in `title` (search still finds it).
    pub orig_title: String,
    pub last_prompt: String,
    /// "claude", "antigravity", "codex" or "cursor".
    pub tool: String,
}
