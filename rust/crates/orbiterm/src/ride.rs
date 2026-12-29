//! The terminal windows ride above the dashboard: clicking it never buries them, they go behind other apps with it, step aside while
//! one of its menus is open, and let go of it while it or they are in the Dock. One kept on top of everything (the pin) never rides.

use crate::desk::Desk;
use crate::{native, pin, window};
use gpui::*;

#[derive(Default)]
struct Riders {
    /// A menu or a question of the dashboard is open: the windows wait out of its way.
    aside: bool,
    /// The windows that stepped aside.
    away: Vec<AnyWindowHandle>,
    /// The window that is dragged by its head: it rides again when the button is up.
    dragged: Option<AnyWindowHandle>,
    /// Each window's changes, by its number.
    loops: std::collections::HashMap<isize, Loop>,
}
impl Global for Riders {}

/// What the rules about a window need to know.
#[derive(Clone, Copy, Debug)]
pub struct Rider {
    /// Kept on top of everything: never somebody's child.
    pub pinned: bool,
    /// In the Dock.
    pub minimized: bool,
    /// On the dashboard's display and Space: a child is pulled to its parent's Space, so one elsewhere stays free.
    pub with_main: bool,
}

/// The dashboard as the rules see it.
#[derive(Clone, Copy, Debug)]
pub struct Dash {
    pub shown: bool,
    pub minimized: bool,
    /// A menu or a question of it is open.
    pub aside: bool,
}

/// Whether a window rides the dashboard now (MainWindowController.rejoinRiders): not while the dashboard is gone or in the Dock,
/// not while a menu of it is open, never pinned, never minimized, never from another display or Space.
pub fn should_ride(dash: Dash, w: Rider) -> bool {
    dash.shown && !dash.minimized && !dash.aside && !w.pinned && !w.minimized && w.with_main
}

/// A window of the screen's stack, front to back.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub number: isize,
    /// This app's, or another app's wholly on another display: it may stand between a terminal and the dashboard.
    pub ours: bool,
}

/// Whether a terminal that let go may ride the dashboard again (MainWindowController.rejoinRiders): the pin orders the dashboard and its
/// children as one group, so with another app's window between them it would take the dashboard down behind that window. Both must be
/// seen, and nothing of another app between.
pub fn nothing_between(stack: &[Seen], dash: isize, rider: isize) -> bool {
    let at = |n: isize| stack.iter().position(|s| s.number == n);
    let (Some(d), Some(r)) = (at(dash), at(rider)) else { return false };
    stack[r.min(d) + 1..r.max(d)].iter().all(|s| s.ours)
}

/// Windows takes a window to a bar on the desktop when it is minimized with an owner, and answers each change of an owner with
/// messages of its own: an owner changes only once the messages of a minimize, a restore, a show or a hide have settled this long.
pub const SETTLE: std::time::Duration = std::time::Duration::from_millis(150);

/// A window caught in a loop (windowloop.js): minimized and restored, or hidden and shown, over and over, by Windows and the app
/// answering each other. Its changes are counted over the last 2 s; past 6 it is left alone for 5 s, and the loop's own changes keep it
/// held while they go on.
#[derive(Default)]
pub struct Loop {
    times: std::collections::VecDeque<std::time::Instant>,
    until: Option<std::time::Instant>,
}

impl Loop {
    pub const SPAN: std::time::Duration = std::time::Duration::from_secs(2);
    pub const CAP: usize = 6;
    pub const HOLD: std::time::Duration = std::time::Duration::from_secs(5);

    /// One change of the window at `now`. True only for the change that starts a hold, so the caller acts once per loop.
    pub fn note(&mut self, now: std::time::Instant) -> bool {
        while self.times.front().is_some_and(|t| now.duration_since(*t) >= Self::SPAN) {
            self.times.pop_front();
        }
        self.times.push_back(now);
        if self.times.len() <= Self::CAP {
            return false;
        }
        let starts = self.until.is_none_or(|u| now >= u);
        self.until = Some(now + Self::HOLD);
        starts
    }

    /// Whether the window is being left alone now: no re-owning, no refocusing.
    pub fn held(&self, now: std::time::Instant) -> bool {
        self.until.is_some_and(|u| now < u)
    }
}

/// Runs that are watched from outside show and move no window.
fn hidden() -> bool {
    std::env::var_os("ORBITERM_HIDDEN").is_some()
}

/// The windows with terminals, not the dashboard.
fn windows(cx: &App) -> Vec<(AnyWindowHandle, EntityId)> {
    Desk::try_global(cx).map(|d| d.read(cx).terminal_windows()).unwrap_or_default()
}

/// Once the dashboard is made: its trip to the Dock and back is watched.
pub fn init(main: &Window, cx: &mut App) {
    if hidden() {
        return;
    }
    let (tx, rx) = async_channel::unbounded();
    native::watch_minimize(main, tx);
    let (changes_tx, changes) = async_channel::unbounded();
    native::watch_changes(changes_tx);
    cx.spawn(async move |cx| {
        while rx.recv().await.is_ok() {
            // Windows answers a restore with messages of its own: the owner changes once they have settled.
            if cfg!(windows) {
                loop {
                    cx.background_executor().timer(SETTLE).await;
                    if rx.is_empty() {
                        break;
                    }
                    while rx.try_recv().is_ok() {}
                }
            }
            cx.update(rejoin);
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(number) = changes.recv().await {
            cx.update(|cx| changed(number, cx));
        }
    })
    .detach();
}

/// A minimize, restore, show or hide of a terminal's window: it counts towards a loop, and the one that starts a hold lets the window
/// go of the dashboard, out of the event.
fn changed(number: isize, cx: &mut App) {
    if !cx.default_global::<Riders>().loops.entry(number).or_default().note(std::time::Instant::now()) {
        return;
    }
    cx.defer(move |cx| {
        for (handle, _) in windows(cx) {
            let _ = handle.update(cx, |_, w, _| {
                if native::number(w) == Some(number) {
                    native::release(w);
                }
            });
        }
    });
}

/// Whether the window with this number, or the dashboard, is left alone for a while.
fn held(number: Option<isize>, cx: &mut App) -> bool {
    let now = std::time::Instant::now();
    let loops = &cx.default_global::<Riders>().loops;
    number.is_some_and(|n| loops.get(&n).is_some_and(|l| l.held(now)))
}

/// A new window of terminals: above the dashboard, on top of the others that ride there. While a menu of the dashboard is open it
/// shows over it on the Mac, and waits with the others on Windows.
pub fn opened(handle: AnyWindowHandle, cx: &mut App) {
    if hidden() {
        return;
    }
    // The window may be in the middle of an update.
    cx.defer(move |cx| {
        if cfg!(windows) && cx.default_global::<Riders>().aside {
            return put_away(handle, cx);
        }
        attach(handle, false, cx);
    });
}

/// A window goes for good.
pub fn gone(window: &Window, cx: &mut App) {
    let handle = window.window_handle();
    let riders = cx.default_global::<Riders>();
    riders.away.retain(|w| *w != handle);
    if let Some(n) = native::number(window) {
        riders.loops.remove(&n);
    }
    native::gone(window);
}

/// Windows: the dashboard goes from the screen. The windows let go of it and stay.
pub fn release_all(cx: &mut App) {
    for (handle, _) in windows(cx) {
        let _ = handle.update(cx, |_, w, _| native::release(w));
    }
}

/// A terminal got the keys: it goes on top of the others that ride, unless it let go of the dashboard and has not been taken back
/// (that is `rejoin`'s, with its look at what lies between); and the ones that are free are asked again.
pub fn keyed(handle: AnyWindowHandle, cx: &mut App) {
    if hidden() {
        return;
    }
    cx.defer(move |cx| {
        if !handle.update(cx, |_, w, _| native::loose(w)).unwrap_or(false) {
            attach_now(handle, cx);
        }
        rejoin(cx);
    });
}

/// The Mac: a press on the head of a window of terminals moves it. AppKit moves a child window itself, a few times a second; one that is
/// free goes with the pointer. So it lets go of the dashboard first and rides again once the button is up (ChatWindow.letGoForDrag).
pub fn drag(window: &Window, cx: &mut App) {
    let handle = window.window_handle();
    cx.default_global::<Riders>().dragged = Some(handle);
    native::release(window);
    window.start_window_move();
    cx.spawn(async move |cx| {
        while native::left_down() {
            cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
        }
        cx.update(|cx| {
            cx.default_global::<Riders>().dragged = None;
            attach_now(handle, cx);
        });
    })
    .detach();
}

fn attach_now(handle: AnyWindowHandle, cx: &mut App) {
    let aside = cx.default_global::<Riders>().aside;
    attach(handle, aside, cx);
}

/// Whose pin is set never rides, and floats over the menus as over every app.
fn pinned(handle: AnyWindowHandle, cx: &App) -> bool {
    Desk::try_global(cx).and_then(|d| d.read(cx).in_window(handle)).is_some_and(|w| pin::is(w.entity_id(), cx))
}

fn attach(handle: AnyWindowHandle, aside: bool, cx: &mut App) {
    if cx.default_global::<Riders>().dragged == Some(handle) {
        return;
    }
    let Some(main) = window::main_window(cx).filter(|m| *m != handle) else { return };
    let pinned = pinned(handle, cx);
    let Ok(shown) = main.update(cx, |_, dash, _| native::rideable(dash)) else { return };
    let Ok(minimized) = handle.update(cx, |_, w, _| native::minimized(w)) else { return };
    let dash = Dash { shown, minimized: false, aside };
    if !should_ride(dash, Rider { pinned, minimized, with_main: true }) {
        return;
    }
    // A window in a loop, or the dashboard in one, is left alone.
    let (own, theirs) = (handle.update(cx, |_, w, _| native::number(w)).ok().flatten(), main.update(cx, |_, w, _| native::number(w)).ok().flatten());
    if held(own, cx) || held(theirs, cx) {
        return;
    }
    let taken = main.update(cx, |_, dash, cx| handle.update(cx, |_, w, _| native::ride(w, dash)).unwrap_or(false)).unwrap_or(false);
    // Taken back by the dashboard: one of the changes a loop is made of.
    if taken && cfg!(windows) && let Some(n) = own {
        changed(n, cx);
    }
}

/// The app is in front, or the dashboard is back from the Dock: the windows that let go of it ride it again. Nothing moves: a
/// window that already rides stays, and a pinned or minimized one is left alone.
pub fn rejoin(cx: &mut App) {
    if hidden() || cx.active_window().is_none() {
        return;
    }
    let Some(main) = window::main_window(cx) else { return };
    let mut loose: Vec<(AnyWindowHandle, isize)> = Vec::new();
    for (handle, _) in windows(cx) {
        match handle.update(cx, |_, w, _| native::loose(w).then(|| native::number(w)).flatten()) {
            Ok(Some(number)) => loose.push((handle, number)),
            _ => {
                // Windows has no such list: every window asks.
                if !cfg!(target_os = "macos") {
                    attach_now(handle, cx);
                }
            }
        }
    }
    if loose.is_empty() {
        return;
    }
    let Ok(Some((dash, seen))) = main.update(cx, |_, dash, _| {
        let seen: Vec<Seen> = native::stack(dash)?.into_iter().map(|(number, ours)| Seen { number, ours }).collect();
        Some((native::number(dash)?, seen))
    }) else { return };
    // The one farthest back first, so windows that overlap keep their order.
    let place = |n: isize| seen.iter().position(|s| s.number == n).unwrap_or(usize::MAX);
    loose.sort_by_key(|(_, n)| std::cmp::Reverse(place(*n)));
    for (handle, number) in loose {
        if nothing_between(&seen, dash, number) {
            attach_now(handle, cx);
        }
    }
}

/// Whether this window stepped aside for a menu of the dashboard and is not on the screen now.
pub fn is_away(handle: AnyWindowHandle, cx: &App) -> bool {
    cx.try_global::<Riders>().is_some_and(|r| r.away.contains(&handle))
}

fn put_away(handle: AnyWindowHandle, cx: &mut App) {
    let shown = !pinned(handle, cx) && handle.update(cx, |_, w, _| w.is_visible() && !native::minimized(w)).unwrap_or(false);
    if shown {
        cx.default_global::<Riders>().away.push(handle);
        let _ = handle.update(cx, |_, w, _| native::away(w, true));
    }
}

/// A menu or a question opened on the dashboard, or closed: the windows step out of its way, and come back.
pub fn step_aside(aside: bool, cx: &mut App) {
    if hidden() || cx.default_global::<Riders>().aside == aside {
        return;
    }
    cx.default_global::<Riders>().aside = aside;
    if aside {
        for (handle, _) in windows(cx) {
            put_away(handle, cx);
        }
    } else {
        let back = std::mem::take(&mut cx.default_global::<Riders>().away);
        for handle in back {
            // Windows owns it again before it shows, as the Electron app does; the Mac shows it, then pins it.
            if cfg!(windows) {
                attach_now(handle, cx);
            }
            let _ = handle.update(cx, |_, w, _| native::away(w, false));
            if !cfg!(windows) {
                attach_now(handle, cx);
            }
        }
    }
}
