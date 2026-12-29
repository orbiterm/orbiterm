//! ⌃fn with an arrow (F fills, C centres, R goes back) tiles a window of terminals as macOS tiles one, which it doesn't for a window
//! that rides on another (ChatWindow.tile). A second arrow makes a quarter: left, then up, is the top left one.

use super::{Pair, Rect, Size, ns_window};
use gpui::{App, KeyDownEvent, Window};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use std::cell::RefCell;
use std::collections::HashMap;

/// Which half across (-1 the left, 1 the right, 0 both) and up (-1 the bottom, 1 the top, 0 both).
type Tile = (i8, i8);
const GAP: f64 = 8.0;

#[derive(Default)]
struct Tiled {
    /// Its tile, and the place that gave it: once it is somewhere else it is in none.
    now: Option<(Tile, Rect)>,
    before: Option<Rect>,
}

thread_local!(static TILED: RefCell<HashMap<isize, Tiled>> = RefCell::default());

enum To {
    Tile(Tile),
    Middle,
    Back,
}

pub fn tile(ev: &KeyDownEvent, window: &Window, cx: &App) -> bool {
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    // kCGEventSourceStateCombinedSessionState, kCGEventFlagMaskSecondaryFn: an arrow's own event says fn without it being down.
    let held = |mask: u64| unsafe { CGEventSourceFlagsState(0) } & mask != 0;
    let m = ev.keystroke.modifiers;
    if !m.control || m.alt || m.platform || m.shift || !held(0x80_0000) {
        return false;
    }
    let key = ev.keystroke.key.as_str();
    go(window, cx, |(across, up)| {
        Some(match key {
            "left" | "home" => To::Tile((-1, up)),
            "right" | "end" => To::Tile((1, up)),
            "up" | "pageup" => To::Tile((across, 1)),
            "down" | "pagedown" => To::Tile((across, -1)),
            "f" => To::Tile((0, 0)),
            "c" => To::Middle,
            "r" => To::Back,
            _ => return None,
        })
    })
}

/// The window fills the screen, or goes back from that.
pub fn fill(window: &Window, cx: &App) {
    let filled = super::number(window).is_some_and(|n| TILED.with_borrow(|all| all.get(&n).is_some_and(|t| t.before.is_some() && t.now.is_some_and(|(tile, at)| tile == (0, 0) && frame(window) == Some(at)))));
    go(window, cx, |_| Some(if filled { To::Back } else { To::Tile((0, 0)) }));
}

/// The window goes for good.
pub(super) fn gone(number: isize) {
    TILED.with_borrow_mut(|all| all.remove(&number));
}

fn frame(window: &Window) -> Option<Rect> {
    unsafe { Some(msg_send![ns_window(window)?, frame]) }
}

/// `to` says where to from the tile the window is in. False: nowhere.
fn go(window: &Window, cx: &App, to: impl FnOnce(Tile) -> Option<To>) -> bool {
    let (Some(number), Some(own)) = (super::number(window), frame(window)) else { return false };
    let Some(room) = room(window) else { return false };
    TILED.with_borrow_mut(|all| {
        let kept = all.entry(number).or_default();
        kept.now = kept.now.filter(|(_, at)| *at == own);
        let Some(to) = to(kept.now.map_or((0, 0), |n| n.0)) else { return false };
        let place = match to {
            To::Tile(tile) => {
                let at = place(tile, room);
                if kept.now.replace((tile, at)).is_none() {
                    kept.before = Some(own);
                }
                Some(at)
            }
            To::Middle => {
                kept.now = None;
                let (Rect(at, all), size) = (room, own.1);
                Some(Rect(Pair(at.0 + (all.0 - size.0) / 2.0, at.1 + (all.1 - size.1) / 2.0), size))
            }
            To::Back => kept.before.take().inspect(|_| kept.now = None),
        };
        if let Some(place) = place {
            move_to(window, place, cx);
        }
        true
    })
}

/// What the menu bar and the Dock leave of the window's screen.
fn room(window: &Window) -> Option<Rect> {
    unsafe {
        let own: *mut AnyObject = msg_send![ns_window(window)?, screen];
        let screen = if own.is_null() { msg_send![class!(NSScreen), mainScreen] } else { own };
        (!screen.is_null()).then(|| msg_send![screen, visibleFrame])
    }
}

fn place((across, up): Tile, Rect(at, size): Rect) -> Rect {
    // Half the gap around all, and half of it around each.
    let part = |half: i8, start: f64, long: f64| {
        let (start, long) = (start + GAP / 2.0, long - GAP);
        let (start, long) = if half == 0 { (start, long) } else { (start + if half > 0 { long / 2.0 } else { 0.0 }, long / 2.0) };
        (start + GAP / 2.0, long - GAP)
    };
    let ((x, width), (y, height)) = (part(across, at.0, size.0), part(up, at.1, size.1));
    Rect(Pair(x, y), Size(width, height))
}

/// After what is going on now: the window tells of each step on the way, and GPUI must be free to hear it.
fn move_to(window: &Window, place: Rect, cx: &App) {
    // SAFETY: the window is kept until it is there.
    let Some(own) = (unsafe { ns_window(window).and_then(|w| Retained::retain(w)) }) else { return };
    cx.foreground_executor()
        .spawn(async move {
            let _: () = unsafe { msg_send![&*own, setFrame: place, display: true, animate: true] };
        })
        .detach();
}
