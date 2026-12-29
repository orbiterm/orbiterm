//! Clean Up (Cleanup.swift, windows/src/cleanup.js): what slows the computer down, listed with what it would give back,
//! and ended on one click after a summary that names every item. Chats (an AI the user left alone), programs (what a chat
//! or terminal started: test runs, dev servers, headless browsers, a closed terminal's leftovers, a runaway) and
//! worktrees (finished ones, to the Trash).
//!
//! Nothing here starts by itself. The page lists and ticks; the user's click on the summary's Clean Up is the only thing
//! that makes `run` do anything. Only the user's own processes, and only the process trees of this build's sessions (plus
//! the leftovers and runaways Runaways finds), are ever listed or signalled, each by pid and start time, never by process
//! group. What the window system, the chats' owner, Git and the other watchers know comes through `CleanupHost`.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use anyhow::Result;
use orbiterm_base::proc::{self, Ended, Info, Pid, Snapshot};
use orbiterm_base::{i18n, paths, prefs, t, tp};
use parking_lot::Mutex;
use regex::Regex;
use serde::Serialize;

use crate::runaways;
use crate::support::{is_claude, now_ms, other_ai};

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

#[derive(Serialize)]
struct PrefsJson {
    suggest: bool,
    #[serde(rename = "swapGB")]
    swap_gb: i64,
    #[serde(rename = "idleHours")]
    idle_hours: f64,
}

// MARK: what the host knows

/// A session's root process: a pty session's shell (the app's own child), or the screen daemon of one an older build left.
#[derive(Clone, Debug)]
pub struct SessionRoot {
    pub name: String,
    pub pid: Pid,
    pub started: u64,
}

/// A card's memory: its whole session's tree and its heaviest parts.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub bytes: u64,
    pub top: Vec<(String, u64)>,
}

/// A closed terminal's leftover process (Runaways.left).
#[derive(Clone, Debug)]
pub struct Leftover {
    pub pid: Pid,
    pub cwd: String,
    pub started: f64,
}

/// A runaway (Runaways.found): what it burns.
#[derive(Clone, Debug)]
pub struct RunawayItem {
    pub pid: Pid,
    pub name: String,
    /// Percent of a core.
    pub cpu: f64,
    /// CPU time used, seconds.
    pub cpu_time: f64,
}

/// A live chat as the window system tells it.
#[derive(Clone, Debug, Default)]
pub struct ChatBrief {
    pub id: String,
    /// busy, waiting or idle.
    pub status: String,
    pub status_since: f64,
    pub pid: Option<Pid>,
    pub cwd: String,
    /// The AI's name as a worktree's "in use" message names it (WorktreeNudge.name).
    pub display_name: String,
}

/// A chat Clean Up may list (MainWindowController.cleanupChats).
#[derive(Clone, Debug, Default)]
pub struct ChatCandidate {
    pub brief: ChatBrief,
    /// When the user last typed in it (ms).
    pub last_input: f64,
    pub in_front: bool,
    /// Why ending it would end more than listed (another chat in its terminal, the app itself).
    pub blocker: Option<String>,
    pub title: String,
    /// claude, codex, agy or cursor.
    pub ai: String,
    pub ai_name: String,
}

/// The memory of the computer in Clean Up's words (MemoryWatch.State).
#[derive(Clone, Debug, Default)]
pub struct MemState {
    pub ram: u64,
    pub used: u64,
    pub free: u64,
    pub swap: u64,
    pub level: i64,
    /// fine, low or out.
    pub pressure: String,
    /// What the apps and the compressed memory hold (the picture's scale).
    pub appc: u64,
    pub wired: Option<u64>,
}

/// The repo a folder is in (Worktrees.info).
#[derive(Clone, Debug, Default)]
pub struct WorktreeInfoLite {
    pub main: String,
    pub branch: String,
    pub linked: bool,
}

/// An entry of `git worktree list`.
#[derive(Clone, Debug, Default)]
pub struct GitWorktree {
    pub path: String,
    pub branch: Option<String>,
    pub locked: bool,
    pub prunable: bool,
}

/// What is known of a worktree's work (Git.CleanupProof).
#[derive(Clone, Debug, Default)]
pub struct WorktreeProof {
    pub key: String,
    pub unknown: bool,
    pub text: String,
    pub done: bool,
    pub files: i64,
    pub commits: i64,
}

/// How moving a worktree to the Trash went (WorktreeShip.cleanupTrash).
#[derive(Clone, Debug, Default)]
pub struct TrashResult {
    pub ok: bool,
    pub sha: String,
    pub title: String,
    pub text: String,
}

/// What Clean Up asks of the rest of the app. The ones with a default say "nothing known".
/// What came of asking a chat's window to end it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EndChat {
    Ended,
    /// Edits to its env file aren't saved: the window asks about them, and the chat goes on.
    EnvUnsaved,
    NoWindow,
}

pub trait CleanupHost: Send + Sync + 'static {
    /// This build's sessions' roots among `pids` (Detached.sessionRoots; on Windows the terminals whose parent is the session host).
    fn session_roots(&self, pids: &[Pid]) -> Vec<SessionRoot>;
    /// The AIs' own processes the engine found (MemoryWatch.aiPids).
    fn ai_pids(&self) -> Vec<Pid>;
    /// The cards' memory (MemoryWatch.publish).
    fn publish_trees(&self, trees: HashMap<Pid, Tree>);
    fn leftovers(&self) -> Vec<Leftover>;
    fn runaways(&self) -> Vec<RunawayItem>;
    /// Whether a leftover is one of this build's terminals' (`mac_own_leftover` is the Mac's test).
    fn own_leftover(&self, pid: Pid) -> bool;
    fn chats(&self) -> Vec<ChatCandidate>;
    fn live_briefs(&self) -> Vec<ChatBrief> {
        Vec::new()
    }
    fn brief(&self, sid: &str) -> Option<ChatBrief>;
    /// Ends a chat as its window's End does.
    fn end_chat(&self, sid: &str) -> EndChat;
    fn memory(&self) -> MemState;
    /// A fresh look at the memory (MemoryWatch.refresh).
    fn refresh_memory(&self) {}
    /// Processes that are sessions' own daemons or shells: never ended as programs.
    fn daemons(&self) -> HashSet<Pid> {
        HashSet::new()
    }
    /// The app's own processes (never part of a program).
    fn own_pids(&self) -> HashSet<Pid> {
        HashSet::new()
    }
    fn streamer_on(&self) -> bool {
        false
    }
    fn streamer_fake(&self, _kind: &str, text: &str) -> String {
        text.to_owned()
    }
    fn streamer_project(&self, path: &str) -> String {
        path.to_owned()
    }
    /// A folder's repo (Worktrees.info).
    fn worktree_info(&self, _cwd: &str) -> Option<WorktreeInfoLite> {
        None
    }
    /// A path with its links resolved (Worktrees.real).
    fn real_path(&self, path: &str) -> String {
        std::fs::canonicalize(path).map_or_else(|_| path.to_owned(), |p| p.to_string_lossy().into_owned())
    }
    /// The folders of this build's chats (MainWindowController.cleanupFolders).
    fn worktree_folders(&self) -> Vec<String> {
        Vec::new()
    }
    fn worktree_list(&self, _main: &str) -> Vec<GitWorktree> {
        Vec::new()
    }
    /// The key that tells whether a worktree changed since its proof was made (Git.cleanupProofKey).
    fn worktree_proof_key(&self, _top: &str) -> String {
        String::new()
    }
    fn worktree_proof(&self, _top: &str) -> WorktreeProof {
        WorktreeProof { unknown: true, ..Default::default() }
    }
    /// The branch's last commit and the newest file changed since (ms since 1970); 0 when unknown.
    fn worktree_last_change(&self, _top: &str) -> f64 {
        0.0
    }
    fn worktree_trash(&self, _top: &str, _main: &str, _branch: &str) -> TrashResult {
        TrashResult::default()
    }
    /// To the dashboard's page: `cleanup`, `cleanupStep`, `cleanupPrefs` with a JSON text.
    fn push(&self, name: &str, json: String);
    /// The settings changed: the memory watcher reads them again (MemoryWatch.prefsChanged).
    fn prefs_changed(&self) {}
}

/// The Mac's test for a closed terminal's leftover: it carries this build's TERM_PROGRAM and a session's name (the app's
/// own pty: ORBITERM_SESSION; a screen session an older build left: STY), each starting with `session_prefix`.
pub fn mac_own_leftover(pid: Pid, session_prefix: &str) -> bool {
    proc::environment_variable(pid, "TERM_PROGRAM").as_deref() == Some("AtalaysTerminal")
        && (proc::environment_variable(pid, "ORBITERM_SESSION").unwrap_or_default().starts_with(session_prefix)
            || proc::environment_variable(pid, "STY").unwrap_or_default().contains(&format!(".{session_prefix}")))
}

// MARK: what a round finds

struct Root {
    #[allow(dead_code)]
    name: String,
    pid: Pid,
    started: u64,
    /// Its processes (the user's own), the root first.
    members: Vec<Pid>,
    bytes: u64,
    /// An AI running outside this build's sessions (iTerm2...): measured for its card, never listed.
    external: bool,
}

#[derive(Default)]
struct Scan {
    roots: Vec<Root>,
    /// Process -> the index of the session root it runs in (this build's sessions only).
    owner: HashMap<Pid, usize>,
    snap: Snapshot,
}

struct Job {
    root: usize,
    base: Pid,
    pid: Pid,
    started: u64,
    sub: Vec<Pid>,
    bytes: u64,
    ports: Vec<u16>,
}

#[derive(Clone, Serialize)]
struct ChatJson {
    id: String,
    ai: String,
    #[serde(rename = "aiKey")]
    ai_key: String,
    title: String,
    folder: String,
    status: String,
    #[serde(rename = "idleMs")]
    idle_ms: f64,
    mem: u64,
    kids: Vec<(String, u64)>,
    pre: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    wt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocker: Option<String>,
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
    json: ChatJson,
}

#[derive(Clone, Default, Serialize)]
struct ProgJson {
    id: String,
    mem: u64,
    pre: bool,
    cpu: f64,
    #[serde(rename = "quietMs")]
    quiet_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    busy: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    terminal: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ports: Option<Vec<u16>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extra: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pid: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    burn: Option<bool>,
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    where_: Option<String>,
}

#[derive(Clone)]
struct ProgRow {
    id: String,
    #[allow(dead_code)]
    pid: Pid,
    #[allow(dead_code)]
    started: u64,
    bytes: u64,
    pre: bool,
    chat: Option<String>,
    json: ProgJson,
}

#[derive(Clone, Copy)]
struct CpuSeen {
    cpu: u64,
    at: f64,
    pct: f64,
    active: f64,
    first: f64,
}

#[derive(Clone, Default)]
struct Described {
    name: String,
    kind: String,
    watching: bool,
    compose: bool,
}

struct Wt {
    top: String,
    main: String,
    branch: String,
    locked: bool,
    prunable: bool,
}

#[derive(Default)]
struct Owners {
    chats: Vec<String>,
    blocker: Option<String>,
}

#[derive(Serialize)]
struct MemJson {
    ram: u64,
    swap: u64,
    level: i64,
    pressure: String,
    appc: u64,
    used: u64,
    free: u64,
    orb: u64,
    oth: u64,
    sys: f64,
    others: Vec<(String, u64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wired: Option<u64>,
}

#[derive(Serialize, Default)]
struct WtWarn {
    files: i64,
    commits: i64,
}

#[derive(Serialize, Default)]
struct WtJson {
    id: String,
    branch: String,
    repo: String,
    #[serde(rename = "lastMs", skip_serializing_if = "Option::is_none")]
    last_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    st: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pre: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    users: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    done: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warn: Option<WtWarn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commits: Option<i64>,
}

#[derive(Serialize)]
struct ListJson<'a> {
    mem: MemJson,
    chats: Vec<&'a ChatJson>,
    programs: Vec<&'a ProgJson>,
    worktrees: Vec<WtJson>,
    measuring: bool,
    reclaim: u64,
    running: bool,
}

#[derive(Serialize)]
struct StepJson<'a> {
    id: &'a str,
    kind: &'a str,
    state: &'a str,
    text: &'a str,
    freed: u64,
    trashed: u64,
}

#[derive(Serialize)]
struct SummaryJson {
    ok: i64,
    failed: i64,
    freed: u64,
    trashed: u64,
}

#[derive(Serialize)]
struct DoneJson {
    kind: &'static str,
    id: &'static str,
    state: &'static str,
    summary: SummaryJson,
}

/// One ticked item of the summary: its kind (program, chat or worktree) and its id.
#[derive(Clone, Debug)]
pub struct RunItem {
    pub kind: String,
    pub id: String,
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
    last_json: String,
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

static SHELLS: [&str; 7] = ["zsh", "bash", "fish", "sh", "ksh", "tcsh", "csh"];

/// A program's name as it is told: lower case on Windows without its extension.
fn program_name(pid: Pid) -> String {
    let n = proc::name(pid).unwrap_or_default();
    if cfg!(windows) {
        let l = n.to_lowercase();
        l.strip_suffix(".exe").map_or(l.clone(), str::to_owned)
    } else {
        n
    }
}

/// Lower case as the language has it (Turkish: I is ı, İ is i).
fn lower(s: &str) -> String {
    if i18n::lang() == "tr" { s.replace('İ', "i").replace('I', "ı").to_lowercase() } else { s.to_lowercase() }
}

fn base_of(p: &str) -> String {
    p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").to_owned()
}

/// Claude or another AI tool's own process, by what it runs as.
pub fn is_ai_process(pid: Pid) -> bool {
    is_claude(pid) || other_ai(pid).is_some()
}

fn ai_name(pid: Pid) -> String {
    if is_claude(pid) { "Claude".into() } else { other_ai(pid).unwrap_or("AI").to_owned() }
}

// PowerShell's switches that run something (not a shell waiting for the user), and the ones that take a value.
const PS_RUN: [&str; 9] = ["-c", "-command", "-encodedcommand", "-ec", "-e", "-file", "-f", "-commandwithargs", "-cwa"];
const PS_VALUED: [&str; 19] = [
    "-executionpolicy", "-ep", "-ex", "-workingdirectory", "-wd", "-version", "-v", "-configurationname", "-config", "-windowstyle", "-w",
    "-outputformat", "-o", "-of", "-inputformat", "-if", "-settingsfile", "-custompipename", "-psconsolefile",
];

/// A shell that waits for the user (no `-c`, no script to run): one typed inside the session. A `zsh -c ...` is a
/// command's wrapper and `bash ./dev.sh` runs a script: both are programs' roots.
pub fn is_interactive_shell(pid: Pid) -> bool {
    let name = program_name(pid);
    let args = proc::arguments(pid).unwrap_or_default();
    let rest: Vec<String> = args.iter().skip(1).map(|a| if cfg!(windows) { a.to_lowercase() } else { a.clone() }).collect();
    if cfg!(windows) {
        if !["pwsh", "powershell", "cmd", "bash", "sh", "zsh", "fish", "nu"].contains(&name.as_str()) {
            return false;
        }
        if name == "cmd" {
            return rest.iter().any(|w| w == "/k") || !rest.iter().any(|w| w == "/c" || w == "/r");
        }
        if name == "pwsh" || name == "powershell" {
            if rest.iter().any(|w| w == "-noexit") {
                return true;
            }
            let mut i = 0;
            while i < rest.len() {
                if PS_VALUED.contains(&rest[i].as_str()) {
                    i += 2;
                    continue;
                }
                if !rest[i].starts_with('-') || PS_RUN.contains(&rest[i].as_str()) {
                    return false;
                }
                i += 1;
            }
            return true;
        }
    } else if !SHELLS.contains(&name.as_str()) {
        return false;
    }
    !rest.iter().any(|w| w == "-c" || (w.starts_with('-') && !w.starts_with("--") && w.contains('c'))) && rest.iter().all(|w| w.starts_with('-'))
}

fn is_shell_name(name: &str) -> bool {
    if cfg!(windows) {
        let l = name.to_lowercase();
        let l = l.strip_suffix(".exe").unwrap_or(&l);
        ["pwsh", "powershell", "cmd", "bash", "sh", "zsh", "fish", "nu"].contains(&l)
    } else {
        SHELLS.contains(&name)
    }
}

/// Windows' own processes and the session host: never part of what Clean Up ends.
#[cfg(windows)]
fn windows_refused(pid: Pid) -> bool {
    static SYSTEM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(system|idle|registry|smss|csrss|wininit|winlogon|services|lsass|lsaiso|svchost|dwm|explorer|sihost|fontdrvhost|ctfmon|taskhostw|runtimebroker|searchhost|searchindexer|startmenuexperiencehost|shellexperiencehost|textinputhost|dllhost|audiodg|spoolsv|msmpeng|securityhealthsystray|smartscreen|orbiterm)$").unwrap()
    });
    let name = proc::name(pid).unwrap_or_default();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    pid <= 4 || SYSTEM.is_match(stem) || stem.to_lowercase().starts_with("atalay-terminal-host")
}

#[cfg(not(windows))]
fn windows_refused(_pid: Pid) -> bool {
    false
}

fn gib(b: u64) -> String {
    format!("{:.2}GiB", b as f64 / GIB as f64)
}

fn gb(b: u64) -> String {
    format!("{:.2}GB", b as f64 / 1e9)
}

fn stamp_us(us: u64) -> String {
    format!("{:.3}", us as f64 / 1e6)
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

/// The name an app has in Activity Monitor: the outermost `.app` the process runs from (Chrome's helpers are Google
/// Chrome), else its own name.
fn app_name(pid: Pid) -> String {
    let Some(path) = proc::path(pid) else { return proc::name(pid).unwrap_or_else(|| t("cleanupNative.name.other")) };
    if let Some(at) = path.find(".app/") {
        return base_of(&path[..at]);
    }
    proc::name(pid).unwrap_or_else(|| base_of(&path))
}

// MARK: naming (spec 3.5)

static JEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[/ ])jest([ .]|$)").unwrap());
// node running a package manager is only a wrapper: the program is what it runs.
static NODE_WRAPPERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(npm-cli|npx-cli|pnpm|pnpx|yarn|yarnpkg|corepack|bun)(\.c?js|\.mjs)?$").unwrap());
const WRAPPERS: [&str; 14] = ["zsh", "bash", "fish", "sh", "env", "npm", "npx", "pnpm", "yarn", "bun", "login", "caffeinate", "cmd", "conhost"];
const NODE_VALUED: [&str; 10] = ["--eval", "--print", "--require", "--import", "--loader", "--experimental-loader", "--env-file", "--conditions", "-C", "--title"];

/// One process of a tree as describe reads it.
struct ProcText {
    args: Vec<String>,
    name: String,
    path: String,
}

fn describe_procs(procs: &[ProcText]) -> Described {
    let lines: Vec<String> = procs.iter().map(|p| format!("{} {}", p.args.join(" "), p.path).replace('\\', "/").to_lowercase()).collect();
    let tokens: Vec<Vec<String>> = procs.iter().map(|p| p.args.iter().map(|a| a.replace('\\', "/").to_lowercase()).collect()).collect();
    let titles: Vec<String> = procs.iter().map(|p| p.name.to_lowercase()).collect();
    let any = |f: &dyn Fn(&str) -> bool| lines.iter().any(|l| f(l));
    let count = |s: &str| lines.iter().filter(|l| l.contains(s)).count();
    let has_token = |i: usize, set: &[&str]| tokens[i].iter().any(|t| set.contains(&t.as_str()));
    let mut d = Described { kind: "gear".into(), ..Default::default() };

    let server = |name: &str, d: &mut Described| {
        d.name = name.to_owned();
        d.kind = "server".into();
    };
    if titles.iter().any(|n| n.starts_with("next-server"))
        || any(&|l| l.contains("next-server (v"))
        || lines.iter().enumerate().any(|(i, l)| l.contains("next/dist/bin/next") && has_token(i, &["dev"]))
        || any(&|l| l.contains("next-render-worker"))
    {
        server(&tp("cleanupNative.name.devServer", &[("name", "Next.js")]), &mut d);
        return d;
    }
    if any(&|l| l.contains("vitest")) {
        let workers = count("vitest/dist/workers/forks.js");
        d.name = "Vitest".into();
        if workers > 1 {
            d.name = tp("cleanupNative.name.workers", &[("name", &d.name), ("count", &workers.to_string())]);
        }
        let running = lines.iter().enumerate().any(|(i, l)| l.contains("vitest") && has_token(i, &["run", "--run"]));
        if !running {
            d.name = tp("cleanupNative.name.watching", &[("name", &d.name)]);
            d.watching = true;
        }
        d.kind = "test".into();
        return d;
    }
    if any(&|l| l.contains("jest-worker/build/workers/processchild.js") || JEST.is_match(l)) {
        let workers = count("jest-worker/build/workers/processchild.js");
        d.name = "Jest".into();
        if workers > 1 {
            d.name = tp("cleanupNative.name.workers", &[("name", &d.name), ("count", &workers.to_string())]);
        }
        if (0..lines.len()).any(|i| has_token(i, &["--watch", "--watchall"])) {
            d.name = tp("cleanupNative.name.watching", &[("name", &d.name)]);
            d.watching = true;
        }
        d.kind = "test".into();
        return d;
    }
    let token_base = |t: &str| {
        let b = base_of(t);
        ["exe", "cmd", "bat", "ps1"].iter().find_map(|e| b.strip_suffix(&format!(".{e}")).map(str::to_owned)).unwrap_or(b)
    };
    if (0..procs.len()).any(|i| tokens[i].iter().any(|t| token_base(t) == "vite") || lines[i].contains("/vite/bin/vite.js")) {
        server(&tp("cleanupNative.name.devServer", &[("name", "Vite")]), &mut d);
        return d;
    }
    if any(&|l| l.contains("webpack serve") || l.contains("webpack-dev-server")) || lines.iter().enumerate().any(|(i, l)| l.contains("webpack") && has_token(i, &["serve"])) {
        server(&tp("cleanupNative.name.devServer", &[("name", "webpack")]), &mut d);
        return d;
    }
    if any(&|l| l.contains("storybook")) {
        server("Storybook", &mut d);
        return d;
    }
    if any(&|l| l.contains("chrome-headless-shell") || l.contains("google chrome for testing") || l.contains("ms-playwright/")) {
        d.name = "Headless Chrome (Playwright)".into();
        d.kind = "browser".into();
        return d;
    }
    if any(&|l| l.contains(".cache/puppeteer/")) {
        d.name = "Headless Chrome (Puppeteer)".into();
        d.kind = "browser".into();
        return d;
    }
    if lines.iter().enumerate().any(|(i, l)| l.contains("tsc") && has_token(i, &["--watch", "-w"]) && tokens[i].iter().any(|t| token_base(t) == "tsc")) {
        d.name = "tsc --watch".into();
        return d;
    }
    if lines.iter().any(|l| l.contains("docker") && (l.contains("compose up") || l.contains("docker-compose up"))) {
        d.name = "docker compose".into();
        d.compose = true;
        return d;
    }
    const SERVERS: [(&str, &str); 5] = [("uvicorn", "Uvicorn"), ("flask run", "Flask"), ("manage.py runserver", "Django"), ("rails s", "Rails"), ("php artisan serve", "Laravel")];
    for (needle, label) in SERVERS {
        if any(&|l| l.contains(needle)) {
            server(&tp("cleanupNative.name.server", &[("name", label)]), &mut d);
            return d;
        }
    }
    // Otherwise the first process that isn't only a wrapper: a node script by its file name, else the program.
    for p in procs {
        let name = p.name.strip_suffix(".exe").unwrap_or(&p.name);
        if name.is_empty() || WRAPPERS.contains(&name.to_lowercase().as_str()) || ["pwsh", "powershell"].contains(&name.to_lowercase().as_str()) {
            continue;
        }
        if name == "node" {
            // The script's file name: never inline code (-e, -p) or a preloaded module's name, which can hold a token.
            let mut skip = false;
            let mut script: Option<&String> = None;
            for a in p.args.iter().skip(1) {
                if skip {
                    skip = false;
                    continue;
                }
                // -e, -p, -pe, -r (a cluster ending in one of them) and the long flags that take a value.
                if NODE_VALUED.contains(&a.as_str()) || (a.starts_with('-') && !a.starts_with("--") && a.chars().count() > 1 && a.ends_with(['e', 'p', 'r'])) {
                    skip = true;
                    continue;
                }
                if a.starts_with('-') {
                    continue;
                }
                script = Some(a);
                break;
            }
            if script.is_some_and(|s| NODE_WRAPPERS.is_match(&base_of(s))) {
                continue;
            }
            d.name = script.map_or_else(|| "node".into(), |s| base_of(s));
        } else {
            d.name = p.name.clone();
        }
        return d;
    }
    d.name = match procs.first() {
        Some(p) if !p.name.is_empty() => p.name.clone(),
        _ => t("cleanupNative.name.aProgram"),
    };
    d
}

// MARK: the log (spec 9.5)

fn log_path() -> PathBuf {
    #[cfg(windows)]
    {
        let base = dirs_local().unwrap_or_else(|| paths::home().join("AppData").join("Local"));
        base.join("Orbiterm").join("Logs").join("cleanup.log")
    }
    #[cfg(not(windows))]
    {
        paths::home().join("Library").join("Logs").join("Orbiterm").join("cleanup.log")
    }
}

#[cfg(windows)]
fn dirs_local() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from)
}

static LOG_LOCK: Mutex<()> = Mutex::new(());

/// The cleanup log's file.
pub fn log_file() -> PathBuf {
    log_path()
}

/// One line per action, fields apart by tabs. Never a command line (it can hold a token), an environment or a file's content.
pub fn log(fields: &[String]) {
    let _g = LOG_LOCK.lock();
    let path = log_path();
    if let Some(dir) = path.parent() {
        paths::make_private(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20) {
        let old = path.with_extension("log.1");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    let mut parts = vec![chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string()];
    parts.extend(fields.iter().filter(|f| !f.is_empty()).map(|f| f.replace(['\t', '\n', '\r'], " ")));
    let line = format!("{}\n", parts.join("\t"));
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&path).and_then(|mut f| f.write_all(line.as_bytes())) {
        Ok(()) => {}
        Err(e) => tracing::warn!("cannot write {}: {e}", path.display()),
    }
}

fn logs(fields: &[&str]) {
    log(&fields.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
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

    // MARK: settings

    pub fn push_prefs(&self) {
        let p = PrefsJson { suggest: suggest(), swap_gb: swap_gb(), idle_hours: idle_hours() };
        if let Ok(json) = serde_json::to_string(&p) {
            self.host.push("cleanupPrefs", json);
        }
    }

    pub fn set_prefs(&self, msg: &serde_json::Value) {
        if let Some(on) = msg.get("suggest").and_then(|v| v.as_bool()) {
            prefs::set("cleanupSuggest", on);
        }
        if let Some(g) = msg.get("swapGB").and_then(|v| v.as_f64()).filter(|g| [2.0, 4.0, 8.0].contains(g)) {
            prefs::set("cleanupSwapGB", g as i64);
        }
        if let Some(h) = msg.get("idleHours").and_then(|v| v.as_f64()).filter(|h| [1.0, 12.0, 24.0, 72.0].contains(h)) {
            prefs::set("cleanupIdleHours", h);
        }
        self.push_prefs();
        self.host.prefs_changed();
    }

    // MARK: a round

    fn memo(fp: &mut HashMap<Pid, u64>, pid: Pid) -> u64 {
        *fp.entry(pid).or_insert_with(|| proc::footprint(pid).unwrap_or(0))
    }

    fn subtree(snap: &Snapshot, pid: Pid) -> Vec<Pid> {
        let mut out = vec![pid];
        let mut i = 0;
        while i < out.len() && out.len() < 400 {
            if let Some(c) = snap.children.get(&out[i]) {
                out.extend(c);
            }
            i += 1;
        }
        out
    }

    fn ports_of(inner: &mut Inner, sub: &[Pid], snap: &Snapshot) -> Vec<u16> {
        let mut all: std::collections::BTreeSet<u16> = std::collections::BTreeSet::new();
        for pid in sub {
            let Some(started) = snap.infos.get(pid).map(|i| i.started) else { continue };
            if let Some((s, ports, at)) = inner.port_cache.get(pid)
                && *s == started && (snap.wall - at) / 1000.0 < 15.0 {
                    all.extend(ports);
                    continue;
                }
            let p = proc::listening_ports(*pid);
            inner.port_cache.insert(*pid, (started, p.clone(), snap.wall));
            all.extend(p);
        }
        all.into_iter().collect()
    }

    /// CPU of a subtree, the way Runaways measures it (CPU time's change over the wall clock): busy now, and since when it
    /// was last busy. Returns (percent now, recent percent, quiet since ms).
    fn cpu_state(inner: &mut Inner, key: &str, sub: &[Pid], snap: &Snapshot) -> (f64, f64, f64) {
        let ns = sub.iter().fold(0u64, |a, p| a.wrapping_add(snap.infos.get(p).map_or(0, |i| i.cpu_time)));
        let prev = inner.cpu_seen.get(key).copied();
        let mut s = prev.unwrap_or(CpuSeen { cpu: ns, at: snap.wall, pct: 0.0, active: 0.0, first: snap.wall });
        let mut pct = 0.0;
        if let Some(p) = prev
            && snap.wall > p.at && ns >= p.cpu {
                pct = (ns - p.cpu) as f64 / (((snap.wall - p.at) / 1000.0) * 1e9) * 100.0;
            }
        let recent = pct.max(s.pct);
        if pct >= 5.0 {
            s.active = snap.wall;
        }
        s.cpu = ns;
        s.at = snap.wall;
        s.pct = pct;
        inner.cpu_seen.insert(key.to_owned(), s);
        (pct, recent, if s.active > 0.0 { s.active } else { s.first })
    }

    fn args_of(inner: &mut Inner, pid: Pid, snap: &Snapshot) -> ProcText {
        let started = snap.infos.get(&pid).map_or(0, |i| i.started);
        if let Some((s, args, name, path)) = inner.arg_cache.get(&pid)
            && *s == started {
                return ProcText { args: args.clone(), name: name.clone(), path: path.clone() };
            }
        let args = proc::arguments(pid).unwrap_or_default();
        let name = proc::name(pid).unwrap_or_default();
        let path = proc::path(pid).unwrap_or_default();
        inner.arg_cache.insert(pid, (started, args.clone(), name.clone(), path.clone()));
        ProcText { args, name, path }
    }

    /// What a process tree is, by the first rule that holds (matched on argv and paths, over every process of the tree).
    fn describe(inner: &mut Inner, sub: &[Pid], snap: &Snapshot) -> Described {
        let procs: Vec<ProcText> = sub.iter().take(60).map(|p| Self::args_of(inner, *p, snap)).collect();
        describe_procs(&procs)
    }

    /// One round (from MemoryWatch): the sessions' trees, what the cards show, the chats and programs Clean Up would list,
    /// and how much of it would be ticked by itself. `snap` is the round's process snapshot; `want_others` measures the
    /// other apps too.
    pub fn round(&self, snap: Snapshot, want_others: bool) {
        let host = &self.host;
        let ai_set: HashSet<Pid> = host.ai_pids().into_iter().collect();
        let mut inner = self.inner.lock();
        let mut s = Scan::default();
        let mut fp: HashMap<Pid, u64> = HashMap::new();
        // This build's sessions: a pty session's shell is the root (the app's own child); for a screen session an older
        // build left it is the screen daemon, and login(1) between it and the shell runs as root, so the walk goes through
        // the live process table and keeps only the user's processes.
        for r in host.session_roots(&snap.pids) {
            let mut root = Root { name: r.name, pid: r.pid, started: r.started, members: vec![r.pid], bytes: 0, external: false };
            let mut stack: Vec<(Pid, usize)> = vec![(r.pid, 0)];
            while let Some((p, depth)) = stack.pop() {
                for c in proc::children(p) {
                    if snap.infos.contains_key(&c) {
                        root.members.push(c);
                    }
                    if depth < 16 {
                        stack.push((c, depth + 1));
                    }
                }
            }
            root.bytes = root.members.iter().map(|m| Self::memo(&mut fp, *m)).sum();
            let idx = s.roots.len();
            for m in &root.members {
                s.owner.insert(*m, idx);
            }
            s.roots.push(root);
        }
        runaways::saw_ours(s.owner.keys().copied(), &snap);
        let owned = s.roots.len();
        // An AI that runs outside (iTerm2): its own tree, for its card.
        let mut externals: Vec<Pid> = ai_set.iter().copied().filter(|p| !s.owner.contains_key(p) && snap.infos.contains_key(p)).collect();
        externals.sort_unstable();
        for pid in externals {
            let members = Self::subtree(&snap, pid);
            let bytes = members.iter().map(|m| Self::memo(&mut fp, *m)).sum();
            s.roots.push(Root { name: String::new(), pid, started: snap.infos.get(&pid).map_or(0, |i| i.started), members, bytes, external: true });
        }
        // Leftovers and runaways: not in any session, listed as programs. Only what is Orbiterm's: a leftover of one of this
        // build's terminals, a runaway that was part of a terminal's session. A service started by launchd (its own session
        // leader), or a job from iTerm2, is another app's.
        let ours = |pid: Pid, left: bool| snap.infos.get(&pid).is_some_and(|i| self.loose_is_ours(pid, i.started, left));
        let left: Vec<Leftover> = host.leftovers().into_iter().filter(|l| ours(l.pid, true)).collect();
        let found: Vec<RunawayItem> = host.runaways().into_iter().filter(|r| ours(r.pid, false)).collect();
        let mut left_set: HashSet<Pid> = HashSet::new();
        let mut loose: Vec<(Pid, Vec<Pid>, u64)> = Vec::new();
        let mut order: Vec<Pid> = left.iter().map(|l| l.pid).collect();
        order.extend(found.iter().map(|f| f.pid));
        for pid in order {
            if !snap.infos.contains_key(&pid) || s.owner.contains_key(&pid) || loose.iter().any(|l| l.0 == pid) {
                continue;
            }
            let sub = Self::subtree(&snap, pid);
            left_set.extend(&sub);
            let bytes = sub.iter().map(|m| Self::memo(&mut fp, *m)).sum();
            loose.push((pid, sub, bytes));
        }
        if want_others {
            let mut groups: HashMap<String, u64> = HashMap::new();
            let mut oth = 0u64;
            for pid in snap.infos.keys() {
                if s.owner.contains_key(pid) || left_set.contains(pid) {
                    continue;
                }
                let Some(b) = proc::footprint(*pid) else { continue };
                oth += b;
                *groups.entry(app_name(*pid)).or_default() += b;
            }
            let mut g: Vec<(String, u64)> = groups.into_iter().collect();
            g.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            g.truncate(3);
            inner.others_top = g;
            inner.others_total = oth;
        }
        inner.orb = s.roots.iter().take(owned).map(|r| r.bytes).sum::<u64>() + loose.iter().map(|l| l.2).sum::<u64>();

        // The programs: what an AI or a shell started that is heavy or listens on a port.
        let own_pids = host.own_pids();
        let mut jobs: Vec<Job> = Vec::new();
        for idx in 0..s.roots.len() {
            let (members, external) = (s.roots[idx].members.clone(), s.roots[idx].external);
            // An AI is any process that is one (the engine names only a launcher, the real binary is its child), never a
            // program's root.
            let ai: Vec<Pid> = members.iter().copied().filter(|m| ai_set.contains(m) || is_ai_process(*m)).collect();
            let mut bases = ai.clone();
            // The session's shell and any interactive shell typed inside it (`bash`, then `npm run dev`): programs are their children.
            if !external {
                bases.extend(members.iter().copied().filter(|m| !ai.contains(m) && is_interactive_shell(*m)));
                if cfg!(windows) && !ai.contains(&s.roots[idx].pid) && !bases.contains(&s.roots[idx].pid) {
                    bases.push(s.roots[idx].pid);
                }
            }
            let mut skip: HashSet<Pid> = bases.iter().copied().collect();
            for a in &ai {
                let mut cur = snap.infos.get(a).map_or(0, |i| i.ppid);
                for _ in 0..12 {
                    if cur <= 1 {
                        break;
                    }
                    skip.insert(cur);
                    cur = snap.infos.get(&cur).map_or(0, |i| i.ppid);
                }
            }
            let mut seen: HashSet<Pid> = HashSet::new();
            for b in bases {
                for c in snap.children.get(&b).cloned().unwrap_or_default() {
                    if skip.contains(&c) || !seen.insert(c) {
                        continue;
                    }
                    let Some(ci) = snap.infos.get(&c) else { continue };
                    let sub = Self::subtree(&snap, c);
                    // Orbiterm itself (`npm start` typed in one of its terminals) is never a program to stop.
                    if sub.iter().any(|p| own_pids.contains(p)) {
                        continue;
                    }
                    let bytes: u64 = sub.iter().map(|m| Self::memo(&mut fp, *m)).sum();
                    let ports = Self::ports_of(&mut inner, &sub, &snap);
                    if bytes >= BIG || !ports.is_empty() {
                        jobs.push(Job { root: idx, base: b, pid: c, started: ci.started, sub, bytes, ports });
                    }
                }
            }
        }

        // What each card shows (the whole session's tree, its heaviest parts) and what the engine reads.
        let mut named: HashMap<usize, Vec<(String, u64)>> = HashMap::new();
        for j in jobs.iter().filter(|j| j.bytes >= BIG) {
            let name = Self::describe(&mut inner, &j.sub, &snap).name;
            named.entry(j.root).or_default().push((name, j.bytes));
        }
        let mut trees: HashMap<Pid, Tree> = HashMap::new();
        for (idx, r) in s.roots.iter().enumerate() {
            for a in r.members.iter().filter(|a| ai_set.contains(a)) {
                let mut parts = named.get(&idx).cloned().unwrap_or_default();
                parts.push((ai_name(*a), Self::memo(&mut fp, *a)));
                parts.sort_by(|x, y| y.1.cmp(&x.1));
                parts.truncate(3);
                trees.insert(*a, Tree { bytes: r.bytes, top: parts });
            }
        }
        host.publish_trees(trees);

        // The chats.
        let now = now_ms();
        let idle_ms = idle_hours() * 3_600_000.0;
        let mut rows: Vec<ChatRow> = Vec::new();
        let found0 = host.chats();
        let mut per_root: HashMap<usize, usize> = HashMap::new();
        for c in &found0 {
            if let Some(idx) = c.brief.pid.and_then(|p| s.owner.get(&p)) {
                *per_root.entry(*idx).or_default() += 1;
            }
        }
        for c in &found0 {
            let b = &c.brief;
            let (Some(pid), true) = (b.pid, b.pid.is_some_and(|p| s.owner.contains_key(&p))) else { continue };
            let idx = s.owner[&pid];
            let Some(info) = snap.infos.get(&pid) else { continue };
            let status = if b.status == "busy" || b.status == "waiting" { b.status.clone() } else { "idle".to_owned() };
            let bytes = if per_root.get(&idx) == Some(&1) {
                s.roots[idx].bytes
            } else {
                Self::subtree(&snap, pid).iter().map(|m| Self::memo(&mut fp, *m)).sum()
            };
            let idle = if status == "idle" { (now - b.status_since.max(c.last_input)).max(0.0) } else { 0.0 };
            // Ending a chat ends its terminal: never one that holds another chat, nor one Orbiterm was started from.
            let blocker = c.blocker.clone().or_else(|| {
                if per_root.get(&idx).is_some_and(|n| *n > 1) {
                    Some(t("cleanupNative.blocker.otherChat"))
                } else {
                    s.roots[idx].members.iter().any(|m| own_pids.contains(m) || runaways::is_orbiterm(*m)).then(|| t("cleanupNative.blocker.orbitermItself"))
                }
            });
            let pre = status == "idle" && idle >= idle_ms && !c.in_front && blocker.is_none();
            let mut kids = named.get(&idx).cloned().unwrap_or_default();
            kids.push((c.ai_name.clone(), Self::memo(&mut fp, pid)));
            kids.sort_by(|x, y| y.1.cmp(&x.1));
            kids.truncate(3);
            let wt = host.worktree_info(&b.cwd);
            let folder_path = wt.as_ref().map_or(b.cwd.clone(), |w| w.main.clone());
            let mut json = ChatJson {
                id: b.id.clone(),
                ai: c.ai_name.clone(),
                ai_key: c.ai.clone(),
                title: c.title.clone(),
                folder: base_of(&folder_path),
                status: status.clone(),
                idle_ms: idle,
                mem: bytes,
                kids,
                pre,
                wt: wt.as_ref().filter(|w| w.linked).map(|w| w.branch.clone()),
                blocker,
            };
            if host.streamer_on() {
                json.title = host.streamer_fake("title", &c.title);
                json.folder = host.streamer_project(&folder_path);
                json.wt = json.wt.map(|w| host.streamer_fake("branch", &w));
            }
            rows.push(ChatRow {
                sid: b.id.clone(),
                pid,
                started: info.started,
                root: idx,
                status,
                bytes,
                pre,
                ai: c.ai.clone(),
                ai_name: c.ai_name.clone(),
                title: c.title.clone(),
                json,
            });
        }
        rows.sort_by(|a, b| {
            let (fa, fb) = (a.status == "idle", b.status == "idle");
            if fa != fb { fb.cmp(&fa) } else { b.bytes.cmp(&a.bytes) }
        });
        let chat_of_pid: HashMap<Pid, &ChatRow> = rows.iter().rev().map(|r| (r.pid, r)).collect();

        // The programs.
        let mut out: Vec<ProgRow> = Vec::new();
        for j in &jobs {
            let root = &s.roots[j.root];
            if root.external {
                continue;
            }
            let d = Self::describe(&mut inner, &j.sub, &snap);
            let owner: Option<&ChatRow> = chat_of_pid.get(&j.base).copied().or_else(|| rows.iter().find(|r| r.root == j.root));
            let id = format!("{}:{}", j.pid, j.started);
            let (pct, recent, quiet_since) = Self::cpu_state(&mut inner, &id, &j.sub, &snap);
            let mut note: Option<String> = None;
            if let Some(o) = owner {
                if o.status == "busy" {
                    note = Some(tp("cleanupNative.note.using", &[("ai", &o.ai_name)]));
                } else if let (Some(ai), Some(ci)) = (snap.infos.get(&o.pid), snap.infos.get(&j.pid))
                    && (ci.started as f64 - ai.started as f64).abs() < 10_000_000.0 && j.bytes >= BIG {
                        note = Some(tp("cleanupNative.note.mayNeed", &[("ai", &o.ai_name)]));
                    }
            }
            let quiet = (now - quiet_since).max(0.0);
            let watching = d.kind == "test" && d.watching;
            let pre = watching && quiet >= 3_600_000.0 && owner.is_none_or(|o| o.status != "busy") && note.is_none();
            let cwd = proc::cwd(j.pid).or_else(|| proc::cwd(root.pid)).map_or_else(|| paths::home().to_string_lossy().into_owned(), |p| p.to_string_lossy().into_owned());
            let folder = if host.streamer_on() {
                host.streamer_project(&cwd)
            } else {
                base_of(&host.worktree_info(&cwd).map_or(cwd.clone(), |w| w.main))
            };
            let json = ProgJson {
                id: id.clone(),
                kind: Some(d.kind.clone()),
                name: Some(d.name.clone()),
                mem: j.bytes,
                pre,
                cpu: pct.round(),
                busy: Some(recent >= 10.0),
                quiet_ms: quiet,
                folder: Some(folder),
                chat: owner.map(|o| o.sid.clone()),
                terminal: owner.is_none().then_some(true),
                ports: (!j.ports.is_empty()).then(|| j.ports.clone()),
                note,
                extra: d.compose.then(|| t("cleanupNative.extra.containers")),
                ..Default::default()
            };
            out.push(ProgRow { id, pid: j.pid, started: j.started, bytes: j.bytes, pre, chat: owner.map(|o| o.sid.clone()), json });
        }
        for (pid, sub, bytes) in &loose {
            let Some(info) = snap.infos.get(pid) else { continue };
            let is_left = left.iter().find(|l| l.pid == *pid);
            let item = found.iter().find(|f| f.pid == *pid);
            let id = format!("{pid}:{}", info.started);
            let (pct, _, _) = Self::cpu_state(&mut inner, &id, sub, &snap);
            let home = paths::home().to_string_lossy().into_owned();
            let cwd = match is_left {
                Some(l) => if l.cwd.is_empty() { home } else { l.cwd.clone() },
                None => proc::cwd(*pid).map_or_else(String::new, |p| p.to_string_lossy().into_owned()),
            };
            let mut json = ProgJson {
                id: id.clone(),
                mem: *bytes,
                pre: is_left.is_some(),
                cpu: pct.round(),
                quiet_ms: 0.0,
                terminal: Some(false),
                pid: Some(i64::from(*pid)),
                left: is_left.map(|l| format!("left:{}:{}", l.pid, l.started as i64)),
                ..Default::default()
            };
            
            if let Some(item) = item.filter(|i| i.cpu > 0.0) {
                json.kind = Some("flame".into());
                json.name = Some(proc::name(*pid).unwrap_or_else(|| item.name.clone()));
                json.burn = Some(true);
                json.where_ = Some(burning(item.cpu_time, item.cpu));
                json.folder = Some(t("cleanupNative.folder.noTerminal"));
                if is_left.is_some() || (cfg!(windows) && !cwd.is_empty()) {
                    json.folder = Some(if host.streamer_on() { host.streamer_project(&cwd) } else { base_of(&cwd) });
                }
            } else {
                let d = Self::describe(&mut inner, sub, &snap);
                json.kind = Some(d.kind);
                json.name = Some(d.name);
                json.where_ = Some(t("cleanupNative.where.left"));
                json.folder = Some(if host.streamer_on() { host.streamer_project(&cwd) } else { base_of(&cwd) });
                if d.compose {
                    json.extra = Some(t("cleanupNative.extra.containers"));
                }
            }
            if is_left.is_some() && item.is_some() {
                json.where_ = Some(t("cleanupNative.where.left"));
            }
            let ports = Self::ports_of(&mut inner, sub, &snap);
            if !ports.is_empty() {
                json.ports = Some(ports);
            }
            out.push(ProgRow { id, pid: *pid, started: info.started, bytes: *bytes, pre: is_left.is_some(), chat: None, json });
        }
        out.sort_by(|a, b| {
            let (la, lb) = (a.json.where_.is_some(), b.json.where_.is_some());
            if la != lb { lb.cmp(&la) } else { b.bytes.cmp(&a.bytes) }
        });
        if inner.view_open {
            for p in &out {
                inner.seen_progs.insert(p.id.clone(), p.clone());
            }
        }
        let pre_chats: HashSet<&str> = rows.iter().filter(|r| r.pre).map(|r| r.sid.as_str()).collect();
        inner.reclaimable = rows.iter().filter(|r| r.pre).map(|r| r.bytes).sum::<u64>()
            + out.iter().filter(|p| p.pre && !p.chat.as_deref().is_some_and(|c| pre_chats.contains(c))).map(|p| p.bytes).sum::<u64>();
        // What a round no longer sees isn't remembered.
        let mut live: HashSet<String> = out.iter().map(|p| p.id.clone()).collect();
        live.extend(jobs.iter().map(|j| format!("{}:{}", j.pid, j.started)));
        inner.cpu_seen.retain(|k, _| live.contains(k));
        let same = |cache_started: u64, pid: &Pid| snap.infos.get(pid).is_some_and(|i| i.started == cache_started);
        if inner.port_cache.len() > 300 {
            inner.port_cache.retain(|k, v| same(v.0, k));
        }
        if inner.arg_cache.len() > 600 {
            inner.arg_cache.retain(|k, v| same(v.0, k));
        }
        inner.chats = rows;
        inner.progs = out;
        s.snap = snap;
        inner.scan = s;
    }

    /// Whether a leftover or runaway came out of one of this app's terminals. On the Mac a leftover says so itself, and a
    /// runaway was part of a terminal's session (its own session leader isn't it: a service of launchd's is another app's);
    /// Runaways already left out another Orbiterm's. Windows has neither: only what a round saw in a terminal of ours counts,
    /// and never an AI.
    fn loose_is_ours(&self, pid: Pid, started: u64, left: bool) -> bool {
        #[cfg(unix)]
        {
            let _ = started;
            // SAFETY: getsid only reads the process table.
            let sid = unsafe { libc::getsid(pid) };
            if left { self.host.own_leftover(pid) } else { sid > 1 && sid != pid }
        }
        #[cfg(not(unix))]
        {
            let _ = left;
            runaways::was_ours(pid, started) && !is_ai_process(pid)
        }
    }

    /// Whether ending the tree under `pid` would end what Clean Up never does: Orbiterm itself (or the installed one beside
    /// it), a session's own shell or daemon; on Windows also a process of the system's or an AI.
    fn tree_refused(&self, pid: Pid) -> bool {
        let (own, daemons) = (self.host.own_pids(), self.host.daemons());
        let refused = |p: Pid| own.contains(&p) || daemons.contains(&p) || runaways::is_orbiterm(p) || windows_refused(p) || (cfg!(windows) && is_ai_process(p));
        refused(pid) || proc::descendants(pid, 30).into_iter().any(refused)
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
        let Some(json) = self.list_json() else { return };
        {
            let mut inner = self.inner.lock();
            if !force && json == inner.last_json {
                return;
            }
            inner.last_json = json.clone();
        }
        self.host.push("cleanup", json);
    }

    /// The list the page shows: memory, chats, programs, worktrees.
    pub fn list_json(&self) -> Option<String> {
        let mem = self.host.memory();
        let mut inner = self.inner.lock();
        let (orb, oth) = (inner.orb, inner.others_total);
        let f = if orb + oth == 0 { 1.0 } else { (mem.appc as f64 / (orb + oth) as f64).min(1.0) };
        let sys = mem.used as f64 - (orb + oth) as f64 * f;
        let mem_j = MemJson {
            ram: mem.ram,
            swap: mem.swap,
            level: mem.level,
            pressure: mem.pressure.clone(),
            appc: mem.appc,
            used: mem.used,
            free: mem.free,
            orb,
            oth,
            sys: sys.max(0.0),
            others: inner.others_top.clone(),
            wired: mem.wired,
        };
        let (wts, measuring) = self.worktree_rows(&mut inner);
        let all = ListJson {
            mem: mem_j,
            chats: inner.chats.iter().map(|c| &c.json).collect(),
            programs: inner.progs.iter().map(|p| &p.json).collect(),
            worktrees: wts,
            measuring,
            reclaim: inner.reclaimable,
            running: self.running(),
        };
        serde_json::to_string(&all).ok()
    }

    // MARK: worktrees (spec 3.6)

    /// Looks at the worktrees of the chats' repos on a thread of its own: the list, each one's size and last change, and
    /// what is known of its work. Pushes the list as it learns.
    pub fn refresh_worktrees(self: &Arc<Self>) {
        let (sizes, proofs) = {
            let mut inner = self.inner.lock();
            if inner.wt_busy {
                return;
            }
            inner.wt_busy = true;
            inner.wt_asked = true;
            (inner.wt_size.clone(), inner.wt_proof.iter().map(|(k, v)| (k.clone(), (v.0.key.clone(), v.1))).collect::<HashMap<_, _>>())
        };
        let me = Arc::clone(self);
        let spawned = std::thread::Builder::new().name("cleanup-worktrees".into()).spawn(move || {
            let host = &me.host;
            let mut mains: Vec<String> = Vec::new();
            for f in host.worktree_folders() {
                if let Some(i) = host.worktree_info(&f)
                    && !mains.contains(&i.main) {
                        mains.push(i.main);
                    }
            }
            mains.sort();
            let mut list: Vec<Wt> = Vec::new();
            for main in &mains {
                let real_main = host.real_path(main);
                for e in host.worktree_list(main) {
                    if host.real_path(&e.path) == real_main {
                        continue;
                    }
                    let branch = e.branch.clone().or_else(|| host.worktree_info(&e.path).map(|i| i.branch)).unwrap_or_default();
                    let gone = !Path::new(&e.path).exists();
                    list.push(Wt { top: e.path, main: main.clone(), branch, locked: e.locked, prunable: e.prunable || gone });
                }
            }
            let tops: Vec<(String, bool)> = list.iter().map(|w| (w.top.clone(), w.prunable)).collect();
            me.inner.lock().wt_list = list;
            me.push_list(false);
            for (top, prunable) in tops.into_iter().filter(|(_, p)| !*p) {
                let _ = prunable;
                let key = newest_top_level(&top);
                let mut size = sizes.get(&top).filter(|s| s.0 == key).map(|s| s.1);
                if size.is_none() {
                    size = Some(folder_size(&top));
                }
                let last = host.worktree_last_change(&top);
                {
                    let mut inner = me.inner.lock();
                    inner.wt_size.insert(top.clone(), (key, size.unwrap_or(0)));
                    inner.wt_last.insert(top.clone(), last);
                }
                me.push_list(false);
                let nowd = now_ms() / 1000.0;
                if let Some((pk, at)) = proofs.get(&top)
                    && nowd - at < 600.0 && host.worktree_proof_key(&top) == *pk {
                        continue;
                    }
                let proof = host.worktree_proof(&top);
                me.inner.lock().wt_proof.insert(top.clone(), (proof, now_ms() / 1000.0));
                me.push_list(false);
            }
            me.inner.lock().wt_busy = false;
            me.push_list(false);
        });
        if let Err(e) = spawned {
            tracing::warn!("cleanup: cannot start the worktree look: {e}");
            self.inner.lock().wt_busy = false;
        }
    }

    /// What holds a worktree: the chats of this build's sessions that run in it, or the one thing that blocks it (a
    /// terminal, a program, an AI in another app). Looked at from the processes' working folders.
    fn owners_of(&self, top: &str, cwds: &[(Pid, String)], scan: &Scan, chat_sids: &HashMap<usize, Vec<String>>) -> Owners {
        let host = &self.host;
        let tr = host.real_path(top);
        let inside = |p: &str| p == tr || p.strip_prefix(&tr).is_some_and(|r| r.starts_with('/') || r.starts_with('\\'));
        let mut o = Owners::default();
        let briefs = host.live_briefs();
        let by_pid: HashMap<Pid, &ChatBrief> = briefs.iter().rev().filter_map(|b| b.pid.map(|p| (p, b))).collect();
        let me = std::process::id() as Pid;
        for (pid, cwd) in cwds {
            if !inside(cwd) || *pid == me {
                continue;
            }
            if let Some(idx) = scan.owner.get(pid) {
                match chat_sids.get(idx).filter(|s| !s.is_empty()) {
                    Some(sids) => {
                        for s in sids {
                            if !o.chats.contains(s) {
                                o.chats.push(s.clone());
                            }
                        }
                    }
                    None => {
                        if o.blocker.is_none() {
                            o.blocker = Some(t("cleanupNative.blocker.terminal"));
                        }
                    }
                }
            } else if let Some(b) = by_pid.get(pid) {
                if o.blocker.is_none() {
                    o.blocker = Some(tp("cleanupNative.blocker.ai", &[("name", &b.display_name)]));
                }
            } else if o.blocker.is_none() {
                let name = proc::name(*pid).unwrap_or_else(|| t("cleanupNative.name.aProgram"));
                o.blocker = Some(tp("cleanupNative.blocker.program", &[("name", &name)]));
            }
        }
        // A live AI whose own folder is in it holds it too, wherever its process was started from (`codex --cd <worktree>`).
        for b in briefs.iter().filter(|b| !b.cwd.is_empty()) {
            if !inside(&host.real_path(&b.cwd)) {
                continue;
            }
            if let Some(sids) = b.pid.and_then(|p| scan.owner.get(&p)).and_then(|idx| chat_sids.get(idx)).filter(|s| !s.is_empty()) {
                for s in sids {
                    if !o.chats.contains(s) {
                        o.chats.push(s.clone());
                    }
                }
            } else if o.blocker.is_none() {
                o.blocker = Some(tp("cleanupNative.blocker.ai", &[("name", &b.display_name)]));
            }
        }
        o
    }

    /// The name a worktree shows by: its branch, else its folder's name (a detached HEAD has no branch); made up in streamer mode.
    fn branch_name(&self, w: &Wt) -> String {
        let real = if w.branch.is_empty() { base_of(&w.top) } else { w.branch.clone() };
        if self.host.streamer_on() { self.host.streamer_fake("branch", &real) } else { real }
    }

    /// Every process of the user and its working folder; the round's table, looked at again after 15 s (`fresh`: now, with
    /// a scan of its own).
    fn process_cwds(&self, inner: &mut Inner, fresh: bool) -> (Vec<(Pid, String)>, Option<Scan>) {
        if fresh {
            let snap = proc::snapshot();
            let mut s = Scan::default();
            for r in self.host.session_roots(&snap.pids) {
                let mut root = Root { name: r.name, pid: r.pid, started: r.started, members: vec![r.pid], bytes: 0, external: false };
                let mut stack = vec![r.pid];
                while let Some(p) = stack.pop() {
                    for c in proc::children(p) {
                        if snap.infos.contains_key(&c) {
                            root.members.push(c);
                        }
                        stack.push(c);
                    }
                }
                for m in &root.members {
                    s.owner.insert(*m, s.roots.len());
                }
                s.roots.push(root);
            }
            let list = snap.infos.keys().filter_map(|p| proc::cwd(*p).map(|c| (*p, c.to_string_lossy().into_owned()))).collect();
            s.snap = snap;
            return (list, Some(s));
        }
        let now = now_ms() / 1000.0;
        if now - inner.cwd_cache.0 > 15.0 {
            let list = inner.scan.snap.infos.keys().filter_map(|p| proc::cwd(*p).map(|c| (*p, c.to_string_lossy().into_owned()))).collect();
            inner.cwd_cache = (now, list);
        }
        (inner.cwd_cache.1.clone(), None)
    }

    fn worktree_rows(&self, inner: &mut Inner) -> (Vec<WtJson>, bool) {
        if !(inner.view_open || inner.wt_asked) {
            return (Vec::new(), false);
        }
        let mut sids_by_root: HashMap<usize, Vec<String>> = HashMap::new();
        for c in &inner.chats {
            sids_by_root.entry(c.root).or_default().push(c.sid.clone());
        }
        let (cwds, _) = self.process_cwds(inner, false);
        let mut rows: Vec<WtJson> = Vec::new();
        let mut measuring = inner.wt_list.is_empty() && inner.wt_busy;
        let streamer = self.host.streamer_on();
        for w in &inner.wt_list {
            let repo = if streamer { self.host.streamer_project(&w.main) } else { base_of(&w.main) };
            let mut j = WtJson { id: w.top.clone(), branch: self.branch_name(w), repo, ..Default::default() };
            if let Some(l) = inner.wt_last.get(&w.top).filter(|l| **l > 0.0) {
                j.last_ms = Some(now_ms() - l);
            }
            if let Some(s) = inner.wt_size.get(&w.top) {
                j.size = Some(s.1);
            } else if !w.prunable {
                measuring = true;
            }
            if w.locked {
                j.state = "locked".into();
                j.st = Some(t("cleanupNative.wt.locked"));
                rows.push(j);
                continue;
            }
            if w.prunable {
                j.state = "gone".into();
                j.st = Some(t("cleanupNative.wt.gone"));
                j.pre = Some(true);
                rows.push(j);
                continue;
            }
            let o = self.owners_of(&w.top, &cwds, &inner.scan, &sids_by_root);
            if let Some(b) = o.blocker {
                j.state = "use".into();
                j.detail = Some(b);
                j.users = Some(Vec::new());
                rows.push(j);
                continue;
            }
            if !o.chats.is_empty() {
                j.users = Some(o.chats.clone());
            }
            let Some((p, _)) = inner.wt_proof.get(&w.top) else {
                j.state = "checking".into();
                j.st = Some(t("cleanupNative.wt.checking"));
                rows.push(j);
                continue;
            };
            if p.unknown {
                j.state = "unknown".into();
                j.st = Some(p.text.clone());
            } else if !o.chats.is_empty() {
                j.state = "use".into();
                j.st = Some(p.text.clone());
                j.done = Some(p.done);
                if !p.done {
                    j.warn = Some(WtWarn { files: p.files, commits: p.commits });
                }
            } else if p.done {
                j.state = "done".into();
                j.st = Some(p.text.clone());
                j.pre = Some(true);
            } else {
                j.state = "work".into();
                j.st = Some(p.text.clone());
                j.files = Some(p.files);
                j.commits = Some(p.commits);
            }
            if !o.chats.is_empty() && p.done {
                j.pre = Some(true);
            }
            rows.push(j);
        }
        let order = |s: &str| match s {
            "done" | "gone" => 0,
            "use" | "work" => 1,
            "locked" => 3,
            _ => 2,
        };
        rows.sort_by(|a, b| order(&a.state).cmp(&order(&b.state)).then_with(|| b.size.unwrap_or(0).cmp(&a.size.unwrap_or(0))));
        (rows, measuring)
    }

    // MARK: running (spec 9): programs, then chats, then worktrees

    /// Stop After This One: what runs finishes, what comes next doesn't start.
    pub fn halt(&self) {
        self.halted.store(true, Ordering::SeqCst);
    }

    /// The app quits while it cleans: what runs finishes, nothing more starts.
    pub fn quit(&self) {
        if !self.running() {
            return;
        }
        self.quitting.store(true, Ordering::SeqCst);
        self.halted.store(true, Ordering::SeqCst);
        logs(&["aborted: app quit"]);
    }

    fn step(&self, id: &str, kind: &str, state: &str, text: &str, freed: u64, trashed: u64) {
        if let Ok(json) = serde_json::to_string(&StepJson { id, kind, state, text, freed, trashed }) {
            self.host.push("cleanupStep", json);
        }
    }

    /// The footprint of a process and everything under it, now.
    fn tree_bytes(root: Pid) -> u64 {
        let mut total = 0;
        let mut stack = vec![root];
        let mut n = 0;
        while let Some(p) = stack.pop() {
            if n >= 600 {
                break;
            }
            n += 1;
            total += proc::footprint(p).unwrap_or(0);
            stack.extend(proc::children(p));
        }
        total
    }

    /// Whether the process is one of Orbiterm's to end: it runs under one of this build's sessions, or it is a leftover or
    /// runaway Runaways found. Anything else is refused, whatever the page said.
    fn is_ours(&self, inner: &Inner, pid: Pid, started: u64) -> bool {
        let Some(info) = proc::info(pid).filter(|i| i.mine && i.started == started) else { return false };
        let _: &Info = &info;
        if windows_refused(pid) || self.host.own_pids().contains(&pid) {
            return false;
        }
        // Never a session's own root (a pty's shell, a screen daemon), shell or AI: those are chats, ended as chats.
        let daemons = self.host.daemons();
        let ai_pids: HashSet<Pid> = self.host.ai_pids().into_iter().collect();
        if daemons.contains(&pid) || ai_pids.contains(&pid) || is_ai_process(pid) {
            return false;
        }
        // A runaway or a closed terminal's leftover is ended as one, whatever it is (a script runner too).
        // On Windows a shell that waits for the user never is.
        if !(cfg!(windows) && is_interactive_shell(pid))
            && (self.host.leftovers().iter().any(|l| l.pid == pid) && self.loose_is_ours(pid, started, true)
                || self.host.runaways().iter().any(|r| r.pid == pid) && self.loose_is_ours(pid, started, false))
        {
            return true;
        }
        // The session's own shell (the one under the daemon, `zsh -ilc "...; exec zsh -il"`), a shell typed inside it, and
        // anything the AI runs under: those are the chat's.
        if let Some(idx) = inner.scan.owner.get(&pid)
            && inner.scan.roots[*idx].members.iter().find(|m| is_shell_name(&proc::name(**m).unwrap_or_default())) == Some(&pid) {
                return false;
            }
        if is_interactive_shell(pid) {
            return false;
        }
        let mut ais = ai_pids;
        if let Some(idx) = inner.scan.owner.get(&pid) {
            for m in &inner.scan.roots[*idx].members {
                if is_ai_process(*m) {
                    ais.insert(*m);
                }
            }
        }
        for a in ais {
            let mut up = proc::parent(a).unwrap_or(0);
            for _ in 0..14 {
                if up <= 1 {
                    break;
                }
                if up == pid {
                    return false;
                }
                up = proc::parent(up).unwrap_or(0);
            }
        }
        let mut cur = pid;
        for _ in 0..20 {
            if daemons.contains(&cur) {
                return true;
            }
            match proc::parent(cur) {
                Some(parent) if parent > 1 => cur = parent,
                _ => return false,
            }
        }
        false
    }

    /// The chat is over: its AI is gone, and what is left of its session is nothing but its shell (a pane's chat leaves the shell).
    fn chat_gone(row: &ChatRow, root: Pid, root_started: u64) -> bool {
        if proc::info(row.pid).is_some_and(|i| i.started == row.started) {
            return false;
        }
        if proc::info(root).is_none_or(|r| r.started != root_started) {
            return true;
        }
        let mut left = 0;
        let mut stack = vec![root];
        while let Some(p) = stack.pop() {
            for c in proc::children(p) {
                stack.push(c);
                if let Some(n) = proc::name(c)
                    && !is_shell_name(&n) && proc::info(c).is_some_and(|i| i.mine) {
                        left += 1;
                    }
            }
        }
        left == 0
    }

    /// Ends what the user ticked in the summary: programs together, then chats together, then worktrees one by one. Blocks
    /// until it is done (about 15 s at most for the chats): call it from a thread of its own. Returns when nothing runs.
    pub fn run(self: &Arc<Self>, items: &[RunItem]) -> Result<()> {
        let ids = |kind: &str| -> Vec<String> { items.iter().filter(|i| i.kind == kind).map(|i| i.id.clone()).collect() };
        let (pids, sids, tops) = (ids("program"), ids("chat"), ids("worktree"));
        if pids.len() + sids.len() + tops.len() == 0 {
            return Ok(());
        }
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        self.halted.store(false, Ordering::SeqCst);
        let mem = self.host.memory();
        logs(&[
            "run",
            &format!("{} items", pids.len() + sids.len() + tops.len()),
            &format!("ticked: {} chats, {} programs, {} worktrees", sids.len(), pids.len(), tops.len()),
            &format!("pressure={} swap={}", mem.pressure, gib(mem.swap)),
        ]);
        let (mut ok, mut bad, mut freed, mut trashed) = (0i64, 0i64, 0u64, 0u64);
        // A: programs, all together.
        let names: HashMap<String, String> = {
            let inner = self.inner.lock();
            inner.seen_progs.values().chain(inner.progs.iter()).map(|p| (p.id.clone(), p.json.name.clone().unwrap_or_default())).collect()
        };
        let mut work: Vec<(String, Pid, u64)> = Vec::new();
        for id in &pids {
            let f: Vec<&str> = id.split(':').collect();
            let (Some(pid), Some(started)) = (f.first().and_then(|p| p.parse::<Pid>().ok()), f.get(1).and_then(|s| s.parse::<u64>().ok())) else { continue };
            if f.len() != 2 {
                continue;
            }
            if proc::info(pid).is_none_or(|i| i.started != started) {
                self.step(id, "program", "gone", "", 0, 0);
                logs(&["stop", "program", &format!("pid={pid}"), "already gone"]);
                continue;
            }
            let known = {
                let inner = self.inner.lock();
                (inner.progs.iter().any(|p| p.id == *id) || inner.seen_progs.contains_key(id)) && self.is_ours(&inner, pid, started)
            };
            if !known {
                self.step(id, "program", "skip", "", 0, 0);
                logs(&["stop", "program", &format!("pid={pid}"), "refused", "not one of Orbiterm's"]);
                continue;
            }
            if self.tree_refused(pid) {
                self.step(id, "program", "skip", "", 0, 0);
                logs(&["stop", "program", &format!("pid={pid}"), "refused", "its tree holds what Orbiterm never stops"]);
                continue;
            }
            self.step(id, "program", "now", "", 0, 0);
            work.push((id.clone(), pid, started));
        }
        let results: Vec<(String, Pid, u64, Ended, u64)> = std::thread::scope(|sc| {
            let handles: Vec<_> = work
                .iter()
                .map(|(id, pid, started)| {
                    let (id, pid, started) = (id.clone(), *pid, *started);
                    sc.spawn(move || {
                        let bytes = Self::tree_bytes(pid);
                        let r = proc::end_tree(pid, started, Duration::from_secs(5));
                        (id, pid, started, r, bytes)
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (id, pid, started, r, bytes) in results {
            let name = names.get(&id).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| t("cleanupNative.name.program"));
            match r {
                Ended::Stopped => {
                    ok += 1;
                    freed += bytes;
                    self.step(&id, "program", "done", "", bytes, 0);
                    logs(&["stop", "program", &format!("\"{name}\""), &format!("pid={pid} started={}", stamp_us(started)), "ok", &format!("freed={}", gib(bytes))]);
                }
                Ended::Gone => {
                    self.step(&id, "program", "gone", "", 0, 0);
                    logs(&["stop", "program", &format!("\"{name}\""), &format!("pid={pid}"), "already gone"]);
                }
                Ended::Failed => {
                    bad += 1;
                    self.step(&id, "program", "bad", &tp("cleanupNative.step.stopFail", &[("name", &name)]), 0, 0);
                    logs(&["stop", "program", &format!("\"{name}\""), &format!("pid={pid} started={}", stamp_us(started)), "fail", "still running"]);
                }
            }
        }
        // B: chats, all together (a fresh look first: still there, still idle).
        struct Ending {
            row: ChatRow,
            bytes: u64,
            root: Pid,
            root_started: u64,
        }
        let mut ending: Vec<Ending> = Vec::new();
        // Each with its terminal's root, read together: a round in between numbers the roots anew.
        let current: Vec<(ChatRow, Pid, u64)> = {
            let inner = self.inner.lock();
            inner.chats.iter().filter_map(|c| inner.scan.roots.get(c.root).map(|r| (c.clone(), r.pid, r.started))).collect()
        };
        for sid in &sids {
            let Some((row, root_pid, root_started)) = current.iter().find(|c| c.0.sid == *sid) else {
                self.step(sid, "chat", "gone", "", 0, 0);
                continue;
            };
            let (root_pid, root_started) = (*root_pid, *root_started);
            if self.halted.load(Ordering::SeqCst) || self.quitting.load(Ordering::SeqCst) {
                self.step(sid, "chat", "skip", "", 0, 0);
                continue;
            }
            let idle_now = self.host.brief(sid).is_some_and(|b| b.status == "idle" && b.pid == Some(row.pid));
            if !idle_now {
                self.step(sid, "chat", "skip", &tp("cleanupNative.step.startedWorking", &[("title", &row.json.title)]), 0, 0);
                logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "skipped", "not idle any more"]);
                continue;
            }
            if let Some(bl) = &row.json.blocker {
                self.step(sid, "chat", "skip", &tp("cleanupNative.step.leftAlone", &[("title", &row.json.title), ("why", &lower(bl))]), 0, 0);
                logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "skipped", "would end more than listed"]);
                continue;
            }
            // Orbiterm itself in that terminal (started from its shell since the list was made): ending it would end the app.
            if runaways::holds_orbiterm(root_pid) || self.host.own_pids().contains(&root_pid) {
                let why = lower(&t("cleanupNative.blocker.orbitermItself"));
                self.step(sid, "chat", "skip", &tp("cleanupNative.step.leftAlone", &[("title", &row.json.title), ("why", &why)]), 0, 0);
                logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "refused", "Orbiterm itself runs in its terminal"]);
                continue;
            }
            // Another chat in the same terminal, started since the list was made (not one this chat's AI runs itself).
            let (all, its) = (proc::descendants(root_pid, 30), proc::descendants(row.pid, 30));
            if self.host.live_briefs().iter().filter(|b| b.id != *sid).filter_map(|b| b.pid).any(|p| p != row.pid && all.contains(&p) && !its.contains(&p)) {
                let why = lower(&t("cleanupNative.blocker.otherChat"));
                self.step(sid, "chat", "skip", &tp("cleanupNative.step.leftAlone", &[("title", &row.json.title), ("why", &why)]), 0, 0);
                logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "skipped", "would end more than listed"]);
                continue;
            }
            let bytes = Self::tree_bytes(root_pid);
            self.step(sid, "chat", "now", "", 0, 0);
            match self.host.end_chat(sid) {
                EndChat::Ended => ending.push(Ending { row: row.clone(), bytes, root: root_pid, root_started }),
                EndChat::EnvUnsaved => {
                    let why = t("cleanupNative.blocker.envUnsaved");
                    self.step(sid, "chat", "skip", &tp("cleanupNative.step.leftAlone", &[("title", &row.json.title), ("why", &why)]), 0, 0);
                    logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "skipped", "env changes not saved"]);
                }
                EndChat::NoWindow => {
                    bad += 1;
                    self.step(sid, "chat", "bad", &tp("cleanupNative.step.stopFail", &[("name", &row.ai_name)]), 0, 0);
                    logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "fail", "no window to end it"]);
                }
            }
        }
        let mut pending = ending;
        let deadline = Instant::now() + Duration::from_secs(8);
        while !pending.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(250));
            pending.retain(|p| {
                if !Self::chat_gone(&p.row, p.root, p.root_started) {
                    return true;
                }
                ok += 1;
                freed += p.bytes;
                self.step(&p.row.sid, "chat", "done", "", p.bytes, 0);
                logs(&["end", "chat", &p.row.ai, &format!("\"{}\"", p.row.title), &format!("sid={}", p.row.sid), &format!("pid={}", p.row.pid), "ok", &format!("freed={}", gib(p.bytes))]);
                false
            });
        }
        for p in &pending {
            bad += 1;
            self.step(&p.row.sid, "chat", "bad", &tp("cleanupNative.step.stopFail", &[("name", &p.row.ai_name)]), 0, 0);
            logs(&["end", "chat", &p.row.ai, &format!("\"{}\"", p.row.title), &format!("sid={}", p.row.sid), &format!("pid={}", p.row.pid), "fail", "still running after 8s"]);
        }
        // C: worktrees, one by one (git's locks), each looked at again right before.
        for top in &tops {
            if self.halted.load(Ordering::SeqCst) || self.quitting.load(Ordering::SeqCst) {
                self.step(top, "worktree", "skip", "", 0, 0);
                continue;
            }
            let found = {
                let inner = self.inner.lock();
                inner.wt_list.iter().find(|w| w.top == *top).map(|w| (w.main.clone(), w.branch.clone(), w.locked, w.prunable, self.branch_name(w)))
            };
            let Some((main, branch, locked, prunable, shown)) = found else {
                self.step(top, "worktree", "gone", "", 0, 0);
                continue;
            };
            // Only one the page could have ticked: git doesn't hold it, and what is in it is known (or its folder is gone).
            let unknown = self.inner.lock().wt_proof.get(top).is_none_or(|p| p.0.unknown);
            if locked || (!prunable && unknown) {
                self.step(top, "worktree", "skip", "", 0, 0);
                logs(&["trash", "worktree", top, "refused", "locked or not checked"]);
                continue;
            }
            let name = if branch.is_empty() { base_of(top) } else { branch.clone() };
            let o = {
                let mut inner = self.inner.lock();
                let (cwds, sc) = self.process_cwds(&mut inner, true);
                let sc = sc.unwrap_or_default();
                let mut sids_by: HashMap<usize, Vec<String>> = HashMap::new();
                for c in &inner.chats {
                    if let Some(idx) = sc.owner.get(&c.pid) {
                        sids_by.entry(*idx).or_default().push(c.sid.clone());
                    }
                }
                self.owners_of(top, &cwds, &sc, &sids_by)
            };
            if !o.chats.is_empty() || o.blocker.is_some() {
                let why = o.blocker.unwrap_or_else(|| t("cleanupNative.blocker.chat"));
                self.step(top, "worktree", "use", &tp("cleanupNative.step.inUse", &[("shown", &shown), ("why", &why)]), 0, 0);
                logs(&["trash", "worktree", &name, top, "skipped", &format!("in use: {why}")]);
                continue;
            }
            self.step(top, "worktree", "now", "", 0, 0);
            let size = self.inner.lock().wt_size.get(top).map_or(0, |s| s.1);
            let r = self.host.worktree_trash(top, &main, &branch);
            let home = paths::home().to_string_lossy().into_owned();
            let shown_top = top.replace(&home, "~");
            if r.ok {
                ok += 1;
                trashed += size;
                self.step(top, "worktree", "done", "", 0, size);
                logs(&["trash", "worktree", &name, &shown_top, &format!("branch={branch}@{} kept", r.sha), "ok", &format!("size={}", gb(size))]);
                self.inner.lock().wt_list.retain(|w| w.top != *top);
            } else {
                bad += 1;
                let title = if r.title.is_empty() { t("cleanupNative.step.couldntMove") } else { r.title.clone() };
                // Git's sentences name the real branch and folder: in streamer mode only the plain verdict is shown.
                let text = if self.host.streamer_on() { t("cleanupNative.step.couldntMove") } else { [title.as_str(), r.text.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ") };
                self.step(top, "worktree", "bad", &text, 0, 0);
                logs(&["trash", "worktree", &name, &shown_top, "fail", &title]);
            }
        }
        logs(&["done", &format!("{ok} ok, {bad} failed"), &format!("freed={}", gib(freed)), &format!("trash={}", gb(trashed))]);
        self.running.store(false, Ordering::SeqCst);
        let done = DoneJson { kind: "done", id: "", state: "done", summary: SummaryJson { ok, failed: bad, freed, trashed } };
        match serde_json::to_string(&done) {
            Ok(json) => self.host.push("cleanupStep", json),
            Err(e) => anyhow::bail!("cleanup summary: {e}"),
        }
        self.host.refresh_memory();
        // What is left of the worktrees (their sizes, their work) is looked at again.
        self.refresh_worktrees();
        Ok(())
    }
}

/// The newest change among a folder's top-level entries (seconds), what tells that its size must be measured again.
fn newest_top_level(top: &str) -> f64 {
    let Ok(rd) = std::fs::read_dir(top) else { return 0.0 };
    rd.flatten()
        .filter_map(|e| e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .fold(0.0, f64::max)
}

/// The size a folder takes on the disk (allocated, as Finder counts), without following links or leaving the disk.
fn folder_size(top: &str) -> u64 {
    #[cfg(unix)]
    fn dev(m: &std::fs::Metadata) -> u64 {
        use std::os::unix::fs::MetadataExt;
        m.dev()
    }
    #[cfg(not(unix))]
    fn dev(_m: &std::fs::Metadata) -> u64 {
        0
    }
    #[cfg(unix)]
    fn allocated(m: &std::fs::Metadata) -> u64 {
        use std::os::unix::fs::MetadataExt;
        m.blocks() * 512
    }
    #[cfg(not(unix))]
    fn allocated(m: &std::fs::Metadata) -> u64 {
        m.len()
    }
    let Ok(root) = std::fs::metadata(top) else { return 0 };
    let root_dev = dev(&root);
    let mut total = 0u64;
    let mut stack = vec![PathBuf::from(top)];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                if dev(&m) == root_dev {
                    stack.push(e.path());
                }
                continue;
            }
            total += allocated(&m);
        }
    }
    total
}
