//! What the screens show: the engine's news and the chats list, kept in one place for every window.

use crate::modes::{self, ModesChanged};
use gpui::*;
use orbiterm_base::links::{Launch, Links};
use orbiterm_base::proc::{self, Pid};
use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_engine::view::{Event, NativeEvent, SessionBrief, SessionView, StateView};
use orbiterm_engine::{ClaudeAccountInfo, Engine, EngineEvent, Host, WorktreeInfo};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::names::ChatNames;
use crate::party::{self, Show};
use orbiterm_model::sidebar::{SidebarModel, Snapshot, TermRow};
use orbiterm_model::trash::TrashedChat;
use orbiterm_model::worktree;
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
    /// A session began to wait for the user.
    Needs,
    /// The chats list changed.
    Chats,
    /// A chat got a new name by hand.
    Renamed(String),
    /// Every record the engine had, the ones no log line is made of too (the map's page draws them all), with the show's.
    Feed(Arc<Vec<Event>>),
    /// The sessions' calls and results as they came.
    Calls(Arc<Vec<NativeEvent>>),
}

/// Which AIs work for which, as far as the app knows it.
pub trait Helping: Send + Sync {
    /// The AIs a shell command opens in a terminal of their own.
    fn opens(&self, command: &str) -> HashSet<&'static str>;
    /// `live`: each live session's id and pid; `launches`: the commands that opened one.
    fn links(&self, live: &[(String, i32)], launches: &[Launch]) -> Links;
}

/// What the engine asks the app: the chats' names, the Claude accounts, the worktrees and who works for whom.
struct AppHost {
    read_only: bool,
    helping: Option<Box<dyn Helping>>,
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

    fn worktree_info(&self, cwd: &str) -> Option<WorktreeInfo> {
        let w = worktree::source().info(cwd)?;
        Some(WorktreeInfo { main: w.main, top: w.top, branch: w.branch, sub: w.sub, linked: w.linked })
    }

    fn opens(&self, command: &str) -> HashSet<&'static str> {
        self.helping.as_ref().map(|h| h.opens(command)).unwrap_or_default()
    }

    fn links(&self, live: &[(String, i32)], launches: &[Launch]) -> Links {
        self.helping.as_ref().map(|h| h.links(live, launches)).unwrap_or_default()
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

impl Shell {
    /// The folder it is in now; the one it started in when that can't be told.
    fn dir(&self) -> String {
        self.pid.and_then(proc::cwd).map_or_else(|| self.cwd.clone(), |p| p.to_string_lossy().into_owned())
    }
}

pub struct Hub {
    pub engine: Arc<Engine>,
    pub chats: SidebarModel,
    /// The chats list as it is drawn, taken again after each change.
    pub list: Snapshot,
    /// What the screens show: the engine's day, with party mode's show in it while it is on. The app makes the real texts up
    /// itself as it draws (streamer mode), so only the show's own are made up here.
    pub state: Option<Arc<StateView>>,
    /// What the engine says, as it is: for what must keep the real sessions (pings, the chats list, clean-up).
    pub raw: Option<Arc<StateView>>,
    /// The log as shown, with the show's lines in it.
    pub log: VecDeque<Event>,
    /// The log as it is.
    pub raw_log: VecDeque<Event>,
    /// Party mode's show while it is on, and which run of it the timer is for.
    show: Option<Show>,
    show_run: u64,
    show_ticks: u64,
    shells: Vec<Shell>,
    colors: RefCell<HashMap<String, usize>>,
    /// Every session's name as last seen: the log still names one that is gone.
    names: HashMap<String, String>,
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
    pub fn init(read_only: bool, helping: Option<Box<dyn Helping>>, cx: &mut App) {
        let modes = modes::global(cx);
        let (engine, news) = Engine::channel(Arc::new(AppHost { read_only, helping }));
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
                    let Ok(plain) = this.update(cx, |hub, cx| cx.active_window().map(|_| hub.plain_shells())) else { break };
                    let Some(plain) = plain else { continue };
                    // Windows reads the list of all processes for it, some milliseconds for each terminal.
                    let rows = cx.background_spawn(async move { rows_of(plain) }).await;
                    let _ = this.update(cx, |hub, cx| {
                        let still: HashSet<String> = hub.plain_shells().into_iter().map(|s| s.name).collect();
                        hub.show_shells(rows.into_iter().filter(|r| still.contains(&r.id)).collect(), cx);
                    });
                }
            })
            .detach();
            let mut chats = SidebarModel::new();
            let list = chats.snapshot();
            // A mode switched in the map's corner or anywhere else.
            cx.subscribe(&modes, |hub, _, _: &ModesChanged, cx| hub.modes_changed(cx)).detach();
            Hub {
                engine: Arc::new(engine),
                chats,
                list,
                state: None,
                raw: None,
                log: VecDeque::new(),
                raw_log: VecDeque::new(),
                show: None,
                show_run: 0,
                show_ticks: 0,
                shells: Vec::new(),
                colors: RefCell::default(),
                names: HashMap::new(),
                calls: HashMap::new(),
            }
        });
        cx.set_global(Global_(hub));
    }

    fn take(&mut self, batch: Vec<EngineEvent>, cx: &mut Context<Self>) {
        let (mut state, mut events, mut chats, mut needs) = (false, false, false, false);
        for e in batch {
            match e {
                EngineEvent::Init { state: s, log } => {
                    modes::learn(&s);
                    self.raw = Some(s);
                    self.raw_log = log.into_iter().filter(Event::is_logged).collect();
                    self.log = self.raw_log.clone();
                    (state, events) = (true, true);
                }
                EngineEvent::State { state: s, briefs } => {
                    modes::learn(&s);
                    let before = self.raw.replace(s.clone());
                    for line in before.iter().flat_map(|b| turns(b, &s)) {
                        needs |= line.err == Some(true);
                        self.raw_log.push_back(line.clone());
                        self.log.push_back(line);
                        events = true;
                    }
                    self.calls.retain(|id, _| briefs.iter().any(|b| b.live && b.id == *id));
                    self.chats.set_briefs(briefs.into_iter().map(|b| (b.id.clone(), b)).collect());
                    (state, chats) = (true, true);
                }
                EngineEvent::Events { events: new } => {
                    for e in &new {
                        self.log_event(e);
                    }
                    cx.emit(HubEvent::Feed(Arc::new(new)));
                    events = true;
                }
                EngineEvent::History(items) => {
                    self.chats.items = items;
                    chats = true;
                }
                EngineEvent::NativeEvents(new) => {
                    for e in new.iter().filter(|e| e.kind != "usage" && e.kind != "result") {
                        let calls = self.calls.entry(e.sid.clone()).or_default();
                        calls.push_back((now_ms(), e.clone()));
                        while calls.len() > CALLS_EACH {
                            calls.pop_front();
                        }
                    }
                    cx.emit(HubEvent::Calls(Arc::new(new)));
                    events = true;
                }
            }
        }
        while self.raw_log.len() > LOG_LINES {
            self.raw_log.pop_front();
        }
        self.trim_log();
        if state {
            self.reshow();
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
        if needs {
            cx.emit(HubEvent::Needs);
        }
        cx.notify();
    }

    /// A call's result goes to the line of its call.
    fn log_event(&mut self, e: &Event) {
        if e.k == "result" {
            for log in [&mut self.raw_log, &mut self.log] {
                if let Some(line) = log.iter_mut().rev().find(|l| l.k == "tool" && l.id == e.id) {
                    (line.ok, line.d, line.m) = (e.ok, e.d, e.m.clone());
                }
            }
        } else if e.is_logged() {
            self.raw_log.push_back(e.clone());
            self.log.push_back(e.clone());
        }
    }

    /// The shown log keeps 220 lines, 380 while the show is on (its own go first: the real ones stay).
    fn trim_log(&mut self) {
        let keep = if self.show.is_some() { 380 } else { LOG_LINES };
        while self.log.len() > keep {
            match self.log.iter().position(|e| party::is_show(&e.s)) {
                Some(i) => self.log.remove(i),
                None => self.log.pop_front(),
            };
        }
    }

    /// What is shown, made again from what the engine said and the show.
    fn reshow(&mut self) {
        self.state = match (&self.raw, &self.show) {
            (Some(raw), Some(show)) => Some(Arc::new(party::view(raw, show))),
            (raw, _) => raw.clone(),
        };
        for s in self.state.iter().flat_map(|s| &s.sessions) {
            if self.names.get(&s.id) != Some(&s.name) {
                self.names.insert(s.id.clone(), s.name.clone());
            }
        }
    }

    /// A mode was switched: the show starts or stops at once, and what is shown is made again.
    fn modes_changed(&mut self, cx: &mut Context<Self>) {
        match (party::on(), self.show.is_some()) {
            (true, false) => {
                self.show = Some(Show::start(now_ms()));
                self.show_run += 1;
                self.run_show(cx);
            }
            (false, true) => {
                // Its lines in the log go with it.
                self.show = None;
                self.names.retain(|id, _| !party::is_show(id));
                self.log = self.raw_log.clone();
            }
            _ => {}
        }
        self.reshow();
        self.list = self.chats.snapshot();
        cx.emit(HubEvent::State);
        cx.emit(HubEvent::Events);
        cx.emit(HubEvent::Chats);
        cx.notify();
    }

    /// The show's timer: a step four times a second, the picture twice. It ends with the show.
    fn run_show(&mut self, cx: &mut Context<Self>) {
        let run = self.show_run;
        cx.spawn(async move |this: WeakEntity<Hub>, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                match this.update(cx, |hub, cx| hub.step_show(run, cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        })
        .detach();
    }

    fn step_show(&mut self, run: u64, cx: &mut Context<Self>) -> bool {
        let Some(show) = self.show.as_mut().filter(|_| run == self.show_run) else { return false };
        let lines = show.step(now_ms());
        let news = !lines.is_empty();
        for e in &lines {
            self.show_line(e.clone());
        }
        self.show_ticks += 1;
        if news {
            self.trim_log();
            cx.emit(HubEvent::Feed(Arc::new(lines)));
            cx.emit(HubEvent::Events);
        }
        if self.show_ticks.is_multiple_of(2) {
            self.reshow();
            cx.emit(HubEvent::State);
        }
        cx.notify();
        true
    }

    /// One of the show's lines: the shown log only, never the real one.
    fn show_line(&mut self, e: Event) {
        if e.k == "result" {
            if let Some(line) = self.log.iter_mut().rev().find(|l| l.k == "tool" && l.id == e.id) {
                (line.ok, line.d, line.m) = (e.ok, e.d, e.m);
            }
        } else {
            self.log.push_back(e);
        }
    }

    /// A card's red button on one of the show's sessions: it just goes.
    pub fn end_show(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(show) = self.show.as_mut() {
            show.end(id);
            self.reshow();
            cx.emit(HubEvent::State);
            cx.notify();
        }
    }

    /// The engine's day as the map shows it: while a mode is on every text is made up (streamer mode's names), with the show in it.
    pub fn map_state(&self) -> Option<Arc<StateView>> {
        if !modes::names_on() {
            return self.state.clone();
        }
        let made = modes::made_up_state(self.raw.as_ref()?);
        Some(Arc::new(match &self.show {
            Some(show) => party::view(&made, show),
            None => made,
        }))
    }

    /// A log line as the map shows it: made up while a mode is on.
    pub fn map_event(&self, e: &Event) -> Event {
        if modes::names_on() { modes::made_up_event(e) } else { e.clone() }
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

    /// The files of deleted chats are gone (`failed`: all but these): the engine reads the folders again.
    pub fn erased(&mut self, chats: &[TrashedChat], failed: &[String], cx: &mut Context<Self>) {
        if self.chats.finish_erase(chats, failed) {
            self.engine.refresh_history_soon();
        }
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
    pub fn look_at_shells(&mut self, cx: &mut Context<Self>) {
        let rows = rows_of(self.plain_shells());
        self.show_shells(rows, cx);
    }

    fn plain_shells(&self) -> Vec<Shell> {
        let with_ai: HashSet<&str> = self.chats.briefs.values().filter(|b| b.live).filter_map(|b| b.tab.as_deref()).collect();
        self.shells.iter().filter(|s| !with_ai.contains(s.name.as_str())).cloned().collect()
    }

    fn show_shells(&mut self, rows: Vec<TermRow>, cx: &mut Context<Self>) {
        if rows != self.chats.terminals {
            self.chats.terminals = rows;
            self.refresh(cx);
        }
    }

    /// The sessions as shown: the real ones and the show's.
    pub fn sessions(&self) -> &[SessionView] {
        self.state.as_ref().map_or(&[], |s| &s.sessions)
    }

    /// The live session in one of the app's terminals.
    pub fn brief_in(&self, terminal: &str) -> Option<&SessionBrief> {
        self.chats.briefs.values().find(|b| b.live && b.tab.as_deref() == Some(terminal))
    }

    /// The folders the app's terminals are in now.
    pub fn shell_dirs(&self) -> Vec<String> {
        self.shells.iter().map(Shell::dir).filter(|d| !d.is_empty()).collect()
    }

    /// One of the app's terminals by its session's name.
    pub fn shell(&self, name: &str) -> Option<&Shell> {
        self.shells.iter().find(|s| s.name == name)
    }

    pub fn shell_pids(&self) -> Vec<Pid> {
        self.shells.iter().filter_map(|s| s.pid).collect()
    }

    /// A session's last calls and lines, the newest last.
    pub fn calls_of(&self, id: &str) -> impl DoubleEndedIterator<Item = &(f64, NativeEvent)> {
        self.calls.get(id).into_iter().flatten()
    }

    pub fn session_name(&self, id: &str) -> String {
        self.names.get(id).cloned().unwrap_or_else(|| id.chars().take(6).collect())
    }

    /// A session's colour, given in the order they are first seen.
    pub fn hue(&self, id: &str) -> Hsla {
        const HUES: [&str; 10] = ["hue0", "hue1", "hue2", "hue3", "hue4", "hue5", "hue6", "hue7", "hue8", "hue9"];
        crate::c(HUES[self.number(id) % HUES.len()])
    }

    /// A session's number, in the order they were first seen: its colour is by it, here and on the map.
    pub fn number(&self, id: &str) -> usize {
        let mut colors = self.colors.borrow_mut();
        let next = colors.len();
        *colors.entry(id.to_owned()).or_insert(next)
    }

    /// How long a session has had its status.
    pub fn since(s: &SessionView) -> f64 {
        now_ms() - if s.status_since > 0.0 { s.status_since } else { s.last_ts }
    }
}

/// The log's own lines: a session came, needs you, is done, went on or ended.
fn turns(before: &StateView, now: &StateView) -> Vec<Event> {
    let line = |id: &str, text: String, needs: bool| Event { err: needs.then_some(true), ..Event::new("state", now_ms(), id, None).label(text) };
    let mut out = Vec::new();
    for s in &now.sessions {
        let Some(b) = before.sessions.iter().find(|b| b.id == s.id) else {
            out.push(line(&s.id, tp("app.log.online", &[("cwd", &s.cwd)]), false));
            continue;
        };
        if b.status != s.status {
            match s.status.as_str() {
                "waiting" => {
                    let what = s.waiting_for.as_deref().filter(|w| !w.is_empty()).map_or_else(|| t("app.log.needs.default"), party::wait_shown);
                    out.push(line(&s.id, tp("app.log.needs", &[("what", &what)]), true));
                }
                "idle" => out.push(line(&s.id, t("app.log.finished"), false)),
                "ended" => out.push(line(&s.id, t("app.log.ended"), false)),
                "busy" if b.status == "waiting" => out.push(line(&s.id, t("app.log.unblocked"), false)),
                _ => {}
            }
        } else if s.status == "idle" && s.prompts > b.prompts {
            // A turn so quick that it began and ended between two states.
            out.push(line(&s.id, t("app.log.finished"), false));
        }
    }
    for b in before.sessions.iter().filter(|b| b.status != "ended" && !now.sessions.iter().any(|s| s.id == b.id)) {
        out.push(line(&b.id, t("app.log.ended"), false));
    }
    out
}

fn rows_of(shells: Vec<Shell>) -> Vec<TermRow> {
    let row = |s: Shell| TermRow {
        cwd: s.dir(),
        title: String::new(),
        job: s.pid.and_then(job).unwrap_or_default(),
        shown: s.shown,
        id: s.name,
    };
    shells.into_iter().map(row).collect()
}

/// The program in front in a shell, if it isn't the shell itself.
fn job(shell: Pid) -> Option<String> {
    proc::name(proc::foreground_group(shell).filter(|p| *p != shell)?)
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
