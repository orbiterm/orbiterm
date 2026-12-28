//! The list's view of worktrees: an implementation of `orbiterm_model::worktree::WorktreeSource` over this crate. The app
//! installs it once at launch with `install()`.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use orbiterm_model::worktree as model;
use parking_lot::Mutex;

use crate::ship::{phase, ChecksKind, Phase};
use crate::ship_state::{chip, Ship};
use crate::worktrees;

/// The source the app installs.
pub struct GitWorktrees {
    ship: Ship,
    watched: Mutex<HashMap<String, u32>>,
}

fn shared() -> &'static Arc<GitWorktrees> {
    static ONE: OnceLock<Arc<GitWorktrees>> = OnceLock::new();
    ONE.get_or_init(|| {
        let (ship, _events) = Ship::new();
        let me = Arc::new(GitWorktrees { ship, watched: Mutex::new(HashMap::new()) });
        // What the list shows is read again every 20 seconds (git), the PR every minute.
        let timer = me.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(20));
            let tops: Vec<String> = timer.watched.lock().keys().cloned().collect();
            for t in tops {
                timer.ship.refresh(&t, false, false);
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
        let status = self.ship.status(top);
        let text = if deleted {
            chip(status.as_ref(), true).map(|c| c.word).unwrap_or_default()
        } else if let Some(s) = &status {
            match phase(s) {
                Phase::Pr => match s.pr.as_ref() {
                    Some(p) => {
                        let ck = match p.checks.kind {
                            ChecksKind::Pass => " ok",
                            ChecksKind::Fail => " fail",
                            ChecksKind::Run => " ...",
                            _ => "",
                        };
                        format!("#{}{ck}", p.number)
                    }
                    None => String::new(),
                },
                Phase::Work if s.add + s.del > 0 => format!("+{} -{}", s.add, s.del),
                _ => chip(Some(s), false).filter(|c| c.phase == "merged" || c.phase == "gone").map(|c| c.word).unwrap_or_default(),
            }
        } else {
            String::new()
        };
        let mut items: Vec<model::ShipItem> = self.ship.items(top).into_iter().map(|i| model::ShipItem { id: i.id.into(), title: i.title, enabled: i.enabled }).collect();
        if streamer {
            // The menu names no branch while the made-up names are on.
            if let Some(s) = &status {
                for i in &mut items {
                    i.title = i.title.replace(&s.base, "…");
                }
            }
        }
        model::ShipView { text, deleted, items }
    }

    fn watch(&self, top: &str, on: bool) {
        let mut w = self.watched.lock();
        if on {
            *w.entry(top.to_string()).or_insert(0) += 1;
            drop(w);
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
