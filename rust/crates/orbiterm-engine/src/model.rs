//! What the engine keeps of each session, subagent and chat (Engine/Model.swift).

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hash, Hasher};


use crate::support::CATS;
use crate::view::AgentView;

/// An id (a record's uuid, a call's name) as the day's sets keep it: 64 bits instead of its text. A busy day has tens of
/// thousands, and nothing reads them back.
pub fn id_key(id: &str) -> u64 {
    let mut h = DefaultHasher::new();
    id.hash(&mut h);
    h.finish()
}

/// The keys above are hashes already.
#[derive(Clone, Copy, Default)]
pub struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(*b);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

pub type IdMap<V> = HashMap<u64, V, BuildHasherDefault<KeyHasher>>;
pub type IdSet = HashSet<u64, BuildHasherDefault<KeyHasher>>;

/// Calls per 20 seconds, of which only the last ten minutes are ever shown.
#[derive(Clone, Debug, Default)]
pub struct Spark(Vec<(i64, i64)>);

impl Spark {
    const SHOWN: i64 = 30;

    pub fn add(&mut self, ts: f64) {
        let k = (ts / 20_000.0) as i64;
        match self.0.iter_mut().rev().find(|b| b.0 == k) {
            Some(b) => b.1 += 1,
            None => self.0.push((k, 1)),
        }
        if self.0.len() > 2 * Self::SHOWN as usize {
            let last = self.0.iter().map(|b| b.0).max().unwrap_or(k);
            self.0.retain(|b| b.0 > last - Self::SHOWN);
        }
    }

    /// The thirty counts up to `now`, the oldest first.
    pub fn shown(&self, now: f64) -> Vec<i64> {
        let last = (now / 20_000.0) as i64;
        let mut out = vec![0; Self::SHOWN as usize];
        for (k, n) in &self.0 {
            if let Some(slot) = usize::try_from(k - (last - Self::SHOWN + 1)).ok().and_then(|i| out.get_mut(i)) {
                *slot = *n;
            }
        }
        out
    }

    pub fn clear(&mut self) {
        self.0 = Vec::new();
    }
}

/// A tool call that has no result yet: name, category, label, start (ms).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pending {
    pub n: String,
    pub c: String,
    pub l: String,
    pub t: f64,
}

impl Pending {
    pub fn new(n: &str, c: &str, l: impl Into<String>, t: f64) -> Self {
        Pending { n: n.into(), c: c.into(), l: l.into(), t }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: i64,
    pub out: i64,
    pub cr: i64,
    pub cw: i64,
}

/// Counters shared by a session and its subagents (today only).
#[derive(Default)]
pub struct Track {
    pub tok: Tokens,
    pub cost: f64,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub prompts: i64,
    pub by_cat: HashMap<String, i64>,
    pub spark: Spark,
    pub pending: Vec<(String, Pending)>,
    pub last: Option<Pending>,
    pub sig: Vec<String>,
    pub model: String,
    pub end_turn: bool,
    pub first_ts: f64,
    pub last_ts: f64,
}

impl Track {
    pub fn reset_counters(&mut self) {
        self.tok = Tokens::default();
        self.cost = 0.0;
        self.tools = 0;
        self.errors = 0;
        self.web = 0;
        self.prompts = 0;
        self.by_cat.clear();
        self.spark.clear();
    }

    pub fn add_tok(&mut self, i: i64, o: i64, r: i64, w: i64) {
        self.tok.input += i;
        self.tok.out += o;
        self.tok.cr += r;
        self.tok.cw += w;
    }

    pub fn pending_get(&self, id: &str) -> Option<&Pending> {
        self.pending.iter().find(|(k, _)| k == id).map(|(_, p)| p)
    }

    pub fn pending_remove(&mut self, id: &str) {
        self.pending.retain(|(k, _)| k != id);
    }

    pub fn pending_set(&mut self, id: &str, p: Pending) {
        self.pending_remove(id);
        self.pending.push((id.to_owned(), p));
    }

    /// The last three calls were the same.
    pub fn is_loop(&self) -> bool {
        self.sig.len() >= 3 && self.sig[self.sig.len() - 3..].iter().all(|s| Some(s) == self.sig.last())
    }
}

pub struct Session {
    pub t: Track,
    pub id: String,
    pub name: String,
    pub title: String,
    pub last_prompt: String,
    pub cwd: String,
    pub branch: String,
    pub effort: String,
    /// The title came from Claude's /rename: a later AI-written one doesn't replace it.
    pub title_is_custom: bool,
    /// The AI's own title, kept under a /rename one, for when that is cleared.
    pub ai_title: String,
    pub live: bool,
    pub reg: Option<String>,
    pub waiting_for: Option<String>,
    pub status_since: f64,
    pub pid: Option<i32>,
    pub ppid: Option<i32>,
    /// `updatedAt` of the registry entry that carries this chat: of two live processes on one conversation, the one
    /// updated last carries the card.
    pub reg_updated: f64,
    pub tty: Option<String>,
    pub cpu: f64,
    pub mem: i64,
    pub kind: String,
    pub entry: String,
    pub ctx: i64,
    pub ctx_max: f64,
    pub turn_ms: f64,
    pub ended_at: f64,
    pub host_tab: Option<String>,
    /// The session this conversation continues in: Claude resumed it under a new session id.
    pub superseded_by: Option<String>,
    /// The Claude account whose registry holds it, and when its transcript last showed a rate-limit error that no later
    /// reply has followed (0 if none).
    pub account: String,
    pub limit_hit_at: f64,
    /// When the Claude process now carrying it started: a limit error from before it is not this one's.
    pub proc_started_at: f64,
}

impl Session {
    pub fn new(id: &str) -> Self {
        Session {
            t: Track::default(),
            id: id.into(),
            name: String::new(),
            title: String::new(),
            last_prompt: String::new(),
            cwd: String::new(),
            branch: String::new(),
            effort: String::new(),
            title_is_custom: false,
            ai_title: String::new(),
            live: false,
            reg: None,
            waiting_for: None,
            status_since: 0.0,
            pid: None,
            ppid: None,
            reg_updated: 0.0,
            tty: None,
            cpu: 0.0,
            mem: 0,
            kind: String::new(),
            entry: String::new(),
            ctx: 0,
            ctx_max: 0.0,
            turn_ms: 0.0,
            ended_at: 0.0,
            host_tab: None,
            superseded_by: None,
            account: String::new(),
            limit_hit_at: 0.0,
            proc_started_at: 0.0,
        }
    }
}

/// A Claude subagent (its own transcript under the session's folder, or a shell that runs another AI's CLI).
pub struct SubAgent {
    pub t: Track,
    pub key: String,
    pub id: String,
    pub sid: String,
    pub desc: String,
    pub kind: String,
    pub bg: bool,
    /// End signals (handback, task-notification, interrupted, API error, foreground result) set `ended_at`; newer work
    /// from the agent itself (`work_ts`) lifts it again, as when a finished agent is resumed with SendMessage.
    /// `in_flight`: a model call is open.
    pub ended_at: f64,
    pub work_ts: f64,
    pub in_flight: bool,
}

impl SubAgent {
    pub fn new(sid: &str, id: &str) -> Self {
        SubAgent {
            t: Track::default(),
            key: format!("{sid}:{id}"),
            id: id.into(),
            sid: sid.into(),
            desc: String::new(),
            kind: String::new(),
            bg: false,
            ended_at: 0.0,
            work_ts: 0.0,
            in_flight: false,
        }
    }

    pub fn ended(&self) -> bool {
        self.ended_at > 0.0 && self.ended_at >= self.work_ts
    }

    pub fn end(&mut self, ts: f64) {
        self.ended_at = self.ended_at.max(if ts > 0.0 { ts } else { 1.0 });
        self.in_flight = false;
    }
}

/// A transcript being read.
#[derive(Default)]
pub struct Cursor {
    pub path: String,
    /// The end of its last whole line, and how long the file was at the last look.
    pub off: u64,
    pub seen: u64,
    pub sid: Option<String>,
    pub agent_id: Option<String>,
    pub started: bool,
    /// `off` is in the middle of a line (a long file is begun near today's first record).
    pub cut: bool,
    /// Its first read is done: what comes now was just written.
    pub caught_up: bool,
}

/// An Antigravity conversation's last reply's tool calls: its step, the calls in order (each runs as one of the steps
/// right after it), when.
#[derive(Clone, Debug, Default)]
pub struct AgyPlan {
    pub idx: i64,
    pub calls: Vec<serde_json::Value>,
    pub ts: f64,
}

/// A Cursor subagent: one call of its Task tool.
#[derive(Clone, Debug, Default)]
pub struct CursorSub {
    pub id: String,
    pub call_id: String,
    pub conv: String,
    pub kind: String,
    pub desc: String,
    pub model: String,
    pub start: f64,
    pub last: f64,
    pub ended: bool,
    pub background: bool,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub tok_in: i64,
    pub tok_out: i64,
    pub tok_cache: i64,
    pub call: Option<(String, Pending)>,
    pub offset: u64,
}

pub struct AgyCall {
    pub key: String,
    pub p: Pending,
    pub file: Option<String>,
    pub command: Option<String>,
}

pub struct AgyResult {
    pub key: String,
    pub ok: bool,
    pub ts: f64,
    pub d: Option<f64>,
}

pub struct AgyUsageRow {
    pub key: String,
    pub ts: f64,
    pub i: i64,
    pub o: i64,
    pub r: i64,
}

/// What an Antigravity subagent's transcript says, read again when it changes.
#[derive(Default)]
pub struct AgyLog {
    pub mtime: f64,
    pub first_ts: f64,
    pub last_ts: f64,
    pub prompt: String,
    pub plan: Option<AgyPlan>,
    pub tools: i64,
    pub errors: i64,
    pub web: i64,
    pub tok_in: i64,
    pub tok_out: i64,
    pub tok_cache: i64,
    pub calls: Vec<AgyCall>,
    pub results: Vec<AgyResult>,
    pub usage: Vec<AgyUsageRow>,
}

/// Another AI tool running in a terminal (Codex, Antigravity, Cursor...): a session on the dashboard.
pub struct OtherAI {
    pub t: Track,
    pub id: String,
    pub tool: String,
    pub pid: i32,
    pub cwd: String,
    pub tty: Option<String>,
    pub ppid: i32,
    /// The folder Codex's latest turn runs in (its log's turn_context), which a patch's relative file names are from.
    pub codex_cwd: String,
    pub cpu: f64,
    pub mem: i64,
    pub busy: bool,
    pub busy_until: f64,
    pub status_since: f64,
    /// The status it shows (status_since is since when).
    pub shown: String,
    pub ended_at: f64,
    pub host_tab: Option<String>,
    /// A shell it runs right now, and since when.
    pub command: Option<String>,
    pub command_since: f64,
    /// When that command's shell started, and when its records last started a turn: a shell older than the turn is a
    /// server it keeps, no work of that turn.
    pub command_started: f64,
    pub turn_start: f64,
    /// What its own log tells: the log, how far it was read, when it was looked for, the turn open or over (None: no
    /// log), the tool call it waits on.
    pub log: Option<String>,
    pub log_offset: u64,
    pub log_checked: f64,
    pub turn_open: Option<bool>,
    pub call: Option<(String, Pending)>,
    /// Its own record says it waits for the user (Antigravity's step WAITING: a permission).
    pub waits_for_user: bool,
    pub conv_id: Option<String>,
    pub plan: Option<AgyPlan>,
    pub steps_known: bool,
    pub transcript_open: bool,
    pub user_step_idx: i64,
    pub wake_at: f64,
    pub running_bg_tasks: HashSet<String>,
    /// When a command it started last used the CPU.
    pub child_cpu_at: f64,
    /// When a Cursor, with everything below it, last used 8 % of the CPU or more.
    pub cursor_work_at: f64,
    pub title: String,
    pub agents: Vec<AgentView>,
    pub agent_waiting: Option<Pending>,
    pub agent_logs: HashMap<String, AgyLog>,
    pub agent_roles: HashMap<String, (String, String)>,
    pub prompt: String,
    pub effort: String,
    pub ctx: i64,
    pub ctx_max: f64,
    pub cursor_subs: HashMap<String, CursorSub>,
    pub cursor_meta_mark: f64,
    pub cursor_sub_files: HashMap<String, f64>,
    pub cursor_skip: HashSet<String>,
    pub cursor_tr_offset: HashMap<String, u64>,
    pub cursor_tr_lines: HashMap<String, i64>,
    /// Web calls Cursor's transcript showed that no hook told, still without an end: key to (start, subagent).
    pub cursor_web_open: HashMap<String, (f64, Option<String>)>,
    pub cursor_files: HashMap<String, String>,
    pub cursor_mcp_server: HashMap<String, String>,
    pub codex_token_total: Option<HashMap<String, i64>>,
    pub turns: i64,
    pub model_mark: String,
    /// Its records already in its counts, and its calls whose result is (`id_key`s).
    pub counted: IdSet,
    pub resulted: IdSet,
    /// Whether its record was seen in its first look (Antigravity's `agyTurns` and `agyConfirms` live in State).
    pub started: f64,
}

impl OtherAI {
    pub fn new(id: &str, tool: &str, pid: i32) -> Self {
        OtherAI {
            t: Track::default(),
            id: id.into(),
            tool: tool.into(),
            pid,
            cwd: String::new(),
            tty: None,
            ppid: 0,
            codex_cwd: String::new(),
            cpu: 0.0,
            mem: 0,
            busy: false,
            busy_until: 0.0,
            status_since: 0.0,
            shown: String::new(),
            ended_at: 0.0,
            host_tab: None,
            command: None,
            command_since: 0.0,
            command_started: 0.0,
            turn_start: 0.0,
            log: None,
            log_offset: 0,
            log_checked: 0.0,
            turn_open: None,
            call: None,
            waits_for_user: false,
            conv_id: None,
            plan: None,
            steps_known: false,
            transcript_open: false,
            user_step_idx: 0,
            wake_at: 0.0,
            running_bg_tasks: HashSet::new(),
            child_cpu_at: 0.0,
            cursor_work_at: 0.0,
            title: String::new(),
            agents: Vec::new(),
            agent_waiting: None,
            agent_logs: HashMap::new(),
            agent_roles: HashMap::new(),
            prompt: String::new(),
            effort: String::new(),
            ctx: 0,
            ctx_max: 0.0,
            cursor_subs: HashMap::new(),
            cursor_meta_mark: 0.0,
            cursor_sub_files: HashMap::new(),
            cursor_skip: HashSet::new(),
            cursor_tr_offset: HashMap::new(),
            cursor_tr_lines: HashMap::new(),
            cursor_web_open: HashMap::new(),
            cursor_files: HashMap::new(),
            cursor_mcp_server: HashMap::new(),
            codex_token_total: None,
            turns: 0,
            model_mark: String::new(),
            counted: IdSet::default(),
            resulted: IdSet::default(),
            started: 0.0,
        }
    }

    pub fn reset_counters(&mut self) {
        self.t.reset_counters();
        self.counted = IdSet::default();
        self.resulted = IdSet::default();
    }

    /// Whether a session of this tool is live.
    pub fn live(&self) -> bool {
        self.ended_at == 0.0
    }
}

/// One file the AIs touched today.
#[derive(Default)]
pub struct FileHeat {
    pub r: i64,
    pub w: i64,
    pub last: f64,
    /// Who wrote it, each once.
    pub editors: Vec<Editor>,
}

pub struct Editor {
    pub at: f64,
    pub sid: String,
    pub agent: Option<String>,
}

#[derive(Default)]
pub struct Minute {
    pub tools: i64,
    pub tok: i64,
    pub cost: f64,
    /// By category, in CATS' order.
    pub cats: [i64; CATS.len()],
}

/// Today's spend of one model (and the tool it ran in).
pub struct ModelAgg {
    pub model: String,
    pub priced: bool,
    pub tool: String,
    pub tok: Tokens,
    pub cost: f64,
    pub calls: i64,
}

impl ModelAgg {
    pub fn new(model: &str, priced: bool, tool: &str) -> Self {
        ModelAgg { model: model.into(), priced, tool: tool.into(), tok: Tokens::default(), cost: 0.0, calls: 0 }
    }
}

/// The day's counts.
pub struct Globals {
    pub cost: f64,
    pub saved: f64,
    pub tok: Tokens,
    pub tools: i64,
    pub errors: i64,
    pub prompts: i64,
    pub web: i64,
    pub turns: i64,
    pub turn_ms: f64,
    pub by_cat: HashMap<String, i64>,
    pub last_by_cat: HashMap<String, crate::view::LastCall>,
    pub research: Vec<crate::view::Research>,
    pub shells: Vec<crate::view::ShellCall>,
    pub ticker: Vec<crate::view::TickerItem>,
    /// By path.
    pub files: HashMap<String, FileHeat>,
    /// Files shell commands wrote, deleted or moved today, with the sessions that ran them: for Source Control only.
    pub shell_files: HashMap<String, Vec<String>>,
    pub minutes: HashMap<i64, Minute>,
    pub by_model: HashMap<String, ModelAgg>,
    /// Today's spend by project folder and model, for the spend ledger.
    pub by_project: orbiterm_usage::ledger::Day,
}

impl Default for Globals {
    fn default() -> Self {
        Globals {
            cost: 0.0,
            saved: 0.0,
            tok: Tokens::default(),
            tools: 0,
            errors: 0,
            prompts: 0,
            web: 0,
            turns: 0,
            turn_ms: 0.0,
            by_cat: CATS.iter().map(|c| ((*c).to_owned(), 0)).collect(),
            last_by_cat: HashMap::new(),
            research: Vec::new(),
            shells: Vec::new(),
            ticker: Vec::new(),
            files: HashMap::new(),
            shell_files: HashMap::new(),
            minutes: HashMap::new(),
            by_model: HashMap::new(),
            by_project: Default::default(),
        }
    }
}
