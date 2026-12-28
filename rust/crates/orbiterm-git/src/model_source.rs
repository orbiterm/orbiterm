//! The list's view of worktrees: an implementation of `orbiterm_model::worktree::WorktreeSource` over this crate. The app
//! installs it once at launch with `install()`.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use orbiterm_base::{t, tp};
use orbiterm_model::worktree as model;
use parking_lot::{Condvar, Mutex};

use crate::ship::{ChecksKind, Phase, WorktreeStatus, phase};
use crate::ship_state::{Ship, create_keys};
use crate::worktrees;

/// The source the app installs.
pub struct GitWorktrees {
    ship: Ship,
    watched: Mutex<HashMap<String, u32>>,
    /// Told when the first worktree is watched: with none, nothing runs.
    some: Condvar,
}

fn shared() -> &'static Arc<GitWorktrees> {
    static ONE: OnceLock<Arc<GitWorktrees>> = OnceLock::new();
    ONE.get_or_init(|| {
        let (ship, _events) = Ship::new();
        let me = Arc::new(GitWorktrees { ship, watched: Mutex::new(HashMap::new()), some: Condvar::new() });
        // What the list shows is read again every 20 seconds (git), the PR every minute.
        let timer = me.clone();
        std::thread::spawn(move || {
            loop {
                {
                    let mut w = timer.watched.lock();
                    while w.is_empty() {
                        timer.some.wait(&mut w);
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(20));
                let tops: Vec<String> = timer.watched.lock().keys().cloned().collect();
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

impl model::WorktreeSource for GitWorktrees {
    fn info(&self, cwd: &str) -> Option<model::WorktreeInfo> {
        let i = worktrees::info(cwd)?;
        Some(model::WorktreeInfo { main: i.main, top: i.top, branch: i.branch, sub: i.sub, linked: i.linked })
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
            *w.entry(top.to_string()).or_insert(0) += 1;
            drop(w);
            self.some.notify_one();
            self.ship.refresh(top, false, false);
        } else if let Some(n) = w.get_mut(top) {
            if *n <= 1 {
                w.remove(top);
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
