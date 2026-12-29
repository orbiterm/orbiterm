//! The list's view of worktrees: an implementation of `orbiterm_model::worktree::WorktreeSource` over this crate. The app
//! installs it once at launch with `install()`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use orbiterm_base::{t, tp};
use orbiterm_model::worktree as model;
use parking_lot::{Condvar, Mutex};

use crate::ship::{ChecksKind, Phase, WorktreeStatus, phase};
use crate::ship_state::{Ship, ShipEvent, create_keys};
use crate::worktrees;

/// The source the app installs.
pub struct GitWorktrees {
    ship: Ship,
    events: Mutex<Option<Receiver<ShipEvent>>>,
    watched: Mutex<Watched>,
    /// Told when there may be something to look at: with nothing on the screen, nothing runs.
    some: Condvar,
}

/// The worktrees whose state is kept fresh.
struct Watched {
    /// Those on the list, and how many times each.
    list: HashMap<String, u32>,
    list_seen: bool,
    /// Those of the chats on the screen.
    chats: HashSet<String>,
}

impl Watched {
    fn tops(&self) -> HashSet<String> {
        let list = self.list.keys().filter(|_| self.list_seen);
        self.chats.iter().chain(list).cloned().collect()
    }
}

/// Between two looks at the same worktree (the PR is asked for every minute, see `Ship::refresh`).
const EVERY: Duration = Duration::from_secs(20);

fn shared() -> &'static Arc<GitWorktrees> {
    static ONE: OnceLock<Arc<GitWorktrees>> = OnceLock::new();
    ONE.get_or_init(|| {
        let (ship, events) = Ship::new();
        let me = Arc::new(GitWorktrees { ship, events: Mutex::new(Some(events)), watched: Mutex::new(Watched { list: HashMap::new(), list_seen: true, chats: HashSet::new() }), some: Condvar::new() });
        let timer = me.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            loop {
                let tops = {
                    let mut w = timer.watched.lock();
                    while w.tops().is_empty() {
                        timer.some.wait(&mut w);
                    }
                    w.tops()
                };
                let left = EVERY.saturating_sub(last.elapsed());
                if !left.is_zero() {
                    std::thread::sleep(left);
                    continue;
                }
                last = Instant::now();
                for t in tops {
                    timer.ship.refresh(&t, false, false);
                }
            }
        });
        me
    })
}

/// Hands the git crate's answers to the list.
pub fn install() {
    model::set_source(shared().clone());
}

/// The manager behind it, for the screens that open sheets.
pub fn ship() -> Ship {
    shared().ship.clone()
}

/// What `ship()` tells the screens; the app takes it once and passes it on.
pub fn events() -> Option<Receiver<ShipEvent>> {
    shared().events.lock().take()
}

/// What is on the screen: whether the chats list can be seen (its window shown, not covered, the app in front), and the
/// worktrees of the chats that are. The app says so on every change; the rest isn't looked at.
pub fn on_screen(list_seen: bool, chats: impl IntoIterator<Item = String>) {
    let me = shared();
    let mut w = me.watched.lock();
    w.list_seen = list_seen;
    w.chats = chats.into_iter().collect();
    drop(w);
    me.some.notify_one();
}

impl model::WorktreeSource for GitWorktrees {
    fn info(&self, cwd: &str) -> Option<model::WorktreeInfo> {
        let i = worktrees::info(cwd)?;
        Some(model::WorktreeInfo { main: i.main, top: i.top, branch: i.branch, sub: i.sub, linked: i.linked })
    }

    fn linked_root(&self, dir: &str) -> bool {
        worktrees::is_linked_root(dir)
    }

    fn real(&self, cwd: &str) -> String {
        worktrees::real(cwd)
    }

    fn ship(&self, top: &str, streamer: bool) -> model::ShipView {
        let deleted = self.ship.is_deleted(top);
        let text = if deleted { t("window.wt.deleted") } else { self.ship.status(top).map(|s| state_text(&s)).unwrap_or_default() };
        let items = self.ship.items(top, streamer, create_keys()).into_iter().map(|i| model::ShipItem { id: i.id.into(), title: i.title, enabled: i.enabled }).collect();
        model::ShipView { text, deleted, items }
    }

    fn watch(&self, top: &str, on: bool) {
        let mut w = self.watched.lock();
        if on {
            *w.list.entry(top.to_string()).or_insert(0) += 1;
            drop(w);
            self.some.notify_one();
            self.ship.refresh(top, false, false);
        } else if let Some(n) = w.list.get_mut(top) {
            if *n <= 1 {
                w.list.remove(top);
            } else {
                *n -= 1;
            }
        }
    }
}

/// What a linked worktree's header says on the right: `+42 -7`, `#48 ✓`, `merged ✓`.
fn state_text(s: &WorktreeStatus) -> String {
    match (phase(s), &s.pr) {
        (Phase::Work, Some(p)) if p.state == "CLOSED" => tp("window.wt.closed", &[("n", &p.number.to_string())]),
        (Phase::Work, _) => format!("+{} \u{2212}{}", s.add, s.del),
        (Phase::Pr, Some(p)) if p.draft => format!("#{} {}", p.number, t("window.wt.draft")),
        (Phase::Pr, Some(p)) => {
            let mark = match p.checks.kind {
                ChecksKind::Pass => " \u{2713}",
                ChecksKind::Fail => " \u{2715}",
                ChecksKind::Run => " \u{25CC}",
                _ => "",
            };
            format!("#{}{mark}", p.number)
        }
        (Phase::Merged, _) => format!("{} \u{2713}", t("window.wt.merged")),
        (Phase::Gone, _) => t("window.wt.gone"),
        _ => String::new(),
    }
}
