//! ORBITERM: keys that nobody takes scroll, as in a browser: the box around what has the focus, else the one that was pressed
//! last, and if that can't go this way the one it lies in.

use super::{
    scroll_bar::{ScrollState, ScrollTarget, page},
    scroll_motion::Way,
};
use crate::{
    Along, App, Axis, DispatchPhase, FocusId, Hitbox, KeyDownEvent, Keystroke, ListOffset, Modifiers, MouseDownEvent, Point,
    ScrollBars, Window, px,
};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

#[derive(Default)]
pub(crate) struct ScrollKeys {
    /// The boxes under the last press, the outermost first.
    pressed: Vec<Rc<KeyBox>>,
    /// What had the focus after it.
    focus: Option<FocusId>,
    /// The boxes around what has the focus, gathered while the key goes there.
    focused: Vec<Rc<KeyBox>>,
    /// What waited to be drawn before the key.
    waiting: usize,
}

struct KeyBox {
    state: Weak<RefCell<ScrollState>>,
    target: ScrollTarget,
}

#[derive(Clone, Copy)]
enum Far {
    Line,
    Page,
    End,
}

/// Which way a key goes: the axis, back or on, how far. The Mac has Option and Command with the arrows besides.
fn way(stroke: &Keystroke, chromium: bool) -> Option<(Axis, bool, Far)> {
    let held = Modifiers { function: false, ..stroke.modifiers };
    let arrow = match held {
        _ if held == Modifiers::default() => Some(Far::Line),
        _ if !chromium && held == Modifiers::alt() => Some(Far::Page),
        _ if !chromium && held == Modifiers::command() => Some(Far::End),
        _ => None,
    };
    let plain = held == Modifiers::default();
    Some(match stroke.key.as_str() {
        "up" => (Axis::Vertical, true, arrow?),
        "down" => (Axis::Vertical, false, arrow?),
        "left" if held != Modifiers::command() => (Axis::Horizontal, true, arrow?),
        "right" if held != Modifiers::command() => (Axis::Horizontal, false, arrow?),
        "pageup" if plain => (Axis::Vertical, true, Far::Page),
        "pagedown" if plain => (Axis::Vertical, false, Far::Page),
        "home" if plain => (Axis::Vertical, true, Far::End),
        "end" if plain => (Axis::Vertical, false, Far::End),
        "space" if plain || held == Modifiers::shift() => (Axis::Vertical, held.shift, Far::Page),
        _ => return None,
    })
}

impl KeyBox {
    fn go(&self, (axis, back, far): (Axis, bool, Far), window: &mut Window, cx: &mut App) -> bool {
        let Some(state) = self.state.upgrade() else {
            return false;
        };
        // Not a length: most of its rows may not have been measured.
        if let (ScrollTarget::List(list), Far::End, Axis::Vertical) = (&self.target, far, axis) {
            let item_ix = if back { 0 } else { list.item_count() };
            return list.go_to(ListOffset { item_ix, offset_in_item: px(0.0) }, Way::Key, cx);
        }
        let (length, max, chromium) = {
            let state = state.borrow();
            (state.length().along(axis), state.max(), state.chromium())
        };
        let by = match far {
            Far::Line => px(40.0),
            Far::Page => page(length, chromium),
            Far::End => max.along(axis),
        };
        let by = Point::default().apply_along(axis, |_| if back { by } else { -by });
        ScrollState::send(&state, &self.target, by, Way::Key, window, cx)
    }
}

impl Window {
    /// Called while the box is painted: a press on it and a key on its way through it leave its name.
    pub(crate) fn listen_for_scroll_keys(&mut self, hitbox: &Hitbox, state: &Rc<RefCell<ScrollState>>, target: &ScrollTarget) {
        let own = Rc::new(KeyBox { state: Rc::downgrade(state), target: target.clone() });
        let (it, hitbox) = (own.clone(), hitbox.clone());
        self.on_mouse_event(move |_: &MouseDownEvent, phase, window, _| {
            if phase == DispatchPhase::Capture && hitbox.is_hovered(window) {
                window.scroll_keys.pressed.push(it.clone());
            }
        });
        self.on_key_event(move |_: &KeyDownEvent, phase, window, _| {
            if phase == DispatchPhase::Capture {
                window.scroll_keys.focused.push(own.clone());
            }
        });
    }

    pub(crate) fn before_press(&mut self) {
        self.scroll_keys.pressed.clear();
    }

    pub(crate) fn after_press(&mut self) {
        self.scroll_keys.focus = self.focus;
    }

    pub(crate) fn before_key(&mut self, cx: &App) {
        self.scroll_keys.focused.clear();
        self.scroll_keys.waiting = cx.pending_notifications.len();
    }

    /// After a key that nobody stopped. Who draws something anew for it has used it all the same, and a text field gets it later.
    pub(crate) fn scroll_by_key(&mut self, event: &KeyDownEvent, cx: &mut App) {
        let Some(look) = cx.try_global::<ScrollBars>() else {
            return;
        };
        let Some(way) = way(&event.keystroke, look.chromium) else {
            return;
        };
        if self.invalidator.is_dirty() || cx.pending_notifications.len() != self.scroll_keys.waiting || self.takes_text(cx) {
            return;
        }
        let by_focus = self.focus != self.scroll_keys.focus || self.scroll_keys.pressed.is_empty();
        let keys = &mut self.scroll_keys;
        let boxes = std::mem::take(if by_focus { &mut keys.focused } else { &mut keys.pressed });
        if boxes.iter().rev().any(|it| it.go(way, self, cx)) {
            cx.stop_propagation();
        }
        if !by_focus {
            self.scroll_keys.pressed = boxes;
        }
    }

    fn takes_text(&mut self, cx: &mut App) -> bool {
        let Some(mut handler) = self.platform_window.take_input_handler() else {
            return false;
        };
        let takes = handler.accepts_text_input(self, cx);
        self.platform_window.set_input_handler(handler);
        takes
    }
}
