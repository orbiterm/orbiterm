//! What every window and the chats list show about a worktree's next step: the status per folder (kept fresh while shown),
//! the header button's face, the menu, the chip texts, what is being done, and the folders deleted from here in the last
//! 30 days (WorktreeShip.swift, windows/src/worktreeship.js). Nothing here runs by itself: no push, merge or delete
//! happens without a call from a sheet's own button.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use async_channel::{Receiver, Sender};
use orbiterm_base::{now_ms, prefs, streamer, t, tp};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};

use crate::fsx;
use crate::ship::*;
use crate::ship_ops::{self, Failure, Job, MergeOutcome, PrOutcome};
use crate::run::CancelToken;
use crate::worktrees;

const DELETED_KEY: &str = "worktreeDeleted";
const DAY_MS: f64 = 86_400_000.0;

/// The header button's main face: the next step.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ShipFace {
    /// create, merge, prmerge, openpr, delete.
    pub kind: &'static str,
    pub label: String,
    pub tip: String,
    pub enabled: bool,
}

/// One entry of the menu next to the button.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ShipItem {
    pub id: &'static str,
    pub title: String,
    pub enabled: bool,
    pub tip: Option<String>,
    /// A separator goes before it.
    pub after: bool,
    /// The key that does it (⇧⌘P / Ctrl+Shift+P), for create.
    pub key: Option<String>,
}

/// The Create Pull Request shortcut as shipped, for `keys` below (on Windows the user can change it, or have none: "").
pub fn create_keys() -> &'static str {
    if cfg!(windows) { "Ctrl+Shift+P" } else { "\u{21E7}\u{2318}P" }
}

/// A branch as shown: a made-up name in streamer mode.
fn shown(branch: &str, masked: bool) -> String {
    if masked { streamer::fake("branch", branch) } else { branch.to_string() }
}

fn merge_tip_key() -> &'static str {
    if cfg!(windows) { "wtship.tip.merge.win" } else { "wtship.tip.merge.mac" }
}

/// The button's face for a status. `masked` is streamer mode: no real branch in it, so no tooltip.
pub fn face(s: &WorktreeStatus, masked: bool, keys: &str) -> ShipFace {
    let b = s.branch.as_str();
    let base = shown(&s.base, masked);
    let n = s.pr.as_ref().map_or(0, |p| p.number).to_string();
    let f = |kind, label: String, tip: String, enabled| ShipFace { kind, label, tip: if masked { String::new() } else { tip }, enabled };
    match phase(s) {
        Phase::Gone => f("delete", t("wtship.face.delete"), tp("wtship.tip.gone", &[("branch", b)]), true),
        Phase::Merged => f("delete", t("wtship.face.delete"), tp("wtship.tip.merged", &[("branch", b)]), true),
        Phase::Pr => {
            if s.pr.as_ref().is_some_and(|p| p.draft) {
                f("openpr", t("wtship.face.openPr"), tp("wtship.tip.draft", &[("number", &n)]), true)
            } else {
                f("prmerge", t("wtship.face.mergePr"), tp("wtship.tip.mergePr", &[("number", &n)]), true)
            }
        }
        Phase::Work if s.remote.is_none() => f("merge", tp("wtship.face.merge", &[("base", &base)]), tp(merge_tip_key(), &[("branch", b), ("base", &base)]), true),
        Phase::Work => {
            let tip = if keys.is_empty() { tp("wtship.tip.createNoKeys", &[("branch", b), ("base", &base)]) } else { tp("wtship.tip.create", &[("branch", b), ("base", &base), ("keys", keys)]) };
            f("create", t("wtship.face.create"), tip, true)
        }
        Phase::Detached => f("create", t("wtship.face.create"), t("wtship.tip.detached"), false),
        Phase::Nothing => f("create", t("wtship.face.create"), tp("wtship.tip.nothing", &[("branch", b)]), false),
    }
}

/// The menu's entries: none is hidden, the unavailable ones are dimmed.
pub fn items(s: Option<&WorktreeStatus>, deleted: bool, masked: bool, keys: &str) -> Vec<ShipItem> {
    let key = (!keys.is_empty()).then(|| keys.to_string());
    let reveal = t(if cfg!(windows) { "wtship.menu.reveal.win" } else { "wtship.menu.reveal.mac" });
    let it = |id, title: String, enabled| ShipItem { id, title, enabled, tip: None, after: false, key: None };
    let (Some(s), false) = (s, deleted) else {
        let mut c = it("create", t("wtship.menu.create"), false);
        c.key = key;
        let mut ch = it("changes", t("wtship.menu.changes"), false);
        ch.after = true;
        return vec![c, it("merge", tp("wtship.menu.merge", &[("base", "develop")]), false), it("delete", t("wtship.menu.delete"), false), ch, it("reveal", reveal, false)];
    };
    let ph = phase(s);
    let mut out = vec![];
    match (&s.pr, ph) {
        (Some(pr), Phase::Pr) => {
            let n = pr.number.to_string();
            let mut m = it("prmerge", tp("wtship.menu.mergePr", &[("number", &n)]), !pr.draft);
            if pr.draft {
                m.tip = Some(t("wtship.menu.draftTip"));
            }
            out.push(m);
            out.push(it("openpr", tp("wtship.menu.openPr", &[("number", &n)]), true));
        }
        _ => {
            let mut c = it("create", t("wtship.menu.create"), ph == Phase::Work && s.remote.is_some());
            c.key = key;
            if s.remote.is_none() && ph == Phase::Work {
                c.tip = Some(t("gitship.err.noRemote"));
            }
            out.push(c);
        }
    }
    out.push(it("merge", tp("wtship.menu.merge", &[("base", &shown(&s.base, masked))]), matches!(ph, Phase::Work | Phase::Pr)));
    out.push(it("delete", t("wtship.menu.delete"), true));
    let mut ch = it("changes", t("wtship.menu.changes"), !s.gone && ph != Phase::Nothing);
    ch.after = true;
    out.push(ch);
    out.push(it("reveal", reveal, !s.gone));
    out
}

/// The chats list's chip for a worktree: a word, a tip and what a screen reader says.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Chip {
    pub word: String,
    pub tip: String,
    pub label: String,
    pub phase: &'static str,
}

fn checks_tail(s: &WorktreeStatus) -> String {
    let Some(c) = s.pr.as_ref().map(|p| &p.checks) else { return String::new() };
    match c.kind {
        ChecksKind::Run => t("wtship.chip.tip.checksRunning"),
        ChecksKind::Pass => tp("wtship.chip.tip.checksPassed", &[("count", &c.passed.len().to_string())]),
        ChecksKind::Fail => tp("wtship.chip.tip.checksFailed", &[("count", &c.failed.len().max(1).to_string())]),
        _ => String::new(),
    }
}

/// The chip of a worktree whose folder was deleted from here.
pub fn deleted_chip(branch: &str, masked: bool) -> Chip {
    Chip {
        word: t("wtship.chip.deleted"),
        tip: if masked { String::new() } else { t(if cfg!(windows) { "wtship.chip.tip.deleted.win" } else { "wtship.chip.tip.deleted.mac" }) },
        label: if masked { tp("wtship.chip.name", &[("branch", &shown(branch, true))]) } else { tp("wtship.chip.label.deleted", &[("branch", branch)]) },
        phase: "deleted",
    }
}

/// The chip of a worktree. `masked` is streamer mode: nothing real in the tip, nor for a screen reader.
pub fn chip(s: &WorktreeStatus, masked: bool) -> Chip {
    let n = |x: usize| x.to_string();
    let ph = phase(s);
    let number = s.pr.as_ref().map_or(0, |p| p.number).to_string();
    let commits = tp("wtship.chip.commits", &[("count", &n(s.ahead as usize))]);
    let files = tp("wtship.chip.files", &[("count", &n(s.dirty as usize))]);
    let (add, del) = (s.add.to_string(), s.del.to_string());
    let tip = match ph {
        Phase::Gone => tp("wtship.chip.tip.gone", &[("branch", &s.branch)]),
        Phase::Merged => tp("wtship.chip.tip.merged", &[("branch", &s.branch), ("base", &s.base)]),
        Phase::Nothing | Phase::Detached => tp("wtship.chip.tip.nothing", &[("branch", &s.branch), ("base", &s.base)]),
        Phase::Pr => tp("wtship.chip.tip.pr", &[("branch", &s.branch), ("number", &number), ("base", &s.base), ("tail", &checks_tail(s))]),
        Phase::Work => {
            let loose = if s.dirty > 0 { format!(", {}", tp("wtship.chip.loose", &[("files", &tp("wtship.chip.files", &[("count", &n(s.dirty as usize))]))])) } else { String::new() };
            tp("wtship.chip.tip.work", &[("branch", &s.branch), ("commits", &commits), ("loose", &loose), ("add", &add), ("del", &del), ("base", &s.base)])
        }
    };
    let mut label = tp("wtship.chip.label.base", &[("branch", &s.branch)]);
    match ph {
        Phase::Work => label = format!("{label} {}", tp("wtship.chip.label.work", &[("commits", &commits), ("files", &files), ("add", &add), ("del", &del)])),
        Phase::Pr => label = format!("{label} {}", tp("wtship.chip.label.pr", &[("number", &number)])),
        Phase::Merged => label = format!("{label} {}", t("wtship.chip.label.merged")),
        _ => {}
    }
    let word = match (ph, s.pr.as_ref()) {
        (Phase::Gone, _) => t("wtship.chip.folderGone"),
        (Phase::Merged, _) => t("wtship.chip.merged"),
        (Phase::Pr, Some(p)) if p.draft => tp("wtship.chip.draft", &[("number", &number)]),
        (_, Some(p)) if p.state == "CLOSED" => tp("wtship.chip.closed", &[("number", &number)]),
        _ => t("wtship.chip.worktree"),
    };
    if masked {
        return Chip { word, tip: String::new(), label: tp("wtship.chip.name", &[("branch", &shown(&s.branch, true))]), phase: ph.name() };
    }
    Chip { word, tip, label, phase: ph.name() }
}

/// The job a folder is busy with, for every window of it.
#[derive(Debug, Clone, Serialize)]
pub struct Busy {
    pub what: String,
}

/// What the manager tells the screens.
#[derive(Debug, Clone)]
pub enum ShipEvent {
    /// A folder's status changed (None: no longer a worktree).
    Status(String, Option<Box<WorktreeStatus>>),
    /// A folder began or ended a job.
    Busy(String, Option<String>),
    /// Checks of the PR finished (text for the screen reader).
    Announce(String),
    /// A step of a running job began ("commit", "push", "pr", "merge", "trash", "branch", "end").
    Step(String, String),
    /// The folder was deleted from here.
    Deleted(String),
}

#[derive(Default)]
struct Inner {
    status: HashMap<String, WorktreeStatus>,
    busy: HashMap<String, String>,
    git_at: HashMap<String, f64>,
    pr_at: HashMap<String, f64>,
    inflight: HashSet<String>,
    again: HashSet<String>,
    deleted: HashSet<String>,
    /// Folders waiting for a look (and whether their PR is due), and the threads that look.
    waiting: VecDeque<(String, bool)>,
    lookers: usize,
}

/// Folders looked at at once: each look is several git processes, and a list can hold thirty worktrees.
const LOOKERS: usize = 4;

/// The status of every worktree shown, refreshed on demand; jobs on threads.
#[derive(Clone)]
pub struct Ship {
    inner: Arc<Mutex<Inner>>,
    tx: Sender<ShipEvent>,
    jobs: Arc<Mutex<u32>>,
}

impl Ship {
    pub fn new() -> (Ship, Receiver<ShipEvent>) {
        let (tx, rx) = async_channel::unbounded();
        let now = now_ms() as f64;
        let mut map = deleted_map();
        let all = map.len();
        map.retain(|_, v| now - v.get("at").and_then(Value::as_f64).unwrap_or(0.0) < 30.0 * DAY_MS);
        if map.len() != all {
            prefs::set(DELETED_KEY, Value::Object(map.clone()));
        }
        let inner = Inner { deleted: map.keys().cloned().collect(), ..Default::default() };
        (Ship { inner: Arc::new(Mutex::new(inner)), tx, jobs: Arc::new(Mutex::new(0)) }, rx)
    }

    pub fn status(&self, top: &str) -> Option<WorktreeStatus> {
        self.inner.lock().status.get(top).cloned()
    }

    pub fn is_deleted(&self, top: &str) -> bool {
        self.deleted_key(top).is_some()
    }

    /// The folder a deleted one was recorded as. On Windows the chats can write it another way: another case, or through a
    /// junction (the folder is gone, so both are resolved up to the nearest folder that is there).
    fn deleted_key(&self, top: &str) -> Option<String> {
        let keys: Vec<String> = {
            let g = self.inner.lock();
            if g.deleted.contains(top) {
                return Some(top.to_string());
            }
            if !cfg!(windows) || g.deleted.is_empty() {
                return None;
            }
            g.deleted.iter().cloned().collect()
        };
        if let Some(k) = keys.iter().find(|k| same(k, top)) {
            return Some(k.clone());
        }
        // A junction doesn't change the folder's own name: only those named alike are resolved.
        let name = fsx::leaf(top).to_lowercase();
        keys.into_iter().find(|k| fsx::leaf(k).to_lowercase() == name && same(&worktrees::real_up(k), &worktrees::real_up(top)))
    }

    pub fn busy(&self, top: &str) -> Option<String> {
        self.inner.lock().busy.get(top).cloned()
    }

    /// What one of the worktrees is busy with now ("Merging…").
    pub fn doing(&self) -> Option<String> {
        self.inner.lock().busy.values().next().cloned()
    }

    /// Whether a push, merge or delete is under way (a quit waits for them).
    pub fn running(&self) -> bool {
        *self.jobs.lock() > 0
    }

    pub fn face(&self, top: &str, masked: bool, keys: &str) -> Option<ShipFace> {
        self.status(top).map(|s| face(&s, masked, keys))
    }

    pub fn items(&self, top: &str, masked: bool, keys: &str) -> Vec<ShipItem> {
        items(self.status(top).as_ref(), self.is_deleted(top), masked, keys)
    }

    /// The chip of a worktree's window (None: nothing is known yet).
    pub fn chip(&self, top: &str, masked: bool) -> Option<Chip> {
        match self.deleted_record(top) {
            Some((branch, _)) => Some(deleted_chip(if branch.is_empty() { fsx::leaf(top) } else { branch }.as_str(), masked)),
            None => self.status(top).map(|s| chip(&s, masked)),
        }
    }

    /// Reads the folder's status (git always, the PR when it is due or `pr`). Once at a time per folder, 3 seconds apart
    /// unless forced. Call it every 20 s for what is shown, and on events (a window in front, a turn ended).
    pub fn refresh(&self, top: &str, pr: bool, force: bool) {
        if self.is_deleted(top) {
            // A worktree made again at the same folder is a new one.
            if worktrees::info(top).is_some_and(|i| i.linked) {
                self.unmark_deleted(top);
            } else {
                return;
            }
        }
        let now = now_ms() as f64;
        {
            let mut g = self.inner.lock();
            if !force && now - g.git_at.get(top).copied().unwrap_or(0.0) < 3000.0 {
                return;
            }
            if g.inflight.contains(top) {
                // Something was done while a look was under way: that look is old, so it is made again when it ends.
                if force {
                    g.again.insert(top.to_string());
                }
                return;
            }
            g.inflight.insert(top.to_string());
            g.git_at.insert(top.to_string(), now);
            let state = g.status.get(top).and_then(|k| k.pr.as_ref()).map(|p| p.state.clone()).unwrap_or_default();
            let since = now - g.pr_at.get(top).copied().unwrap_or(0.0);
            let slow = matches!(state.as_str(), "MERGED" | "CLOSED" | "STALE");
            let due = force || (pr && since >= 20_000.0) || since >= if slow { 600_000.0 } else { 60_000.0 };
            if due {
                g.pr_at.insert(top.to_string(), now);
            }
            // What the user just did (or has in front) is looked at before the rest of the list.
            if force || pr { g.waiting.push_front((top.to_string(), due)) } else { g.waiting.push_back((top.to_string(), due)) }
            if g.lookers >= LOOKERS {
                return;
            }
            g.lookers += 1;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            loop {
                let (top, due, known) = {
                    let mut g = me.inner.lock();
                    let Some((top, due)) = g.waiting.pop_front() else {
                        g.lookers -= 1;
                        return;
                    };
                    let known = g.status.get(&top).cloned();
                    (top, due, known)
                };
                me.look(&top, due, known);
            }
        });
    }

    /// Git's answer now, and the PR's when it is due (else the one known).
    fn fresh(top: &str, due: bool, known: Option<&WorktreeStatus>) -> Option<WorktreeStatus> {
        let mut s = worktree_status(top, known, false)?;
        s.pr = known.and_then(|k| k.pr.clone());
        if due && !s.gone {
            let r = pr_status(&s);
            if r.ok {
                s.pr = r.pr;
            }
        }
        Some(revalidate(s))
    }

    /// The status read again, for a sheet that opens; call it on a thread. None: the folder isn't a worktree any more.
    pub fn read(&self, top: &str) -> Option<WorktreeStatus> {
        let s = Self::fresh(top, true, self.status(top).as_ref())?;
        let now = now_ms() as f64;
        let old = {
            let mut g = self.inner.lock();
            if g.deleted.contains(top) {
                return Some(s);
            }
            g.git_at.insert(top.to_string(), now);
            g.pr_at.insert(top.to_string(), now);
            g.status.insert(top.to_string(), s.clone())
        };
        if old.as_ref() != Some(&s) {
            let _ = self.tx.try_send(ShipEvent::Status(top.to_string(), Some(Box::new(s.clone()))));
        }
        Some(s)
    }

    fn look(&self, top: &str, due: bool, known: Option<WorktreeStatus>) {
        let s = Self::fresh(top, due, known.as_ref());
        let (old, again) = {
            let mut g = self.inner.lock();
            g.inflight.remove(top);
            let again = g.again.remove(top);
            // Deleted while it was looked at: what was seen is no more.
            if g.deleted.contains(top) {
                return;
            }
            let old = match &s {
                Some(n) => g.status.insert(top.to_string(), n.clone()),
                None => g.status.remove(top),
            };
            (old, again)
        };
        if old != s {
            let _ = self.tx.try_send(ShipEvent::Status(top.to_string(), s.clone().map(Box::new)));
        }
        if let (Some(o), Some(n)) = (old.as_ref().and_then(|o| o.pr.as_ref()), s.as_ref().and_then(|n| n.pr.as_ref()))
            && o.number == n.number
            && o.checks.kind != n.checks.kind
        {
            let key = match n.checks.kind {
                ChecksKind::Pass => "wtship.announce.checksPass",
                ChecksKind::Fail => "wtship.announce.checksFail",
                _ => "",
            };
            if !key.is_empty() {
                let _ = self.tx.try_send(ShipEvent::Announce(tp(key, &[("number", &n.number.to_string())])));
            }
        }
        // After the answer is kept: the second look starts from it, and its own answer can't be written over by this one.
        if again {
            self.refresh(top, true, true);
        }
    }

    /// The status asked for again after something was done, in every window of the worktree.
    pub fn changed(&self, top: &str) {
        worktrees::forget();
        forget_ship(top);
        self.refresh(top, true, true);
    }

    fn begin(&self, top: &str, what: String) -> bool {
        let mut g = self.inner.lock();
        if g.busy.contains_key(top) {
            return false;
        }
        g.busy.insert(top.to_string(), what.clone());
        *self.jobs.lock() += 1;
        let _ = self.tx.try_send(ShipEvent::Busy(top.to_string(), Some(what)));
        true
    }

    fn end(&self, top: &str) {
        self.inner.lock().busy.remove(top);
        let mut j = self.jobs.lock();
        *j = j.saturating_sub(1);
        let _ = self.tx.try_send(ShipEvent::Busy(top.to_string(), None));
    }

    fn busy_failure() -> Failure {
        ship_ops::failure(t("wtship.err.busy"), "", ship_ops::FailKind::Nothing)
    }

    fn step_sink(&self, top: &str) -> impl FnMut(&str) + use<> {
        let tx = self.tx.clone();
        let top = top.to_string();
        move |name: &str| {
            let _ = tx.try_send(ShipEvent::Step(top.clone(), name.to_string()));
        }
    }

    /// Commit, push and the pull request. The result comes on the returned channel; `cancel` stops it between steps.
    pub fn create_pr(&self, top: &str, title: &str, body: &str, into: &str, cancel: CancelToken) -> Receiver<PrOutcome> {
        let (tx, rx) = async_channel::bounded(1);
        let me = self.clone();
        let (top, title, body, into) = (top.to_string(), title.to_string(), body.to_string(), into.to_string());
        if self.status(&top).and_then(|s| s.remote).is_none() || !self.begin(&top, t("wtship.busy.creating")) {
            let _ = tx.try_send(PrOutcome::Failed(Self::busy_failure()));
            return rx;
        }
        std::thread::spawn(move || {
            let mut step = me.step_sink(&top);
            let mut job = Job { cancel: Some(cancel), step: &mut step };
            let r = ship_ops::create_pr(&top, &title, &body, &into, &mut job);
            me.end(&top);
            me.changed(&top);
            let _ = tx.try_send(r);
        });
        rx
    }

    /// The local merge.
    pub fn merge_local(&self, top: &str, message: &str, cancel: CancelToken) -> Receiver<MergeOutcome> {
        let (tx, rx) = async_channel::bounded(1);
        let me = self.clone();
        let (top, message) = (top.to_string(), message.to_string());
        if !self.begin(&top, t("wtship.busy.merging")) {
            let _ = tx.try_send(MergeOutcome::Failed(Self::busy_failure()));
            return rx;
        }
        std::thread::spawn(move || {
            let mut step = me.step_sink(&top);
            let mut job = Job { cancel: Some(cancel), step: &mut step };
            let r = ship_ops::merge_local(&top, &message, &mut job);
            me.end(&top);
            me.changed(&top);
            let _ = tx.try_send(r);
        });
        rx
    }

    /// Merge the open PR with gh. Ok(queued).
    pub fn merge_pr(&self, top: &str, number: u64, sha: &str, method: &str, cancel: CancelToken) -> Receiver<Result<bool, Failure>> {
        let (tx, rx) = async_channel::bounded(1);
        let me = self.clone();
        let (top, sha, method) = (top.to_string(), sha.to_string(), method.to_string());
        if !self.begin(&top, t("wtship.busy.merging")) {
            let _ = tx.try_send(Err(Self::busy_failure()));
            return rx;
        }
        std::thread::spawn(move || {
            let mut step = |_: &str| {};
            let job = Job { cancel: Some(cancel), step: &mut step };
            let r = ship_ops::merge_pr(&top, number, &sha, &method, &job);
            me.end(&top);
            me.changed(&top);
            let _ = tx.try_send(r);
        });
        rx
    }

    /// "Push develop".
    pub fn push_base(&self, top: &str) -> Receiver<Result<(), Failure>> {
        let (tx, rx) = async_channel::bounded(1);
        let top = top.to_string();
        std::thread::spawn(move || {
            let mut step = |_: &str| {};
            let job = Job { cancel: None, step: &mut step };
            let _ = tx.try_send(ship_ops::push_base(&top, &job));
        });
        rx
    }

    /// What stops a delete right now (before any chat ends); None: nothing.
    pub fn delete_check(&self, top: &str, delete_branch: bool, force: bool, expect: &str) -> Receiver<Option<Failure>> {
        let (tx, rx) = async_channel::bounded(1);
        let (top, expect, known) = (top.to_string(), expect.to_string(), self.status(top));
        std::thread::spawn(move || {
            let _ = tx.try_send(ship_ops::delete_check(&top, delete_branch, force, &expect, known.as_ref()));
        });
        rx
    }

    /// The delete itself, after the screen ended the chats the sheet named (and checked: the live chats are the ones the
    /// sheet showed, none is working, none is outside the app). The folder goes to the Trash, git forgets it, the branch
    /// goes when asked. On success the folder is marked deleted.
    pub fn delete(&self, top: &str, delete_branch: bool, force: bool, expect: &str, cancel: CancelToken) -> Receiver<Result<ship_ops::Deleted, Failure>> {
        let (tx, rx) = async_channel::bounded(1);
        let me = self.clone();
        let (top, expect, known) = (top.to_string(), expect.to_string(), self.status(top));
        if !self.begin(&top, t("wtship.busy.deleting")) {
            let _ = tx.try_send(Err(Self::busy_failure()));
            return rx;
        }
        std::thread::spawn(move || {
            let mut step = me.step_sink(&top);
            let mut job = Job { cancel: Some(cancel), step: &mut step };
            let r = ship_ops::delete_worktree(&top, delete_branch, force, &expect, known.as_ref(), &mut job);
            me.end(&top);
            match &r {
                Ok(d) => me.mark_deleted(&top, known.as_ref(), d),
                Err(_) => me.changed(&top),
            }
            let _ = tx.try_send(r);
        });
        rx
    }

    /// Clean Up's delete: the folder to the Trash, the record forgotten, the branch always kept.
    pub fn cleanup_trash(&self, top: &str, main: &str, branch: &str) -> Receiver<Result<ship_ops::Deleted, Failure>> {
        let (tx, rx) = async_channel::bounded(1);
        let me = self.clone();
        let (top, main, branch) = (top.to_string(), main.to_string(), branch.to_string());
        if !self.begin(&top, t("wtship.busy.deleting")) {
            let _ = tx.try_send(Err(Self::busy_failure()));
            return rx;
        }
        let mut known = self.status(&top);
        // A folder git lists but that is gone (a disk that isn't there): nothing to read, the record is all there is to forget.
        if known.is_none() && !std::path::Path::new(&top).exists() {
            known = Some(WorktreeStatus { top: top.clone(), main, detached: branch.is_empty(), branch, gone: true, ..Default::default() });
        }
        std::thread::spawn(move || {
            let mut step = |_: &str| {};
            let mut job = Job { cancel: None, step: &mut step };
            let r = ship_ops::delete_worktree(&top, false, false, "", known.as_ref(), &mut job);
            me.end(&top);
            match &r {
                Ok(d) => me.mark_deleted(&top, known.as_ref(), d),
                Err(_) => me.changed(&top),
            }
            let _ = tx.try_send(r);
        });
        rx
    }

    /// A page of the remote's host (https, and the host the remote or gh named: the sheet can't point the browser
    /// anywhere else). The screen opens the returned URL.
    pub fn open_url(raw: &str, host: &str) -> Option<String> {
        // A browser reads "\\" as "/" and drops line breaks: with those, or with a user name, the host it goes to isn't the
        // one read here.
        if raw.chars().any(|c| c == '\\' || c.is_whitespace() || c.is_control()) {
            return None;
        }
        let rest = raw.strip_prefix("https://")?;
        let authority = rest.split(['/', '?', '#']).next()?;
        if authority.contains('@') || host.is_empty() {
            return None;
        }
        let h = authority.split(':').next()?.to_lowercase();
        (h == host.to_lowercase() || (host == "ssh.dev.azure.com" && h == "dev.azure.com")).then(|| raw.to_string())
    }

    fn unmark_deleted(&self, top: &str) {
        let Some(key) = self.deleted_key(top) else { return };
        let mut map = deleted_map();
        map.remove(&key);
        prefs::set(DELETED_KEY, Value::Object(map));
        self.inner.lock().deleted.remove(&key);
    }

    fn mark_deleted(&self, top: &str, known: Option<&WorktreeStatus>, was: &ship_ops::Deleted) {
        let old = self.deleted_key(top);
        let mut map = deleted_map();
        if let Some(old) = &old {
            map.remove(old);
        }
        map.insert(top.to_string(), json!({"main": known.map(|k| &k.main), "branch": was.branch, "sha": was.sha, "at": now_ms()}));
        prefs::set(DELETED_KEY, Value::Object(map));
        {
            let mut g = self.inner.lock();
            if let Some(old) = &old {
                g.deleted.remove(old);
            }
            g.deleted.insert(top.to_string());
            g.status.remove(top);
        }
        worktrees::forget();
        forget_ship(top);
        let _ = self.tx.try_send(ShipEvent::Deleted(top.to_string()));
    }

    /// The worktree a folder was in that was deleted from here: its windows still say where they were.
    pub fn deleted_with(&self, cwd: &str) -> Option<worktrees::WorktreeInfo> {
        if self.inner.lock().deleted.is_empty() || std::path::Path::new(cwd).exists() {
            return None;
        }
        let cwd = worktrees::real_up(cwd);
        let top = std::path::Path::new(&cwd).ancestors().find_map(|p| self.deleted_key(&p.to_string_lossy()))?;
        let map = deleted_map();
        let v = map.get(&top)?;
        let (main, branch) = (v["main"].as_str()?.to_string(), v["branch"].as_str().unwrap_or("").to_string());
        Some(worktrees::WorktreeInfo { main, top, branch, sub: String::new(), linked: true })
    }

    /// The branch and short sha a deleted folder had (its chats say "deleted"; the chip offers to bring it back).
    pub fn deleted_record(&self, top: &str) -> Option<(String, String)> {
        let map = deleted_map();
        let v = map.get(&self.deleted_key(top)?)?;
        Some((v["branch"].as_str().unwrap_or("").to_string(), v["sha"].as_str().unwrap_or("").to_string()))
    }
}

fn deleted_map() -> serde_json::Map<String, Value> {
    prefs::get(DELETED_KEY).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}
