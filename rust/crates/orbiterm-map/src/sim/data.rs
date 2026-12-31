//! What the app tells the map, as its scene keeps it.
use orbiterm_base::streamer::{fake, project};
use orbiterm_engine::runaways::Item;
use orbiterm_engine::view::{AgentView, Event, EventC, LastCall, SessionView, StateView};
use orbiterm_ui::modes::learn_folder;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub struct AgentIn {
    pub id: String,
    pub running: bool,
    pub parked: bool,
    pub ended: bool,
    pub last_ts: f64,
    /// All the engine says of it, for its tip.
    pub raw: Rc<AgentView>,
}

impl From<&AgentView> for AgentIn {
    fn from(a: &AgentView) -> AgentIn {
        AgentIn {
            id: a.id.clone(),
            running: a.running,
            parked: a.parked.unwrap_or(false),
            ended: a.ended.unwrap_or(false),
            last_ts: a.last_ts,
            raw: Rc::new(a.clone()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessIn {
    pub id: String,
    pub name: String,
    pub status: String,
    pub title: String,
    pub last_prompt: String,
    pub cwd: String,
    pub worktree: bool,
    pub status_since: f64,
    pub ctx: f32,
    pub ctx_max: f32,
    /// The session that gave it its work; it is about to begin with it.
    pub helper_of: Option<String>,
    pub helper_start: bool,
    /// It just gave work away: the helper isn't there yet.
    pub helping: bool,
    pub agents: Vec<AgentIn>,
    /// All the engine says of it, for its tip.
    pub raw: Rc<SessionView>,
}

impl From<&SessionView> for SessIn {
    fn from(s: &SessionView) -> SessIn {
        SessIn {
            id: s.id.clone(),
            name: s.name.clone(),
            status: s.status.clone(),
            title: s.title.clone(),
            last_prompt: s.last_prompt.clone(),
            cwd: s.cwd.clone(),
            worktree: s.wt.is_some(),
            status_since: s.status_since,
            ctx: s.ctx as f32,
            ctx_max: s.ctx_max as f32,
            helper_of: s.helper_of.clone(),
            helper_start: s.helper_start,
            helping: s.helping,
            agents: s.agents.iter().map(AgentIn::from).collect(),
            raw: Rc::new(s.clone()),
        }
    }
}

/// The engine's day, as far as the map reads it.
#[derive(Clone, Debug)]
pub struct StateIn {
    pub sessions: Vec<SessIn>,
    pub tools_per_min: f32,
    pub tools: i64,
    pub ok_rate: f32,
    pub cache_hit: f32,
    pub by_cat: HashMap<String, i64>,
    pub pending_by_cat: HashMap<String, i64>,
    pub last_by_cat: HashMap<String, LastCall>,
}

impl From<&StateView> for StateIn {
    fn from(s: &StateView) -> StateIn {
        StateIn {
            sessions: s.sessions.iter().map(SessIn::from).collect(),
            tools_per_min: s.totals.tools_per_min as f32,
            tools: s.totals.tools,
            ok_rate: s.totals.ok_rate as f32,
            cache_hit: s.totals.cache_hit as f32,
            by_cat: s.by_cat.clone(),
            pending_by_cat: s.pending_by_cat.clone(),
            last_by_cat: s.last_by_cat.clone(),
        }
    }
}

/// One tool event of the engine's feed.
#[derive(Clone, Debug)]
pub struct EventIn {
    pub k: String,
    pub t: f64,
    pub s: String,
    pub a: Option<String>,
    pub c: String,
    pub n: String,
    pub l: String,
    pub ok: bool,
    pub err: bool,
    pub out: i64,
    pub usd: f64,
}

impl From<&Event> for EventIn {
    fn from(e: &Event) -> EventIn {
        // `c` is a category's name on a tool call and a price on usage.
        let (c, usd) = match &e.c {
            Some(EventC::Cat(c)) => (c.clone(), 0.0),
            Some(EventC::Cost(usd)) => (String::new(), *usd),
            None => (String::new(), 0.0),
        };
        EventIn {
            k: e.k.clone(),
            t: e.t,
            s: e.s.clone(),
            a: e.a.clone(),
            c,
            n: e.n.clone().unwrap_or_default(),
            l: e.l.clone().unwrap_or_default(),
            ok: e.ok.unwrap_or(true),
            err: e.err.unwrap_or(false),
            out: e.out.unwrap_or(0),
            usd,
        }
    }
}

/// `f` of a text, but nothing stays nothing.
fn made(text: &str, f: impl Fn(&str) -> String) -> String {
    if text.is_empty() { String::new() } else { f(text) }
}

/// A terminal car: a plain shell, or what a closed terminal left running (`left`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TermIn {
    pub id: String,
    pub cwd: String,
    pub dir: String,
    pub cmd: String,
    pub running: bool,
    pub cpu: f32,
    pub left: bool,
    pub pid: Option<i64>,
}

impl TermIn {
    /// What runs in it, and where, made up (streamer mode).
    pub fn made_up(&self) -> TermIn {
        TermIn { cmd: made(&self.cmd, |c| fake("cmd", c)), dir: made(&self.dir, project), cwd: learn_folder(&self.cwd), ..self.clone() }
    }
}

/// A process burning a core with nobody to see it: a blue box.
#[derive(Clone, Debug, PartialEq)]
pub struct RunawayIn {
    pub pid: i64,
    pub started: f64,
    pub name: String,
    pub cmd: String,
    pub cpu: f32,
}

impl From<&Item> for RunawayIn {
    fn from(r: &Item) -> RunawayIn {
        RunawayIn { pid: r.pid.into(), started: r.started, name: r.name.clone(), cmd: r.cmd.clone(), cpu: r.cpu as f32 }
    }
}

impl RunawayIn {
    /// The process, told apart from a later one with the same pid.
    pub fn key(&self) -> String {
        format!("{}:{}", self.pid, self.started)
    }
    /// Its name and command line made up (streamer mode).
    pub fn made_up(&self) -> RunawayIn {
        RunawayIn { name: made(&self.name, |n| fake("proc", n)), cmd: made(&self.cmd, |c| fake("cmd", c)), ..self.clone() }
    }
}
