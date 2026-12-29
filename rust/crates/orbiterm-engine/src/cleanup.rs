//! Clean Up (Cleanup.swift, windows/src/cleanup.js): what slows the computer down, listed with what it would give back,
//! and ended on one click after a summary that names every item. Chats (an AI the user left alone), programs (what a chat
//! or terminal started: test runs, dev servers, headless browsers, a closed terminal's leftovers, a runaway) and
//! worktrees (finished ones, to the Trash).
//!
//! Nothing here starts by itself. The page lists and ticks; the user's click on the summary's Clean Up is the only thing
//! that makes `run` do anything. Only the user's own processes, and only the process trees of this build's sessions (plus
//! the leftovers and runaways Runaways finds), are ever listed or signalled, each by pid and start time, never by process
//! group. What the window system, the chats' owner, Git and the other watchers know comes through `CleanupHost`.

mod host;
mod list;
mod log;
mod naming;
mod round;
mod shells;
mod work;
mod worktrees;

pub use host::{ChatBrief, ChatCandidate, CleanupHost, EndChat, GitWorktree, Leftover, MemState, RunawayItem, SessionRoot, TrashResult, Tree, WorktreeInfoLite, WorktreeProof};
pub use list::{Chat, List, Mem, News, Program, Step, Worktree};
pub use log::{log, log_file};
pub use shells::{is_ai_process, is_interactive_shell};
pub use work::RunItem;
use log::*;
use naming::*;
use round::*;
use shells::*;
use worktrees::*;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use orbiterm_base::proc::{self, Ended, Info, Pid, Snapshot};
use orbiterm_base::i18n::lower;
use orbiterm_base::{paths, prefs, t, tp};
use parking_lot::Mutex;
use regex::Regex;

use crate::runaways;
use orbiterm_base::ais::{is_claude, other_ai};
use orbiterm_base::now_ms;

const GIB: u64 = 1 << 30;
const MIB: u64 = 1 << 20;
const BIG: u64 = 300 * MIB;

// MARK: settings (Settings > General > memory)

/// Whether the map's line suggests Clean Up.
pub fn suggest() -> bool {
    prefs::bool("cleanupSuggest", true)
}

pub fn swap_gb() -> i64 {
    match prefs::number("cleanupSwapGB") {
        Some(v) if [2.0, 4.0, 8.0].contains(&v) => v as i64,
        _ => 4,
    }
}

pub fn idle_hours() -> f64 {
    match prefs::number("cleanupIdleHours") {
        Some(v) if [1.0, 12.0, 24.0, 72.0].contains(&v) => v,
        _ => 12.0,
    }
}

// MARK: what a round finds

struct Job {
    root: usize,
    base: Pid,
    pid: Pid,
    started: u64,
    sub: Vec<Pid>,
    bytes: u64,
    ports: Vec<u16>,
}

#[derive(Clone)]
struct ChatRow {
    sid: String,
    pid: Pid,
    started: u64,
    root: usize,
    status: String,
    bytes: u64,
    pre: bool,
    ai: String,
    ai_name: String,
    title: String,
    line: Chat,
}

#[derive(Clone)]
struct ProgRow {
    id: String,
    bytes: u64,
    pre: bool,
    chat: Option<String>,
    line: Program,
}

#[derive(Default)]
struct Inner {
    view_open: bool,
    /// What Clean Up would tick by itself (chats and programs, memory only): the strip's `R`.
    reclaimable: u64,
    scan: Scan,
    /// Programs listed since the view opened: one that dipped under the line meanwhile is still the one the user ticked.
    seen_progs: HashMap<String, ProgRow>,
    chats: Vec<ChatRow>,
    progs: Vec<ProgRow>,
    others_top: Vec<(String, u64)>,
    others_total: u64,
    orb: u64,
    /// What the page was told last.
    told: Option<List>,
    cpu_seen: HashMap<String, CpuSeen>,
    port_cache: HashMap<Pid, (u64, Vec<u16>, f64)>,
    arg_cache: HashMap<Pid, (u64, Vec<String>, String, String)>,
    wt_list: Vec<Wt>,
    wt_size: HashMap<String, (f64, u64)>,
    wt_last: HashMap<String, f64>,
    wt_proof: HashMap<String, (WorktreeProof, f64)>,
    wt_busy: bool,
    wt_asked: bool,
    cwd_cache: (f64, Vec<(Pid, String)>),
}

pub struct Cleanup {
    host: Arc<dyn CleanupHost>,
    inner: Mutex<Inner>,
    running: AtomicBool,
    halted: AtomicBool,
    quitting: AtomicBool,
}

/// Names with their bytes, as the page takes them.
fn sized(named: &[(String, u64)]) -> Vec<(String, f64)> {
    named.iter().map(|(name, bytes)| (name.clone(), *bytes as f64)).collect()
}

fn gib(b: u64) -> String {
    format!("{:.2}GiB", b as f64 / GIB as f64)
}

fn gb(b: u64) -> String {
    format!("{:.2}GB", b as f64 / 1e9)
}

/// "Using a full CPU core for 17 hours".
pub fn burning(cpu_time: f64, cpu: f64) -> String {
    if cpu_time >= 3600.0 {
        return tp("cleanupNative.burn.fullCore", &[("duration", &duration(cpu_time))]);
    }
    tp("cleanupNative.burn.pct", &[("pct", &(cpu.round() as i64).to_string())])
}

fn duration(seconds: f64) -> String {
    let h = seconds / 3600.0;
    if h >= 48.0 {
        return tp("cleanupNative.duration.days", &[("count", &((h / 24.0).round() as i64).to_string())]);
    }
    if h >= 24.0 {
        return t("cleanupNative.duration.aDay");
    }
    if h >= 2.0 {
        return tp("cleanupNative.duration.hours", &[("count", &(h.round() as i64).to_string())]);
    }
    if h >= 1.0 {
        return t("cleanupNative.duration.anHour");
    }
    tp("cleanupNative.duration.minutes", &[("count", &(((seconds / 60.0).round() as i64).max(1)).to_string())])
}

// MARK: the Cleanup

impl Cleanup {
    pub fn new(host: Arc<dyn CleanupHost>) -> Self {
        Cleanup { host, inner: Mutex::new(Inner::default()), running: AtomicBool::new(false), halted: AtomicBool::new(false), quitting: AtomicBool::new(false) }
    }

    /// Whether a clean up is under way.
    pub fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// What Clean Up would tick by itself (chats and programs, memory only): the strip's `R`.
    pub fn reclaimable(&self) -> u64 {
        self.inner.lock().reclaimable
    }

    pub fn view_open(&self) -> bool {
        self.inner.lock().view_open
    }

    /// The live AI sessions as the runaway finder takes them: a job in the folder of one that works isn't a runaway.
    pub fn live_sessions(&self) -> Vec<runaways::LiveSession> {
        let started = |b: &ChatBrief| b.pid.and_then(proc::info).map_or(0.0, |i| (i.started / 1000) as f64);
        self.host.live_briefs().into_iter().filter(|b| !b.cwd.is_empty()).map(|b| runaways::LiveSession { started: started(&b), busy: b.status == "busy", cwd: b.cwd }).collect()
    }

    // MARK: the page

    /// The page's Clean Up view opened or closed. Open: the memory and the worktrees are looked at again; the caller asks
    /// `refresh_worktrees` again every 60 s while it is open.
    pub fn view_changed(self: &Arc<Self>, open: bool) {
        {
            let mut inner = self.inner.lock();
            inner.view_open = open;
            inner.seen_progs.clear();
        }
        if !open {
            return;
        }
        self.host.refresh_memory();
        self.refresh_worktrees();
        self.push_list(true);
    }

    pub fn push_list(&self, force: bool) {
        // Nothing goes to the page while its view is closed.
        if !self.view_open() {
            return;
        }
        let list = self.list();
        {
            let mut inner = self.inner.lock();
            if !force && inner.told.as_ref() == Some(&list) {
                return;
            }
            inner.told = Some(list.clone());
        }
        self.host.tell(News::List(list));
    }

    /// The list the page shows: memory, chats, programs, worktrees.
    fn list(&self) -> List {
        let mem = self.host.memory();
        let mut inner = self.inner.lock();
        let (orb, oth) = (inner.orb, inner.others_total);
        let f = if orb + oth == 0 { 1.0 } else { (mem.appc as f64 / (orb + oth) as f64).min(1.0) };
        let sys = mem.used as f64 - (orb + oth) as f64 * f;
        let mem = Mem {
            ram: mem.ram as f64,
            swap: mem.swap as f64,
            pressure: mem.pressure,
            appc: mem.appc as f64,
            free: mem.free as f64,
            orb: orb as f64,
            oth: oth as f64,
            sys: sys.max(0.0),
            others: sized(&inner.others_top),
        };
        let (worktrees, measuring) = self.worktree_rows(&mut inner);
        List {
            mem,
            chats: inner.chats.iter().map(|c| c.line.clone()).collect(),
            programs: inner.progs.iter().map(|p| p.line.clone()).collect(),
            worktrees,
            measuring,
            running: self.running(),
        }
    }
}
