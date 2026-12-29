//! What the engine sends out. The state's JSON has exactly the keys the Swift engine sends the orbit map's page.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use crate::model::{Pending, Tokens};

/// One live-feed record (the page's `session.log`, the ticker's events): `k` is the kind (tool, result, prompt, say, sys,
/// usage, think, turn), `t` when, `s` the session, `a` the subagent.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Event {
    pub k: String,
    pub t: f64,
    pub s: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<String>,
    /// A tool's category, or a usage record's cost.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub c: Option<EventC>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub l: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub err: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cmd: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub m: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub out: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cr: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cw: Option<i64>,
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub input: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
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

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LastCall {
    pub l: String,
    pub t: f64,
    pub s: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Research {
    pub id: String,
    pub t: f64,
    pub s: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    pub kind: String,
    pub l: String,
    pub m: String,
    pub ok: Option<bool>,
    pub d: Option<f64>,
    pub hosts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShellCall {
    pub id: String,
    pub t: f64,
    pub s: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    pub l: String,
    pub cmd: String,
    pub ok: Option<bool>,
    pub d: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TickerItem {
    pub id: String,
    pub t: f64,
    pub c: String,
    pub st: String,
    pub n: String,
}

/// A subagent as the page shows it (Claude's, Antigravity's and Cursor's).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AgentView {
    pub id: String,
    pub sid: String,
    pub desc: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub model: String,
    pub bg: bool,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<bool>,
    #[serde(rename = "firstTs")]
    pub first_ts: f64,
    #[serde(rename = "lastTs")]
    pub last_ts: f64,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub cost: f64,
    pub tok: Tokens,
    pub pending: Vec<Pending>,
    #[serde(rename = "loop")]
    pub is_loop: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<Pending>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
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

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EditorView {
    pub s: String,
    pub a: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SessionView {
    pub id: String,
    pub name: String,
    pub tool: String,
    pub title: String,
    #[serde(rename = "lastPrompt")]
    pub last_prompt: String,
    pub cwd: String,
    pub branch: String,
    pub wt: Option<Value>,
    pub model: String,
    pub effort: String,
    pub status: String,
    pub live: bool,
    #[serde(rename = "statusSince")]
    pub status_since: f64,
    pub cpu: f64,
    pub mem: i64,
    pub kind: String,
    pub entry: String,
    #[serde(rename = "firstTs")]
    pub first_ts: f64,
    #[serde(rename = "lastTs")]
    pub last_ts: f64,
    pub ctx: i64,
    #[serde(rename = "ctxMax")]
    pub ctx_max: f64,
    #[serde(rename = "turnMs")]
    pub turn_ms: f64,
    pub tok: Tokens,
    pub cost: f64,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub prompts: i64,
    #[serde(rename = "byCat")]
    pub by_cat: HashMap<String, i64>,
    pub pending: Vec<Pending>,
    pub spark: Vec<i64>,
    pub flags: Vec<String>,
    pub agents: Vec<AgentView>,
    #[serde(rename = "agentsRunning")]
    pub agents_running: i64,
    #[serde(rename = "waitingFor")]
    pub waiting_for: Option<String>,
    pub tty: Option<String>,
    pub pid: Option<i64>,
    #[serde(rename = "memTree", skip_serializing_if = "Option::is_none")]
    pub mem_tree: Option<u64>,
    /// The biggest processes under it: [name, bytes].
    #[serde(rename = "memTop", skip_serializing_if = "Option::is_none")]
    pub mem_top: Option<Vec<(String, u64)>>,
    pub host: Option<String>,
    pub tab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<Pending>,
    #[serde(rename = "convId", skip_serializing_if = "Option::is_none")]
    pub conv_id: Option<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Totals {
    pub live: i64,
    /// Why no chat is live, on Windows: "noFolder", "noEntries", "notInteractive" or "notRunning".
    #[serde(rename = "liveHint")]
    pub live_hint: Option<&'static str>,
    #[serde(rename = "sessionsToday")]
    pub sessions_today: i64,
    #[serde(rename = "agentsToday")]
    pub agents_today: i64,
    #[serde(rename = "runningAgents")]
    pub running_agents: i64,
    pub cost: f64,
    pub saved: f64,
    pub tok: Tokens,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub prompts: i64,
    #[serde(rename = "cacheHit")]
    pub cache_hit: f64,
    #[serde(rename = "okRate")]
    pub ok_rate: f64,
    #[serde(rename = "avgTurn")]
    pub avg_turn: f64,
    pub turns: i64,
    #[serde(rename = "toolsPerMin")]
    pub tools_per_min: f64,
    #[serde(rename = "tokPerMin")]
    pub tok_per_min: f64,
    #[serde(rename = "costPerHour")]
    pub cost_per_hour: f64,
    #[serde(rename = "agentShare")]
    pub agent_share: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModelView {
    pub model: String,
    pub tool: String,
    pub priced: bool,
    pub cost: f64,
    pub calls: i64,
    pub tok: Tokens,
}

/// The whole picture the orbit map's page reads.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StateView {
    pub day0: f64,
    pub booted: bool,
    pub app: bool,
    pub sessions: Vec<SessionView>,
    pub totals: Totals,
    #[serde(rename = "byCat")]
    pub by_cat: HashMap<String, i64>,
    #[serde(rename = "lastByCat")]
    pub last_by_cat: HashMap<String, LastCall>,
    #[serde(rename = "pendingByCat")]
    pub pending_by_cat: HashMap<String, i64>,
    #[serde(rename = "catSpark")]
    pub cat_spark: HashMap<String, Vec<i64>>,
    #[serde(rename = "toolSpark")]
    pub tool_spark: Vec<i64>,
    #[serde(rename = "tokSpark")]
    pub tok_spark: Vec<i64>,
    #[serde(rename = "costSpark")]
    pub cost_spark: Vec<f64>,
    #[serde(rename = "byModel")]
    pub by_model: Vec<ModelView>,
    pub research: Vec<Research>,
    pub shells: Vec<ShellCall>,
    pub ticker: Vec<TickerItem>,
    pub files: Vec<FileView>,
    pub limits: Option<Value>,
    #[serde(rename = "limitsByAI")]
    pub limits_by_ai: Vec<Value>,
}

/// The first message: the state and the last events of the log.
#[derive(Clone, Debug, Serialize)]
pub struct InitView<'a> {
    pub state: &'a StateView,
    pub log: &'a [Event],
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
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ChatItem {
    pub id: String,
    pub path: String,
    pub cwd: String,
    pub mtime: f64,
    pub size: u64,
    pub title: String,
    /// The chat's own title, kept when a name given in the sidebar takes its place in `title` (search still finds it).
    #[serde(rename = "origTitle")]
    pub orig_title: String,
    #[serde(rename = "lastPrompt")]
    pub last_prompt: String,
    /// "claude", "antigravity", "codex" or "cursor".
    pub tool: String,
}
