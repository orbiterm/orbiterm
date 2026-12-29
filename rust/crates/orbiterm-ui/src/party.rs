//! Party mode: a show for a screen that is recorded. Streamer mode's made-up names, and five made-up sessions among the real
//! ones. Three keep their subagents going (5, 12 and 6 of them), each subagent done 1 to 30 seconds after it started and another
//! taking its place; two make their calls fast, three at a time, and go after a few turns, a new one coming in their place. Each
//! turn is a prompt, the calls flying to the stations and back (now and then failed), now and then a question for the user on the
//! way (needs you) answered a few seconds later, the answer, and the user's turn for a moment. It is the dashboard's own show
//! (app.js `Party`): none of it reaches the app or the real sessions, it is only added to what the screens read (`view`), and
//! goes when the switch is off. The hub runs it (`Hub`), a step at a time.

use gpui::App;
use orbiterm_base::{t, tp};
use orbiterm_engine::model::{Pending, Tokens};
use orbiterm_engine::view::{AgentView, Event, EventC, FileView, Research, SessionView, StateView, TickerItem};
use orbiterm_model::streamer;
use std::cmp::Ordering as Cmp;
use std::collections::{BinaryHeap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};

/// What the show's session ids start with.
pub const PREFIX: &str = "party:";

static ON: AtomicBool = AtomicBool::new(false);

/// Whether the show is on. Off whenever the app starts.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Switches the show; the names go on and off with it (as the dashboard's `applyModes`).
pub fn set(on: bool, cx: &mut App) {
    if ON.swap(on, Ordering::Relaxed) != on {
        crate::modes::changed(cx);
    }
}

/// A session of the show (made up, nothing real behind it: no terminal, no process).
pub fn is_show(id: &str) -> bool {
    id.starts_with(PREFIX)
}

/// A file the show made up: its `p` already reads "~/code/<made-up file>", so it is not made up again.
pub fn is_show_file(path: &str) -> bool {
    path.starts_with("~/code/")
}

/// How often each kind of call comes, its category, tool and the kind of made-up text it has.
const CALLS: [(&str, f64, &str, &str); 8] = [
    ("read", 26.0, "Read", "file"),
    ("edit", 18.0, "Edit", "file"),
    ("bash", 16.0, "Bash", "cmd"),
    ("search", 14.0, "Grep", "grep"),
    ("web", 10.0, "WebSearch", "search"),
    ("mcp", 6.0, "mcp__party__call", "mcp"),
    ("plan", 4.0, "TodoWrite", "plan"),
    ("browser", 3.0, "mcp__browser__navigate", "url"),
];

/// The five: their AI tool, how many subagents each keeps going, and how many calls at once.
const CAST: [(&str, usize, usize); 5] = [("Claude Code", 5, 1), ("Claude Code", 12, 1), ("Codex", 6, 1), ("Claude Code", 0, 3), ("Antigravity", 0, 3)];

/// The cards' order, as the engine gives it: needs you, your turn, working, ended.
fn order(status: &str) -> u8 {
    match status {
        "waiting" => 0,
        "idle" => 1,
        "busy" => 2,
        _ => 3,
    }
}

/// The engine's waiting text keeps an English prefix as data ("approval: ..."); shown in the user's language.
pub fn wait_shown(w: &str) -> String {
    for k in ["approval", "question"] {
        if let Some(what) = w.strip_prefix(&format!("{k}: ")) {
            return tp(&format!("notify.waiting.prefix.{k}"), &[("what", what)]);
        }
    }
    w.to_owned()
}

/// What happens next, and to whom (what the dashboard hands to `later`).
enum Act {
    Arrive { cast: usize, old: bool },
    Lane { sid: String, aid: Option<String>, fast: bool },
    Spawn(String),
    AgentDone { sid: String, aid: String },
    AgentGone { sid: String, aid: String },
    Turn(String),
    Ask(String),
    Unblock(String),
    Finish(String),
    Leave(String),
    Remove(String),
    Stir(String),
    CallDone(Box<Call>),
}

/// A call on its way to its station and back.
struct Call {
    sid: String,
    /// The subagent making it (or, for a subagent's own start, the subagent).
    aid: Option<String>,
    /// Whether it is the call that starts a subagent (`Agent`).
    start: bool,
    id: String,
    cat: String,
    label: String,
    pending: Pending,
    began: f64,
}

struct Due {
    at: f64,
    seq: u64,
    act: Act,
}

impl PartialEq for Due {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Cmp::Equal
    }
}
impl Eq for Due {}
impl PartialOrd for Due {
    fn partial_cmp(&self, other: &Self) -> Option<Cmp> {
        Some(self.cmp(other))
    }
}
impl Ord for Due {
    // The earliest first out of a max-heap.
    fn cmp(&self, other: &Self) -> Cmp {
        other.at.total_cmp(&self.at).then(other.seq.cmp(&self.seq))
    }
}

/// One of the five.
struct Sess {
    v: SessionView,
    cast: usize,
    crew: usize,
    lanes: usize,
    /// The fast ones are done after a few turns.
    until: f64,
    turn_at: f64,
    /// Where its card goes in the list: the latest first, as the engine keeps it.
    rank: f64,
}

/// What the show adds to the day: its sessions, calls, searches, files, squares.
#[derive(Default)]
struct Day {
    made: i64,
    tools: i64,
    web: i64,
    errors: i64,
    cost: f64,
    agents: i64,
    calls: Vec<f64>,
    research: Vec<Research>,
    files: Vec<FileView>,
    ticker: Vec<TickerItem>,
    by_cat: HashMap<String, i64>,
    pending: HashMap<String, i64>,
}

pub struct Show {
    now: f64,
    seq: u64,
    rng: u64,
    queue: BinaryHeap<Due>,
    sessions: Vec<Sess>,
    x: Day,
    /// The lines for the log, taken by `step`.
    out: Vec<Event>,
}

impl Show {
    /// The show begins: they come one after the other.
    pub fn start(now: f64) -> Self {
        let mut s = Show { now, seq: 0, rng: now.to_bits() | 1, queue: BinaryHeap::new(), sessions: Vec::new(), x: Day::default(), out: Vec::new() };
        for cast in 0..CAST.len() {
            let ms = cast as f64 * s.rand(250.0, 700.0);
            s.later(ms, Act::Arrive { cast, old: true });
        }
        s
    }

    fn rand01(&mut self) -> f64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn rand(&mut self, a: f64, b: f64) -> f64 {
        a + self.rand01() * (b - a)
    }

    fn next(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn later(&mut self, ms: f64, act: Act) {
        let (at, seq) = (self.now + ms, self.next());
        self.queue.push(Due { at, seq, act });
    }

    /// One of the made-up texts of a kind.
    fn pick(&mut self, kind: &str) -> String {
        let list = streamer::names(kind);
        if list.is_empty() {
            return "…".into();
        }
        let i = (self.rand01() * list.len() as f64) as usize;
        list[i.min(list.len() - 1)].clone()
    }

    fn at(&self, sid: &str) -> Option<usize> {
        self.sessions.iter().position(|s| s.v.id == sid)
    }

    /// Everything due by `now`, done in its order; the lines it wrote.
    pub fn step(&mut self, now: f64) -> Vec<Event> {
        while self.queue.peek().is_some_and(|d| d.at <= now) {
            let Some(due) = self.queue.pop() else { break };
            self.now = due.at.max(self.now);
            self.run(due.act);
        }
        self.now = now.max(self.now);
        self.x.calls.retain(|c| self.now - c < 60_000.0);
        std::mem::take(&mut self.out)
    }

    fn run(&mut self, act: Act) {
        match act {
            Act::Arrive { cast, old } => self.arrive(cast, old),
            Act::Lane { sid, aid, fast } => self.lane(&sid, aid, fast),
            Act::Spawn(sid) => self.spawn(&sid),
            Act::AgentDone { sid, aid } => self.agent_done(&sid, &aid),
            Act::AgentGone { sid, aid } => {
                if let Some(i) = self.at(&sid) {
                    self.sessions[i].v.agents.retain(|a| a.id != aid);
                }
                self.spawn(&sid);
            }
            Act::Turn(sid) => self.turn(&sid),
            Act::Ask(sid) => self.ask(&sid),
            Act::Unblock(sid) => {
                if let Some(i) = self.at(&sid).filter(|i| self.sessions[*i].v.status == "waiting") {
                    self.status(i, "busy", Some(t("app.log.unblocked")), false);
                }
            }
            Act::Finish(sid) => self.finish(&sid),
            Act::Leave(sid) => self.leave(&sid),
            Act::Remove(sid) => {
                if let Some(i) = self.at(&sid) {
                    self.sessions.remove(i);
                }
            }
            Act::Stir(sid) => {
                let Some(i) = self.at(&sid) else { return };
                if self.sessions[i].v.status == "busy" {
                    self.sessions[i].rank = self.now;
                }
                self.stir(&sid);
            }
            Act::CallDone(call) => self.call_done(*call),
        }
    }

    /// One of the five; the first ones as if they had been at it for a while.
    fn make(&mut self, cast: usize, old: bool) -> Sess {
        let (tool, crew, lanes) = CAST[cast];
        let now = self.now;
        let proj = self.pick("project");
        let id = format!("{PREFIX}{}", self.next());
        let (first, ctx) = if old { (now - self.rand(5.0, 90.0) * 60_000.0, self.rand(30.0, 150.0)) } else { (now, self.rand(8.0, 30.0)) };
        let (cost, tools, prompts) = if old { (self.rand(0.4, 7.0), self.rand(20.0, 260.0).round() as i64, self.rand(2.0, 14.0).round() as i64) } else { (0.0, 0, 0) };
        let spark = (0..30).map(|_| if old { self.rand(2.0, 16.0).round() as i64 } else { 0 }).collect();
        let v = SessionView {
            id,
            name: if tool == "Claude Code" { proj.clone() } else { tool.to_owned() },
            tool: tool.to_owned(),
            title: self.pick("title"),
            last_prompt: String::new(),
            cwd: format!("~/code/{proj}"),
            branch: self.pick("branch"),
            wt: None,
            model: match tool {
                "Codex" => "gpt-5.5",
                "Antigravity" => "gemini-3",
                _ => "opus",
            }
            .into(),
            effort: "high".into(),
            status: "busy".into(),
            live: true,
            status_since: now,
            cpu: self.rand(8.0, 70.0),
            mem: self.rand(180.0, 900.0).round() as i64,
            kind: "interactive".into(),
            entry: String::new(),
            first_ts: first,
            last_ts: now,
            ctx: (ctx * 1000.0).round() as i64,
            ctx_max: 200_000.0,
            turn_ms: 0.0,
            tok: Tokens::default(),
            cost,
            tools,
            errors: 0,
            web: 0,
            prompts,
            by_cat: HashMap::new(),
            pending: Vec::new(),
            spark,
            flags: Vec::new(),
            agents: Vec::new(),
            agents_running: 0,
            waiting_for: None,
            // Nothing real behind it: no terminal, no process to end.
            tty: None,
            pid: None,
            mem_tree: None,
            mem_top: None,
            host: Some("term".into()),
            tab: None,
            last: None,
            conv_id: Some(None),
        };
        let until = if crew > 0 { 0.0 } else { now + self.rand(40.0, 90.0) * 1000.0 };
        Sess { v, cast, crew, lanes, until, turn_at: now, rank: now }
    }

    fn arrive(&mut self, cast: usize, old: bool) {
        let s = self.make(cast, old);
        let (sid, cwd, crew, lanes) = (s.v.id.clone(), s.v.cwd.clone(), s.crew, s.lanes);
        self.sessions.push(s);
        self.x.made += 1;
        self.out.push(Event::new("state", self.now, &sid, None).label(tp("app.log.online", &[("cwd", &cwd)])));
        for _ in 0..lanes {
            self.lane_later(&sid, None, lanes > 1);
        }
        for _ in 0..crew {
            let ms = self.rand(300.0, 6000.0);
            self.later(ms, Act::Spawn(sid.clone()));
        }
        self.turn(&sid);
        self.stir(&sid);
    }

    /// Its new state: the line the engine's own changes write in the log.
    fn status(&mut self, i: usize, st: &str, line: Option<String>, err: bool) {
        let now = self.now;
        let s = &mut self.sessions[i];
        if s.v.status == st {
            return;
        }
        s.v.status = st.to_owned();
        s.v.status_since = now;
        s.rank = now;
        if st != "waiting" {
            s.v.waiting_for = None;
        }
        if let Some(line) = line {
            let mut e = Event::new("state", now, &s.v.id, None).label(line);
            e.err = err.then_some(true);
            self.out.push(e);
        }
    }

    fn lane_later(&mut self, sid: &str, aid: Option<String>, fast: bool) {
        let ms = if fast { self.rand(250.0, 1400.0) } else { self.rand(600.0, 3200.0) };
        self.later(ms, Act::Lane { sid: sid.to_owned(), aid, fast });
    }

    /// A session's calls in its turn, one after the other; a subagent's as long as it runs.
    fn lane(&mut self, sid: &str, aid: Option<String>, fast: bool) {
        let Some(i) = self.at(sid) else { return };
        let s = &self.sessions[i];
        if s.v.status == "ended" {
            return;
        }
        if let Some(a) = &aid
            && !s.v.agents.iter().any(|b| b.id == *a && b.running)
        {
            return;
        }
        if aid.is_some() || s.v.status == "busy" {
            self.call(i, aid.as_deref(), false);
        }
        self.lane_later(sid, aid, fast);
    }

    fn spawn(&mut self, sid: &str) {
        let Some(i) = self.at(sid) else { return };
        if self.sessions[i].v.status == "ended" {
            return;
        }
        // A new subagent comes in the session's turn.
        if self.sessions[i].v.status != "busy" {
            let ms = self.rand(800.0, 2000.0);
            return self.later(ms, Act::Spawn(sid.to_owned()));
        }
        let (now, n) = (self.now, self.next());
        let a = AgentView {
            id: format!("pa{n}"),
            sid: sid.to_owned(),
            desc: self.pick("agent"),
            kind: "general-purpose".into(),
            model: "sonnet".into(),
            running: true,
            first_ts: now,
            last_ts: now,
            ..Default::default()
        };
        let aid = a.id.clone();
        self.sessions[i].v.agents.push(a);
        self.x.agents += 1;
        self.call(i, Some(&aid), true);
        self.lane_later(sid, Some(aid.clone()), true);
        // Done 1 to 30 seconds after it started; another takes its place a little later.
        let ms = self.rand(1.0, 30.0) * 1000.0;
        self.later(ms, Act::AgentDone { sid: sid.to_owned(), aid });
    }

    fn agent_done(&mut self, sid: &str, aid: &str) {
        if let Some(i) = self.at(sid)
            && let Some(a) = self.sessions[i].v.agents.iter_mut().find(|a| a.id == aid)
        {
            a.running = false;
            a.pending.clear();
            a.last_ts = self.now;
        }
        let ms = self.rand(3.0, 9.0) * 1000.0;
        self.later(ms, Act::AgentGone { sid: sid.to_owned(), aid: aid.to_owned() });
    }

    /// A call: to its station and back, done after a moment, now and then failed. `start`: the call that starts a subagent.
    fn call(&mut self, i: usize, aid: Option<&str>, start: bool) {
        let (now, n) = (self.now, self.next());
        let id = format!("pe{n}");
        let mut roll = self.rand01() * 100.0;
        let mut c = CALLS[0];
        for k in CALLS {
            roll -= k.1;
            if roll < 0.0 {
                c = k;
                break;
            }
        }
        let (cat, tool, text) = if start { ("agent", "Agent", "agent") } else { (c.0, c.2, c.3) };
        let label = match (start, aid) {
            (true, Some(aid)) => self.sessions[i].v.agents.iter().find(|a| a.id == aid).map(|a| a.desc.clone()).unwrap_or_default(),
            _ => self.pick(text),
        };
        let p = Pending::new(tool, cat, label.clone(), now);
        let sid = self.sessions[i].v.id.clone();
        if !start {
            match aid.and_then(|aid| self.sessions[i].v.agents.iter_mut().find(|a| a.id == aid)) {
                Some(a) => a.pending = vec![p.clone()],
                None => self.sessions[i].v.pending = vec![p.clone()],
            }
        }
        *self.x.pending.entry(cat.to_owned()).or_default() += 1;
        self.x.ticker.push(TickerItem { id: id.clone(), t: now, c: cat.to_owned(), st: "run".into(), n: tool.to_owned() });
        if self.x.ticker.len() > 160 {
            self.x.ticker.remove(0);
        }
        let mut ev = Event::new("tool", now, &sid, aid.filter(|_| !start));
        ev.id = Some(id.clone());
        ev.n = Some(tool.to_owned());
        ev.c = Some(EventC::Cat(cat.to_owned()));
        ev.l = Some(label.clone());
        self.out.push(ev);
        let slow = cat == "web" || cat == "bash";
        let ms = if slow { self.rand(900.0, 4500.0) } else { self.rand(250.0, 2200.0) };
        let call = Call { sid, aid: aid.map(str::to_owned), start, id, cat: cat.to_owned(), label, pending: p, began: now };
        self.later(ms, Act::CallDone(Box::new(call)));
    }

    fn call_done(&mut self, call: Call) {
        let now = self.now;
        let Call { sid, aid, start, id, cat, label, pending: p, began } = call;
        let ok = self.rand01() > 0.06;
        let d = now - began;
        if let Some(n) = self.x.pending.get_mut(&cat) {
            *n = (*n - 1).max(0);
        }
        let (cost, agent_cost) = (self.rand(0.003, 0.04), self.rand(0.002, 0.02));
        let ctx_add = self.rand(200.0, 2600.0).round() as i64;
        if let Some(i) = self.at(&sid) {
            let s = &mut self.sessions[i];
            // The subagent that made it, if it is still in the list; else the session itself.
            let agent = aid.as_deref().and_then(|aid| s.v.agents.iter_mut().find(|a| a.id == aid));
            match agent {
                Some(a) => {
                    if a.pending.first() == Some(&p) {
                        a.pending.clear();
                    }
                    a.last = Some(p.clone());
                    a.tools += 1;
                    a.last_ts = now;
                    if !ok {
                        a.errors += 1;
                    }
                    a.cost += agent_cost;
                }
                None if aid.is_none() => {
                    if s.v.pending.first() == Some(&p) {
                        s.v.pending.clear();
                    }
                    s.v.last = Some(p.clone());
                    s.v.tools += 1;
                    if !ok {
                        s.v.errors += 1;
                    }
                }
                None => {}
            }
            if aid.is_some() {
                s.v.tools += 1;
            }
            s.v.last_ts = now;
            s.v.cost += cost;
            s.v.ctx = (s.v.ctx_max - 2000.0).min((s.v.ctx + ctx_add) as f64) as i64;
            let last = s.v.spark.last().copied().unwrap_or(0);
            s.v.spark.remove(0);
            s.v.spark.push(last + 1);
            if cat == "web" {
                s.v.web += 1;
            }
        }
        let x_cost = self.rand(0.003, 0.04);
        self.x.tools += 1;
        self.x.calls.push(now);
        self.x.cost += x_cost;
        *self.x.by_cat.entry(cat.clone()).or_default() += 1;
        if !ok {
            self.x.errors += 1;
        }
        if cat == "web" {
            self.x.web += 1;
            let host = self.pick("host");
            self.x.research.insert(
                0,
                Research { id: id.clone(), t: began, s: sid.clone(), a: aid.clone().filter(|_| !start), kind: "search".into(), l: label.clone(), m: if ok { "200" } else { "503" }.into(), ok: Some(ok), d: Some(d), hosts: vec![host] },
            );
            self.x.research.truncate(20);
        }
        if cat == "read" || cat == "edit" {
            let at = self.x.files.iter().position(|f| f.short == label);
            let f = match at {
                Some(at) => &mut self.x.files[at],
                None => {
                    self.x.files.push(FileView { p: format!("~/code/{label}"), short: label.clone(), r: 0, w: 0, last: 0.0, collision: false, clash: Vec::new(), editors: Vec::new() });
                    self.x.files.last_mut().expect("just pushed")
                }
            };
            if cat == "read" {
                f.r += 1;
            } else {
                f.w += 1;
            }
            f.last = now;
            if !f.editors.iter().any(|e| e.s == sid) {
                f.editors.push(orbiterm_engine::view::EditorView { s: sid.clone(), a: None });
            }
        }
        if let Some(q) = self.x.ticker.iter_mut().find(|q| q.id == id) {
            q.st = if ok { "ok" } else { "err" }.into();
        }
        let mut res = Event::new("result", now, &sid, aid.as_deref().filter(|_| !start));
        res.id = Some(id);
        res.ok = Some(ok);
        res.d = Some(d);
        self.out.push(res);
    }

    /// A turn: the prompt, the work, now and then a question for the user on the way, the answer, then the user's turn.
    fn turn(&mut self, sid: &str) {
        let Some(i) = self.at(sid) else { return };
        if self.sessions[i].v.status == "ended" {
            return;
        }
        let title = self.pick("title");
        let (now, crew) = (self.now, self.sessions[i].crew);
        let s = &mut self.sessions[i];
        s.v.title = title.clone();
        s.v.last_prompt = title.clone();
        s.v.prompts += 1;
        s.turn_at = now;
        self.out.push(Event::new("prompt", now, sid, None).label(title));
        self.status(i, "busy", None, false);
        self.sessions[i].rank = now;
        let long = if crew > 0 { self.rand(35.0, 80.0) } else { self.rand(12.0, 30.0) } * 1000.0;
        if self.rand01() < if crew > 0 { 0.5 } else { 0.3 } {
            let ms = long * self.rand(0.25, 0.7);
            self.later(ms, Act::Ask(sid.to_owned()));
        }
        self.later(long, Act::Finish(sid.to_owned()));
    }

    fn ask(&mut self, sid: &str) {
        let Some(i) = self.at(sid).filter(|i| self.sessions[*i].v.status == "busy") else { return };
        let w = self.pick("wait");
        let s = &mut self.sessions[i];
        s.v.waiting_for = Some(w.clone());
        s.v.pending.clear();
        self.status(i, "waiting", Some(tp("app.log.needs", &[("what", &wait_shown(&w))])), true);
        let ms = self.rand(3.0, 8.0) * 1000.0;
        self.later(ms, Act::Unblock(sid.to_owned()));
    }

    fn finish(&mut self, sid: &str) {
        let Some(i) = self.at(sid) else { return };
        if self.sessions[i].v.status == "ended" {
            return;
        }
        if self.sessions[i].v.status == "waiting" {
            return self.later(1000.0, Act::Finish(sid.to_owned()));
        }
        let now = self.now;
        let reply = self.pick("reply");
        let s = &mut self.sessions[i];
        s.v.turn_ms = now - s.turn_at;
        s.v.pending.clear();
        let (until, crew) = (s.until, s.crew);
        self.out.push(Event::new("say", now, sid, None).label(reply));
        self.status(i, "idle", Some(t("app.log.finished")), false);
        if until > 0.0 && now > until {
            let ms = self.rand(3.0, 6.0) * 1000.0;
            self.later(ms, Act::Leave(sid.to_owned()));
        } else {
            let ms = if crew > 0 { self.rand(3.0, 7.0) } else { self.rand(4.0, 11.0) } * 1000.0;
            self.later(ms, Act::Turn(sid.to_owned()));
        }
    }

    /// Done: ended for a moment (its card last, its planet dim), then gone, a new one coming meanwhile.
    fn leave(&mut self, sid: &str) {
        let Some(i) = self.at(sid) else { return };
        let cast = self.sessions[i].cast;
        self.status(i, "ended", Some(t("app.log.ended")), false);
        let (a, b) = (self.rand(2.0, 5.0) * 1000.0, self.rand(5.0, 9.0) * 1000.0);
        self.later(a, Act::Arrive { cast, old: false });
        self.later(b, Act::Remove(sid.to_owned()));
    }

    /// A busy one's card goes up now and then, as a real one's does with its calls.
    fn stir(&mut self, sid: &str) {
        let ms = self.rand(6.0, 15.0) * 1000.0;
        self.later(ms, Act::Stir(sid.to_owned()));
    }

    /// A card's red button on one of the show's sessions: it just goes, and a fast one's place is taken again.
    pub fn end(&mut self, sid: &str) {
        let Some(i) = self.at(sid) else { return };
        let s = self.sessions.remove(i);
        if s.crew == 0 && s.v.status != "ended" {
            let ms = self.rand(2.0, 5.0) * 1000.0;
            self.later(ms, Act::Arrive { cast: s.cast, old: false });
        }
    }
}

/// The day as the screens show it, with the show in it.
pub fn view(raw: &StateView, show: &Show) -> StateView {
    let mut v = raw.clone();
    let x = &show.x;
    let mut fakes: Vec<(f64, SessionView)> = show
        .sessions
        .iter()
        .map(|s| {
            let mut v = s.v.clone();
            v.agents_running = v.agents.iter().filter(|a| a.running).count() as i64;
            (s.rank, v)
        })
        .collect();
    let live: Vec<&SessionView> = fakes.iter().map(|f| &f.1).filter(|s| s.status != "ended").collect();
    let per_min = x.calls.iter().filter(|c| show.now - **c < 60_000.0).count() as f64;
    let t = &mut v.totals;
    t.live += live.len() as i64;
    t.running_agents += live.iter().map(|s| s.agents_running).sum::<i64>();
    t.sessions_today += x.made;
    t.agents_today += x.agents;
    t.tools += x.tools;
    t.web += x.web;
    t.errors += x.errors;
    t.cost += x.cost;
    t.tools_per_min += per_min;
    t.tok_per_min += per_min * 2600.0;
    t.cost_per_hour += per_min * 0.6;
    // The real ones rank by their last call, the show's by its rank.
    let mut all: Vec<(f64, SessionView)> = raw.sessions.iter().map(|s| (s.last_ts, s.clone())).collect();
    all.append(&mut fakes);
    all.sort_by(|a, b| order(&a.1.status).cmp(&order(&b.1.status)).then(b.0.total_cmp(&a.0)));
    v.sessions = all.into_iter().map(|a| a.1).collect();
    for (k, n) in &x.by_cat {
        *v.by_cat.entry(k.clone()).or_default() += n;
    }
    for (k, n) in &x.pending {
        *v.pending_by_cat.entry(k.clone()).or_default() += n;
    }
    v.research = x.research.iter().chain(&raw.research).cloned().collect();
    v.research.sort_by(|a, b| b.t.total_cmp(&a.t));
    v.research.truncate(30);
    v.files = raw.files.iter().chain(&x.files).cloned().collect();
    v.files.sort_by(|a, b| b.collision.cmp(&a.collision).then((b.w * 3 + b.r).cmp(&(a.w * 3 + a.r))));
    v.files.truncate(14);
    v.ticker = raw.ticker.iter().chain(&x.ticker).cloned().collect();
    let over = v.ticker.len().saturating_sub(200);
    v.ticker.drain(..over);
    v
}
