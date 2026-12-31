//! One AI giving work to another. An AI running in one of Orbiterm's terminals asks, through the helpers' MCP server (its own scope,
//! `--mcp-bridge helpers`), for another AI to be opened in a pane beside its chat with a task as its first prompt. The helper is a
//! chat like any the user opens from the menu: no flag is added that skips a permission, no flag or secret of the caller is passed
//! on, and every approval it needs is asked in its own pane and answered only by the user. The caller goes on with its own work;
//! the answer is typed into its chat when the helper finishes.
//!
//! One way for every AI: a helper is a command with a task in a terminal that knows who opened it, what it is doing is what it says
//! itself (`work`), and its answer goes back to its giver. What differs from AI to AI is a row in `agent::ALL`.
//!
//! What the caller check proves and what it doesn't: the request comes from a process whose parent chain runs through the shell of
//! one of this build's own terminals. It doesn't prove that the AI in front of that terminal is the one calling, or that the user
//! asked for it; it only keeps a process outside Orbiterm's terminals from starting anything, and keeps a caller from reaching the
//! helpers of another terminal. An AI whose servers run in a background service of its own is the exception: its chat's id is
//! matched to a terminal (`codex`).
//!
//! `records`: who works for whom and what became of it; `news`: the lines typed for a giver; `typing`: how they are typed;
//! `tools`: what an AI can ask; `links`: who opened whom beyond this app's own helpers, for the map.

pub mod agent;
pub mod codex;
mod input_box;
mod links;
mod news;
mod records;
pub mod tools;
mod typing;
pub mod work;
mod words;

pub use links::opened_by;
pub use tools::{Caller, INSTRUCTIONS};

use crate::mcp::Host;
use crate::mcp::send;
use orbiterm_base::links::{Launch, Links};
use links::Elsewhere;
use news::Note;
use parking_lot::{Condvar, Mutex};
use records::{GiverAi, Record};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Weak};
use std::time::{Duration, Instant};
use typing::Typist;

/// The switch (Settings): on unless the user turned it off.
pub const KEY: &str = "helperAI";

/// Read from any thread (the tools' handlers).
pub fn on() -> bool {
    orbiterm_base::prefs::get(KEY).and_then(|v| v.as_bool()).unwrap_or(true)
}

/// What the app is asked to open.
pub struct Opening {
    /// The giver's session, and its helpers that are open already: the new one goes beside the first and below the last.
    pub giver: String,
    pub after: Vec<String>,
    pub command: Vec<String>,
    pub folder: PathBuf,
    /// The giver's AI, for the note on the new pane.
    pub from: String,
    pub name: Option<String>,
}

pub struct Helpers {
    me: Weak<Self>,
    host: Arc<dyn Host>,
    typist: Typist,
    elsewhere: Elsewhere,
    /// Next to the snapshot of the sessions: an update's restart or a crash brings the chats back under the same names, and they
    /// stay together. Nothing the AIs wrote is in it.
    file: PathBuf,
    state: Mutex<State>,
    /// One look at a time: an older one never writes over a newer one's findings.
    look: Mutex<()>,
    clock: Clock,
}

#[derive(Default)]
struct State {
    records: Vec<Record>,
    /// The lines that wait for each giver.
    notes: HashMap<String, Vec<Note>>,
    /// How many waits run for each helper: its news goes to them.
    waiting: HashMap<String, usize>,
    delivering: HashSet<String>,
    last_try: HashMap<String, f64>,
    giver_missing: HashMap<String, f64>,
    giver_ai: HashMap<String, GiverAi>,
    unsaved: bool,
}

/// When the next look is due: nothing runs until then.
#[derive(Default)]
struct Clock {
    next: Mutex<Option<Instant>>,
    set: Condvar,
}

/// Seconds since the app began.
fn now() -> f64 {
    static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
    BEGAN.elapsed().as_secs_f64()
}

impl Helpers {
    pub fn new(host: Arc<dyn Host>, file: PathBuf) -> Arc<Self> {
        let me = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            typist: Typist::new(host.clone()),
            host,
            elsewhere: Elsewhere::default(),
            file,
            state: Mutex::default(),
            look: Mutex::default(),
            clock: Clock::default(),
        });
        let watch = me.clone();
        if let Err(e) = std::thread::Builder::new().name("helpers".into()).spawn(move || watch.watch()) {
            tracing::error!("AIs can't give work to one another: {e}");
        }
        me
    }

    fn watch(self: Arc<Self>) {
        loop {
            {
                let mut next = self.clock.next.lock();
                loop {
                    match *next {
                        None => self.clock.set.wait(&mut next),
                        Some(at) if at > Instant::now() => _ = self.clock.set.wait_until(&mut next, at),
                        Some(_) => break,
                    }
                }
                *next = None;
            }
            if std::mem::take(&mut self.state.lock().unsaved) {
                self.save();
            }
            self.refresh();
        }
    }

    /// A look after so many seconds, or before that when one is due earlier.
    fn look_in(&self, seconds: f64) {
        let at = Instant::now() + Duration::from_secs_f64(seconds.max(0.0));
        let mut next = self.clock.next.lock();
        if next.is_none_or(|n| at < n) {
            *next = Some(at);
            self.clock.set.notify_one();
        }
    }

    /// The engine's sessions changed, or an AI said something about its work: one look for all that comes at once.
    pub fn changed(&self) {
        if !self.state.lock().records.is_empty() {
            self.look_in(0.05);
        }
    }

    /// The switch went on or off: what waits is dropped, and the AIs of this computer are looked for.
    pub fn switched(&self) {
        if on() {
            std::thread::spawn(agent::installed);
        } else {
            self.state.lock().notes.clear();
        }
    }

    /// `live` is each live session's id and pid; `launches` the commands AIs ran that open another in a terminal.
    pub fn links(&self, live: &[(String, i32)], launches: &[Launch]) -> Links {
        let mut out = self.own_links(live);
        let others = self.elsewhere.links(live, &out.giver, launches);
        out.foreign = others.keys().cloned().collect();
        out.giver.extend(others);
        out
    }

    fn target(&self, r: &Record) -> Option<crate::mcp::Target> {
        send::targets(&*self.host, true).into_iter().find(|t| t.screen == r.helper)
    }
}
