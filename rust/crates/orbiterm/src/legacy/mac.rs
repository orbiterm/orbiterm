//! What the Swift app left: the snapshot it writes as its last act (`sessions-atl.json`; what a crash leaves is read the same way),
//! the scrollback it kept (`history/`), the panes and names in its settings (`standalonePanes`, `parkedPanes`, `tabNames`), and the
//! terminals a build before 0.27 ran in GNU screen, which go on by themselves. Its sessions are `atl-<uuid>` and their panes
//! `atl-x<t|v|h><8 hex>-<window's uuid>`; here they are `atlr-` with the rest the same.

use super::{Node, Plan, Win, given};
use anyhow::Context;
use orbiterm_base::proc::{self, Pid};
use orbiterm_base::{paths, prefs};
use orbiterm_model::session::{Ai, Entry, OWN_PREFIX, SessionSnapshot};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

const OLD_PREFIX: &str = "atl-";
/// When the snapshot that was brought over last had been written (ms): never the same one twice, but a later one again (someone went
/// back to the old app for a while).
const TAKEN: &str = "legacySnapshotTaken";
/// How long an old app that is quitting is waited for.
const QUITS: Duration = Duration::from_secs(8);

pub fn find(settings: impl Fn() -> anyhow::Result<Map<String, Value>>) -> anyhow::Result<Option<(Plan, Box<dyn FnOnce()>)>> {
    let Some(from) = paths::legacy_data() else { return Ok(None) };
    let file = from.join("sessions-atl.json");
    let fresh = || written(&file).filter(|at| prefs::number(TAKEN) != Some(*at));
    if fresh().is_none() && screens(OLD_PREFIX).is_empty() {
        return Ok(None);
    }
    // Its chats are alive while it runs: a second copy of them would fork the AI conversations.
    let until = Instant::now() + QUITS;
    while old_app_runs() {
        anyhow::ensure!(Instant::now() < until, "it still runs");
        std::thread::sleep(Duration::from_millis(250));
    }
    let at = fresh();
    let old = if at.is_some() { read(&file)? } else { SessionSnapshot::new("update", Vec::new()) };
    let settings = settings().unwrap_or_else(|e| {
        tracing::warn!("cannot read the installed app's tabs: {e:#}");
        Map::new()
    });
    let screens = screens(OLD_PREFIX);
    let plan = convert(with_screens(old, &screens), &settings, &from);
    let over = move || {
        if let Some(at) = at {
            prefs::set(TAKEN, at);
        }
        proc::end_sessions(&screens.into_iter().map(|s| s.1).collect::<Vec<_>>());
    };
    Ok(Some((plan, Box::new(over))))
}

fn written(file: &Path) -> Option<f64> {
    Some(file.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as f64)
}

/// The snapshot, an entry that can't be read left out.
fn read(file: &Path) -> anyhow::Result<SessionSnapshot> {
    let all: Value = serde_json::from_slice(&std::fs::read(file)?).context("its list of open terminals can't be read")?;
    anyhow::ensure!(all["v"] == 1, "its list of open terminals is of another version");
    let entries = all["sessions"].as_array().into_iter().flatten().filter_map(|e| serde_json::from_value(e.clone()).ok()).collect();
    Ok(SessionSnapshot::new(all["reason"].as_str().unwrap_or("running"), entries))
}

/// The installed app runs. A staging build beside it has the same program name and other sessions.
fn old_app_runs() -> bool {
    let staging = b"com.atalaykarahan.atalay-terminal.staging";
    proc::all().into_iter().filter_map(proc::path).any(|p| {
        let Some(contents) = p.strip_suffix("/MacOS/atalay-terminal").filter(|c| c.ends_with("/Contents")) else { return false };
        !std::fs::read(format!("{contents}/Info.plist")).is_ok_and(|plist| plist.windows(staging.len()).any(|w| w == staging))
    })
}

/// The screen daemons of sessions with this prefix: the session's name and the daemon.
pub fn screens(prefix: &str) -> Vec<(String, Pid)> {
    let named = |p: Pid| {
        let args = proc::arguments(p).filter(|_| proc::name(p).as_deref() == Some("screen") && proc::info(p).is_some_and(|i| i.mine))?;
        let name = args.get(args.iter().position(|a| a == "-dmS")? + 1)?;
        name.starts_with(prefix).then(|| (name.clone(), p))
    };
    proc::all().into_iter().filter_map(named).collect()
}

/// The snapshot with what runs in screen (a build that ran its terminals there kept no snapshot).
pub fn with_screens(mut old: SessionSnapshot, screens: &[(String, Pid)]) -> SessionSnapshot {
    const SHELLS: [&str; 7] = ["zsh", "bash", "fish", "sh", "ksh", "tcsh", "csh"];
    for (name, daemon) in screens.iter().filter(|(name, _)| !old.sessions.iter().any(|e| e.name == *name)).collect::<Vec<_>>() {
        let ai = super::ai_under(*daemon);
        // Through login, whose name can't be read.
        let shell = proc::descendants(*daemon, 3).into_iter().find(|p| proc::name(*p).is_some_and(|n| SHELLS.contains(&n.as_str())));
        let cwd = ai.as_ref().and_then(|a| a.cwd.clone()).or_else(|| Some(proc::cwd(shell?)?.to_string_lossy().into_owned())).unwrap_or_else(|| paths::home().to_string_lossy().into_owned());
        let title = cwd.rsplit('/').next().unwrap_or("").to_owned();
        old.sessions.push(Entry { name: name.clone(), cwd, title, ai: ai.map(|a| Ai { tool: a.tool.into(), id: a.id }), account: None });
    }
    old
}

fn renamed(old: &str) -> Option<String> {
    Some(format!("{OWN_PREFIX}{}", old.strip_prefix(OLD_PREFIX)?))
}

/// An extra pane's window session and kind (`x<t|v|h><8 hex>-<id>`).
fn extra(name: &str) -> Option<(String, char)> {
    let (head, id) = name.strip_prefix(OLD_PREFIX)?.split_at_checked(11)?;
    let kind = head.strip_prefix('x')?.chars().next().filter(|k| matches!(k, 't' | 'v' | 'h'))?;
    let ok = !id.is_empty() && head.ends_with('-') && head[2..10].chars().all(|c| c.is_ascii_hexdigit());
    ok.then(|| (format!("{OLD_PREFIX}{id}"), kind))
}

/// The windows: a session with no pane name is one; a `t` pane is a tab of its window, a `v` or `h` pane a split beside the last pane
/// of its first tab (as `adoptPane` does it). A pane opened in a window of its own (`standalonePanes`), a closed one (`parkedPanes`: it
/// opens in a window of its own) and one whose window's session is gone are windows of their own.
pub fn convert(old: SessionSnapshot, settings: &Map<String, Value>, from: &Path) -> Plan {
    let alone: HashSet<&str> = ["standalonePanes", "parkedPanes"].iter().filter_map(|k| settings.get(*k)?.as_array()).flatten().filter_map(Value::as_str).collect();
    let sessions: Vec<(String, Entry)> = old.sessions.into_iter().filter_map(|e| Some((renamed(&e.name)?, e))).collect();
    let known: HashSet<&str> = sessions.iter().map(|(_, e)| e.name.as_str()).collect();
    let mut windows: Vec<(&str, Win)> = Vec::new();
    let mut panes: Vec<(&String, String, char)> = Vec::new();
    for (new, e) in &sessions {
        match extra(&e.name) {
            Some((parent, kind)) if known.contains(parent.as_str()) && !alone.contains(e.name.as_str()) => panes.push((new, parent, kind)),
            _ => windows.push((&e.name, Win::of(new.clone()))),
        }
    }
    for (new, parent, kind) in panes {
        // A pane whose window is itself a pane of one gets its own.
        let Some((_, win)) = windows.iter_mut().find(|(n, _)| *n == parent) else {
            windows.push((new, Win::of(new.clone())));
            continue;
        };
        if kind == 't' {
            win.tabs.push(Node::Leaf(new.clone()));
        } else {
            let last = win.tabs[0].last().to_owned();
            win.tabs[0] = win.tabs[0].insert(&last, new, kind == 'h');
        }
    }
    let windows = windows.into_iter().map(|(_, w)| w).collect();
    let texts = sessions.iter().filter_map(|(new, e)| Some((new.clone(), std::fs::read(from.join("history").join(format!("{}.txt", e.name))).ok()?))).collect();
    let plain = |ai: &Ai| orbiterm_engine::chat_paths::is_session_id(&ai.id);
    let sessions = sessions.into_iter().map(|(name, e)| Entry { name, ai: e.ai.filter(plain), ..e }).collect();
    Plan { reason: old.reason, sessions, windows, names: given(settings, renamed), texts }
}

impl Node {
    fn last(&self) -> &str {
        match self {
            Node::Leaf(n) => n,
            Node::Split { parts, .. } => parts[parts.len() - 1].0.last(),
        }
    }

    /// `id` split off `target`: after it, in a split of `column`s or rows. Only the target's place is halved.
    fn insert(&self, target: &str, id: &str, column: bool) -> Node {
        match self {
            Node::Leaf(n) if n == target => Node::Split { column, parts: vec![(self.clone(), 0.5), (Node::Leaf(id.into()), 0.5)] },
            Node::Leaf(_) => self.clone(),
            Node::Split { column: c, parts } => {
                let mut parts = parts.clone();
                if let Some(i) = parts.iter().position(|(n, _)| *n == Node::Leaf(target.into())).filter(|_| *c == column) {
                    parts[i].1 /= 2.0;
                    let half = parts[i].1;
                    parts.insert(i + 1, (Node::Leaf(id.into()), half));
                } else {
                    parts.iter_mut().for_each(|(n, _)| *n = n.insert(target, id, column));
                }
                Node::Split { column: *c, parts }
            }
        }
    }
}
