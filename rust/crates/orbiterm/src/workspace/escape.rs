//! Esc in a terminal: the one that closes it (Settings, Shortcuts) and Antigravity's rewind.

use super::Workspace;
use crate::worktrees;
use orbiterm_base::{ais, proc};
use orbiterm_model::shortcuts::Shortcuts;
use std::cell::Cell;
use std::time::{Duration, Instant};
use gpui::prelude::*;
use gpui::*;

thread_local! {
    /// The last Esc that closed a terminal.
    static ESC_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The last Ctrl+W that became an Esc, until its key is let go (Windows).
    #[cfg(windows)]
    static ESC_ASKED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// That Esc is on its way to the terminal: it isn't one to close it.
    static ESC_SENT: Cell<bool> = const { Cell::new(false) };
    /// Antigravity's rewind: the Esc before this one.
    static REWIND: std::cell::RefCell<orbiterm_engine::agy_rewind::AgyRewind> = std::cell::RefCell::default();
}

/// A key was let go: the next Ctrl+W is a new press.
pub(super) fn key_up() {
    #[cfg(windows)]
    ESC_ASKED.set(None);
}

/// Whether an AI (Claude, Codex, Antigravity...) is the program in front of the shell with this pid.
pub(super) fn ai_in_front(shell: i32) -> bool {
    proc::foreground_group(shell).filter(|g| *g != shell).is_some_and(|g| ais::is_claude(g) || ais::other_ai(g).is_some())
}

/// A real Esc to the terminal that has the keys. A held ⌘W doesn't go on sending it: twice opens the AI's rewind.
pub(super) fn send_esc(window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "macos")]
    let held = crate::native::repeats();
    // The first repeat comes up to a second after the press.
    #[cfg(windows)]
    let held = ESC_ASKED.replace(Some(Instant::now())).is_some_and(|at| at.elapsed() < Duration::from_millis(1100));
    if held {
        return;
    }
    window.defer(cx, |window, cx| {
        ESC_SENT.set(true);
        window.dispatch_keystroke(Keystroke { key: "escape".into(), ..Default::default() }, cx);
        ESC_SENT.set(false);
    });
}

impl Workspace {
    /// The terminal that has the keys itself, not its find bar or what lies over it.
    pub(super) fn typing(&self, window: &Window, cx: &App) -> Option<EntityId> {
        self.front().filter(|p| p.view.focus_handle(cx).is_focused(window)).map(|p| p.view.entity_id())
    }

    /// Settings > Shortcuts > Swap Esc and Close: Esc does in a terminal what ⌘W does, and ⌘W sends it an Esc.
    /// Also Esc Esc in an idle Antigravity chat with an empty prompt: it types `/rewind` (agy has no key for it), the second Esc
    /// swallowed. With the swap on, only the Esc ⌘W sends counts, so ⌘W ⌘W.
    pub(super) fn esc_closes(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key != "escape" || ev.keystroke.modifiers.modified() {
            return;
        }
        // Windows: Esc drops a tab or a terminal that is being dragged, and nothing moves.
        if cfg!(windows) && self.carried.is_some() && cx.stop_active_drag(window) {
            self.call_off(cx);
            return cx.stop_propagation();
        }
        let Some(id) = self.typing(window, cx) else { return };
        if !Shortcuts::esc_closes() || ESC_SENT.get() {
            if !ev.is_held {
                self.agy_rewind(id, cx);
            }
            return;
        }
        REWIND.with(|r| r.borrow_mut().reset());
        cx.stop_propagation();
        // Held, or pressed again right after, it would stop the AI that comes in front next.
        let soon = ESC_AT.get().is_some_and(|at| at.elapsed() < Duration::from_millis(500));
        if !ev.is_held && !soon {
            ESC_AT.set(Some(Instant::now()));
            self.park(id, window, cx);
        }
    }

    /// An Esc that may count for the rewind came to this terminal: types `/rewind` when it is the second one.
    fn agy_rewind(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(id) else { return };
        let (view, brief) = (pane.view.clone(), pane.brief.as_ref());
        let idle = brief.is_some_and(|b| b.live && b.status == "idle" && worktrees::ai_name(b) == "Antigravity");
        let ready = idle && view.read(cx).ai_front() && view.read(cx).agy_prompt_empty();
        let now = orbiterm_base::now_ms() / 1000.0;
        // Every second Esc starts over, swallowed or not: a third one never rewinds. The double-click interval is 0.5 s.
        if REWIND.with(|r| r.borrow_mut().on_esc(now, id.as_u64(), ready, 0.5)) {
            cx.stop_propagation();
            view.update(cx, |v, _| v.type_text("/rewind\r"));
        }
    }
}
