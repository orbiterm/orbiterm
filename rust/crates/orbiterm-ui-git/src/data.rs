//! What the page reads: the repos of today's work and what git says of them. All of it runs on a background thread.

use gpui::*;
use orbiterm_engine::Engine;
use orbiterm_git::repos::{self, Repo, Session, Sources};
use orbiterm_ui::hub::Hub;
use std::sync::{Arc, OnceLock};

static PINNED: OnceLock<Vec<String>> = OnceLock::new();

/// Folders that count as open terminals besides the app's own (for pictures and tries without terminals).
pub fn pin_dirs(dirs: Vec<String>) {
    let _ = PINNED.set(dirs);
}

/// The handle a background job needs: the engine (for today's sessions) and the folders of the terminals.
#[derive(Clone)]
pub struct Reach {
    pub engine: Arc<Engine>,
    pub terminals: Vec<String>,
}

impl Reach {
    pub fn of(cx: &App) -> Reach {
        let hub = Hub::global(cx);
        let hub = hub.read(cx);
        let mut terminals = hub.shell_dirs();
        terminals.extend(PINNED.get().cloned().unwrap_or_default());
        Reach { engine: hub.engine.clone(), terminals }
    }

    /// Today's sessions and files, as the git crate takes them. Blocks briefly: call it on a thread.
    pub fn sources(&self) -> Sources {
        let g = self.engine.git_sources();
        Sources {
            sessions: g.sessions.into_iter().map(|s| Session { id: s.id, name: s.name, title: s.title, status: s.status, live: s.live, cwd: s.cwd }).collect(),
            written: g.written,
            shell: g.shell_files,
            terminals: self.terminals.clone(),
        }
    }
}

/// The repos, as they are now.
pub struct Listing {
    pub repos: Vec<Repo>,
    pub no_git: bool,
}

pub fn listing(reach: &Reach) -> Listing {
    if !repos::git_found() {
        return Listing { repos: vec![], no_git: true };
    }
    Listing { repos: repos::repos(&reach.sources()), no_git: false }
}
