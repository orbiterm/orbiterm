//! A nudge's shake of a window that is not the chat window: the jolt of the chat's own, 1.4 s, ended by a drag or a button down.

use crate::native::{self, Frame};
use crate::parts::jolt;
use crate::store::Messages;
use gpui::*;
use std::time::{Duration, Instant};

/// Moves this window by the nudge's jolt and puts it back. Nothing for a window that is hidden, in the taskbar, maximized or
/// full screen, nor with Reduce Motion; never a focus, a raise or a show.
pub fn window(handle: AnyWindowHandle, cx: &mut App) {
    if native::reduce_motion() || Messages::global(cx).is_some_and(|m| m.read(cx).held) {
        return;
    }
    let Some(own) = handle.update(cx, |_, window, _| native::Native::of(window)).ok().flatten().filter(native::Native::shakeable) else { return };
    let (from, began) = (own.frame(), Instant::now());
    cx.spawn(async move |cx| {
        let mut last = from;
        while let Some((x, y)) = jolt(began.elapsed()).filter(|_| own.shakeable() && own.frame() == last && !native::button_held()) {
            last = Frame { left: from.left + f64::from(x.round()), top: from.top + f64::from(y.round()), ..from };
            own.set_frame(last);
            if cx.update(|cx| Messages::global(cx).is_some_and(|m| m.read(cx).held)) {
                break;
            }
            cx.background_executor().timer(Duration::from_millis(8)).await;
        }
        if own.frame() == last {
            own.set_frame(from);
        }
    })
    .detach();
}
