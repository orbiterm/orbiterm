//! What the page reads: the repos of today's work and what git says of them. All of it runs on a background thread.

use gpui::*;
use orbiterm_base::now_ms;
use orbiterm_engine::Engine;
use orbiterm_git::actions;
use orbiterm_git::repos::{self, Repo, Session, Sources};
use orbiterm_ui::hub::Hub;
use std::sync::{Arc, RwLock};

static PINNED: RwLock<Vec<String>> = RwLock::new(vec![]);

fn pinned() -> Vec<String> {
    PINNED.read().map(|p| p.clone()).unwrap_or_default()
}

/// For pictures and tries in a window that is never shown: folders that count as open terminals, and the page as if it were
/// in sight; none: it isn't.
pub fn stand_in(dirs: Vec<String>) {
    if let Ok(mut p) = PINNED.write() {
        *p = dirs;
    }
}

/// Whether the window can be seen.
pub(crate) fn seen(window: &Window) -> bool {
    window.is_visible() || !pinned().is_empty()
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
        terminals.extend(pinned());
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
    let t = now_ms();
    let src = reach.sources();
    tracing::info!(sources_ms = (now_ms() - t) as u64, sessions = src.sessions.len(), written = src.written.len(), shell = src.shell.len(), terminals = src.terminals.len(), "git sources");
    Listing { repos: repos::repos(&src), no_git: false }
}

/// What the last look found: the number the icons' bar shows, and the repos for the sessions' cards. Watch it to draw
/// again when it changes.
#[derive(Default)]
pub struct Last {
    pub repos: Vec<Repo>,
    /// "12", "99+", or nothing.
    pub badge: String,
    at: f64,
}

struct GlobalLast(Entity<Last>);
impl Global for GlobalLast {}

pub fn last(cx: &mut App) -> Entity<Last> {
    if let Some(l) = cx.try_global::<GlobalLast>() {
        return l.0.clone();
    }
    let l = cx.new(|_| Last::default());
    cx.set_global(GlobalLast(l.clone()));
    l
}

/// How many files have changes, as the icons' bar shows it: "12", "99+", or nothing.
pub fn badge(cx: &mut App) -> String {
    last(cx).read(cx).badge.clone()
}

pub(crate) fn looked(l: &Listing, cx: &mut App) {
    last(cx).update(cx, |last, cx| {
        last.at = now_ms();
        if last.repos != l.repos {
            last.badge = actions::badge(&l.repos);
            last.repos = l.repos.clone();
            cx.notify();
        }
    });
}

/// One look for the number, on a thread, unless one was made in the last 15 s. The page does this by itself while it is in
/// front; this is for the app to call on news of the sessions while its window shows.
pub fn look_for_badge(cx: &mut App) {
    let last = last(cx);
    if now_ms() - last.read(cx).at < 15_000.0 {
        return;
    }
    last.update(cx, |last, _| last.at = now_ms());
    let reach = Reach::of(cx);
    cx.spawn(async move |cx| {
        let l = cx.background_executor().spawn(async move { listing(&reach) }).await;
        cx.update(|cx| looked(&l, cx));
    })
    .detach();
}
