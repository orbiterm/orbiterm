//! A friend's nudge with their chat not on the screen (Windows, no `nudge-chat`): every terminal window on the screen shakes at once;
//! else the map's core when the dashboard is up; else nothing, the card and the buzz are all (main.js `nudgeDashboard`).

use crate::{desk::Desk, native, pin};
use gpui::*;
use orbiterm_ui_messages::store::Messages;

pub fn outside(cx: &mut App) {
    // Nothing moves with Reduce Motion, nor while the notices panel holds the screen (a takeover, the flames, DANGER's banner).
    if orbiterm_ui_messages::native::reduce_motion() || Messages::global(cx).is_some_and(|m| m.read(cx).held) {
        return;
    }
    // Another app may cover them: with no Orbiterm window in front only a pinned terminal counts as seen.
    let front = cx.active_window().is_some();
    let seen: Vec<AnyWindowHandle> = Desk::try_global(cx)
        .map(|d| d.read(cx).terminal_windows())
        .unwrap_or_default()
        .into_iter()
        .filter(|(handle, workspace)| !crate::ride::is_away(*handle, cx) && (front || pin::is(*workspace, cx)) && handle.update(cx, |_, window, _| !native::minimized(window)).unwrap_or(false))
        .map(|(handle, _)| handle)
        .collect();
    if seen.is_empty() {
        if front {
            orbiterm_map::map::nudge_core(cx);
        }
        return;
    }
    for handle in seen {
        orbiterm_ui_messages::shake::window(handle, cx);
    }
}
