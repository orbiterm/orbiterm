//! What the page is told: the list, and how far a run is. Sizes are bytes, times milliseconds.
use super::Pid;

#[derive(Clone, Debug)]
pub enum News {
    List(List),
    Step(Step),
    /// The run is over: the memory it freed, and what went to the Trash.
    Done { freed: f64, trashed: f64 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub mem: Mem,
    pub chats: Vec<Chat>,
    pub programs: Vec<Program>,
    pub worktrees: Vec<Worktree>,
    /// A worktree's size is still being looked up.
    pub measuring: bool,
    /// A clean up is under way.
    pub running: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mem {
    pub ram: f64,
    pub swap: f64,
    /// fine, low or out.
    pub pressure: String,
    /// What the apps and the compressed memory hold (the picture's scale).
    pub appc: f64,
    pub free: f64,
    /// Orbiterm's terminals, the other apps, and the system with the rest.
    pub orb: f64,
    pub oth: f64,
    pub sys: f64,
    pub others: Vec<(String, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chat {
    pub id: String,
    pub ai: String,
    /// claude, codex, agy...: its icon.
    pub ai_key: String,
    pub title: String,
    pub folder: String,
    pub status: String,
    pub idle_ms: f64,
    pub mem: f64,
    pub kids: Vec<(String, f64)>,
    /// Ticked by itself.
    pub pre: bool,
    /// Its worktree's branch.
    pub wt: Option<String>,
    /// Why it can't be ended here.
    pub blocker: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub id: String,
    pub mem: f64,
    pub pre: bool,
    pub cpu: f64,
    pub quiet_ms: f64,
    /// What it is, for its icon.
    pub kind: String,
    pub name: String,
    pub busy: bool,
    pub folder: String,
    /// The chat it runs in.
    pub chat: Option<String>,
    pub ports: Vec<u16>,
    pub note: Option<String>,
    pub extra: Option<String>,
    /// Of a runaway or a leftover: its process, and how it was found, in words.
    pub pid: Option<Pid>,
    pub found: Option<String>,
    /// A closed terminal's leftover, by the name the map has for it.
    pub left: Option<String>,
    /// A runaway.
    pub burn: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Worktree {
    pub id: String,
    pub branch: String,
    pub repo: String,
    /// Since its last change.
    pub last_ms: Option<f64>,
    pub size: Option<f64>,
    /// done, gone, use, work, locked, checking or unknown.
    pub state: &'static str,
    /// That in words.
    pub said: String,
    pub pre: bool,
    /// Who else is in it.
    pub detail: Option<String>,
    /// The chats open in it.
    pub users: Vec<String>,
    /// How many files aren't committed, of one with unfinished work.
    pub files: Option<i64>,
    /// The same of one whose chat is still open.
    pub warn: Option<i64>,
}

/// How far the run is with one item.
#[derive(Clone, Debug)]
pub struct Step {
    pub id: String,
    /// program, chat or worktree.
    pub kind: &'static str,
    /// now, done, gone, skip, use or bad.
    pub state: &'static str,
    pub text: String,
    pub freed: f64,
    pub trashed: f64,
}
