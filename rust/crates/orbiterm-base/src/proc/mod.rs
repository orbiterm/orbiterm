//! Process facts straight from the system (libproc and sysctl on the Mac, Toolhelp and the process's own block on Windows)
//! instead of a `ps` started every few seconds.

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod sys;
#[cfg(windows)]
#[path = "windows.rs"]
mod sys;

pub use sys::{all, arguments, children, cwd, environment_variable, footprint, foreground_group, info, listening_ports, name, parent, path};
#[cfg(target_os = "macos")]
pub use sys::{hang_up, open_files};

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub type Pid = i32;

#[derive(Clone, Debug)]
pub struct Info {
    pub ppid: Pid,
    /// The terminal it runs in ("/dev/ttys004"); None on Windows.
    pub tty: Option<String>,
    /// User + system CPU time in nanoseconds.
    pub cpu_time: u64,
    pub rss: u64,
    /// Whether it is this user's.
    pub mine: bool,
    /// When it started, in microseconds since 1970: with the pid, what tells it apart from a later process that got the
    /// same number.
    pub started: u64,
}

/// Whether `pid` listens on a TCP port: a server, up and waiting for whoever connects.
pub fn listens(pid: Pid) -> bool {
    !listening_ports(pid).is_empty()
}

/// Everything under `pid`, down to `depth` levels, never itself.
#[cfg(windows)]
pub use sys::descendants;

/// Everything under `pid`, down to `depth` levels, never itself.
#[cfg(target_os = "macos")]
pub fn descendants(pid: Pid, depth: usize) -> Vec<Pid> {
    let mut all = Vec::new();
    let mut level = children(pid);
    for _ in 0..depth {
        if level.is_empty() {
            break;
        }
        all.extend_from_slice(&level);
        level = level.iter().flat_map(|p| children(*p)).collect();
    }
    all
}

/// The processes of a task `pid` started at `at` (ms): its descendants that started within three seconds of it, with
/// theirs. Antigravity runs each background command in a terminal of its own and copies its output to the task's file
/// itself, so the time is what ties a task to its processes.
pub fn started_around(at: f64, under: Pid) -> Vec<Pid> {
    let mut next: Vec<Pid> = descendants(under, 5)
        .into_iter()
        .filter(|p| info(*p).is_some_and(|i| (i.started as f64 / 1000.0 - at).abs() < 3000.0))
        .collect();
    let mut found: HashSet<Pid> = next.iter().copied().collect();
    for _ in 0..5 {
        next = next.iter().flat_map(|p| children(*p)).collect();
        if next.is_empty() {
            break;
        }
        found.extend(&next);
    }
    found.into_iter().collect()
}

/// Every process of the user, read once: what the checks of one round share.
#[derive(Default)]
pub struct Snapshot {
    pub pids: Vec<Pid>,
    pub infos: HashMap<Pid, Info>,
    /// Children by parent for the user's processes whose parent isn't the system's first process.
    pub children: HashMap<Pid, Vec<Pid>>,
    pub taken: Option<Instant>,
    /// Milliseconds since 1970 when it was taken.
    pub wall: f64,
}

pub fn snapshot() -> Snapshot {
    let mut s = Snapshot { pids: all(), taken: Some(Instant::now()), wall: crate::now_ms(), ..Default::default() };
    for &pid in &s.pids {
        let Some(info) = (pid > 1).then(|| info(pid)).flatten().filter(|i| i.mine) else { continue };
        if info.ppid > 1 {
            s.children.entry(info.ppid).or_default().push(pid);
        }
        s.infos.insert(pid, info);
    }
    s
}

/// A process seen once, told apart from a later one with the same number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Seen {
    pub pid: Pid,
    pub started: u64,
}

impl Seen {
    pub fn alive(&self) -> bool {
        info(self.pid).is_some_and(|i| i.started == self.started)
    }
}

/// A process as it is now, to be known again later.
pub fn seen(pid: Pid) -> Option<Seen> {
    info(pid).map(|i| Seen { pid, started: i.started })
}

/// A process and everything under it that is this user's, deepest first.
pub fn tree(root: Pid) -> Vec<Seen> {
    fn walk(pid: Pid, depth: usize, out: &mut Vec<Seen>) {
        if depth > 30 {
            return;
        }
        for child in children(pid) {
            walk(child, depth + 1, out);
        }
        if let Some(i) = info(pid).filter(|i| i.mine) {
            out.push(Seen { pid, started: i.started });
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

pub(crate) fn wait_gone(list: &[Seen], limit: Duration) -> Vec<Seen> {
    let deadline = Instant::now() + limit;
    loop {
        let left: Vec<Seen> = list.iter().copied().filter(Seen::alive).collect();
        if left.is_empty() || Instant::now() >= deadline {
            return left;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It was not that process any more.
    Gone,
    Stopped,
    /// It started something meanwhile that must not be ended: nothing was killed.
    Refused,
    Failed,
}

/// Ends the process seen at `started` and everything under it, deepest first: asked first, and after `grace` whatever is
/// still the same process is killed. Only processes seen under it get a signal, never a process group (a group can hold
/// processes that left the tree). Where nothing could be asked (Windows: a program without a window) nothing is waited for,
/// and what it started since the first look goes with it, unless `refuse` says it must not. Blocks up to `grace` + 2 s: call
/// it off the main thread.
pub fn end_tree(root: Pid, started: u64, grace: Duration, refuse: impl Fn(Pid) -> bool) -> Ended {
    let first = Seen { pid: root, started };
    if root <= 1 || !first.alive() || !info(root).is_some_and(|i| i.mine) {
        return Ended::Gone;
    }
    let all = tree(root);
    let mut left = wait_gone(&all, if sys::ask_all(&all) { grace } else { Duration::ZERO });
    if left.is_empty() {
        return Ended::Stopped;
    }
    if cfg!(windows) && first.alive() {
        let since: Vec<Seen> = tree(root).into_iter().filter(|t| !all.contains(t)).collect();
        if since.iter().any(|t| refuse(t.pid)) {
            return Ended::Refused;
        }
        left.splice(0..0, since);
    }
    for t in &left {
        sys::kill(*t);
    }
    if wait_gone(&left, Duration::from_secs(2)).is_empty() { Ended::Stopped } else { Ended::Failed }
}

/// Asks one process to end, or kills it.
pub fn end_one(pid: Pid, now: bool) {
    if !now {
        sys::ask_to_end(pid);
    } else if let Some(t) = seen(pid) {
        sys::kill(t);
    }
}

/// Ends whole session trees, as the app quits: each gets a hangup and is asked to end, and what is still there after three
/// seconds, with what it started meanwhile, is killed. Blocks: call it off the main thread.
pub fn end_sessions(roots: &[Pid]) {
    let all: Vec<Seen> = roots.iter().flat_map(|r| tree(*r)).collect();
    if all.is_empty() {
        return;
    }
    for t in all.iter().filter(|t| t.alive()) {
        sys::hang_up_one(t.pid);
    }
    for t in all.iter().filter(|t| t.alive()) {
        sys::ask_to_end(t.pid);
    }
    let mut left = wait_gone(&all, Duration::from_secs(3));
    let known: HashSet<Pid> = left.iter().map(|t| t.pid).collect();
    let spawned: Vec<Seen> = left.iter().flat_map(|t| children(t.pid)).filter(|c| !known.contains(c)).flat_map(tree).collect();
    left.extend(spawned);
    let killed = left.iter().filter(|t| t.alive()).count();
    for t in left.iter().filter(|t| t.alive()) {
        sys::kill(*t);
    }
    tracing::info!("ended {} terminal sessions, {} processes, {killed} needed KILL", roots.len(), all.len());
}
