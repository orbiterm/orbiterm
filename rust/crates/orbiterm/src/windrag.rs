//! A window of terminals dragged by its header over another one: let go over that one's tabs it joins them with all of its own, over
//! one of its terminals the tab in front goes beside it. What it would do shows once the pointer has rested there a moment (at once
//! with ⇧ held), and Esc calls it off for the rest of the drag. The system moves the window, so it is watched, not steered.

use crate::desk::{self, Desk, Spot};
use crate::native;
use crate::workspace::{Landing, Workspace};
use gpui::*;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(50);
/// How long the pointer rests over the tabs, or a terminal, before it counts.
const REST: Duration = Duration::from_millis(330);
/// How far a rested pointer may stray before it has to rest again.
const STRAY: f32 = 60.0;

#[derive(Default)]
struct Dragging {
    window: Option<AnyWindowHandle>,
    called_off: bool,
}
impl Global for Dragging {}

/// Esc in the window being dragged is for the drag, not for its terminal. False: none is.
pub fn escape(window: AnyWindowHandle, cx: &mut App) -> bool {
    let d = cx.default_global::<Dragging>();
    if d.window != Some(window) {
        return false;
    }
    d.called_off = true;
    clear(None, cx);
    true
}

/// The marks in every window but `but` go.
fn clear(but: Option<EntityId>, cx: &mut App) {
    for w in Desk::global(cx).read(cx).workspaces() {
        if Some(w.entity_id()) != but {
            w.update(cx, |w, cx| w.land(None, cx));
        }
    }
}

/// The window's place changed. While the button is down that is a drag: it is watched until it is let go.
pub fn moved(workspace: &Entity<Workspace>, start: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if cx.default_global::<Dragging>().window.is_some() || !native::left_down() {
        return;
    }
    let here = window.window_handle();
    *cx.global_mut::<Dragging>() = Dragging { window: Some(here), called_off: false };
    let workspace = workspace.downgrade();
    window
        .spawn(cx, async move |cx| {
            // Over what the pointer is, since when and where it came to rest; and what is shown.
            let mut over: Option<(EntityId, Landing)> = None;
            // A display with another scale rounds the size a little differently.
            let resized = |now: Size<Pixels>| (now.width - start.size.width).abs() > px(2.0) || (now.height - start.size.height).abs() > px(2.0);
            let (mut since, mut rest) = (Instant::now(), Point::default());
            let mut shown: Option<(Entity<Workspace>, Landing)> = None;
            loop {
                cx.background_executor().timer(TICK).await;
                let down = native::left_down();
                let step = cx.update(|window, cx| {
                    let now = native::place(window);
                    if cx.global::<Dragging>().called_off || resized(now.size) || (now.origin - start.origin).magnitude() <= 8.0 {
                        (over, shown) = (None, None);
                        clear(None, cx);
                        return;
                    }
                    if !down {
                        return;
                    }
                    let hit = native::pointer(window).and_then(|at| {
                        let (to, inside) = Desk::global(cx).update(cx, |d, cx| d.under(at, window, cx))?;
                        let landing = to.read(cx).landing(inside)?;
                        Some((at, to, landing))
                    });
                    let Some((at, to, landing)) = hit else {
                        (over, shown) = (None, None);
                        clear(None, cx);
                        return;
                    };
                    let same = over.as_ref().is_some_and(|(id, l)| *id == to.entity_id() && *l == landing) && (at - rest).magnitude() <= STRAY as f64;
                    if !same {
                        (over, since, rest) = (Some((to.entity_id(), landing)), Instant::now(), at);
                        shown = None;
                    }
                    if native::shift_down(window) || since.elapsed() >= REST {
                        clear(Some(to.entity_id()), cx);
                        to.update(cx, |w, cx| w.land(Some(landing), cx));
                        shown = Some((to, landing));
                    } else {
                        clear(None, cx);
                    }
                });
                if step.is_err() || !down {
                    break;
                }
            }
            // Not through the window: it may be gone by now, with the last program in it.
            AsyncApp::update(&*cx, |cx| {
                *cx.global_mut::<Dragging>() = Dragging::default();
                clear(None, cx);
            });
            let _ = cx.update(|window, cx| {
                let (Some((to, landing)), Some(from)) = (shown.take(), workspace.upgrade()) else { return };
                match landing {
                    Landing::Tabs => {
                        let front = from.read(cx).front().map(|p| p.view.entity_id());
                        let cargos = from.update(cx, |w, cx| w.unload_all(window, cx));
                        for cargo in cargos {
                            desk::hand_over(cargo, &to, Spot::Tab(None), cx);
                        }
                        // The tab that was in front here is the one in front there.
                        if let Some(front) = front {
                            desk::bring(front, &to, cx);
                        }
                    }
                    Landing::Beside(at, side) => {
                        if let Some(cargo) = from.update(cx, |w, cx| w.unload_tab(w.active, window, cx)) {
                            desk::hand_over(cargo, &to, Spot::Beside(at, side), cx);
                        }
                    }
                }
            });
        })
        .detach();
}
