//! The engine's thread: boot, the file watcher, the timers and publishing (RadarEngine.swift's boot, timers, startWatch
//! and publishing).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Sender;
use notify::{RecursiveMode, Watcher};
use orbiterm_base::paths;
use orbiterm_usage::ledger::{Days, Ledger};
use orbiterm_usage::{codex_hooks, cursor_hooks, cursor_usage, limits};
use parking_lot::Mutex;
use serde_json::Value;

use crate::chat_paths::cursor_home;
use crate::state::{EngineEvent, Job, MIN, State};
use crate::support::{claude_dir, now_ms};
use crate::usage_glue;
use crate::view::{InitView, NativeEvent, SessionBrief, StateView};
use crate::{Host, GitSession};

/// What the app and the engine's helper threads tell its thread.
pub(crate) enum Cmd {
    Start,
    RequestInit,
    PageOpen(bool),
    SetAppShells(HashMap<i32, String>),
    Dismiss(String, Option<i32>),
    RefreshHistory,
    RepublishNames,
    /// The watcher put the first of some changed paths in the engine's list.
    Paths,
    EventsLost,
    CodexUsage(Option<Value>),
    AgyUsage(Option<Value>),
    CursorUsage(cursor_usage::Outcome),
    LedgerDone(Days, f64, f64),
    LogPathOfOther(String, mpsc::Sender<Option<String>>),
    SpendHistory(String, mpsc::Sender<Value>),
    RecentFolders(usize, mpsc::Sender<Vec<(String, f64)>>),
    GitSources(mpsc::Sender<GitSources>),
    Stop,
}

/// What Source Control needs: today's sessions and where they work, the files they wrote today with the sessions that
/// wrote each, and the files their shell commands wrote, deleted or moved.
#[derive(Clone, Debug, Default)]
pub struct GitSources {
    pub sessions: Vec<GitSession>,
    pub written: HashMap<String, Vec<String>>,
    pub shell_files: HashMap<String, Vec<String>>,
}

/// The handle the app holds. Everything runs on the engine's own thread.
pub struct Engine {
    tx: mpsc::Sender<Cmd>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Engine {
    /// An engine that sends what it finds to `out`. Nothing happens until `start`.
    pub fn new(host: Arc<dyn Host>, out: Sender<EngineEvent>) -> Engine {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let state = State::new(host, out, tx.clone());
        let thread = thread::Builder::new()
            .name("orbiterm-engine".into())
            .spawn(move || Runner::new(state, rx).run())
            .map_err(|e| tracing::error!("cannot start the engine's thread: {e}"))
            .ok();
        Engine { tx, thread }
    }

    /// An engine and the channel its events come on.
    pub fn channel(host: Arc<dyn Host>) -> (Engine, async_channel::Receiver<EngineEvent>) {
        let (out, rx) = async_channel::unbounded();
        (Engine::new(host, out), rx)
    }

    fn send(&self, c: Cmd) {
        if self.tx.send(c).is_err() {
            tracing::warn!("the engine's thread is gone");
        }
    }

    /// Reads everything once (the first index), then watches. The first state is sent as `EngineEvent::Init` as soon as the
    /// index is done.
    pub fn start(&self) {
        self.send(Cmd::Start);
    }

    /// Sends the first state again (a page that was loaded after the engine booted).
    pub fn request_init(&self) {
        self.send(Cmd::RequestInit);
    }

    /// Whether the orbit map's page is open. Only then do the events carry their JSON; opening it sends the first state
    /// again, with it.
    pub fn set_page_open(&self, open: bool) {
        self.send(Cmd::PageOpen(open));
    }

    /// Shell pid of every in-app terminal tab, so their sessions can be matched by parent pid.
    pub fn set_app_shells(&self, map: HashMap<i32, String>) {
        self.send(Cmd::SetAppShells(map));
    }

    /// The user ended this session in a chat window: it leaves the dashboard now. It comes back if the conversation is
    /// resumed later (another Claude process).
    pub fn dismiss(&self, session_id: &str, pid: Option<i32>) {
        self.send(Cmd::Dismiss(session_id.to_owned(), pid));
    }

    pub fn refresh_history_soon(&self) {
        self.send(Cmd::RefreshHistory);
    }

    /// A chat was renamed (or its name cleared): the state and the saved chats go out again with the new names.
    pub fn republish_names(&self) {
        self.send(Cmd::RepublishNames);
    }

    /// The record file (Codex's log, Antigravity's transcript) the engine matched to another AI's session. Blocks briefly.
    pub fn log_path_of_other(&self, id: &str) -> Option<String> {
        let (r, rx) = mpsc::channel();
        self.send(Cmd::LogPathOfOther(id.to_owned(), r));
        rx.recv().ok().flatten()
    }

    /// The spend panel's history: the last 7 or 30 days, 12 weeks or 12 months by project, today live. Blocks briefly.
    pub fn spend_history(&self, range: &str) -> Value {
        let (r, rx) = mpsc::channel();
        self.send(Cmd::SpendHistory(range.to_owned(), r));
        rx.recv().unwrap_or(Value::Null)
    }

    /// Folders where Claude chats ran, newest first (for the folder picker's "recent" list). Blocks briefly.
    pub fn recent_folders(&self, limit: usize) -> Vec<(String, f64)> {
        let (r, rx) = mpsc::channel();
        self.send(Cmd::RecentFolders(limit, r));
        rx.recv().unwrap_or_default()
    }

    /// For Source Control: today's sessions and where they work. Blocks briefly.
    pub fn git_sources(&self) -> GitSources {
        let (r, rx) = mpsc::channel();
        self.send(Cmd::GitSources(r));
        rx.recv().unwrap_or_default()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The timers of the Swift engine (a few slow safety nets; the file watcher delivers changes as they happen).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tick {
    Registry,
    Processes,
    CursorPump,
    Collect,
    History,
    Usage,
    NewDay,
    Ledger,
}

/// Timers due this soon run with the one that is due now: one wake-up instead of several.
const TOGETHER: Duration = Duration::from_millis(400);
/// The state goes out at most this often while things happen, and this often when nothing does (its figures by time).
const BUSY: Duration = Duration::from_secs(1);
const QUIET: Duration = Duration::from_secs(5);
/// How often every transcript's time is looked at again, for a change the watcher didn't tell. FSEvents says when it lost
/// some, so there it is only a net under the net; on Windows nothing says so. (A little under the minutes it stands for:
/// the timer that asks may come a moment early.)
const RESCAN: Duration = Duration::from_secs(if cfg!(windows) { 50 } else { 590 });

struct Timer {
    every: Duration,
    next: Instant,
    tick: Tick,
}

struct Runner {
    st: State,
    rx: mpsc::Receiver<Cmd>,
    timers: Vec<Timer>,
    watcher: Option<notify::RecommendedWatcher>,
    /// Folders to watch that aren't there yet (an AI that isn't installed).
    unwatched: Vec<PathBuf>,
    last_rescan: Instant,
    /// Changed paths, put there by the watcher's thread and taken a moment after the first (FSEvents' 0.2 s latency in the
    /// Swift engine): a burst wakes the engine once.
    paths: Arc<Mutex<Vec<PathBuf>>>,
    paths_due: Option<Instant>,
}

impl Runner {
    fn new(st: State, rx: mpsc::Receiver<Cmd>) -> Self {
        Runner { st, rx, timers: Vec::new(), watcher: None, unwatched: Vec::new(), last_rescan: Instant::now(), paths: Arc::default(), paths_due: None }
    }

    fn run(mut self) {
        // The app waits for the first index; after it the engine is no one's hurry (`boot` lowers it).
        set_priority(Priority::First);
        loop {
            let now = Instant::now();
            // What is due.
            let due_jobs: Vec<Job> = self.st.jobs.iter().filter(|(t, _)| *t <= now).map(|(_, j)| *j).collect();
            self.st.jobs.retain(|(t, _)| *t > now);
            for j in due_jobs {
                self.job(j);
            }
            if self.timers.iter().any(|t| t.next <= now) {
                let mut due: Vec<Tick> = Vec::new();
                for t in self.timers.iter_mut().filter(|t| t.next <= now + TOGETHER) {
                    t.next = now + t.every;
                    due.push(t.tick);
                }
                for t in due {
                    self.tick(t);
                }
            }
            if self.paths_due.is_some_and(|d| d <= now) {
                self.paths_due = None;
                let paths = std::mem::take(&mut *self.paths.lock());
                self.on_paths(paths);
            }
            if self.publish_due().is_some_and(|d| d <= Instant::now()) {
                self.st.publish_state();
            }
            let next = self.st.jobs.iter().map(|(t, _)| *t).chain(self.timers.iter().map(|t| t.next)).chain(self.paths_due).chain(self.publish_due()).min();
            let wait = next.map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now()));
            match self.rx.recv_timeout(wait) {
                Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(c) => self.command(c),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// When the state goes out next: a second after the last one if something changed, else a few seconds after it.
    fn publish_due(&self) -> Option<Instant> {
        let last = self.st.last_state_at.filter(|_| self.st.booted)?;
        Some(last + if self.st.state_dirty { BUSY } else { QUIET })
    }

    fn command(&mut self, c: Cmd) {
        let st = &mut self.st;
        match c {
            Cmd::Start => self.boot(),
            Cmd::RequestInit => {
                // Before the index is done there is none; it is sent by itself then.
                if st.booted {
                    st.send_init();
                }
            }
            Cmd::PageOpen(open) => {
                let opened = open && !st.page_open;
                st.page_open = open;
                if opened && st.booted {
                    st.send_init();
                }
            }
            Cmd::SetAppShells(map) => {
                st.app_shells = map;
                st.match_tabs();
            }
            Cmd::Dismiss(sid, pid) => {
                st.dismissed.insert(sid, pid.unwrap_or(0));
                st.state_dirty = true;
                st.publish_state();
            }
            Cmd::RefreshHistory => st.scan_history(false),
            Cmd::RepublishNames => {
                st.state_dirty = true;
                // The state may be unchanged (ended chats aren't in it): the windows still need the names.
                st.sent = None;
                st.publish_state();
                st.publish_history();
            }
            Cmd::Paths => {
                self.paths_due.get_or_insert(Instant::now() + Duration::from_millis(200));
            }
            Cmd::EventsLost => st.after(1.0, Job::Rescan),
            Cmd::CodexUsage(fresh) => {
                st.usage.codex_pending = false;
                if let Some(fresh) = fresh {
                    limits::save(&fresh, "codex");
                    st.usage.codex = Some(fresh);
                    st.state_dirty = true;
                    st.publish_state();
                }
            }
            Cmd::AgyUsage(fresh) => {
                st.usage.agy_pending = false;
                if let Some(fresh) = fresh {
                    usage_glue::save_agy(&fresh, &st.usage.agy_model);
                    st.usage.agy = Some(fresh);
                    st.state_dirty = true;
                    st.publish_state();
                }
            }
            Cmd::CursorUsage(outcome) => {
                st.usage.cursor_pending = false;
                let running = st.others.values().any(|o| o.tool == "Cursor" && o.ended_at == 0.0);
                match outcome {
                    cursor_usage::Outcome::Value(v) => {
                        limits::save(&v, "cursor");
                        st.usage.cursor = Some(v);
                        st.usage.cursor_next = now_ms() + if running { 300_000.0 } else { 1_800_000.0 };
                    }
                    cursor_usage::Outcome::None => {
                        st.usage.cursor = None;
                        limits::remove("cursor");
                        st.usage.cursor_next = now_ms() + 1_800_000.0;
                    }
                    cursor_usage::Outcome::Retry { after } => st.usage.cursor_next = now_ms() + after * 1000.0,
                }
                st.state_dirty = true;
                st.publish_state();
            }
            Cmd::LedgerDone(days, to, secs) => {
                let n = days.len();
                st.usage.ledger.freeze(days, to);
                tracing::info!("spend ledger read {n} days in {secs:.1}s");
                give_back();
            }
            Cmd::LogPathOfOther(id, reply) => {
                let _ = reply.send(st.others.get(&id).and_then(|o| o.log.clone()));
            }
            Cmd::SpendHistory(range, reply) => {
                let out = st.usage.ledger.summary(&range, st.day0, &st.g.by_project, 4);
                let _ = reply.send(out);
            }
            Cmd::RecentFolders(limit, reply) => {
                let _ = reply.send(st.recent_folders(limit));
            }
            Cmd::GitSources(reply) => {
                let _ = reply.send(st.git_sources());
            }
            Cmd::Stop => {}
        }
    }

    fn job(&mut self, j: Job) {
        let st = &mut self.st;
        match j {
            Job::RegistryChanged => {
                st.poll_registry();
                st.publish_state();
            }
            Job::AgyChanged => st.agy_changed(),
            Job::HistoryChanged => st.scan_history(false),
            Job::CodexChanged => st.codex_changed(),
            Job::CursorChanged => st.cursor_changed(),
            Job::CodexWaitChanged => st.codex_wait_changed(),
            Job::FlushEvents => st.flush_events(),
            Job::ReadLedger => st.read_ledger(),
            Job::Rescan => {
                tracing::info!("the watcher lost events: looking at everything again");
                self.rescan();
                let st = &mut self.st;
                st.poll_registry();
                st.codex_changed();
                st.codex_wait_changed();
                st.agy_changed();
                st.cursor_changed();
                st.scan_history(false);
            }
        }
    }

    /// Reads on every transcript written since the last time.
    fn rescan(&mut self) {
        self.last_rescan = Instant::now();
        let st = &mut self.st;
        let since = st.last_scan - 5000.0;
        st.last_scan = now_ms();
        for fp in st.collect_files(since) {
            st.pump(&fp);
        }
    }

    fn tick(&mut self, t: Tick) {
        let st = &mut self.st;
        match t {
            Tick::Registry => st.poll_registry(),
            Tick::Processes => st.poll_processes(),
            Tick::CursorPump => {
                let now = now_ms();
                let paths: Vec<String> = st
                    .cursors
                    .values()
                    .filter(|c| now - c.sid.as_ref().and_then(|s| st.sessions.get(s)).map_or(0.0, |s| s.t.last_ts) < 30.0 * MIN)
                    .map(|c| c.path.clone())
                    .collect();
                for p in paths {
                    st.pump(&p);
                }
            }
            Tick::Collect => {
                let more = self.watch_more();
                let watched = self.watcher.is_some() && !self.unwatched.iter().any(|p| p.as_os_str() == self.st.projects.as_str());
                if more || !watched || self.last_rescan.elapsed() >= RESCAN {
                    self.rescan();
                }
            }
            Tick::History => st.scan_history(false),
            Tick::Usage => {
                st.refresh_codex_usage();
                st.refresh_agy_usage();
                st.refresh_cursor_usage();
            }
            Tick::NewDay => {
                if st.maybe_new_day() {
                    give_back();
                }
            }
            Tick::Ledger => st.read_ledger(),
        }
    }

    /// The first index is what the dashboard waits for. Everything after it is slow safety nets and the watcher.
    fn boot(&mut self) {
        let st = &mut self.st;
        // Claude's status line script, Codex's and Cursor's hooks.
        if !st.host.read_only() {
            let accounts = limits_accounts(&st.host.claude_accounts());
            limits::install_script(&accounts);
            st.host.sync_claude_accounts();
            codex_hooks::install();
            cursor_hooks::install();
        }
        let t0 = Instant::now();
        st.last_scan = now_ms();
        st.poll_registry();
        let n = st.index_today();
        st.settle_rings();
        st.booted = true;
        st.poll_processes();
        tracing::info!("indexed {n} transcripts in {:.1}s", t0.elapsed().as_secs_f64());
        st.send_init();
        st.scan_history(true);
        self.start_watch();
        // What was written while the index ran, before anyone watched.
        self.rescan();
        let st = &mut self.st;
        st.refresh_codex_usage();
        st.refresh_agy_usage();
        st.refresh_cursor_usage();
        st.schedule_ledger();
        let now = Instant::now();
        for (secs, tick) in [
            (5, Tick::Registry),
            (3, Tick::Processes),
            (10, Tick::CursorPump),
            (60, Tick::Collect),
            (120, Tick::History),
            (60, Tick::Usage),
            (60, Tick::NewDay),
            (3600, Tick::Ledger),
        ] {
            let every = Duration::from_secs(secs);
            self.timers.push(Timer { every, next: now + every, tick });
        }
        // What the index needed and nothing else will.
        self.st.reader.release();
        give_back();
        set_priority(Priority::Utility);
    }

    // MARK: the watcher

    fn start_watch(&mut self) {
        let tx = self.st.cmd.clone();
        let paths = self.paths.clone();
        let handler = move |res: notify::Result<notify::Event>| match res {
            Ok(ev) => {
                if ev.need_rescan() {
                    let _ = tx.send(Cmd::EventsLost);
                }
                let mut list = paths.lock();
                let first = list.is_empty();
                for p in ev.paths {
                    if list.last() != Some(&p) {
                        list.push(p);
                    }
                }
                if first && !list.is_empty() {
                    let _ = tx.send(Cmd::Paths);
                }
            }
            Err(e) => tracing::warn!("watcher: {e}"),
        };
        let watcher = match notify::recommended_watcher(handler) {
            Ok(w) => w,
            Err(e) => return tracing::error!("cannot watch files: {e}"),
        };
        // Also watch ~/.gemini/antigravity-cli so conversation_summaries.db and step changes arrive immediately, and
        // Codex's approval requests (the moment its hook writes or drops one) with its own log, where the user's answer to
        // one lands, and Cursor's hooks events and transcripts.
        let accounts_root = paths::home().join(".claude-accounts");
        let mut watched: Vec<PathBuf> = vec![PathBuf::from(&self.st.projects), Path::new(claude_dir()).join("sessions")];
        watched.push(accounts_root);
        watched.push(crate::codex::codex_sessions_root().into());
        watched.push(paths::agy().to_path_buf());
        watched.push(codex_hooks::dir());
        watched.push(paths::codex().to_path_buf());
        watched.push(cursor_hooks::dir());
        watched.push(cursor_home().join("chats"));
        watched.push(cursor_home().join("projects"));
        self.watcher = Some(watcher);
        self.unwatched = watched;
        self.watch_more();
    }

    /// Watches the folders that are there by now; whether there were any. Claude, or another AI, may be installed, or a
    /// second account added, while the app runs.
    fn watch_more(&mut self) -> bool {
        let Some(watcher) = &mut self.watcher else { return false };
        let before = self.unwatched.len();
        self.unwatched.retain(|p| {
            if !p.exists() {
                return true;
            }
            if let Err(e) = watcher.watch(p, RecursiveMode::Recursive) {
                tracing::warn!("cannot watch {}: {e}", p.display());
            }
            false
        });
        self.unwatched.len() < before
    }

    fn on_paths(&mut self, mut paths: Vec<PathBuf>) {
        paths.sort();
        paths.dedup();
        let st = &mut self.st;
        let norm = |p: &Path| p.to_string_lossy().replace('\\', "/");
        let cursor_dir = norm(&cursor_hooks::dir());
        let cursor_projects = norm(&cursor_home().join("projects"));
        let cursor_chats = norm(&cursor_home().join("chats"));
        let codex_sessions = norm(Path::new(&crate::codex::codex_sessions_root()));
        let codex_dir = norm(paths::codex());
        let codex_log_db = norm(&codex_hooks::log_database());
        let codex_hooks_dir = norm(&codex_hooks::dir());
        let agy_dir = norm(paths::agy());
        let accounts_root = norm(&paths::home().join(".claude-accounts"));
        let registry = norm(&Path::new(claude_dir()).join("sessions"));
        let under = |p: &str, dir: &str| p.starts_with(&format!("{dir}/"));
        for path in paths {
            let p = norm(&path);
            // Cursor's first: its hooks' events files end in .jsonl too, and its own transcripts are what Claude's are.
            if under(&p, &cursor_dir) {
                st.after(0.05, Job::CursorChanged);
            } else if under(&p, &cursor_projects) {
                if p.ends_with(".jsonl") {
                    st.after(0.05, Job::CursorChanged);
                }
            } else if under(&p, &codex_sessions) {
                if p.ends_with(".jsonl") {
                    st.after(0.1, Job::CodexChanged);
                }
            } else if under(&p, &codex_dir) {
                // Codex's own log database: the user's answer to a request waiting on screen lands there.
                if (p.starts_with(&codex_log_db) && !st.codex.waits.is_empty()) || under(&p, &codex_hooks_dir) {
                    st.after(0.05, Job::CodexWaitChanged);
                }
            } else if p == agy_dir || under(&p, &agy_dir) {
                st.after(0.05, Job::AgyChanged);
                if p.ends_with("conversation_summaries.db") || p.ends_with("conversation_summaries.db-wal") || p.ends_with("transcript.jsonl") {
                    st.after(8.0, Job::HistoryChanged);
                }
            } else if under(&p, &accounts_root) {
                // Another Claude account's folder: its registry (its chats come and go); the rest of it, the history
                // included, is the default account's by links.
                if p.contains("/sessions/") {
                    st.after(0.05, Job::RegistryChanged);
                }
            } else if p.ends_with(".jsonl") {
                if !st.cursors.contains_key(&path.to_string_lossy().to_string()) {
                    st.after(8.0, Job::HistoryChanged);
                }
                st.pump(&path.to_string_lossy());
            } else if under(&p, &registry) {
                st.after(0.05, Job::RegistryChanged);
            } else if under(&p, &codex_hooks_dir) {
                st.after(0.05, Job::CodexWaitChanged);
            } else if under(&p, &cursor_chats) && p.ends_with("meta.json") {
                // Cursor's chats: a new one, or a title it gave.
                st.after(8.0, Job::HistoryChanged);
            }
        }
    }
}

pub(crate) fn limits_accounts(accounts: &[crate::ClaudeAccountInfo]) -> limits::Accounts {
    limits::Accounts {
        root: paths::home().join(".claude-accounts"),
        default_id: accounts.iter().find(|a| a.dir.is_none()).map_or_else(|| "default".to_owned(), |a| a.id.clone()),
        dirs: accounts.iter().map(|a| (a.id.clone(), a.dir.clone().map_or_else(|| paths::claude().to_path_buf(), PathBuf::from))).collect(),
    }
}

impl State {
    // MARK: jobs

    fn refresh_status_of(&mut self, ids: Vec<String>, read: impl Fn(&mut State, &mut crate::model::OtherAI)) {
        let ms = now_ms();
        for id in ids {
            self.with_other(&id, |st, o| {
                read(st, o);
                let shown = st.other_status(o, ms).0;
                if shown != o.shown {
                    o.shown = shown;
                    o.status_since = ms;
                    st.state_dirty = true;
                }
            });
        }
        self.publish_state();
    }

    fn agy_changed(&mut self) {
        let ids: Vec<String> = self.live_others("Antigravity").into_iter().filter(|id| self.others.get(id).is_some_and(|o| !o.cwd.is_empty())).collect();
        self.refresh_status_of(ids, |st, o| {
            let cwd = o.cwd.clone();
            st.read_antigravity(o, &cwd);
        });
    }

    fn codex_changed(&mut self) {
        let ids = self.live_others("Codex");
        let ms = now_ms();
        self.refresh_status_of(ids, move |st, o| {
            let (cwd, since) = (o.cwd.clone(), o.t.first_ts / 1000.0);
            st.read_codex_log(o, &cwd, since, ms);
        });
    }

    /// Cursor's hook wrote an event: its planet's turn, calls and subagents are read again at once.
    fn cursor_changed(&mut self) {
        let ids = self.live_others("Cursor");
        self.refresh_status_of(ids, |st, o| st.read_cursor_events(o));
    }

    /// A Codex asked for an approval, or its answer came: its planet waits, or works again, now.
    fn codex_wait_changed(&mut self) {
        self.refresh_codex_waits();
        let ms = now_ms();
        for id in self.live_others("Codex") {
            if let Some(o) = self.others.get(&id) {
                let shown = self.other_status(o, ms).0;
                if shown != o.shown {
                    if let Some(o) = self.others.get_mut(&id) {
                        o.shown = shown;
                        o.status_since = ms;
                    }
                    self.state_dirty = true;
                }
            }
        }
        self.publish_state();
    }

    // MARK: usage limits

    /// Codex app-server reads the authenticated account's current server-side rate limits. Kept off the engine's thread:
    /// starting the local app-server and waiting for its response can take a moment. Only while a Codex runs, as each read
    /// starts Codex itself; in between the last one read shows, with its time.
    pub(crate) fn refresh_codex_usage(&mut self) {
        if self.usage.codex_pending || !self.codex_running() || self.host.read_only() {
            return;
        }
        self.usage.codex_pending = true;
        let tx = self.cmd.clone();
        spawn_low("codex usage", Priority::Utility, move || {
            let _ = tx.send(Cmd::CodexUsage(usage_glue::read_codex()));
        });
    }

    /// Antigravity's limits, the same way: only while an Antigravity chat runs, each read a run of its CLI (~3 s).
    pub(crate) fn refresh_agy_usage(&mut self) {
        // Not while an Antigravity turn works: each `agy -p /usage` writes the conversation's summary back as idle.
        let working = self.others.values().any(|o| o.tool == "Antigravity" && o.ended_at == 0.0 && o.turn_open == Some(true));
        if self.usage.agy_pending || !self.agy_running() || working || self.host.read_only() {
            return;
        }
        self.usage.agy_pending = true;
        let tx = self.cmd.clone();
        spawn_low("agy usage", Priority::Utility, move || {
            let _ = tx.send(Cmd::AgyUsage(usage_glue::read_agy()));
        });
    }

    /// Cursor's usage limit, from its server: every 5 minutes while a Cursor runs, every 30 otherwise; only with a login,
    /// and after a failure not before its wait is over. No login or a refusal clears it.
    pub(crate) fn refresh_cursor_usage(&mut self) {
        if self.usage.cursor_pending || now_ms() < self.usage.cursor_next || self.host.read_only() {
            return;
        }
        self.usage.cursor_pending = true;
        let tx = self.cmd.clone();
        spawn_low("cursor usage", Priority::Utility, move || {
            let _ = tx.send(Cmd::CursorUsage(usage_glue::read_cursor()));
        });
    }

    // MARK: spend ledger

    /// The days before today the ledger doesn't have yet, read from the transcripts on a thread of their own (the first
    /// time all of them, gigabytes, in the background), then frozen.
    pub(crate) fn read_ledger(&mut self) {
        if now_ms() - self.day0 < 10.0 * MIN {
            return;
        }
        let Some((from, to)) = self.usage.ledger.begin_reading(self.day0) else { return };
        let projects = PathBuf::from(&self.projects);
        let tx = self.cmd.clone();
        spawn_low("spend ledger", Priority::Background, move || {
            let t0 = Instant::now();
            let days = Ledger::scan(&projects, from, to);
            let _ = tx.send(Cmd::LedgerDone(days, to, t0.elapsed().as_secs_f64()));
        });
    }

    // MARK: publishing

    pub(crate) fn send_init(&mut self) {
        let (state, briefs) = self.take_snapshot();
        let log = self.log.clone();
        let page_log = &log[log.len().saturating_sub(160)..];
        let json = self.page_json(&InitView { state: &state, log: page_log });
        let _ = self.out.try_send(EngineEvent::Init { state: state.clone(), log, json });
        let json = self.page_json(&*state);
        let _ = self.out.try_send(EngineEvent::State { state: state.clone(), briefs: briefs.clone(), json });
        self.sent = Some((state, briefs));
    }

    /// The JSON of what goes out, for the orbit map's page: only while it is open.
    fn page_json(&self, v: &impl serde::Serialize) -> Option<String> {
        if !self.page_open {
            return None;
        }
        serde_json::to_string(v).map_err(|e| tracing::warn!("no JSON for the page: {e}")).ok()
    }

    fn take_snapshot(&mut self) -> (Arc<StateView>, Vec<SessionBrief>) {
        self.state_dirty = false;
        self.last_state_at = Some(Instant::now());
        let snap = self.snapshot();
        // An AI session that was busy and no longer is: the notes drop it from the notes it was working in.
        let busy_now: HashSet<i32> = snap.briefs.iter().filter(|b| b.status == "busy").filter_map(|b| b.pid).collect();
        for pid in self.last_busy_pids.difference(&busy_now) {
            self.host.session_idle(*pid);
        }
        self.last_busy_pids = busy_now;
        (Arc::new(snap.state), snap.briefs)
    }

    /// Builds and sends the state when something changed (and every few seconds for the time-based figures), and sends
    /// nothing at all when the result is identical.
    pub(crate) fn publish_state(&mut self) {
        if !self.booted || !self.state_dirty && self.last_state_at.is_some_and(|at| at.elapsed() < QUIET) {
            return;
        }
        let (state, briefs) = self.take_snapshot();
        if self.sent.as_ref().is_some_and(|(s, b)| *s == state && *b == briefs) {
            return;
        }
        let json = self.page_json(&*state);
        let _ = self.out.try_send(EngineEvent::State { state: state.clone(), briefs: briefs.clone(), json });
        self.sent = Some((state, briefs));
    }

    pub(crate) fn flush_events(&mut self) {
        if self.outbox.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.outbox);
        let native: Vec<NativeEvent> = batch
            .iter()
            .filter(|e| ["tool", "result", "prompt", "say", "sys", "usage"].contains(&e.k.as_str()) && e.a.is_none())
            .map(|e| NativeEvent {
                sid: e.s.clone(),
                id: e.id.clone(),
                kind: e.k.clone(),
                cat: match &e.c {
                    Some(crate::view::EventC::Cat(c)) => Some(c.clone()),
                    _ => None,
                },
                name: e.n.clone(),
                label: if e.k == "usage" { format!("+{} out", e.out.unwrap_or(0)) } else { e.l.clone().unwrap_or_default() },
                ok: e.ok,
                dur: e.d,
                meta: e.m.clone().unwrap_or_default(),
            })
            .collect();
        let json = self.page_json(&batch);
        let _ = self.out.try_send(EngineEvent::Events { events: batch, json });
        if !native.is_empty() {
            let _ = self.out.try_send(EngineEvent::NativeEvents(native));
        }
    }

    /// Folders where Claude chats ran, newest first.
    pub(crate) fn git_sources(&self) -> GitSources {
        let mut sessions: Vec<GitSession> = self
            .sessions
            .values()
            .filter(|s| !s.cwd.is_empty() && (s.live || s.t.last_ts >= self.day0))
            .map(|s| GitSession {
                id: s.id.clone(),
                name: if s.name.is_empty() { crate::support::clips(&format!("{}-{}", crate::support::last_component(&s.cwd), s.id.chars().take(2).collect::<String>()), 24) } else { s.name.clone() },
                title: self.host.chat_title(&s.id, None, &s.title),
                status: Self::status_of(s, now_ms()).to_owned(),
                live: s.live,
                cwd: s.cwd.clone(),
            })
            .collect();
        // Cursor's too: its hooks name the files it writes, so its repo shows with its chip and its files carry its mark.
        let now = now_ms();
        for o in self.others.values().filter(|o| o.tool == "Cursor" && !o.cwd.is_empty() && (o.ended_at == 0.0 || o.t.last_ts >= self.day0)) {
            let fallback = if o.title.is_empty() { &o.prompt } else { &o.title };
            sessions.push(GitSession {
                id: o.id.clone(),
                name: o.tool.clone(),
                title: self.host.chat_title(&o.id, o.conv_id.as_deref(), fallback),
                status: self.other_status(o, now).0,
                live: o.ended_at == 0.0,
                cwd: o.cwd.clone(),
            });
        }
        let mut written: HashMap<String, Vec<String>> = HashMap::new();
        for (path, f) in self.g.files.iter().filter(|(_, f)| f.w > 0) {
            let mut ids: Vec<String> = Vec::new();
            for e in &f.editors {
                if !ids.contains(&e.sid) {
                    ids.push(e.sid.clone());
                }
            }
            written.insert(path.clone(), ids);
        }
        GitSources { sessions, written, shell_files: self.g.shell_files.clone() }
    }
}

/// How much the system should hurry a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Priority {
    /// The user waits for it.
    First,
    /// Work of the app's own accord.
    Utility,
    /// Long work nobody waits for (the ledger's gigabytes): the slow cores, and the disk after everyone else.
    Background,
}

/// Sets the calling thread's priority.
#[cfg(target_os = "macos")]
fn set_priority(p: Priority) {
    use libc::qos_class_t::{QOS_CLASS_BACKGROUND, QOS_CLASS_USER_INITIATED, QOS_CLASS_UTILITY};
    let class = match p {
        Priority::First => QOS_CLASS_USER_INITIATED,
        Priority::Utility => QOS_CLASS_UTILITY,
        Priority::Background => QOS_CLASS_BACKGROUND,
    };
    // SAFETY: changes the calling thread's class, nothing else.
    let r = unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
    if r != 0 {
        tracing::warn!("cannot set a thread's priority: {r}");
    }
}

#[cfg(windows)]
fn set_priority(p: Priority) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut core::ffi::c_void;
        fn SetThreadPriority(thread: *mut core::ffi::c_void, priority: i32) -> i32;
    }
    let level = match p {
        Priority::First => 0,
        Priority::Utility => -1,           // THREAD_PRIORITY_BELOW_NORMAL
        Priority::Background => 0x0001_0000, // THREAD_MODE_BACKGROUND_BEGIN
    };
    // SAFETY: the calling thread's own pseudo handle, and a documented level.
    if unsafe { SetThreadPriority(GetCurrentThread(), level) } == 0 {
        tracing::warn!("cannot set a thread's priority: {}", std::io::Error::last_os_error());
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn set_priority(_: Priority) {}

/// Gives the memory freed so far back to the system now: the Mac's allocator keeps it for a minute or so otherwise.
fn give_back() {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut core::ffi::c_void, goal: usize) -> usize;
        }
        // SAFETY: no zone means all of them, a goal of 0 as much as there is.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    }
}

/// A thread for slow work that must not hold the engine's.
fn spawn_low(name: &str, priority: Priority, f: impl FnOnce() + Send + 'static) {
    let run = move || {
        set_priority(priority);
        f();
    };
    if let Err(e) = thread::Builder::new().name(format!("orbiterm-{name}")).spawn(run) {
        tracing::warn!("cannot start the {name} thread: {e}");
    }
}
