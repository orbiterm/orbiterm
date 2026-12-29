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
/// How far a rested pointer may stray before it has to rest again, and how far it may go in a tenth of a second at rest.
const STRAY: f64 = 60.0;
const SLOW: f64 = 4.0;

#[derive(Default)]
struct Dragging {
    window: Option<AnyWindowHandle>,
    called_off: bool,
}
impl Global for Dragging {}

/// How the pointer has rested over what it is over.
#[derive(Default)]
struct Rest {
    /// The window and the terminal in it (none: the window's header), and since when.
    over: Option<((EntityId, Option<EntityId>), Instant)>,
    last: Option<(Point<Pixels>, Instant)>,
    /// Where it was when that began to count.
    counted: Option<Point<Pixels>>,
}

impl Rest {
    /// Whether it counts now: over a header after a moment, over a terminal when it is at rest and well inside too, and from then on
    /// until it strays. With ⇧ at once.
    fn counts(&mut self, at: Point<Pixels>, over: (EntityId, Option<EntityId>), deep: bool, shift: bool) -> bool {
        let now = Instant::now();
        let speed = self.last.replace((at, now)).map_or(f64::MAX, |(from, then)| (at - from).magnitude() / now.duration_since(then).as_secs_f64().max(0.001) / 10.0);
        let header = over.1.is_none();
        let since = self.over.filter(|o| o.0 == over && !shift).map(|o| o.1);
        if since.is_some() && self.counted.is_some_and(|from| header || (at - from).magnitude() <= STRAY) {
            return true;
        }
        let still = since.filter(|_| self.counted.is_none() && (header || deep && speed <= SLOW));
        self.over = Some((over, still.unwrap_or(now)));
        self.counted = still.is_some_and(|since| now.duration_since(since) >= REST).then_some(at);
        shift || self.counted.is_some()
    }
}

/// Where the pointer is, the window under it, what the dragged one would become there, and whether that is well inside.
fn hit(dragged: &WeakEntity<Workspace>, window: &Window, cx: &mut App) -> Option<(Point<Pixels>, Entity<Workspace>, Landing, bool)> {
    let at = native::pointer(window)?;
    let (to, inside) = Desk::global(cx).update(cx, |d, cx| d.under(at, window, true, cx))?;
    let (landing, deep) = to.read(cx).landing(inside)?;
    // As the window can: all its tabs for the tabs, its tab in front for a split.
    let dragged = dragged.upgrade()?;
    let from = dragged.read(cx);
    let can = if matches!(landing, Landing::Beside(..)) { from.can_split_out(cx) } else { from.can_dissolve(cx) };
    can.then_some((at, to, landing, deep))
}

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

/// The window's place changed from `start`, or its title row is pressed. While the button is down that is a drag: it is watched until it
/// is let go.
pub fn moved(workspace: &Entity<Workspace>, start: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if cx.default_global::<Dragging>().window.is_some() || !native::left_down() {
        return;
    }
    let here = window.window_handle();
    *cx.global_mut::<Dragging>() = Dragging { window: Some(here), called_off: false };
    let workspace = workspace.downgrade();
    window
        .spawn(cx, async move |cx| {
            // A display with another scale rounds the size a little differently.
            let resized = |now: Size<Pixels>| (now.width - start.size.width).abs() > px(2.0) || (now.height - start.size.height).abs() > px(2.0);
            let mut rest = Rest::default();
            let mut shown: Option<(Entity<Workspace>, Landing)> = None;
            loop {
                cx.background_executor().timer(TICK).await;
                let down = native::left_down();
                let step = cx.update(|window, cx| {
                    let now = native::place(window);
                    let moved = !cx.global::<Dragging>().called_off && !resized(now.size) && (now.origin - start.origin).magnitude() > 8.0;
                    // Let go: what shows is what happens.
                    if moved && !down {
                        return;
                    }
                    shown = match moved.then(|| hit(&workspace, window, cx)).flatten() {
                        Some((at, to, landing, deep)) => rest.counts(at, (to.entity_id(), landing.over()), deep, native::shift_down(window)).then_some((to, landing)),
                        None => {
                            rest = Rest::default();
                            None
                        }
                    };
                    clear(shown.as_ref().map(|s| s.0.entity_id()), cx);
                    if let Some((to, landing)) = &shown {
                        to.update(cx, |w, cx| w.land(Some(*landing), cx));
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
                    Landing::Tabs(_) | Landing::Middle(_) => desk::pour(&from, &to, window, cx),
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
