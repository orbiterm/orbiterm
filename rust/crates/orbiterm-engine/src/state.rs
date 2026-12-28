//! The engine's state and the counting every reader shares: events, the day's rings, files, and the other AIs' calls,
//! replies and prompts (the helpers of RadarEngine.swift's "the other AI tools' work, counted as Claude's is").

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use async_channel::Sender;
use serde_json::Value;

use crate::agy::AgyState;
use crate::codex::CodexState;
use crate::cursor::CursorState;
use crate::history::HistoryState;
use crate::model::{Cursor, FileHeat, Globals, Minute, ModelAgg, OtherAI, Pending, Session, SubAgent};
use crate::support::{clips, day_start, now_ms, redact};
use crate::usage_glue::UsageState;
use crate::view::{ChatItem, Event, EventC, LastCall, NativeEvent, Research, SessionBrief, ShellCall, StateView, TickerItem};
use crate::Host;

pub const MIN: f64 = 60_000.0;

/// What the engine tells the app. The JSON strings are for the orbit map's page, the typed values for native windows.
#[derive(Clone, Debug)]
pub enum EngineEvent {
    /// The first state and the last events of the log.
    Init { state: std::sync::Arc<StateView>, log: Vec<Event>, json: String },
    /// A changed state, and what the native UI needs of each session (the list is empty only for the first state).
    State { state: std::sync::Arc<StateView>, briefs: Vec<SessionBrief>, json: String },
    /// A batch of live-feed records.
    Events { events: Vec<Event>, json: String },
    /// The same, for the chat windows (the main session's tool calls, results, prompts, replies).
    NativeEvents(Vec<NativeEvent>),
    /// The saved chats for the sidebar.
    History(Vec<ChatItem>),
}

/// Work the engine's thread does later (the debounces of the Swift engine's `queue.asyncAfter`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    RegistryChanged,
    AgyChanged,
    HistoryChanged,
    CodexChanged,
    CursorChanged,
    CodexWaitChanged,
    FlushEvents,
    ReadLedger,
}

pub struct State {
    pub(crate) host: std::sync::Arc<dyn Host>,
    pub(crate) out: Sender<EngineEvent>,
    pub(crate) projects: String,
    pub(crate) booted: bool,
    pub(crate) init_wanted: bool,
    pub(crate) day0: f64,
    pub(crate) sessions: HashMap<String, Session>,
    pub(crate) agents: HashMap<String, SubAgent>,
    pub(crate) cursors: HashMap<String, Cursor>,
    pub(crate) seen_msg: HashSet<String>,
    /// Session of every record uuid seen: a session repeating another one's records continues that chat.
    pub(crate) rec_owner: HashMap<String, String>,
    pub(crate) agent_hints: HashMap<String, (String, String)>,
    /// Bash tool uses that spawn another AI CLI: tool_use id to the SubAgent key holding the drone on the orbit.
    pub(crate) external_bash_agent: HashMap<String, String>,
    /// End signals that reached an agent's key before its own transcript did.
    pub(crate) early_ends: HashMap<String, f64>,
    pub(crate) log: Vec<Event>,
    pub(crate) outbox: Vec<Event>,
    pub(crate) g: Globals,
    pub(crate) app_shells: HashMap<i32, String>,
    /// Sessions ended from a chat window, by the pid of the Claude that was ended (0 if none ran).
    pub(crate) dismissed: HashMap<String, i32>,
    pub(crate) history: HashMap<String, ChatItem>,
    pub(crate) last_scan: f64,
    /// Registry file name to what it said last time: (mtime, session id, pid, chat).
    pub(crate) reg_cache: HashMap<String, (f64, String, i32, bool)>,
    pub(crate) cpu_seen: HashMap<i32, (u64, f64)>,
    pub(crate) others: HashMap<String, OtherAI>,
    pub(crate) other_cpu: HashMap<i32, (u64, f64)>,
    /// What of their records today's counts already have, and their calls by name, for their results.
    pub(crate) other_seen: HashSet<String>,
    pub(crate) other_calls: HashMap<String, (Pending, bool)>,
    pub(crate) other_chats_today: HashSet<String>,
    pub(crate) other_agents_today: HashSet<String>,
    pub(crate) state_dirty: bool,
    pub(crate) last_state_json: String,
    pub(crate) last_state_at: f64,
    pub(crate) last_busy_pids: HashSet<i32>,
    pub(crate) usage: UsageState,
    pub(crate) codex: CodexState,
    pub(crate) agy: AgyState,
    pub(crate) cursor: CursorState,
    #[allow(dead_code)]
    pub(crate) hist: HistoryState,
    pub(crate) jobs: Vec<(Instant, Job)>,
    pub(crate) acct_limits: HashMap<String, (f64, Option<Value>)>,
    pub(crate) limits: (f64, Option<Value>),
    /// Back to the engine's thread: what helper threads found.
    pub(crate) cmd: std::sync::mpsc::Sender<crate::engine::Cmd>,
}

impl State {
    pub(crate) fn new(host: std::sync::Arc<dyn Host>, out: Sender<EngineEvent>, cmd: std::sync::mpsc::Sender<crate::engine::Cmd>) -> Self {
        let projects = format!("{}/projects", crate::support::claude_dir());
        State {
            host,
            out,
            projects,
            booted: false,
            init_wanted: false,
            day0: day_start(),
            sessions: HashMap::new(),
            agents: HashMap::new(),
            cursors: HashMap::new(),
            seen_msg: HashSet::new(),
            rec_owner: HashMap::new(),
            agent_hints: HashMap::new(),
            external_bash_agent: HashMap::new(),
            early_ends: HashMap::new(),
            log: Vec::new(),
            outbox: Vec::new(),
            g: Globals::default(),
            app_shells: HashMap::new(),
            dismissed: HashMap::new(),
            history: HashMap::new(),
            last_scan: 0.0,
            reg_cache: HashMap::new(),
            cpu_seen: HashMap::new(),
            others: HashMap::new(),
            other_cpu: HashMap::new(),
            other_seen: HashSet::new(),
            other_calls: HashMap::new(),
            other_chats_today: HashSet::new(),
            other_agents_today: HashSet::new(),
            state_dirty: true,
            last_state_json: String::new(),
            last_state_at: 0.0,
            last_busy_pids: HashSet::new(),
            usage: UsageState::load(),
            codex: CodexState::default(),
            agy: AgyState::default(),
            cursor: CursorState::default(),
            hist: HistoryState::default(),
            jobs: Vec::new(),
            acct_limits: HashMap::new(),
            limits: (-1.0, None),
            cmd,
        }
    }

    /// Runs `job` after `secs`, unless the same job is already waiting (the Swift engine's `...Pending` flags).
    pub(crate) fn after(&mut self, secs: f64, job: Job) {
        if self.jobs.iter().any(|(_, j)| *j == job) {
            return;
        }
        self.jobs.push((Instant::now() + Duration::from_secs_f64(secs), job));
    }

    /// Takes one of the other AIs out of the map for the time of `f`, so `f` can change it and the engine together.
    pub(crate) fn with_other<R>(&mut self, id: &str, f: impl FnOnce(&mut State, &mut OtherAI) -> R) -> Option<R> {
        let mut o = self.others.remove(id)?;
        let r = f(self, &mut o);
        self.others.insert(id.to_owned(), o);
        Some(r)
    }

    /// Ids of the live ones of a tool, oldest first.
    pub(crate) fn live_others(&self, tool: &str) -> Vec<String> {
        let mut list: Vec<&OtherAI> = self.others.values().filter(|o| o.tool == tool && o.ended_at == 0.0).collect();
        list.sort_by(|a, b| a.t.first_ts.total_cmp(&b.t.first_ts));
        list.into_iter().map(|o| o.id.clone()).collect()
    }

    pub(crate) fn codex_running(&self) -> bool {
        self.others.values().any(|o| o.tool == "Codex" && o.ended_at == 0.0)
    }

    pub(crate) fn agy_running(&self) -> bool {
        self.others.values().any(|o| o.tool == "Antigravity" && o.ended_at == 0.0)
    }

    // MARK: lookup helpers

    pub(crate) fn session(&mut self, sid: &str) -> &mut Session {
        self.sessions.entry(sid.to_owned()).or_insert_with(|| Session::new(sid))
    }

    pub(crate) fn agent(&mut self, sid: &str, aid: &str) -> &mut SubAgent {
        let key = format!("{sid}:{aid}");
        if !self.agents.contains_key(&key) {
            let mut a = SubAgent::new(sid, aid);
            if let Some(t) = self.early_ends.remove(&key) {
                a.end(t);
            }
            self.agents.insert(key.clone(), a);
        }
        self.agents.get_mut(&key).expect("just inserted")
    }

    pub(crate) fn minute(&mut self, ts: f64) -> &mut Minute {
        self.g.minutes.entry((ts / MIN) as i64).or_default()
    }

    // MARK: events

    /// A record for the live feed. Only today's count, and only once the first index is done.
    pub(crate) fn emit(&mut self, e: Event, today: bool) {
        if !today {
            return;
        }
        if e.k == "result" {
            if let Some(id) = &e.id
                && let Some(entry) = self.log.iter_mut().rev().find(|x| x.k == "tool" && x.id.as_ref() == Some(id)) {
                    entry.ok = e.ok;
                    if e.d.is_some() {
                        entry.d = e.d;
                    }
                    entry.m = e.m.clone();
                }
        } else if e.is_logged() {
            self.log.push(e.clone());
            if self.booted && self.log.len() > 240 {
                self.log.remove(0);
            }
        }
        if !self.booted {
            return;
        }
        self.outbox.push(e);
        self.state_dirty = true;
        self.after(0.12, Job::FlushEvents);
    }

    /// Rings fill out of order while boot reads file after file, so they are trimmed by time once at the end.
    pub(crate) fn settle_rings(&mut self) {
        self.log.sort_by(|a, b| a.t.total_cmp(&b.t));
        if self.log.len() > 240 {
            self.log.drain(..self.log.len() - 240);
        }
        fn keep<T>(v: &mut Vec<T>, n: usize, t: impl Fn(&T) -> f64) {
            v.sort_by(|a, b| t(a).total_cmp(&t(b)));
            if v.len() > n {
                v.drain(..v.len() - n);
            }
        }
        keep(&mut self.g.research, 60, |r| r.t);
        keep(&mut self.g.shells, 40, |r| r.t);
        keep(&mut self.g.ticker, 200, |r| r.t);
    }

    pub(crate) fn ring_trim<T>(booted: bool, v: &mut Vec<T>, n: usize) {
        if booted && v.len() > n {
            v.remove(0);
        }
    }

    // MARK: files

    /// Files a shell command wrote, deleted or moved: their repos are listed in Source Control when they have changes.
    pub(crate) fn touch_shell(&mut self, sid: &str, files: &[String]) {
        for f in files {
            if !self.g.shell_files.contains_key(f) {
                if self.g.shell_files.len() >= 3000 {
                    break;
                }
                self.g.shell_files.insert(f.clone(), Vec::new());
            }
            let list = self.g.shell_files.get_mut(f).expect("inserted");
            if !list.iter().any(|s| s == sid) {
                list.push(sid.to_owned());
            }
        }
    }

    pub(crate) fn touch_file(&mut self, fp: &str, name: &str, sid: &str, aid: Option<&str>, ts: f64) {
        let f = self.g.files.entry(fp.to_owned()).or_insert_with(|| FileHeat::new(fp));
        if name == "Read" || name == "NotebookRead" {
            f.r += 1;
        } else {
            f.w += 1;
            let key = aid.map_or_else(|| sid.to_owned(), |a| format!("{sid}:{a}"));
            f.editors.insert(key, (ts, sid.to_owned(), aid.map(str::to_owned)));
        }
        f.last = ts;
    }

    // MARK: the other AI tools' work, counted as Claude's is

    // Every panel Claude's calls fill (tool.mix, the ticker, research.feed, files.heat, session.log, the card's tools, web
    // and errors, the tokens) gets Codex's, Antigravity's and Cursor's too, from their own records. Each call, prompt or
    // reply has a name of its own (`key`), so a record read again counts nothing twice; only today's count, as Claude's.
    // `aid`: the subagent it's from, if any.

    /// Whether `key` is new to the day's counts (`.0`) and to the session's (`.1`); either way it's counted from here.
    pub(crate) fn other_once(&mut self, o: &mut OtherAI, key: &str) -> (bool, bool) {
        (self.other_seen.insert(key.to_owned()), o.counted.insert(key.to_owned()))
    }

    /// A tool call, on `files` if it reads or edits some, and on the files its shell command changes (`shell`: worked out
    /// only for a call not seen yet; a subagent's log is read again whole).
    pub(crate) fn other_tool(&mut self, o: &mut OtherAI, key: &str, p: &Pending, files: &[String], shell: impl FnOnce() -> Vec<String>, aid: Option<&str>) {
        let ts = p.t;
        let c = p.c.as_str();
        if ts < self.day0 {
            return;
        }
        if o.counted.insert(key.to_owned()) {
            o.t.tools += 1;
            *o.t.by_cat.entry(c.to_owned()).or_default() += 1;
            if c == "web" {
                o.t.web += 1;
            }
            *o.t.spark.entry((ts / 20_000.0) as i64).or_default() += 1;
            self.state_dirty = true;
        }
        if self.other_calls.contains_key(key) {
            return;
        }
        self.other_calls.insert(key.to_owned(), (p.clone(), false));
        self.g.tools += 1;
        *self.g.by_cat.entry(c.to_owned()).or_default() += 1;
        self.note_last_call(c, &p.l, ts, &o.id);
        let mb = self.minute(ts);
        mb.tools += 1;
        *mb.cats.entry(c.to_owned()).or_default() += 1;
        self.g.ticker.push(TickerItem { id: key.into(), t: ts, c: c.into(), st: "run".into(), n: p.n.clone() });
        Self::ring_trim(self.booted, &mut self.g.ticker, 200);
        if c == "web" {
            self.g.web += 1;
            self.g.research.push(Research {
                id: key.into(),
                t: ts,
                s: o.id.clone(),
                a: aid.map(str::to_owned),
                kind: if p.n == "WebSearch" { "search" } else { "fetch" }.into(),
                l: p.l.clone(),
                m: String::new(),
                ok: None,
                d: None,
                hosts: Vec::new(),
            });
            Self::ring_trim(self.booted, &mut self.g.research, 60);
        }
        if c == "bash" {
            self.g.shells.push(ShellCall { id: key.into(), t: ts, s: o.id.clone(), a: aid.map(str::to_owned), l: p.l.clone(), cmd: p.l.clone(), ok: None, d: None });
            Self::ring_trim(self.booted, &mut self.g.shells, 40);
        }
        for f in files {
            self.touch_file(f, if c == "read" { "Read" } else { "Edit" }, &o.id, aid, ts);
        }
        let changed = shell();
        self.touch_shell(&o.id, &changed);
        let mut e = Event::new("tool", ts, &o.id, aid);
        e.id = Some(key.into());
        e.n = Some(p.n.clone());
        e.c = Some(EventC::Cat(c.into()));
        e.l = Some(p.l.clone());
        self.emit(e, true);
    }

    pub(crate) fn note_last_call(&mut self, cat: &str, label: &str, ts: f64, sid: &str) {
        if self.g.last_by_cat.get(cat).is_none_or(|l| ts >= l.t) {
            self.g.last_by_cat.insert(cat.to_owned(), LastCall { l: label.to_owned(), t: ts, s: sid.to_owned() });
        }
    }

    /// A call over: a failed one counts as an error; the ticker, research.feed, the shells and session.log get how it went.
    pub(crate) fn other_result(&mut self, o: &mut OtherAI, key: &str, ok: bool, ts: f64, d: Option<f64>, aid: Option<&str>) {
        if o.counted.contains(key) && o.resulted.insert(key.to_owned()) && !ok {
            o.t.errors += 1;
            self.state_dirty = true;
        }
        let Some((call, done)) = self.other_calls.get_mut(key) else { return };
        if *done {
            return;
        }
        *done = true;
        let call = call.clone();
        if !ok {
            self.g.errors += 1;
        }
        if let Some(t) = self.g.ticker.iter_mut().rev().find(|t| t.id == key) {
            t.st = if ok { "ok" } else { "err" }.into();
        }
        if let Some(r) = self.g.research.iter_mut().rev().find(|r| r.id == key) {
            r.ok = Some(ok);
            r.d = d;
        }
        if let Some(s) = self.g.shells.iter_mut().rev().find(|s| s.id == key) {
            s.ok = Some(ok);
            s.d = d;
        }
        let mut e = Event::new("result", ts, &o.id, aid);
        e.id = Some(key.into());
        e.ok = Some(ok);
        e.m = Some(String::new());
        e.n = Some(call.n.clone());
        e.c = Some(EventC::Cat(call.c.clone()));
        e.d = d;
        self.emit(e, true);
    }

    /// A reply's tokens: the day's (the top bar, spend.ledger's line of the model, at no price: none is listed) and the card's.
    pub(crate) fn other_tokens(&mut self, o: &mut OtherAI, key: &str, ts: f64, i: i64, out: i64, r: i64) {
        if ts < self.day0 || i + out + r <= 0 {
            return;
        }
        let (all, mine) = self.other_once(o, key);
        if mine {
            o.t.add_tok(i, out, r, 0);
        }
        self.state_dirty = true;
        if !all {
            return;
        }
        self.g.tok.input += i;
        self.g.tok.out += out;
        self.g.tok.cr += r;
        // Its own row in spend.ledger: keyed by the tool too, as another tool may name a model the same way.
        let mk = if o.t.model.is_empty() { o.tool.clone() } else { o.t.model.clone() };
        let bm = self.g.by_model.entry(format!("{}|{mk}", o.tool)).or_insert_with(|| ModelAgg::new(&mk, false, &o.tool));
        bm.tok.input += i;
        bm.tok.out += out;
        bm.tok.cr += r;
        bm.calls += 1;
        self.minute(ts).tok += i + out + r;
    }

    /// What the user asked, or what it answered, into session.log (a prompt counts as Claude's do).
    pub(crate) fn other_text(&mut self, o: &mut OtherAI, key: &str, kind: &str, text: &str, ts: f64) {
        let t = text.trim();
        if ts < self.day0 || t.is_empty() {
            return;
        }
        let (all, mine) = self.other_once(o, key);
        if kind == "prompt" && mine {
            o.t.prompts += 1;
            self.state_dirty = true;
        }
        if !all {
            return;
        }
        if kind == "prompt" {
            self.g.prompts += 1;
        }
        let label = clips(&redact(Some(t)), if kind == "prompt" { 180 } else { 160 });
        self.emit(Event::new(kind, ts, &o.id, None).label(label), true);
    }

    // MARK: the new day

    pub(crate) fn maybe_new_day(&mut self) {
        let d = day_start();
        if d == self.day0 {
            return;
        }
        // The day that ended stays in the spend panel's history as counted, until its transcripts are read.
        crate::usage_glue::hold_provisional(&mut self.usage, &self.g.by_project, self.day0);
        self.day0 = d;
        self.g = Globals::default();
        self.schedule_ledger();
        self.seen_msg.clear();
        self.rec_owner.clear();
        for s in self.sessions.values_mut() {
            s.t.reset_counters();
        }
        for a in self.agents.values_mut() {
            a.t.reset_counters();
        }
        self.other_seen.clear();
        self.other_calls.clear();
        self.other_chats_today.clear();
        self.other_agents_today.clear();
        for o in self.others.values_mut() {
            o.reset_counters();
        }
    }

    /// Reads the ledger's days soon: ten minutes into the day, so the last replies of the day before are on disk.
    pub(crate) fn schedule_ledger(&mut self) {
        let wait = ((self.day0 + 10.0 * MIN - now_ms()) / 1000.0).max(0.0) + 1.0;
        self.jobs.push((Instant::now() + Duration::from_secs_f64(wait), Job::ReadLedger));
    }

    #[allow(dead_code)]
    pub(crate) fn mark_dirty(&mut self) {
        self.state_dirty = true;
    }
}
