//! Who opened whom, among all the AIs that run on this computer, wherever they run: for the map's bridges. Beside this app's own
//! helpers, told by the one that knows:
//!  1. a helper of another Orbiterm (a staging app beside the released one): the environment its shell was started with names it;
//!  2. Herdr: its own list of terminals says which one opened which;
//!  3. any other terminal (tmux, a window opened by a script, Herdr from outside of it): the command an AI ran that opens one, and
//!     the AI that came up while it ran (`Launch`, from the engine's reading of the AIs' records).
//!
//! Never a guess: when two could be the opener, there is no link.

use super::agent;
use orbiterm_base::links::Launch;
use orbiterm_base::{paths, proc};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};

/// A live terminal of a Herdr server.
#[derive(Clone)]
struct Terminal {
    address: String,
    parent: Option<String>,
    pid: i32,
}

/// The live ones in Herdr's list; None when it can't be read (caught in the middle of being written).
fn live_terminals(json: &[u8]) -> Option<Vec<Terminal>> {
    let v: Value = serde_json::from_slice(json).ok()?;
    let one = |t: &Value| {
        let text = |k: &str| t.get(k).and_then(Value::as_str).map(str::to_owned);
        let pid = t.get("pid").and_then(Value::as_i64).and_then(|p| i32::try_from(p).ok()).filter(|p| *p > 1)?;
        Some(Terminal { address: text("address")?, parent: text("parent"), pid }).filter(|_| text("state").as_deref() == Some("live"))
    };
    Some(v.get("terminals").and_then(Value::as_object).into_iter().flat_map(|m| m.values()).filter_map(one).collect())
}

/// What a process' environment says, kept by its start: it doesn't change.
#[derive(Clone, Default)]
struct Env {
    started: u64,
    session: Option<String>,
    giver: Option<String>,
}

#[derive(Default)]
struct Seen {
    /// Herdr's lists (`~/.local/state/herdr-core/<session>/terminals.json`), looked for every 15 seconds.
    folders: Option<(Instant, Vec<PathBuf>)>,
    /// Each as last read: read again only when the file changed.
    lists: HashMap<PathBuf, (Option<SystemTime>, u64, Vec<Terminal>)>,
    envs: HashMap<i32, Env>,
}

#[derive(Default)]
pub(super) struct Elsewhere(Mutex<Seen>);

impl Seen {
    fn herdr(&mut self) -> Vec<Vec<Terminal>> {
        if self.folders.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(15)) {
            let root = paths::home().join(".local/state/herdr-core");
            let files = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path().join("terminals.json")).collect();
            self.folders = Some((Instant::now(), files));
        }
        let files = self.folders.as_ref().map(|(_, f)| f.clone()).unwrap_or_default();
        files.into_iter().filter_map(|f| self.list(f)).filter(|l| !l.is_empty()).collect()
    }

    fn list(&mut self, file: PathBuf) -> Option<Vec<Terminal>> {
        let Some(meta) = std::fs::metadata(&file).ok().filter(|m| m.len() < 16 << 20) else {
            self.lists.remove(&file);
            return None;
        };
        let stamp = (meta.modified().ok(), meta.len());
        if let Some((_, _, live)) = self.lists.get(&file).filter(|(at, size, _)| (*at, *size) == stamp) {
            return Some(live.clone());
        }
        let Some(live) = std::fs::read(&file).ok().and_then(|b| live_terminals(&b)) else {
            // The last good one, and again at the next look.
            return self.lists.get(&file).map(|(_, _, live)| live.clone());
        };
        self.lists.insert(file, (stamp.0, stamp.1, live.clone()));
        Some(live)
    }

    fn env(&mut self, pid: i32) -> Env {
        let Some(started) = proc::info(pid).map(|i| i.started) else { return Env::default() };
        if let Some(e) = self.envs.get(&pid).filter(|e| e.started == started) {
            return e.clone();
        }
        let read = |name| proc::environment_variable(pid, name);
        let e = Env { started, session: read("ORBITERM_SESSION"), giver: read("ORBITERM_GIVER") };
        self.envs.insert(pid, e.clone());
        e
    }
}

/// The terminal of `terminals` a process runs in: the one whose program is it or started it.
fn hosting(pid: i32, terminals: &[Terminal]) -> Option<&Terminal> {
    let mut cur = pid;
    for _ in 0..12 {
        if let Some(t) = terminals.iter().find(|t| t.pid == cur) {
            return Some(t);
        }
        cur = proc::parent(cur).filter(|p| *p > 1)?;
    }
    None
}

impl Elsewhere {
    /// The links beside this app's own (`own`): helper → who opened it. `live` is each session's id and pid.
    pub fn links(&self, live: &[(String, i32)], own: &HashMap<String, String>, launches: &[Launch]) -> HashMap<String, String> {
        let mut out = HashMap::new();
        if live.len() < 2 {
            return out;
        }
        let mut seen = self.0.lock();
        let mut in_herdr = HashSet::new();
        for terminals in seen.herdr() {
            let hosts: Vec<(&String, &Terminal)> = live.iter().filter_map(|(id, pid)| Some((id, hosting(*pid, &terminals)?))).collect();
            in_herdr.extend(hosts.iter().map(|(id, _)| (*id).clone()));
            for (id, t) in &hosts {
                let giver = t.parent.as_ref().and_then(|p| hosts.iter().find(|(g, o)| o.address == *p && g != id));
                if let Some((g, _)) = giver {
                    out.insert((*id).clone(), (*g).clone());
                }
            }
        }
        // Another Orbiterm's: not for one in Herdr, whose server passes on the environment it was once started with.
        let named: Vec<(&String, Env)> = live.iter().filter(|(id, _)| !in_herdr.contains(id)).map(|(id, pid)| (id, seen.env(*pid))).collect();
        for (id, env) in named.iter().filter(|(id, _)| !own.contains_key(*id)) {
            let Some(giver) = env.giver.as_ref().filter(|g| Some(*g) != env.session.as_ref()) else { continue };
            let mut of = named.iter().filter(|(g, e)| e.session.as_ref() == Some(giver) && g != id);
            if let (Some((g, _)), None) = (of.next(), of.next()) {
                out.insert((*id).clone(), (*g).clone());
            }
        }
        for (id, pid) in live.iter().filter(|_| !launches.is_empty()) {
            if own.contains_key(id) || out.contains_key(id) {
                continue;
            }
            if let Some(g) = launched(id, *pid, launches).filter(|g| live.iter().any(|(id, _)| id == g) && out.get(g) != Some(id)) {
                out.insert(id.clone(), g);
            }
        }
        seen.envs.retain(|pid, _| live.iter().any(|(_, p)| p == pid));
        out
    }
}

/// By the command that opened it: the one AI that ran one for this kind of AI as it came up.
fn launched(id: &str, pid: i32, launches: &[Launch]) -> Option<String> {
    let started = proc::info(pid)?.started as f64 / 1000.0;
    let tool = agent::running(pid)?.key;
    let fits = |l: &&Launch| l.by != id && l.tools.contains(tool) && started >= l.at - 1_500.0 && started <= l.end.unwrap_or(f64::INFINITY) + 8_000.0;
    let by: HashSet<&String> = launches.iter().filter(fits).map(|l| &l.by).collect();
    let mut by = by.into_iter();
    by.next().filter(|_| by.next().is_none()).cloned()
}

/// The AIs (`agent` keys) a shell command opens in a terminal of its own; empty for any other command. `hc run` may name a
/// template: any AI.
pub fn opened_by(command: &str) -> HashSet<&'static str> {
    use fancy_regex::Regex;
    static OPENS: LazyLock<Regex> = LazyLock::new(|| {
        let here = if cfg!(windows) { r"wt(?:\.exe)?|start" } else { "osascript|open|screen|dtach|abduco" };
        Regex::new(&format!(r"(?:^|[;&|(\s/])(?:(hc)\s+(?:-\S+\s+)*run|tmux|zellij|wezterm|kitty|kitten|alacritty|ghostty|{here})(?=\s)")).expect("opener pattern")
    });
    static NAMES: LazyLock<Regex> = LazyLock::new(|| {
        let names: Vec<String> = agent::ALL.iter().flat_map(|a| std::iter::once(a.binary).chain(a.aliases.iter().copied())).map(|n| fancy_regex::escape(n).into_owned()).collect();
        Regex::new(&format!(r"(?<![\w.\-])({})(?![\w.\-/])", names.join("|"))).expect("names pattern")
    });
    let Ok(Some(m)) = OPENS.captures(command) else { return HashSet::new() };
    let found: HashSet<&'static str> = NAMES.find_iter(command).flatten().filter_map(|n| agent::named(n.as_str())).map(|a| a.key).collect();
    if found.is_empty() && m.get(1).is_some() { agent::ALL.iter().map(|a| a.key).collect() } else { found }
}
