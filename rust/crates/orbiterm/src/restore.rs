//! What comes back after an update's restart or a crash: the terminals with the AI chats in them, and the tabs and splits they
//! were in.

use crate::hub::Hub;
use crate::desk::Desk;
use gpui::*;
use orbiterm_base::proc::{self, Pid};
use orbiterm_base::{now_ms, paths};
use orbiterm_base::ais::{is_claude, other_ai};
use orbiterm_model::launch::{self, Tool};
use orbiterm_model::session::{self, LiveSession, NearestBrief, Restored, SessionSnapshot, SessionState};
use orbiterm_term::host::{self, Survivor};
use orbiterm_term::session::Launch;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// What the next start finds of the terminals of this run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Back {
    /// Nothing: they end.
    No,
    /// They start again as they were (or are still there, in the session host).
    AfterUpdate,
    /// The session host keeps them running until then.
    Attached,
}

/// The snapshot's reason for a quit that left the terminals in the session host.
const HOSTED: &str = "hosted";

/// Writes down what runs, whenever it changes: on another thread, as it looks at the terminals' processes (Windows reads the list
/// of all of them for each terminal) and its files have to be safe on the disk.
#[derive(Default)]
pub struct Keeper {
    /// Off until this launch has read what the last one left.
    ready: bool,
    writer: Arc<Writer>,
}

#[derive(Default)]
struct Writer {
    /// What is written next, and whether somebody is at it: of what comes meanwhile only the last counts.
    next: Mutex<(Option<Open>, bool)>,
    /// Held while the files are written. The window's thread only waits for it when the app goes.
    known: Mutex<Known>,
}

impl Writer {
    fn next(&self) -> Option<Open> {
        let mut next = self.next.lock();
        let open = next.0.take();
        next.1 = open.is_some();
        open
    }
}

/// The app's terminals and tabs at one moment.
struct Open {
    reason: &'static str,
    terminals: Vec<Terminal>,
    tabs: Value,
}

struct Terminal {
    name: String,
    shell: Option<Pid>,
    /// Its shell is still to come: it is written down all the same.
    starting: bool,
    start: Launch,
    /// The nearest AI's, its folder and its title.
    brief: Option<(NearestBrief, String, String)>,
}

fn open(reason: &'static str, desk: &Entity<Desk>, hub: &Entity<Hub>, cx: &App) -> Open {
    let (desk, hub) = (desk.read(cx), hub.read(cx));
    let all = desk.workspaces();
    let sessions = all.iter().map(|w| w.read(cx)).flat_map(|w| w.panes.iter().chain(&w.parked)).map(|p| p.view.read(cx).session()).filter(|s| !s.finished());
    let terminals = sessions
        .map(|s| {
            let name = s.name();
            let brief = hub.brief_in(&name).map(|b| (NearestBrief { id: b.id.clone(), name: b.name.clone(), conv_id: b.conv_id.clone() }, b.cwd.clone(), b.title.clone()));
            Terminal { shell: s.pid(), starting: s.starting(), start: s.launch(), brief, name }
        })
        .collect();
    Open { reason, terminals, tabs: desk.layout(cx) }
}

#[derive(Default)]
struct Known {
    states: HashMap<String, SessionState>,
    last: Option<(SessionSnapshot, Value)>,
    /// What could not be started again: the next launch tries once more.
    lost: Vec<LiveSession>,
}

impl Known {
    fn write(&mut self, open: Open) {
        self.states.retain(|name, _| open.terminals.iter().any(|t| t.name == *name));
        let mut live: Vec<LiveSession> = open.terminals.into_iter().filter_map(|t| self.look(t)).collect();
        self.lost.retain(|l| l.ai.is_none() || live.iter().all(|s| s.ai != l.ai));
        live.extend(self.lost.iter().cloned());
        let now = (session::current_snapshot(open.reason, live), open.tabs);
        if self.last.as_ref() == Some(&now) {
            return;
        }
        if let Err(e) = now.0.write() {
            tracing::warn!("cannot write down the open terminals: {e:#}");
        }
        if let Err(e) = paths::write_private(&layout_path(), now.1.to_string().as_bytes()) {
            tracing::warn!("cannot write down the tabs: {e}");
        }
        self.last = Some(now);
    }

    fn look(&mut self, Terminal { name, shell, starting, start, brief }: Terminal) -> Option<LiveSession> {
        if shell.is_none() && !starting {
            return None;
        }
        let state = self.states.entry(name.clone()).or_insert_with(|| {
            let args = start.command.as_ref().map(|c| if c.first().is_some_and(|p| p == "claude") { &c[1..] } else { &c[..] });
            SessionState { ai: launch::resuming(args), ai_seen: false, started: now_ms() }
        });
        if starting {
            // Its AI's time to show runs from when the shell is there.
            state.started = now_ms();
        }
        let nearest = brief.as_ref().map(|b| &b.0);
        let known = nearest.and_then(|b| if b.id.starts_with("ai:") { tool_named(&b.name) } else { Some(Tool::Claude) });
        session::inspect(state, nearest, |tool| known == Some(tool) || shell.is_some_and(|s| runs(s, tool)), now_ms());
        Some(LiveSession {
            name,
            cwd: start.cwd.to_string_lossy().into_owned(),
            shell_cwd: shell.and_then(proc::cwd).map(|p| p.to_string_lossy().into_owned()),
            account: start.account_dir.and_then(|d| account_in(&d)),
            ai: state.ai.clone(),
            brief_cwd: brief.as_ref().map(|b| b.1.clone()),
            brief_title: brief.map(|b| b.2),
        })
    }
}

impl Keeper {
    /// The last run's terminals are back, all but `lost`.
    pub fn begin(&mut self, lost: Vec<Restored>) {
        self.ready = true;
        self.writer.known.lock().lost = lost.into_iter().map(|r| LiveSession { ai: r.resumed, name: r.name, cwd: r.cwd, account: r.account, shell_cwd: None, brief_cwd: None, brief_title: Some(r.title) }).collect();
    }

    pub fn keep(&mut self, desk: &Entity<Desk>, hub: &Entity<Hub>, cx: &App) {
        if !self.ready {
            return;
        }
        let open = open("running", desk, hub, cx);
        let mut next = self.writer.next.lock();
        next.0 = Some(open);
        if std::mem::replace(&mut next.1, true) {
            return;
        }
        drop(next);
        let writer = self.writer.clone();
        cx.background_spawn(async move {
            while let Some(open) = writer.next() {
                writer.known.lock().write(open);
            }
        })
        .detach();
    }

    /// The app is on its way out: what comes back is written once more, before an update with what each terminal showed.
    pub fn leave(&mut self, back: Back, desk: &Entity<Desk>, hub: &Entity<Hub>, cx: &App) {
        // Before this launch has read what the last one left, the files are that one's.
        if !std::mem::take(&mut self.ready) {
            return;
        }
        session::end_restore_mark();
        // The one under way ends first, and none comes after this one.
        self.writer.next();
        let mut known = self.writer.known.lock();
        match back {
            Back::No => {
                SessionSnapshot::delete();
                let _ = std::fs::remove_file(layout_path());
                return;
            }
            Back::Attached => return known.write(open(HOSTED, desk, hub, cx)),
            Back::AfterUpdate => known.write(open("update", desk, hub, cx)),
        }
        let all = desk.read(cx).workspaces();
        for pane in all.iter().map(|w| w.read(cx)).flat_map(|w| w.panes.iter().chain(&w.parked)) {
            let view = pane.view.read(cx);
            if let Err(e) = session::save_history(&view.session().name(), &view.whole_text(), 0) {
                tracing::warn!("cannot keep a terminal's text: {e}");
            }
        }
    }
}

fn tool_named(name: &str) -> Option<Tool> {
    match name {
        "Codex" => Some(Tool::Codex),
        "Antigravity" => Some(Tool::Agy),
        "Cursor" => Some(Tool::Cursor),
        _ => None,
    }
}

fn runs(shell: Pid, tool: Tool) -> bool {
    proc::descendants(shell, 6).into_iter().any(|p| match tool {
        Tool::Claude => is_claude(p),
        _ => other_ai(p).and_then(tool_named) == Some(tool),
    })
}

fn account_in(dir: &std::path::Path) -> Option<String> {
    let all = orbiterm_model::accounts::ClaudeAccounts::all();
    all.into_iter().find(|a| a.dir.as_deref().is_some_and(|d| std::path::Path::new(d) == dir)).map(|a| a.id)
}

/// Whether a window's saved tabs have this terminal in them.
pub fn mentions(layout: &Value, name: &str) -> bool {
    match layout {
        Value::String(s) => s == name,
        Value::Array(a) => a.iter().any(|v| mentions(v, name)),
        Value::Object(o) => o.values().any(|v| mentions(v, name)),
        _ => false,
    }
}

pub fn layout_path() -> PathBuf {
    paths::data().join(format!("tabs-{}.json", session::prefix().trim_end_matches('-')))
}

/// Starts again what the last run left, once, when the window opens. `done` gets the sessions and the tabs they were in.
pub fn read(cx: &mut App, done: impl FnOnce(Vec<Restored>, Option<Value>, &mut App) + 'static) {
    cx.spawn(async move |cx| {
        let (back, layout) = cx.background_spawn(async { left() }).await;
        cx.update(|cx| done(back, layout, cx));
        cx.background_spawn(async { host::end_unclaimed() }).await;
        // A run that lives this long isn't one that dies of what it restored.
        cx.background_executor().timer(Duration::from_secs(60)).await;
        session::end_restore_mark();
    })
    .detach();
}

/// The last run's terminals, with the installed app's when this one has just taken its place. Blocks.
fn left() -> (Vec<Restored>, Option<Value>) {
    let survivors = host::survivors();
    let kept = |name: &str| survivors.iter().any(|s| s.name == name);
    let mut snapshot = SessionSnapshot::read();
    let known: Vec<String> = snapshot.iter().flat_map(|s| &s.sessions).map(|e| e.name.clone()).collect();
    // Left in the host by a quit: what it doesn't have any more (the computer was off) is over.
    if let Some(s) = snapshot.as_mut().filter(|s| s.reason == HOSTED) {
        s.sessions.retain(|e| kept(&e.name));
    }
    let snapshot = crate::legacy::bring_over(snapshot);
    let looping = session::begin_restore(snapshot.is_some());
    let mut back = snapshot.map_or_else(Vec::new, |snapshot| {
        let elsewhere = session::running_elsewhere(&snapshot, &paths::claude().join("sessions"));
        session::plan_restore(&snapshot, &elsewhere, looping, &Default::default())
    });
    for s in survivors {
        match back.iter_mut().find(|r| r.name == s.name) {
            Some(r) => r.args = args_of(&s),
            None => back.push(attached(s)),
        }
    }
    // What one that doesn't come back showed is of no use to anybody.
    known.iter().filter(|n| !back.iter().any(|r| r.name == **n)).for_each(|n| session::forget_history(n));
    (back, std::fs::read(layout_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()))
}

/// What a terminal still running in the session host was started with, as a snapshot says it.
fn args_of(s: &Survivor) -> Option<Vec<String>> {
    s.launch.command.as_ref().map(|c| if c.first().is_some_and(|p| p == "claude") { c[1..].to_vec() } else { c.clone() })
}

/// A terminal the host kept that no snapshot knows (the app was killed before it wrote one).
fn attached(s: Survivor) -> Restored {
    Restored {
        args: args_of(&s),
        cwd: s.launch.cwd.to_string_lossy().into_owned(),
        resumed: None,
        notice: String::new(),
        title: String::new(),
        account: s.launch.account_dir.as_deref().and_then(account_in),
        claude_session_id: None,
        name: s.name,
    }
}

/// What a restored terminal shows first: what the last run kept of it, then why it is a new shell, dimmed.
pub fn first_text(r: &Restored) -> String {
    let mut text = String::new();
    for line in session::take_history(&r.name) {
        text.push_str(&line);
        text.push_str("\r\n");
    }
    format!("{text}\x1b[2m{}\x1b[0m\r\n\r\n", r.notice)
}
