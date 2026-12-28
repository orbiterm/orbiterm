//! What the screens show: the engine's news and the chats list, kept in one place for every window.

use gpui::*;
use orbiterm_base::proc::{self, Pid};
use orbiterm_base::{now_ms, prefs};
use orbiterm_engine::view::{Event, NativeEvent, SessionBrief, SessionView, StateView};
use orbiterm_engine::{ClaudeAccountInfo, Engine, EngineEvent, Host};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::names::ChatNames;
use orbiterm_model::sidebar::{SidebarModel, Snapshot, TermRow};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

/// Lines the log keeps.
const LOG_LINES: usize = 220;
/// Calls kept of each session, for the line under its terminal.
const CALLS_EACH: usize = 9;

pub enum HubEvent {
    /// The engine's picture changed: sessions, counters, limits.
    State,
    /// New lines of the log.
    Events,
    /// The chats list changed.
    Chats,
    /// A chat got a new name by hand.
    Renamed(String),
}

/// What the engine asks the app: the chats' names and the Claude accounts.
struct AppHost {
    read_only: bool,
}

impl Host for AppHost {
    fn chat_title(&self, id: &str, conversation: Option<&str>, fallback: &str) -> String {
        ChatNames::resolve_alt(id, conversation, fallback)
    }

    fn note_custom_title(&self, id: &str, title: &str, live: bool, when: &dyn Fn(f64) -> Option<f64>) {
        ChatNames::note_custom(id, title, live, when);
    }

    fn prune_chat_names(&self, keep: &HashSet<String>) {
        ChatNames::prune(keep);
    }

    fn claude_accounts(&self) -> Vec<ClaudeAccountInfo> {
        let info = |a: orbiterm_model::accounts::ClaudeAccount| ClaudeAccountInfo {
            limits_path: Some(ClaudeAccounts::limits_path(&a).to_string_lossy().into_owned()),
            id: a.id,
            dir: a.dir,
            label: a.label,
            initial: a.initial,
            hue: a.hue,
            email: a.email,
            org_id: a.org_id,
            org_name: a.org_name,
            plan: a.plan,
        };
        ClaudeAccounts::all().into_iter().map(info).collect()
    }

    fn sync_claude_accounts(&self) {
        if !self.read_only {
            ClaudeAccounts::check_picked();
        }
    }

    fn read_only(&self) -> bool {
        self.read_only
    }
}

/// One of the app's terminals, as the workspace tells it.
#[derive(Clone, Debug)]
pub struct Shell {
    pub name: String,
    pub pid: Option<Pid>,
    pub cwd: String,
    pub shown: bool,
}

pub struct Hub {
    pub engine: Arc<Engine>,
    pub chats: SidebarModel,
    /// The chats list as it is drawn, taken again after each change.
    pub list: Snapshot,
    pub state: Option<Arc<StateView>>,
    pub log: VecDeque<Event>,
    shells: Vec<Shell>,
    colors: RefCell<HashMap<String, usize>>,
    /// Each live session's last calls and lines, with when they came (`calls_of`).
    calls: HashMap<String, VecDeque<(f64, NativeEvent)>>,
}

struct Global_(Entity<Hub>);
impl Global for Global_ {}

impl EventEmitter<HubEvent> for Hub {}

impl Hub {
    pub fn global(cx: &App) -> Entity<Hub> {
        cx.global::<Global_>().0.clone()
    }

    /// Starts the engine. `read_only`: it installs nothing in the AIs' settings (a look at real data, a second Orbiterm).
    pub fn init(read_only: bool, cx: &mut App) {
        let (engine, news) = Engine::channel(Arc::new(AppHost { read_only }));
        engine.start();
        let hub = cx.new(|cx| {
            cx.spawn(async move |this: WeakEntity<Hub>, cx| {
                while let Ok(first) = news.recv().await {
                    // What came meanwhile goes in the same go: one redraw for all of it.
                    let mut batch = vec![first];
                    while let Ok(more) = news.try_recv() {
                        batch.push(more);
                    }
                    if this.update(cx, |hub, cx| hub.take(batch, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
            // What runs in the plain terminals: looked at while the app is in use.
            cx.spawn(async move |this: WeakEntity<Hub>, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    if this.update(cx, |hub, cx| if cx.active_window().is_some() { hub.look_at_shells(cx) }).is_err() {
                        break;
                    }
                }
            })
            .detach();
            let mut chats = SidebarModel::new();
            let list = chats.snapshot();
            Hub { engine: Arc::new(engine), chats, list, state: None, log: VecDeque::new(), shells: Vec::new(), colors: RefCell::default(), calls: HashMap::new() }
        });
        cx.set_global(Global_(hub));
    }

    fn take(&mut self, batch: Vec<EngineEvent>, cx: &mut Context<Self>) {
        let (mut state, mut events, mut chats) = (false, false, false);
        for e in batch {
            match e {
                EngineEvent::Init { state: s, log, .. } => {
                    self.state = Some(s);
                    self.log = log.into_iter().filter(Event::is_logged).collect();
                    (state, events) = (true, true);
                }
                EngineEvent::State { state: s, briefs, .. } => {
                    self.state = Some(s);
                    self.calls.retain(|id, _| briefs.iter().any(|b| b.live && b.id == *id));
                    self.chats.set_briefs(briefs.into_iter().map(|b| (b.id.clone(), b)).collect());
                    (state, chats) = (true, true);
                }
                EngineEvent::Events { events: new, .. } => {
                    for e in new {
                        self.log_event(e);
                    }
                    events = true;
                }
                EngineEvent::History(items) => {
                    self.chats.items = items;
                    chats = true;
                }
                EngineEvent::NativeEvents(new) => {
                    for e in new.into_iter().filter(|e| e.kind != "usage" && e.kind != "result") {
                        let calls = self.calls.entry(e.sid.clone()).or_default();
                        calls.push_back((now_ms(), e));
                        while calls.len() > CALLS_EACH {
                            calls.pop_front();
                        }
                    }
                    events = true;
                }
            }
        }
        while self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
        if chats {
            self.refresh(cx);
        }
        if state {
            cx.emit(HubEvent::State);
        }
        if events {
            cx.emit(HubEvent::Events);
        }
        cx.notify();
    }

    /// A call's result goes to the line of its call.
    fn log_event(&mut self, e: Event) {
        if e.k == "result" {
            if let Some(line) = self.log.iter_mut().rev().find(|l| l.k == "tool" && l.id == e.id) {
                (line.ok, line.d, line.m) = (e.ok, e.d, e.m);
            }
        } else if e.is_logged() {
            self.log.push_back(e);
        }
    }

    /// The list again, after a change to what it is made of; told only when it differs.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let list = self.chats.snapshot();
        if list != self.list {
            self.list = list;
            cx.emit(HubEvent::Chats);
            cx.notify();
        }
    }

    /// A change the user made to the list.
    pub fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SidebarModel)) {
        f(&mut self.chats);
        self.refresh(cx);
    }

    pub fn rename(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        self.chats.rename(id, name);
        self.engine.republish_names();
        self.refresh(cx);
        cx.emit(HubEvent::Renamed(id.to_owned()));
    }

    /// The app's terminals changed: the engine matches the sessions in them, the list shows the others.
    pub fn set_shells(&mut self, shells: Vec<Shell>, front: Option<String>, cx: &mut Context<Self>) {
        self.engine.set_app_shells(shells.iter().filter_map(|s| Some((s.pid?, s.name.clone()))).collect());
        self.shells = shells;
        let brief = |name: &str| self.chats.briefs.values().find(|b| b.live && b.tab.as_deref() == Some(name));
        self.chats.active_session_id = front.as_deref().and_then(brief).map(|b| b.conv_id.clone().unwrap_or_else(|| b.id.clone()));
        self.chats.open_in_tabs = self.chats.briefs.values().filter(|b| b.live && b.tab.is_some()).map(|b| b.id.clone()).collect();
        self.look_at_shells(cx);
    }

    /// The terminals with no AI in them, and what runs in each.
    fn look_at_shells(&mut self, cx: &mut Context<Self>) {
        let with_ai: HashSet<&str> = self.chats.briefs.values().filter(|b| b.live).filter_map(|b| b.tab.as_deref()).collect();
        let rows: Vec<TermRow> = self
            .shells
            .iter()
            .filter(|s| !with_ai.contains(s.name.as_str()))
            .map(|s| TermRow {
                id: s.name.clone(),
                cwd: s.pid.and_then(proc::cwd).map_or_else(|| s.cwd.clone(), |p| p.to_string_lossy().into_owned()),
                title: String::new(),
                job: s.pid.and_then(job).unwrap_or_default(),
                shown: s.shown,
            })
            .collect();
        if rows != self.chats.terminals {
            self.chats.terminals = rows;
            self.refresh(cx);
        }
    }

    pub fn sessions(&self) -> &[SessionView] {
        self.state.as_ref().map_or(&[], |s| &s.sessions)
    }

    /// The live session in one of the app's terminals.
    pub fn brief_in(&self, terminal: &str) -> Option<&SessionBrief> {
        self.chats.briefs.values().find(|b| b.live && b.tab.as_deref() == Some(terminal))
    }

    /// The folders the app's plain terminals are in now (Source Control lists their repos).
    pub fn shell_dirs(&self) -> Vec<String> {
        self.shells.iter().map(|s| s.cwd.clone()).filter(|d| !d.is_empty()).collect()
    }

    pub fn shell_pids(&self) -> Vec<Pid> {
        self.shells.iter().filter_map(|s| s.pid).collect()
    }

    /// A session's last calls and lines, the newest last.
    pub fn calls_of(&self, id: &str) -> impl DoubleEndedIterator<Item = &(f64, NativeEvent)> {
        self.calls.get(id).into_iter().flatten()
    }

    pub fn session_name(&self, id: &str) -> String {
        self.sessions().iter().find(|s| s.id == id).map_or_else(|| id.chars().take(8).collect(), |s| s.name.clone())
    }

    /// A session's colour, given in the order they are first seen.
    pub fn hue(&self, id: &str) -> Hsla {
        const HUES: [&str; 10] = ["hue0", "hue1", "hue2", "hue3", "hue4", "hue5", "hue6", "hue7", "hue8", "hue9"];
        let mut colors = self.colors.borrow_mut();
        let next = colors.len();
        crate::c(HUES[*colors.entry(id.to_owned()).or_insert(next) % HUES.len()])
    }

    /// How long a session has had its status.
    pub fn since(s: &SessionView) -> f64 {
        now_ms() - if s.status_since > 0.0 { s.status_since } else { s.last_ts }
    }
}

/// The program in front in a shell, if it isn't the shell itself.
fn job(shell: Pid) -> Option<String> {
    #[cfg(target_os = "macos")]
    let front = proc::foreground_group(shell).filter(|p| *p != shell)?;
    #[cfg(not(target_os = "macos"))]
    let front = proc::children(shell).into_iter().last()?;
    proc::name(front)
}

/// A setting that is a list of texts.
pub fn pref_set(key: &str) -> HashSet<String> {
    match prefs::get(key) {
        Some(serde_json::Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        _ => HashSet::new(),
    }
}

pub fn keep_pref_set(key: &str, set: &HashSet<String>) {
    let mut all: Vec<&String> = set.iter().collect();
    all.sort();
    prefs::set(key, serde_json::json!(all));
}
