//! Runaway processes: one of yours left burning a CPU core where nobody sees it. Its parent is gone (on the Mac it hangs
//! off launchd now), it has no terminal and it isn't an app: a shell's leftover helper (powerlevel10k's once kept a core
//! at 100% for 17 hours after its terminal closed), a stuck script. Half a core or more for two minutes makes it one. The
//! dashboard sounds the alarm and the orbit shows it as a meteor; ending it is a click. Read from the system every few
//! seconds as Activity Monitor does, with no admin rights.
//! On Windows (windows/src/runaways.js) a process without a parent is everyday (an app's launcher exits), so only a shell
//! or a script runtime whose parent is gone counts.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use orbiterm_base::proc::{self, Info, Snapshot};
use parking_lot::Mutex;
use serde::Serialize;

use crate::support::home_str;
use orbiterm_base::ais::{is_claude, other_ai};
use orbiterm_base::folders::last_part;

/// % of one core that makes a runaway, and for how long (ms).
const LINE: f64 = 50.0;
const SUSTAIN: f64 = 120.0;

/// A process that burns a core.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub pid: i32,
    pub name: String,
    pub cmd: String,
    /// % of one core over the last few seconds.
    pub cpu: f64,
    /// When it went over the line, and when it started (ms since 1970). End checks the start, so a later process with the
    /// same pid is never touched.
    pub since: f64,
    pub started: f64,
    /// Seconds of CPU it has used in all.
    #[serde(rename = "cpuTime")]
    pub cpu_time: f64,
}

/// Left behind by a terminal that closed: a dev server still holding its port after its tab went. The session it ran in
/// has no leader any more (its shell is gone) and it hangs off launchd. The orbit shows it as a car whatever it burns,
/// and ending it is a click there.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Left {
    pub pid: i32,
    /// ms since 1970, as Item's.
    pub started: f64,
    pub args: Vec<String>,
    pub cwd: String,
}

/// A live AI session: its folder, when it started (ms) and whether it works.
#[derive(Clone, Debug)]
pub struct LiveSession {
    pub cwd: String,
    pub started: f64,
    pub busy: bool,
}

#[derive(Default)]
pub struct Runaways {
    /// What this build's session names start with: another Orbiterm's programs are its own business.
    own_sessions: String,
    pub left: Vec<Left>,
    /// The runaways of the last look (Clean Up lists them with the programs).
    pub found: Vec<Item>,
    /// Live AI sessions from the engine, so background work a live session started isn't mistaken for a leftover from a
    /// closed terminal.
    pub live_sessions: Vec<LiveSession>,
    last: HashMap<i32, (u64, u64, f64)>,
    over: HashMap<i32, f64>,
    /// Windows: until when an orphan's tree was actively working (ms).
    busy_until: HashMap<i32, f64>,
}

/// System daemons, XPC services and app bundles are the system's business, never a shell's leftover or runaway script.
/// (macOS ships the `python3` CLI interpreter inside `Python.app`, so keep Python scripts eligible.)
pub fn is_excluded(path: &str, name: Option<&str>) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    if ["/System/", "/usr/libexec/", "/usr/sbin/", "/Library/Apple/", "/Library/Application Support/Apple/"].iter().any(|p| path.starts_with(p)) {
        return true;
    }
    if path.contains(".xpc/") || path.contains(".appex/") {
        return true;
    }
    let base = name.unwrap_or_else(|| last_part(path));
    if base.starts_with("com.apple.") || path.contains("/com.apple.") {
        return true;
    }
    if path.contains("/Python.app/Contents/MacOS/Python") {
        return false;
    }
    path.contains(".app/")
}

fn trim_slash(s: &str) -> &str {
    if s.len() > 1 { s.strip_suffix('/').unwrap_or(s) } else { s }
}

/// Whether `dir` is `root` or inside it (never for the home folder or the root as a root).
pub fn in_folder(dir: &str, root: &str) -> bool {
    let (d, r) = if cfg!(windows) {
        (dir.replace('\\', "/").to_lowercase(), root.replace('\\', "/").to_lowercase())
    } else {
        (dir.to_owned(), root.to_owned())
    };
    let (d, r) = (trim_slash(&d), trim_slash(&r));
    if d.is_empty() || r.is_empty() || r == "/" {
        return false;
    }
    if d == r {
        return true;
    }
    let home = if cfg!(windows) { home_str().replace('\\', "/").to_lowercase() } else { home_str().to_owned() };
    r != trim_slash(&home) && d.starts_with(&format!("{r}/"))
}

/// Shells and script runtimes: what counts as a leftover on Windows.
fn is_script_runtime(name: &str) -> bool {
    let n = name.to_lowercase();
    let n = n.strip_suffix(".exe").unwrap_or(&n);
    ["pwsh", "powershell", "cmd", "bash", "sh", "zsh", "fish", "node", "ruby", "perl", "php", "java", "deno", "bun"].contains(&n) || n.starts_with("python")
}

/// What ran under this app's terminals (pid and start), from Clean Up's rounds: the one sure sign, once its terminal is
/// gone, that a process was ours.
static OURS: LazyLock<Mutex<HashMap<i32, u64>>> = LazyLock::new(Mutex::default);

pub fn saw_ours(members: impl Iterator<Item = i32>, snap: &Snapshot) {
    let mut ours = OURS.lock();
    ours.retain(|pid, started| snap.infos.get(pid).is_some_and(|i| i.started == *started));
    ours.extend(members.filter_map(|m| Some((m, snap.infos.get(&m)?.started))));
}

pub fn was_ours(pid: i32, started: u64) -> bool {
    OURS.lock().get(&pid) == Some(&started)
}

/// Orbiterm itself, this one or the installed one: the app and what hosts its sessions.
pub fn is_orbiterm(pid: i32) -> bool {
    if pid == std::process::id() as i32 {
        return true;
    }
    let name = proc::name(pid).unwrap_or_default().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    ["orbiterm", "atalay-terminal", "atalay's terminal"].contains(&name)
        || ["atalay-terminal-host", "orbiterm-host"].iter().any(|h| name.starts_with(h))
        || screen_session(pid, name).is_some_and(|s| s.starts_with("atl"))
}

/// The session a `screen` daemon runs (`screen -dmS atl-…`).
fn screen_session(pid: i32, name: &str) -> Option<String> {
    if !name.eq_ignore_ascii_case("screen") {
        return None;
    }
    let args = proc::arguments(pid)?;
    let at = args.iter().position(|a| a.starts_with('-') && !a.starts_with("--") && a.ends_with('S'))?;
    args.get(at + 1).cloned()
}

/// The Orbiterm session a process says it runs in.
fn session_name(pid: i32) -> Option<String> {
    // Orbiterm alone sets the first; `screen` runs for others too.
    proc::environment_variable(pid, "ORBITERM_SESSION").filter(|s| !s.is_empty()).or_else(|| {
        let sty = proc::environment_variable(pid, "STY").and_then(|s| s.split_once('.').map(|(_, name)| name.to_owned()));
        sty.or_else(|| screen_session(pid, &proc::name(pid).unwrap_or_default())).filter(|s| s.starts_with("atl"))
    })
}

static BASE: LazyLock<Instant> = LazyLock::new(Instant::now);

fn seconds(at: Option<Instant>) -> f64 {
    at.unwrap_or_else(Instant::now).saturating_duration_since(*BASE).as_secs_f64()
}

fn started_ms(i: &Info) -> f64 {
    (i.started / 1000) as f64
}

/// Whether ending `pid` and what it started would end Orbiterm, or a session of it.
pub fn holds_orbiterm(pid: i32) -> bool {
    is_orbiterm(pid) || proc::descendants(pid, 30).into_iter().any(is_orbiterm)
}

impl Runaways {
    /// `own_sessions`: what this build's session names start with ("atlr-").
    pub fn new(own_sessions: String) -> Self {
        Runaways { own_sessions, ..Default::default() }
    }

    /// Whether an orphan belongs to another Orbiterm (the installed app may run beside this one): it, what it started or its
    /// session's leader names a session that isn't ours. When nothing of it can be read (macOS hides Apple's own programs'
    /// environment, Windows everyone's) and another Orbiterm runs, it may be that one's: left to it.
    fn anothers(&self, pid: i32, leader: i32, tree: &[i32], snap: &Snapshot, beside: &mut Option<bool>) -> bool {
        if snap.infos.get(&pid).is_some_and(|i| was_ours(pid, i.started)) {
            return false;
        }
        let mut said = tree.iter().copied().take(40).chain([leader].into_iter().filter(|l| *l > 1)).filter_map(session_name).peekable();
        if said.peek().is_some() {
            return said.any(|s| !s.starts_with(&self.own_sessions));
        }
        if proc::environment_variable(pid, "PATH").or_else(|| proc::environment_variable(pid, "HOME")).is_some() {
            return false;
        }
        *beside.get_or_insert_with(|| {
            let me = std::process::id() as i32;
            snap.infos.keys().any(|p| *p != me && is_orbiterm(*p) && session_name(*p).is_none_or(|s| !s.starts_with(&self.own_sessions)))
        })
    }

    /// Live AI sessions in terminals (besides those the engine passed), so background work a live session started in
    /// its project folder isn't mistaken for a leftover from a closed terminal.
    fn sessions_now(&self, infos: &HashMap<i32, Info>) -> Vec<LiveSession> {
        let mut sessions = self.live_sessions.clone();
        for (&pid, info) in infos {
            if (cfg!(windows) || info.tty.is_some())
                && (is_claude(pid) || other_ai(pid).is_some())
                && let Some(cwd) = proc::cwd(pid).map(|p| p.to_string_lossy().into_owned()).filter(|c| !c.is_empty())
                && !sessions.iter().any(|s| s.cwd == cwd)
            {
                sessions.push(LiveSession { cwd, started: started_ms(info), busy: true });
            }
        }
        sessions
    }

    /// The processor a tree used since the last look (%), its processor time (s), and whether there was a last look.
    fn measure(&mut self, tree: &[i32], infos: &HashMap<i32, Info>, now: f64) -> (f64, f64, bool) {
        let (mut tree_cpu, mut tree_cpu_time, mut had_prev) = (0.0, 0.0, false);
        for q in tree {
            let Some(qi) = infos.get(q) else { continue };
            tree_cpu_time += qi.cpu_time as f64 / 1e9;
            if let Some(&(started, cpu, at)) = self.last.get(q)
                && started == qi.started && now > at && qi.cpu_time >= cpu {
                    tree_cpu += (qi.cpu_time - cpu) as f64 / 1e9 / (now - at) * 100.0;
                    had_prev = true;
                }
            self.last.insert(*q, (qi.started, qi.cpu_time, now));
        }
        (tree_cpu, tree_cpu_time, had_prev)
    }

    /// Looked at from MemoryWatch's round, every few seconds, with the one process snapshot it took (nothing scans twice).
    /// `hosted(pid)`: the process is what a detached screen session of the app hosts (never a leftover). Returns the new
    /// JSON when the runaways changed.
    pub fn sample(&mut self, snap: &Snapshot, hosted: &dyn Fn(i32) -> bool) -> bool {
        let now = seconds(snap.taken);
        let wall = snap.wall;
        let alive: HashSet<i32> = snap.pids.iter().copied().collect();
        let infos = &snap.infos;

        let sessions = self.sessions_now(infos);
        let mut seen: HashSet<i32> = HashSet::new();
        let mut roots: HashSet<i32> = HashSet::new();
        let mut items: Vec<Item> = Vec::new();
        let mut behind: Vec<Left> = Vec::new();
        // Whether another Orbiterm runs, looked up once and only when something would be listed.
        let mut beside: Option<bool> = None;
        for &pid in snap.pids.iter().filter(|p| **p > 1) {
            // Only yours, hanging off launchd (or with a parent gone), without a terminal.
            let Some(p) = infos.get(&pid) else { continue };
            let orphan = if cfg!(windows) { p.ppid <= 1 } else { p.ppid == 1 };
            if !orphan || p.tty.is_some() {
                continue;
            }
            #[cfg(unix)]
            let (sid, pgid) = unsafe { (libc::getsid(pid), libc::getpgid(pid)) };
            #[cfg(not(unix))]
            let (sid, pgid) = (0, 0);
            // Its session leader, or its group's leader on a terminal, still alive: its terminal (or screen) is open, so
            // it isn't a leftover. It can still be a runaway (checked first, below).
            let terminal_open = (sid > 1 && sid != pid && alive.contains(&sid)) || (pgid > 1 && pgid != pid && alive.contains(&pgid) && infos.get(&pgid).is_some_and(|i| i.tty.is_some()));
            let Some(path) = proc::path(pid) else { continue };
            let name = proc::name(pid);
            if is_excluded(&path, name.as_deref()) || is_claude(pid) || other_ai(pid).is_some() || hosted(pid) {
                continue;
            }
            if cfg!(windows) && !name.as_deref().is_some_and(is_script_runtime) {
                continue;
            }

            // Measure the whole process tree under this orphan root (e.g. `npm run dev` waiting on a frozen `node` child).
            let tree = tree_of(pid, snap);
            let (tree_cpu, tree_cpu_time, had_prev) = self.measure(&tree, infos, now);
            seen.extend(tree.iter().copied().filter(|q| infos.contains_key(q)));
            roots.insert(pid);
            let started = started_ms(p);
            let proc_cwd = proc::cwd(pid).map(|c| c.to_string_lossy().into_owned());
            let matching: Vec<&LiveSession> = proc_cwd
                .as_deref()
                .map(|cwd| sessions.iter().filter(|s| started >= s.started - 5_000.0 && in_folder(cwd, &s.cwd)).collect())
                .unwrap_or_default();
            if cfg!(windows) {
                // A tree an AI session's work is busy in stays "busy" a while, and a new process is its session's own.
                if tree_cpu >= 1.0 && matching.iter().any(|s| s.busy) {
                    self.busy_until.insert(pid, wall + 15_000.0);
                }
                let live_work = !matching.is_empty() && (matching.iter().any(|s| s.busy) || self.busy_until.get(&pid).is_some_and(|u| *u > wall) || wall - started < 15_000.0);
                if live_work {
                    self.over.remove(&pid);
                    continue;
                }
            } else if matching.iter().any(|s| s.busy) {
                // A job started by a live AI session that is currently working is doing the user's work, not a runaway.
                self.over.remove(&pid);
                continue;
            }
            if let Some(item) = self.runaway(pid, p, &path, tree_cpu, tree_cpu_time, had_prev, wall) {
                if !self.anothers(pid, sid, &tree, snap, &mut beside) {
                    items.push(item);
                }
                continue;
            }
            // While the AI session that started this process in its folder is still open, it isn't a closed terminal's
            // leftover.
            if !matching.is_empty() {
                continue;
            }
            if cfg!(windows) {
                // Not one just started, nor one still working.
                if wall - started < 10_000.0 || tree_cpu >= 1.0 {
                    continue;
                }
            } else if sid <= 1 || sid == pid || terminal_open {
                continue;
            }
            if self.anothers(pid, sid, &tree, snap, &mut beside) {
                continue;
            }
            behind.push(Left { pid, started, args: proc::arguments(pid).unwrap_or_else(|| vec![path.clone()]), cwd: proc_cwd.unwrap_or_else(|| home_str().to_owned()) });
        }
        behind.sort_by(|a, b| a.started.total_cmp(&b.started));
        self.left = behind;
        self.last.retain(|k, _| seen.contains(k));
        self.over.retain(|k, _| roots.contains(k));
        self.busy_until.retain(|k, _| roots.contains(k));
        items.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        let changed = items != self.found;
        self.found = items;
        changed
    }

    /// Whether it (or its process tree) has burned half a core or more for two minutes.
    #[allow(clippy::too_many_arguments)]
    fn runaway(&mut self, pid: i32, p: &Info, path: &str, cpu: f64, cpu_time: f64, valid: bool, wall: f64) -> Option<Item> {
        if !valid {
            return None;
        }
        if cpu < LINE {
            self.over.remove(&pid);
            return None;
        }
        let since = *self.over.entry(pid).or_insert(wall);
        if wall - since < SUSTAIN * 1000.0 {
            return None;
        }
        let name = proc::name(pid).unwrap_or_else(|| last_part(path).to_owned());
        let cmd = proc::arguments(pid).map_or_else(|| path.to_owned(), |a| a.join(" "));
        Some(Item { pid, name, cmd: cmd.chars().take(300).collect(), cpu: (cpu * 10.0).round() / 10.0, since, started: started_ms(p), cpu_time })
    }

    /// A car left behind, ended on the orbit, or the dashboard's End button: the process and everything it started,
    /// deepest first, asked to end, then killed after `grace` for what's still there. Only the process the page showed:
    /// same pid, same start, yours, and never a tree that holds Orbiterm. None: refused, or not that process any more.
    /// Blocks up to `grace` + 2 s: call it off the main thread.
    pub fn end(pid: i32, started: f64, grace: Duration) -> Option<proc::Ended> {
        if pid <= 1 {
            return None;
        }
        let p = proc::info(pid).filter(|i| i.mine && (started_ms(i) - started).abs() < 1.0)?;
        if holds_orbiterm(pid) {
            return None;
        }
        Some(proc::end_tree(pid, p.started, grace, is_orbiterm))
    }

    /// The same, for a car left behind (two seconds' grace).
    pub fn end_left(pid: i32, started: f64) -> Option<proc::Ended> {
        Self::end(pid, started, Duration::from_secs(2))
    }
}

/// A process and what it started, six levels deep, without the system's own.
fn tree_of(pid: i32, snap: &Snapshot) -> Vec<i32> {
    let mut tree = vec![pid];
    let mut level = vec![pid];
    for _ in 0..6 {
        if level.is_empty() {
            break;
        }
        level = level
            .iter()
            .flat_map(|q| snap.children.get(q).cloned().unwrap_or_default())
            .filter(|c| proc::path(*c).is_none_or(|cp| !is_excluded(&cp, proc::name(*c).as_deref())))
            .collect();
        tree.extend(level.iter().copied());
    }
    tree
}
