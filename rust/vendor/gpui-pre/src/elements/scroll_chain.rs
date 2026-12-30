//! ORBITERM: where scrolling boxes lie in one another, a turn of the wheel moves one of them, as in a browser: the innermost
//! that can still go that way. A gesture stays with the box it began in until it is over, whatever comes under the pointer.

use crate::{Hitbox, HitboxId, Modifiers, Pixels, Point, ScrollDelta, ScrollEvent, TouchPhase, Window, px};
use scheduler::Instant;
use std::time::Duration;

/// A gesture this soon after the last one goes on with its box (WebKit's `ScrollingTreeLatchingController`).
const PAUSE: Duration = Duration::from_millis(100);

/// The notches of a wheel are one gesture while they come this fast, the pointer stays about where it was and no key is pressed
/// or let go (Chromium's `MouseWheelPhaseHandler`). WebKit looks for the box anew at each notch.
const NOTCHES: Duration = Duration::from_millis(500);
/// The end of a momentum has not come: its box is let go all the same.
const LOST: Duration = Duration::from_millis(500);
const NOTCHES_SLOP: Pixels = px(10.0);

/// What a line of a wheel's notch is: WebKit's `pixelsPerLineStep`, Chromium's `kScrollbarPixelsPerLine` (three lines to a notch).
pub(crate) const LINE: Pixels = if cfg!(windows) { px(100.0 / 3.0) } else { px(40.0) };

/// A box that isn't one of GPUI's own holds the gesture: a terminal, a text field.
const ANOTHER: usize = 0;

#[derive(Default)]
pub(crate) struct ScrollChain {
    /// A box has used the event that is under way.
    taken: bool,
    /// The event under way may give the gesture its box.
    begins: bool,
    /// The fingers are on the trackpad.
    down: bool,
    held: Option<Held>,
    /// The hit test was cut down to the box that holds the gesture.
    cut: bool,
    /// A scroll bar is held: until it is let go nothing is under the pointer.
    pub(crate) bar_is_held: bool,
}

struct Held {
    by: usize,
    at: Instant,
    position: Point<Pixels>,
    modifiers: Modifiers,
}

impl ScrollChain {
    /// Before an event reaches its listeners.
    pub(crate) fn begin(&mut self, event: &ScrollEvent) {
        let now = Instant::now();
        let ago = self.held.as_ref().map(|held| now - held.at);
        let over = match (event.delta, event.touch_phase) {
            (ScrollDelta::Pixels(_), TouchPhase::Started) => {
                self.down = true;
                ago.is_some_and(|ago| ago >= PAUSE)
            }
            // Without a way: the momentum has ended.
            (ScrollDelta::Pixels(delta), TouchPhase::Moved) => {
                // Fingers that only lay there were lifted.
                if delta == Point::default() && self.held.is_none() {
                    self.down = false;
                }
                !self.down && (delta == Point::default() || ago.is_some_and(|ago| ago >= LOST))
            }
            (ScrollDelta::Pixels(_), TouchPhase::Ended | TouchPhase::Cancelled) => {
                self.down = false;
                false
            }
            (ScrollDelta::Lines(_), _) => {
                self.down = false;
                !cfg!(windows)
                    || self.held.as_ref().is_some_and(|held| {
                        let way = event.position - held.position;
                        now - held.at >= NOTCHES
                            || way.x.abs() >= NOTCHES_SLOP
                            || way.y.abs() >= NOTCHES_SLOP
                            || held.modifiers != event.modifiers
                    })
            }
        };
        if over {
            self.held = None;
        }
        if let Some(held) = &mut self.held {
            held.at = now;
        }
        self.taken = false;
        self.begins = match event.delta {
            ScrollDelta::Pixels(delta) => event.touch_phase == TouchPhase::Started && delta != Point::default(),
            ScrollDelta::Lines(_) => cfg!(windows),
        };
        if self.begins && self.held.is_none() {
            self.held = Some(Held { by: usize::MAX, at: now, position: event.position, modifiers: event.modifiers });
        }
    }

    /// After it: `used` when a listener has stopped it. True when the hit test has to be made anew.
    pub(crate) fn finish(&mut self, used: bool) -> bool {
        if let Some(held) = &mut self.held
            && held.by == usize::MAX
        {
            if used {
                held.by = ANOTHER;
            } else {
                self.held = None;
            }
        }
        std::mem::take(&mut self.cut)
    }

    /// Whether fingers lie on the trackpad and it is this box they move, or may move.
    pub(crate) fn fingers_on(&self, id: usize) -> bool {
        self.down && self.held.as_ref().is_none_or(|held| held.by == id)
    }

    pub(crate) fn is_held_by(&self, id: usize) -> bool {
        self.held.as_ref().is_some_and(|held| held.by == id)
    }

    /// Whether the event is still there for this box.
    pub(crate) fn is_open_to(&self, id: usize) -> bool {
        !self.taken && self.held.as_ref().is_none_or(|held| held.by == id || held.by == usize::MAX)
    }

    pub(crate) fn take(&mut self, id: usize) {
        self.taken = true;
        if let Some(held) = &mut self.held {
            held.by = id;
        }
    }
}

/// Fingers were laid on the trackpad and haven't moved yet.
pub(crate) fn lays_fingers(event: &ScrollEvent) -> bool {
    event.touch_phase == TouchPhase::Started && matches!(event.delta, ScrollDelta::Pixels(delta) if delta == Point::default())
}

impl Window {
    /// In the capture phase: when this box holds the gesture, what lies in it or over it doesn't get the event, and it does also
    /// after the pointer has left it.
    pub(crate) fn hold_scroll(&mut self, id: usize, hitbox: HitboxId) {
        if !self.scroll_chain.is_held_by(id) {
            return;
        }
        self.scroll_chain.cut = true;
        let test = &mut self.mouse_hit_test;
        match test.ids.iter().position(|it| *it == hitbox) {
            Some(at) => drop(test.ids.drain(..at)),
            None => {
                test.ids.clear();
                test.ids.push(hitbox);
            }
        }
        test.hover_hitbox_count = test.hover_hitbox_count.min(test.ids.len());
    }

    /// Whether this box may move with the event.
    pub(crate) fn may_scroll(&self, id: usize, hitbox: &Hitbox) -> bool {
        hitbox.should_handle_scroll(self) && self.scroll_chain.is_open_to(id)
    }
}
