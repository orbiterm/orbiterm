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
use crate::lines::LineReader;
use crate::model::{Cursor, Editor, Globals, IdMap, IdSet, Minute, ModelAgg, OtherAI, Pending, Session, SubAgent, id_key};
use crate::support::{cat_index, day_start, label_of, now_ms};
use crate::usage_glue::UsageState;
use crate::view::{ChatItem, Event, EventC, LastCall, NativeEvent, Research, SessionBrief, ShellCall, StateView, TickerItem};
use crate::Host;

pub const MIN: f64 = 60_000.0;

/// How much the day's rings keep.
const LOG: usize = 240;
const TICKER: usize = 200;
const RESEARCH: usize = 60;
const SHELLS: usize = 40;

/// Something the rings keep, by its time.
pub(crate) trait Timed {
    fn at(&self) -> f64;
}

impl Timed for Event {
    fn at(&self) -> f64 {
        self.t
    }
}

impl Timed for TickerItem {
    fn at(&self) -> f64 {
        self.t
    }
}

impl Timed for Research {
    fn at(&self) -> f64 {
        self.t
    }
}

impl Timed for ShellCall {
    fn at(&self) -> f64 {
        self.t
    }
}

/// The newest `n` of a ring, in time order.
fn keep_newest<T: Timed>(v: &mut Vec<T>, n: usize) {
    v.sort_by(|a, b| a.at().total_cmp(&b.at()));
    if v.len() > n {
        v.drain(..v.len() - n);
    }
}

/// Adds to a ring of `n`. The first index reads file after file, out of time order: until it is over the ring may grow to
/// four times its size before the oldest go.
fn ring_push<T: Timed>(booted: bool, v: &mut Vec<T>, n: usize, item: T) {
    v.push(item);
    if booted {
        if v.len() > n {
            v.remove(0);
        }
    } else if v.len() >= 4 * n {
        keep_newest(v, n);
    }
}

/// What the engine tells the app: typed values, and for the orbit map's page the same as JSON, only while it is open
/// (`Engine::set_page_open`), else None.
#[derive(Clone, Debug)]
pub enum EngineEvent {
    /// The first state and the last events of the log (all it keeps; the JSON has the page's last 160). Sent once the first
    /// index is done, and again when it is asked for or the page opens.
    Init { state: std::sync::Arc<StateView>, log: Vec<Event>, json: Option<String> },
    /// A changed state, and what the native UI needs of each session.
    State { state: std::sync::Arc<StateView>, briefs: Vec<SessionBrief>, json: Option<String> },
    /// A batch of live-feed records.
    Events { events: Vec<Event>, json: Option<String> },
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
    /// The watcher lost events: everything it watches is looked at again.
    Rescan,
}

pub struct State {
    pub(crate) host: std::sync::Arc<dyn Host>,
    pub(crate) out: Sender<EngineEvent>,
    pub(crate) projects: String,
    pub(crate) booted: bool,
    /// The orbit map's page is open: the events carry its JSON.
    pub(crate) page_open: bool,
    pub(crate) day0: f64,
    pub(crate) sessions: HashMap<String, Session>,
    pub(crate) agents: HashMap<String, SubAgent>,
    pub(crate) cursors: HashMap<String, Cursor>,
    /// The reader every log goes through.
    pub(crate) reader: LineReader,
    pub(crate) seen_msg: IdSet,
    /// Session of every record uuid seen, both as `id_key`s: a session repeating another one's records continues that chat.
    pub(crate) rec_owner: IdMap<u64>,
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
    /// What the registries say about there being no live chat.
    pub(crate) live_hint: Option<&'static str>,
    pub(crate) cpu_seen: HashMap<i32, (u64, f64)>,
    pub(crate) others: HashMap<String, OtherAI>,
    pub(crate) other_cpu: HashMap<i32, (u64, f64)>,
    /// What of their records today's counts already have, and their calls by name, for their results.
    /// (by `id_key`; the label of one that is over isn't kept).
    pub(crate) other_seen: IdSet,
    pub(crate) other_calls: IdMap<(Pending, bool)>,
    pub(crate) other_chats_today: HashSet<String>,
    pub(crate) other_agents_today: HashSet<String>,
    pub(crate) state_dirty: bool,
    /// What was sent last: the same again isn't.
    pub(crate) sent: Option<(std::sync::Arc<StateView>, Vec<SessionBrief>)>,
    pub(crate) last_state_at: Option<Instant>,
    pub(crate) last_busy_pids: HashSet<i32>,
    pub(crate) usage: UsageState,
    pub(crate) codex: CodexState,
    pub(crate) agy: AgyState,
    pub(crate) cursor: CursorState,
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
            page_open: false,
            day0: day_start(),
            sessions: HashMap::new(),
            agents: HashMap::new(),
            cursors: HashMap::new(),
            reader: LineReader::default(),
            seen_msg: IdSet::default(),
            rec_owner: IdMap::default(),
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
            live_hint: None,
            cpu_seen: HashMap::new(),
            others: HashMap::new(),
            other_cpu: HashMap::new(),
            other_seen: IdSet::default(),
            other_calls: IdMap::default(),
            other_chats_today: HashSet::new(),
            other_agents_today: HashSet::new(),
            state_dirty: true,
            sent: None,
            last_state_at: None,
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

    /// Counts into the minute of `ts`. Only the last hour and a half is ever looked at: an older one isn't kept.
    pub(crate) fn minute(&mut self, ts: f64, add: impl FnOnce(&mut Minute)) {
        if ts >= now_ms() - 90.0 * MIN {
            add(self.g.minutes.entry((ts / MIN) as i64).or_default());
        }
    }

    /// Gives `each` the whole lines a log got since `offset` (of a long one, its last 2 MB) and returns where to go on
    /// from. None: nothing new.
    pub(crate) fn new_lines(&mut self, path: &str, offset: u64, mut each: impl FnMut(&mut State, &[u8])) -> Option<u64> {
        let (size, _) = crate::claude::file_stat(path)?;
        if size <= offset {
            return None;
        }
        let mut file = std::fs::File::open(path).ok()?;
        let from = offset.max(size.saturating_sub(2 << 20));
        let mut reader = std::mem::take(&mut self.reader);
        let end = reader.read(&mut file, from, size, from > offset, |_| false, |line| each(self, line));
        self.reader = reader;
        (end > from).then_some(end)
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
            if !self.booted {
                return ring_push(false, &mut self.log, LOG, e);
            }
            ring_push(true, &mut self.log, LOG, e.clone());
        }
        if !self.booted {
            return;
        }
        self.outbox.push(e);
        self.state_dirty = true;
        self.after(0.12, Job::FlushEvents);
    }

    /// Rings fill out of order while boot reads file after file, so they are put in time order once at the end.
    pub(crate) fn settle_rings(&mut self) {
        fn settle<T: Timed>(v: &mut Vec<T>, n: usize) {
            keep_newest(v, n);
            v.shrink_to(n + 1);
        }
        settle(&mut self.log, LOG);
        settle(&mut self.g.research, RESEARCH);
        settle(&mut self.g.shells, SHELLS);
        settle(&mut self.g.ticker, TICKER);
    }

    pub(crate) fn note_ticker(&mut self, item: TickerItem) {
        ring_push(self.booted, &mut self.g.ticker, TICKER, item);
    }

    pub(crate) fn note_research(&mut self, item: Research) {
        ring_push(self.booted, &mut self.g.research, RESEARCH, item);
    }

    pub(crate) fn note_shell(&mut self, item: ShellCall) {
        ring_push(self.booted, &mut self.g.shells, SHELLS, item);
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
        if !self.g.files.contains_key(fp) {
            self.g.files.insert(fp.to_owned(), Default::default());
        }
        let Some(f) = self.g.files.get_mut(fp) else { return };
        if name == "Read" || name == "NotebookRead" {
            f.r += 1;
        } else {
            f.w += 1;
            match f.editors.iter_mut().find(|e| e.sid == sid && e.agent.as_deref() == aid) {
                Some(e) => e.at = ts,
                None => f.editors.push(Editor { at: ts, sid: sid.to_owned(), agent: aid.map(str::to_owned) }),
            }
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
        let id = id_key(key);
        (self.other_seen.insert(id), o.counted.insert(id))
    }

    /// A tool call, on `files` if it reads or edits some, and on the files its shell command changes (`shell`: worked out
    /// only for a call not seen yet; a subagent's log is read again whole).
    pub(crate) fn other_tool(&mut self, o: &mut OtherAI, key: &str, p: &Pending, files: &[String], shell: impl FnOnce() -> Vec<String>, aid: Option<&str>) {
        let ts = p.t;
        let c = p.c.as_str();
        if ts < self.day0 {
            return;
        }
        let id = id_key(key);
        if o.counted.insert(id) {
            o.t.tools += 1;
            *o.t.by_cat.entry(c.to_owned()).or_default() += 1;
            if c == "web" {
                o.t.web += 1;
            }
            o.t.spark.add(ts);
            self.state_dirty = true;
        }
        if self.other_calls.contains_key(&id) {
            return;
        }
        self.other_calls.insert(id, (p.clone(), false));
        self.g.tools += 1;
        *self.g.by_cat.entry(c.to_owned()).or_default() += 1;
        self.note_last_call(c, &p.l, ts, &o.id);
        self.minute(ts, |m| {
            m.tools += 1;
            m.cats[cat_index(c)] += 1;
        });
        self.note_ticker(TickerItem { id: key.into(), t: ts, c: c.into(), st: "run".into(), n: p.n.clone() });
        if c == "web" {
            self.g.web += 1;
            self.note_research(Research {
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
        }
        if c == "bash" {
            self.note_shell(ShellCall { id: key.into(), t: ts, s: o.id.clone(), a: aid.map(str::to_owned), l: p.l.clone(), cmd: p.l.clone(), ok: None, d: None });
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
        let id = id_key(key);
        if o.counted.contains(&id) && o.resulted.insert(id) && !ok {
            o.t.errors += 1;
            self.state_dirty = true;
        }
        let Some((call, done)) = self.other_calls.get_mut(&id) else { return };
        if *done {
            return;
        }
        *done = true;
        call.l = String::new();
        let (name, cat) = (call.n.clone(), call.c.clone());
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
        e.n = Some(name);
        e.c = Some(EventC::Cat(cat));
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
        self.minute(ts, |m| m.tok += i + out + r);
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
        let label = label_of(Some(t), if kind == "prompt" { 180 } else { 160 });
        self.emit(Event::new(kind, ts, &o.id, None).label(label), true);
    }

    // MARK: the new day

    /// At midnight the counts start over. Whether it was.
    pub(crate) fn maybe_new_day(&mut self) -> bool {
        let d = day_start();
        if d == self.day0 {
            return false;
        }
        // The day that ended stays in the spend panel's history as counted, until its transcripts are read.
        crate::usage_glue::hold_provisional(&mut self.usage, &self.g.by_project, self.day0);
        self.day0 = d;
        self.g = Globals::default();
        self.schedule_ledger();
        // New ones, not emptied: yesterday's room goes back.
        self.seen_msg = IdSet::default();
        self.rec_owner = IdMap::default();
        for s in self.sessions.values_mut() {
            s.t.reset_counters();
        }
        for a in self.agents.values_mut() {
            a.t.reset_counters();
        }
        self.other_seen = IdSet::default();
        self.other_calls = IdMap::default();
        self.other_chats_today.clear();
        self.other_agents_today.clear();
        for o in self.others.values_mut() {
            o.reset_counters();
        }
        self.forget_old(d);
        true
    }

    /// What ended long before today began (`day`) isn't kept for good: ended chats, their subagents, the places their
    /// transcripts were read to, what waited for them. A chat that goes on later is read again from its transcript.
    fn forget_old(&mut self, day: f64) {
        let before = day - 24.0 * 60.0 * MIN;
        self.sessions.retain(|_, s| s.live || s.t.last_ts.max(s.ended_at) >= before);
        let sessions = &self.sessions;
        self.agents.retain(|_, a| a.t.last_ts >= before || sessions.get(&a.sid).is_some_and(|s| s.live));
        self.cursors.retain(|_, c| c.sid.as_ref().is_some_and(|s| sessions.contains_key(s)));
        let agents = &self.agents;
        self.external_bash_agent.retain(|_, key| agents.contains_key(key));
        self.agent_hints.clear();
        self.early_ends.retain(|_, at| *at >= before);
    }

    /// Reads the ledger's days soon: ten minutes into the day, so the last replies of the day before are on disk.
    pub(crate) fn schedule_ledger(&mut self) {
        let wait = ((self.day0 + 10.0 * MIN - now_ms()) / 1000.0).max(0.0) + 1.0;
        self.jobs.push((Instant::now() + Duration::from_secs_f64(wait), Job::ReadLedger));
    }
}
