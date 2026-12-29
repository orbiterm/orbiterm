//! What the Ring, the folder picker, Clean Up and the watch over runaway programs ask of the app. Clean Up asks from its own
//! threads: what it may know of the windows is kept here, and ending a chat is handed to the window's thread.

use crate::home::Home;
use crate::hub::{Hub, HubEvent};
use crate::workspace::{Along, Card, Workspace, end_ai};
use crate::{desk, outside, worktrees};
use gpui::*;
use orbiterm_base::{now_ms, proc, t};
use orbiterm_engine::cleanup::{
    ChatBrief, ChatCandidate, Cleanup, CleanupHost, EndChat, GitWorktree, Leftover, MemState, News, RunawayItem, SessionRoot, TrashResult, Tree, WorktreeInfoLite, WorktreeProof,
};
use orbiterm_engine::memory;
use orbiterm_engine::runaways::{Item as RunawayFound, Left as LeftFound};
use orbiterm_engine::view::SessionBrief;
use orbiterm_git::{model_source, nudge, repos, run, ship, ship_ops, worktrees as trees};
use orbiterm_model::streamer;
use orbiterm_term::session;
use orbiterm_ui_overlay::watch::{Found, Watch};
use orbiterm_ui_overlay::{self as overlay, Alarm, MemoryLine};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

#[derive(Default)]
struct Facts {
    chats: Vec<ChatCandidate>,
    briefs: Vec<ChatBrief>,
    folders: Vec<String>,
}

struct AppHost {
    facts: Arc<Mutex<Facts>>,
    found: Arc<Mutex<Found>>,
    ends: async_channel::Sender<(String, SyncSender<EndChat>)>,
}

/// The programs of an Orbiterm: this one, and the installed one that may run beside it.
fn is_orbiterm(name: &str) -> bool {
    let name = name.to_lowercase();
    ["orbiterm", "atalay-terminal", "atalay's terminal"].iter().any(|own| name.starts_with(own))
}

impl CleanupHost for AppHost {
    fn session_roots(&self, pids: &[i32]) -> Vec<SessionRoot> {
        let alive: HashSet<i32> = pids.iter().copied().collect();
        let root = |s: Arc<session::Session>| {
            let pid = s.pid().filter(|p| alive.contains(p))?;
            Some(SessionRoot { pid, started: proc::info(pid)?.started })
        };
        session::live().into_iter().filter_map(root).collect()
    }

    fn ai_pids(&self) -> Vec<i32> {
        memory::ai_pids()
    }

    fn publish_trees(&self, trees: HashMap<i32, Tree>) {
        memory::publish(trees.into_iter().map(|(pid, t)| (pid, memory::MemTree { bytes: t.bytes, top: t.top })).collect());
    }

    fn leftovers(&self) -> Vec<Leftover> {
        self.found.lock().left.iter().map(|l| Leftover { pid: l.pid, cwd: l.cwd.clone(), started: l.started }).collect()
    }

    fn runaways(&self) -> Vec<RunawayItem> {
        self.found.lock().runaways.iter().map(|r| RunawayItem { pid: r.pid, name: r.name.clone(), cpu: r.cpu, cpu_time: r.cpu_time }).collect()
    }

    fn own_leftover(&self, pid: i32) -> bool {
        proc::environment_variable(pid, "ORBITERM_SESSION").is_some_and(|name| name.starts_with(&orbiterm_model::session::prefix()))
    }

    fn chats(&self) -> Vec<ChatCandidate> {
        self.facts.lock().chats.clone()
    }

    fn live_briefs(&self) -> Vec<ChatBrief> {
        self.facts.lock().briefs.clone()
    }

    fn brief(&self, sid: &str) -> Option<ChatBrief> {
        self.facts.lock().briefs.iter().find(|b| b.id == sid).cloned()
    }

    fn end_chat(&self, sid: &str) -> EndChat {
        let (tx, answer) = sync_channel(1);
        let asked = self.ends.try_send((sid.to_owned(), tx)).is_ok();
        asked.then(|| answer.recv_timeout(Duration::from_secs(5)).ok()).flatten().unwrap_or(EndChat::NoWindow)
    }

    fn memory(&self) -> MemState {
        let m = self.found.lock().memory;
        MemState {
            ram: m.ram,
            used: m.used(),
            free: m.ram.saturating_sub(m.used()),
            swap: m.swap,
            pressure: m.pressure(orbiterm_engine::cleanup::swap_gb() as u64).into(),
            appc: m.app + m.compressed,
        }
    }

    fn refresh_memory(&self) {
        let now = memory::read();
        self.found.lock().memory = now;
    }

    // What ends here are programs under these shells, never the shells.
    fn daemons(&self) -> HashSet<i32> {
        session::live().iter().filter_map(|s| s.pid()).collect()
    }

    fn own_pids(&self) -> HashSet<i32> {
        proc::all().into_iter().filter(|p| proc::name(*p).is_some_and(|n| is_orbiterm(&n))).chain([std::process::id() as i32]).collect()
    }

    fn streamer_on(&self) -> bool {
        streamer::on()
    }

    fn streamer_fake(&self, kind: &str, text: &str) -> String {
        streamer::fake(kind, text)
    }

    fn streamer_project(&self, path: &str) -> String {
        streamer::project(path)
    }

    fn worktree_info(&self, cwd: &str) -> Option<WorktreeInfoLite> {
        trees::info(cwd).map(|i| WorktreeInfoLite { main: i.main, branch: i.branch, linked: i.linked })
    }

    fn real_path(&self, path: &str) -> String {
        trees::real(path)
    }

    fn worktree_folders(&self) -> Vec<String> {
        let mut all: HashSet<String> = self.facts.lock().folders.iter().cloned().collect();
        all.extend(repos::listed_roots());
        all.into_iter().collect()
    }

    fn worktree_list(&self, main: &str) -> Vec<GitWorktree> {
        let one = |w: ship::Wt| GitWorktree { path: w.path, branch: w.branch, locked: w.locked, prunable: w.prunable };
        ship::worktree_list(main).unwrap_or_default().into_iter().map(one).collect()
    }

    fn worktree_proof_key(&self, top: &str) -> String {
        ship_ops::cleanup_proof_key(top)
    }

    fn worktree_proof(&self, top: &str) -> WorktreeProof {
        let pr = model_source::ship().status(top).and_then(|s| s.pr);
        let p = ship_ops::cleanup_proof(top, pr.as_ref());
        WorktreeProof { key: p.key, unknown: p.unknown, text: p.text, done: p.done, files: p.files as i64 }
    }

    fn worktree_last_change(&self, top: &str) -> f64 {
        let ask = |args: &[&str]| run::read(top, args).unwrap_or_default();
        let committed: f64 = ask(&["log", "-1", "--format=%ct"]).trim().parse().unwrap_or(0.0);
        let changed = ask(&["ls-files", "-z", "--modified", "--others", "--exclude-standard"]);
        let time = |p: &str| {
            let at = Path::new(top).join(p).symlink_metadata().ok()?.modified().ok()?;
            Some(at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64())
        };
        changed.split('\0').filter(|p| !p.is_empty()).take(3000).filter_map(time).fold(committed, f64::max) * 1000.0
    }

    fn worktree_trash(&self, top: &str, main: &str, branch: &str) -> TrashResult {
        match model_source::ship().cleanup_trash(top, main, branch).recv_blocking() {
            Ok(Ok(d)) => TrashResult { ok: true, sha: d.sha, ..Default::default() },
            Ok(Err(f)) => TrashResult { title: f.title, text: f.text, ..Default::default() },
            Err(_) => TrashResult::default(),
        }
    }

    fn tell(&self, news: News) {
        overlay::push(news);
    }
}

/// The overlay's screens.
struct ForOverlay {
    cleanup: Arc<Cleanup>,
    facts: Arc<Mutex<Facts>>,
}

impl overlay::Host for ForOverlay {
    fn new_terminal(&self, dir: &str, account: Option<&str>, told: bool, window: &mut Window, cx: &mut App) {
        if told { worktrees::start_told(dir, account, window, cx) } else { worktrees::start_in(dir, None, account, window, cx) }
    }

    fn new_worktree(&self, dir: &str, account: Option<&str>, window: &mut Window, cx: &mut App) {
        worktrees::new_worktree(dir, account, window, cx);
    }

    fn worktrees(&self) -> bool {
        true
    }

    fn recent_folders(&self, max: usize, cx: &App) -> Vec<(String, f64)> {
        let mut latest: HashMap<&str, f64> = HashMap::new();
        for i in Hub::global(cx).read(cx).chats.items.iter().filter(|i| !i.cwd.is_empty()) {
            let at = latest.entry(&i.cwd).or_default();
            *at = at.max(i.mtime);
        }
        let mut all: Vec<(String, f64)> = latest.into_iter().map(|(d, at)| (d.to_owned(), at)).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all.truncate(max);
        all
    }

    fn ais(&self) -> Option<overlay::AskAis> {
        let facts = self.facts.clone();
        Some(Arc::new(move |dir| ais_in(&facts, dir)))
    }

    fn cleanup(&self) -> Option<Arc<Cleanup>> {
        Some(self.cleanup.clone())
    }

    fn event(&self, event: overlay::Event, cx: &mut App) {
        match event {
            overlay::Event::BlowUp(pid) => orbiterm_map::map::blow_up(pid, cx),
            overlay::Event::TerminalGone(id) => orbiterm_map::map::terminal_gone(&id, cx),
        }
    }
}

/// The AIs at work in the repo `dir` is in. It reads files: not for the main thread.
fn ais_in(facts: &Mutex<Facts>, dir: &str) -> Vec<String> {
    let Some(top) = trees::info(dir).map(|i| i.top) else { return Vec::new() };
    let briefs = facts.lock().briefs.clone();
    let mut names = Vec::new();
    for b in briefs.into_iter().filter(|b| trees::info(&b.cwd).is_some_and(|i| i.top == top)) {
        if !names.contains(&b.display_name) {
            names.push(b.display_name);
        }
    }
    names
}

struct Running {
    found: Arc<Mutex<Found>>,
    watch: Watch,
    cleanup: Arc<Cleanup>,
}
impl Global for Running {}

pub fn init(cx: &mut App) {
    let (facts, found): (Arc<Mutex<Facts>>, Arc<Mutex<Found>>) = Default::default();
    let (ends, asked) = async_channel::unbounded();
    let cleanup = Arc::new(Cleanup::new(Arc::new(AppHost { facts: facts.clone(), found: found.clone(), ends })));
    overlay::set_host(Rc::new(ForOverlay { cleanup: cleanup.clone(), facts: facts.clone() }), cx);
    overlay::start_triggers(cx);
    let watch = Watch::start(Some(cleanup.clone()), found.clone(), |pid| session::hosting(pid).is_some(), cx);
    cx.set_global(Running { found, watch, cleanup });
    cx.spawn(async move |cx| {
        while let Ok((sid, tx)) = asked.recv().await {
            let done = cx.update(|cx| end_chat(&sid, cx));
            let _ = tx.send(done);
        }
    })
    .detach();
    let hub = Hub::global(cx);
    cx.subscribe(&hub, move |hub, event: &HubEvent, cx| {
        if matches!(event, HubEvent::State) {
            let now = look(&hub, cx);
            memory::set_ai_pids(now.briefs.iter().filter_map(|b| b.pid).collect());
            *facts.lock() = now;
        }
    })
    .detach();
}

/// The runaways' card, over the main window.
pub fn alarm(cx: &App) -> Option<Entity<Alarm>> {
    cx.try_global::<Running>().map(|r| r.watch.view())
}

/// The line on the map that says memory is short.
pub fn memory_line(cx: &App) -> Option<Entity<MemoryLine>> {
    cx.try_global::<Running>().map(|r| r.watch.line())
}

/// Tells of the runaway programs whenever the watch may have found others.
pub fn on_runaways(tell: impl Fn(&[RunawayFound], &mut App) + 'static, cx: &mut App) {
    if let Some(alarm) = alarm(cx) {
        cx.observe(&alarm, move |_, cx| {
            let found = cx.global::<Running>().found.lock().runaways.clone();
            tell(&found, cx);
        })
        .detach();
    }
}

/// The runaways and the leftovers of the last look.
pub fn found(cx: &App) -> (Vec<RunawayFound>, Vec<LeftFound>) {
    cx.try_global::<Running>().map_or_else(Default::default, |r| {
        let found = r.found.lock();
        (found.runaways.clone(), found.left.clone())
    })
}

/// What a closed terminal left running, by its program: the card that offers to end it.
pub fn open_left(pid: i32, cx: &mut App) {
    if let (Some(left), Some(alarm)) = (found(cx).1.into_iter().find(|l| l.pid == pid), alarm(cx)) {
        alarm.update(cx, |a, cx| a.open_left(left, cx));
    }
}

pub fn open_runaways(cx: &mut App) {
    if let Some(worst) = found(cx).0.first().map(|r| r.pid) {
        open_runaway(worst, cx);
    }
}

/// The runaways' card; the map, when it is open, turns to this one.
pub fn open_runaway(pid: i32, cx: &mut App) {
    orbiterm_map::map::focus_runaway(pid, cx);
    if let Some(alarm) = alarm(cx) {
        alarm.update(cx, |a, cx| a.open_runaways(cx));
    }
}

/// Whether the user is at the app: the watch looks more often then.
pub fn set_active(on: bool, cx: &App) {
    if let Some(r) = cx.try_global::<Running>() {
        r.watch.set_active(on);
    }
}

pub fn running(cx: &App) -> bool {
    cx.try_global::<Running>().is_some_and(|r| r.cleanup.running())
}

pub fn open(window: &mut Window, cx: &mut App) {
    Home::open(window, cx);
    overlay::open_cleanup(window, cx);
}

fn brief(b: &SessionBrief) -> ChatBrief {
    ChatBrief {
        id: b.id.clone(),
        status: b.status.clone(),
        status_since: b.status_since,
        pid: b.pid,
        cwd: b.cwd.clone(),
        display_name: worktrees::ai_name(b).to_owned(),
    }
}

/// What Clean Up may know now.
fn look(hub: &Entity<Hub>, cx: &mut App) -> Facts {
    let front = cx.active_window().and_then(|_| {
        let desk = desk::Desk::global(cx);
        let w = desk.read(cx).front(cx)?;
        Some(w.read(cx).front()?.view.read(cx).session().name())
    });
    // Ending a copy ends the Claude it was copied from too, which the list doesn't name: those are left alone.
    let all = desk::Desk::global(cx).read(cx).workspaces();
    let panes = all.iter().map(|w| w.read(cx)).flat_map(|w| w.panes.iter().chain(&w.parked));
    let copies: HashSet<String> = panes.filter(|p| outside::original_of(p.view.entity_id(), cx).is_some()).map(|p| p.view.read(cx).session().name()).collect();
    // On the Mac a window ends with what was closed out of it, which the list doesn't name either.
    let hides = |w: &Entity<Workspace>| {
        let of = w.read(cx);
        let all = of.panes.iter().chain(&of.parked).filter(|p| of.along(p.view.entity_id(), w.entity_id(), cx).is_hidden());
        all.map(|p| p.view.read(cx).session().name()).collect::<Vec<_>>()
    };
    let hiding: HashSet<String> = all.iter().flat_map(hides).collect();
    let hub = hub.read(cx);
    let live: Vec<&SessionBrief> = hub.chats.briefs.values().filter(|b| b.live && b.status != "ended").collect();
    let under: HashMap<&str, HashSet<i32>> = live.iter().filter_map(|b| Some((b.id.as_str(), proc::descendants(b.pid?, 8).into_iter().collect()))).collect();
    let chat = |b: &&SessionBrief| {
        let pid = b.pid?;
        let ai = nudge::ai_of(&b.name, b.id.starts_with("ai:"))?;
        // One that runs under another's process (Claude's own `codex exec`) is part of that chat.
        if under.iter().any(|(id, set)| *id != b.id && set.contains(&pid)) {
            return None;
        }
        let s = session::hosting(pid)?;
        let folder = Path::new(&b.cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Some(ChatCandidate {
            brief: brief(b),
            last_input: s.typed_at(),
            in_front: front.as_deref() == Some(&s.name()),
            blocker: if hiding.contains(&s.name()) { Some(t("chat.blocker.parked")) } else { copies.contains(&s.name()).then(|| t("chat.blocker.copied")) },
            title: if b.title.is_empty() { folder } else { b.title.clone() },
            ai: ai.into(),
            ai_name: worktrees::ai_name(b).into(),
        })
    };
    let month = now_ms() - 30.0 * 86_400_000.0;
    let recent = hub.chats.items.iter().filter(|i| i.mtime >= month && !i.cwd.is_empty()).map(|i| i.cwd.clone());
    let mut folders: HashSet<String> = live.iter().filter(|b| !b.cwd.is_empty()).map(|b| b.cwd.clone()).chain(recent).collect();
    folders.extend(hub.shell_dirs());
    Facts { chats: live.iter().filter_map(chat).collect(), briefs: live.iter().map(|b| brief(b)).collect(), folders: folders.into_iter().collect() }
}

/// The app goes: a Clean Up under way finishes what it is at and starts nothing more.
pub fn quit(cx: &App) {
    if let Some(r) = cx.try_global::<Running>() {
        r.cleanup.quit();
    }
}

/// Ends the chat the user ticked, as its End button does. False: it isn't there, or it is at work.
fn end_chat(sid: &str, cx: &mut App) -> EndChat {
    let hub = Hub::global(cx);
    let pid = hub.read(cx).chats.briefs.get(sid).filter(|b| b.live && b.status == "idle").and_then(|b| b.pid);
    let Some((pid, name)) = pid.and_then(|pid| Some((pid, session::hosting(pid)?.name()))) else { return EndChat::NoWindow };
    let Some(main) = crate::window::main_window(cx) else { return EndChat::NoWindow };
    let mut end = None;
    // Alone, whatever else is in its window: the summary the user agreed to names nothing more.
    let _ = main.update(cx, |_, window, cx| desk::with(&name, window, cx, |w, id, window, cx| end = Some(w.end_card(id, Along::default(), window, cx))));
    match end {
        None => return EndChat::NoWindow,
        Some(Card::Held) => return EndChat::EnvUnsaved,
        Some(Card::Ended) => {}
        Some(Card::OnlyAi) => {
            end_ai(sid, pid);
            hub.read(cx).engine.dismiss(sid, Some(pid));
        }
    }
    EndChat::Ended
}
