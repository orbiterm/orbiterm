//! The note a second AI gets when it starts in a folder where another one works: it could move to a worktree. It never
//! asks, never takes the focus, never blocks; it goes at the first prompt or "Not now" (WorktreeNudge.swift).

use std::collections::{HashMap, HashSet};

use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_model::streamer;
use serde::Serialize;
use serde_json::Value;

use crate::worktrees;

const ENABLED_KEY: &str = "worktreeNudge";
const QUIET_KEY: &str = "worktreeNudgeQuiet";
const DAY_MS: f64 = 86_400_000.0;

pub fn enabled() -> bool {
    prefs::bool(ENABLED_KEY, true)
}

pub fn set_enabled(on: bool) {
    prefs::set(ENABLED_KEY, on);
}

fn quiet_map() -> HashMap<String, f64> {
    prefs::get(QUIET_KEY).and_then(|v| v.as_object().cloned()).map(|o| o.into_iter().filter_map(|(k, v)| v.as_f64().map(|n| (k, n))).collect()).unwrap_or_default()
}

/// "Not now": nothing for this working tree for 24 hours (entries older than 7 days are dropped as it's written).
pub fn quiet(top: &str) {
    let now = now_ms() as f64;
    let mut map = quiet_map();
    map.retain(|_, v| now - *v < 7.0 * DAY_MS);
    map.insert(top.to_string(), now + DAY_MS);
    prefs::set(QUIET_KEY, Value::Object(map.into_iter().map(|(k, v)| (k, Value::from(v))).collect()));
}

pub fn is_quiet(top: &str) -> bool {
    quiet_map().get(top).copied().unwrap_or(0.0) > now_ms() as f64
}

/// A live AI session as the nudge sees it.
#[derive(Debug, Clone)]
pub struct Live {
    pub id: String,
    /// Shown name ("Claude", "Codex", "Antigravity", "Cursor", ...).
    pub name: String,
    pub cwd: String,
    pub pid: Option<i32>,
    /// The process tree under `pid` (the process and all its children).
    pub tree: HashSet<i32>,
    pub ended: bool,
}

/// The AI a session is, as the name sheet starts it: claude, codex, agy or cursor; None for others (not movable).
pub fn ai_of(name: &str, is_ai_entry: bool) -> Option<&'static str> {
    if !is_ai_entry {
        return Some("claude");
    }
    match name {
        "Codex" => Some("codex"),
        "Antigravity" => Some("agy"),
        "Cursor" => Some("cursor"),
        _ => None,
    }
}

/// The other live sessions in the same working tree. One that is a child of another's process tree (Claude's own
/// `codex exec`) is part of that chat, not counted.
pub fn others<'a>(me: &Live, top: &str, live: &'a [Live]) -> Vec<&'a Live> {
    let live: Vec<&Live> = live.iter().filter(|l| !l.ended).collect();
    let found: Vec<&Live> = live.iter().copied().filter(|o| o.id != me.id && !o.cwd.is_empty() && worktrees::info(&o.cwd).is_some_and(|i| i.top == top)).collect();
    found.into_iter().filter(|o| o.pid.is_none_or(|pid| !live.iter().any(|x| x.id != o.id && x.tree.contains(&pid)))).collect()
}

/// What the note offers: this chat, the folder both work in, and who else is working there.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    pub sid: String,
    pub tool: String,
    pub folder: String,
    pub top: String,
    pub dir: String,
    pub ai: String,
    pub others: Vec<String>,
    /// After "Open in a worktree": the strip says the branch's name and offers to close this chat; nothing closes by itself.
    pub opened_in: Option<String>,
}

impl Offer {
    /// The note's two sentences: the first bold, the second after it.
    pub fn line(&self) -> (String, String) {
        if self.others.len() >= 2 {
            return (tp("wtship.nudge.many.main", &[("count", &self.others.len().to_string()), ("folder", &self.folder)]), t("wtship.nudge.many.rest"));
        }
        let who = self.others.first().cloned().unwrap_or_else(|| t("wtship.nudge.anotherAi"));
        let main = if who == self.tool { tp("wtship.nudge.same.main", &[("tool", &self.tool), ("folder", &self.folder)]) } else { tp("wtship.nudge.other.main", &[("who", &who), ("folder", &self.folder)]) };
        (main, t("wtship.nudge.one.rest"))
    }
}

/// The offer for a session and the others in its working tree. `masked`: streamer mode, the folder's made-up name.
pub fn offer(me: &Live, ai: &str, top: &str, rest: &[&Live], masked: bool) -> Offer {
    let folder = if masked { streamer::project(top) } else { crate::fsx::leaf(top) };
    Offer { sid: me.id.clone(), tool: me.name.clone(), folder, top: top.into(), dir: me.cwd.clone(), ai: ai.into(), others: rest.iter().map(|o| o.name.clone()).collect(), opened_in: None }
}
