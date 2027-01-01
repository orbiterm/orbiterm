//! What only the app can do for these screens. Every method has a harmless default, so a program that only draws needs none.

use gpui::{App, Window};
use orbiterm_base::program;
use orbiterm_engine::cleanup::Cleanup;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;

/// Which AIs work in a folder, asked from any thread.
pub type AskAis = Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;

/// The folders the AIs ran in lately, newest first, with when (ms), asked from another thread: the engine may be busy.
pub type AskRecent = Box<dyn FnOnce() -> Vec<(String, f64)> + Send>;

pub trait Host {
    /// A terminal in `dir` (the Ring's slice, a folder of the picker). `account`: the Claude account picked in the picker's chip
    /// (only with two or more); `told`: the picker's bottom bar said who works there, so the new chat doesn't say it again.
    fn new_terminal(&self, _dir: &str, _account: Option<&str>, _told: bool, _window: &mut Window, _cx: &mut App) {}

    /// The name sheet for a new worktree of the repo `dir` is in (crates/orbiterm-ui-git). It makes the worktree and opens the AI
    /// in it. `account`: the picker's chip. The picker stays open under the sheet: when the worktree is there, call `close_picker`
    /// before the terminal opens.
    fn new_worktree(&self, _dir: &str, _account: Option<&str>, _window: &mut Window, _cx: &mut App) {}

    /// Whether `new_worktree` does anything: the Ring and the picker offer a worktree only then.
    fn worktrees(&self) -> bool {
        false
    }

    /// The picker's RECENT list, `max` folders at most.
    fn recent_folders(&self, _max: usize, _cx: &App) -> AskRecent {
        Box::new(Vec::new)
    }

    /// The AI tools working in the repo `dir` is in (`["Claude", "Codex"]`): the picker's bottom bar says so.
    fn ais_in(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }

    /// `ais_in` as something another thread can ask, since it reads files. None: `ais_in` is asked on the main thread.
    fn ais(&self) -> Option<AskAis> {
        None
    }

    /// How the Ring opens, for the line under it.
    fn ring_hint(&self) -> String {
        orbiterm_model::shortcuts::Shortcuts::default().ring_hint()
    }

    /// Clean Up's engine (the app builds it with its own `CleanupHost`).
    fn cleanup(&self) -> Option<Arc<Cleanup>> {
        None
    }

    /// Opens Clean Up's log (Console on the Mac), an empty one when nothing was ever ended.
    fn show_log(&self, path: &Path) {
        if !path.exists() {
            let _ = orbiterm_base::paths::write_private(path, b"");
        }
        let mut viewer = Command::new(if cfg!(windows) { "explorer" } else { "open" });
        if !cfg!(windows) {
            viewer.args(["-a", "Console"]);
        }
        viewer.arg(path);
        program::start(viewer);
    }

    /// Something the app may show: a program ended on the orbit map, a terminal's leftovers gone.
    fn event(&self, _ev: crate::Event, _cx: &mut App) {}

    /// Activity Monitor (Task Manager on Windows), for Clean Up's "other apps" line.
    fn open_activity_monitor(&self, cx: &mut App) {
        if cfg!(windows) {
            // Through the shell: Windows starts it with an administrator's rights, which a plain start is refused.
            let root = std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), std::path::PathBuf::from);
            cx.open_with_system(&root.join("System32").join("Taskmgr.exe"));
        } else {
            let mut monitor = Command::new("open");
            monitor.args(["-a", "Activity Monitor"]);
            program::start(monitor);
        }
    }
}

struct Global(Rc<dyn Host>);
impl gpui::Global for Global {}

struct Nothing;
impl Host for Nothing {}

pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    cx.set_global(Global(host));
}

pub fn host(cx: &App) -> Rc<dyn Host> {
    cx.try_global::<Global>().map_or_else(|| Rc::new(Nothing) as Rc<dyn Host>, |g| g.0.clone())
}
