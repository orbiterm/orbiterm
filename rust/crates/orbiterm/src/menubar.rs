//! The menu bar of Windows, where the system has none for a window with no title bar: Alt (pressed and let go alone) shows it over
//! the top of the window, Alt or Esc hides it; so does F10, except in a terminal, whose program may want it (htop, mc). It is drawn
//! from the menus `keys::menus` gives GPUI (the Mac's own bar), opened and walked with the mouse or the arrows, Enter and Esc, the
//! keys of each item at its right.

use crate::desk::{self, Listed};
use crate::keys;
use crate::ui::{c, em, line, mono};
use crate::window::come_up;
use gpui::prelude::*;
use gpui::*;

/// The window's own buttons are at the right: the bar stops before them.
const BUTTONS: f32 = 3.0 * orbiterm_ui::caption::WIDTH;

pub fn enabled() -> bool {
    cfg!(windows)
}

enum Row {
    Line,
    /// It runs an action, or brings a window to the front.
    Item { name: String, keys: String, action: Option<Box<dyn Action>>, window: Option<Listed>, checked: bool, off: bool },
}

struct Drop {
    name: String,
    rows: Vec<Row>,
}

pub struct MenuBar {
    focus: FocusHandle,
    /// What had the keys before the bar: they go back to it.
    back: Option<FocusHandle>,
    shown: bool,
    /// A menu is open under its name.
    open: bool,
    at: usize,
    row: Option<usize>,
    /// Alt is down, and nothing else was touched since it went down: its release shows the bar.
    alt: bool,
    held: bool,
    menus: Vec<Drop>,
    _subs: [Subscription; 2],
}

/// Puts the bar and the keys that show it on the root of a window. Elsewhere than on Windows it does nothing.
pub fn attach(root: Div, window: &mut Window, cx: &mut App) -> Div {
    if !enabled() {
        return root;
    }
    let bar = window.use_keyed_state("menu-bar", cx, MenuBar::new);
    root.capture_key_down({
        let bar = bar.clone();
        move |ev, window, cx| {
            if bar.update(cx, |b, cx| b.key(ev, window, cx)) {
                cx.stop_propagation();
            }
        }
    })
    .on_modifiers_changed({
        let bar = bar.clone();
        move |ev, window, cx| bar.update(cx, |b, cx| b.modifiers(ev, window, cx))
    })
    .capture_any_mouse_down({
        let bar = bar.clone();
        move |_, _, cx| bar.update(cx, |b, _| b.alt = false)
    })
    .child(bar)
}

impl MenuBar {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = [
            // Alt+Tab: the window goes with Alt down, and its release is told only once it is back.
            cx.observe_window_activation(window, |this, window, cx| {
                this.alt = false;
                if this.shown && !window.is_window_active() {
                    this.hide(window, cx);
                }
            }),
            // Alt with a letter that is a shortcut never comes to `key`.
            cx.observe_keystrokes(|this, _, _, _| this.alt = false),
        ];
        MenuBar { focus: cx.focus_handle(), back: None, shown: false, open: false, at: 0, row: None, alt: false, held: false, menus: Vec::new(), _subs: subs }
    }

    fn modifiers(&mut self, ev: &ModifiersChangedEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = ev.modifiers;
        let was = std::mem::replace(&mut self.held, m.alt);
        if !window.is_window_active() {
            self.alt = false;
            return;
        }
        // Alt alone: AltGr is Ctrl and Alt, and Alt with a letter goes to the program as the key it is.
        if m.alt && !was && !m.control && !m.shift && !m.platform {
            self.alt = true;
        } else if !m.alt && was {
            if std::mem::take(&mut self.alt) {
                self.toggle(window, cx);
            }
        } else if m.alt && (m.control || m.shift || m.platform) {
            self.alt = false;
        }
    }

    /// Whether the key was the bar's.
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (k, m) = (ev.keystroke.key.as_str(), ev.keystroke.modifiers);
        if k != "alt" {
            self.alt = false;
        }
        if k == "f10" && !m.modified() && !window.context_stack().iter().any(|c| c.contains("Terminal")) {
            self.toggle(window, cx);
            return true;
        }
        if !self.shown {
            return false;
        }
        match k {
            "escape" if self.open => {
                self.open = false;
                self.row = None;
            }
            "escape" => self.hide(window, cx),
            "left" | "right" => {
                let n = self.menus.len().max(1);
                self.at = (self.at + if k == "right" { 1 } else { n - 1 }) % n;
                self.row = if self.open { self.step(None, 1) } else { None };
            }
            "down" | "up" => {
                if self.open {
                    self.row = self.step(self.row, if k == "down" { 1 } else { -1 });
                } else {
                    self.open = true;
                    self.row = self.step(None, 1);
                }
            }
            "home" | "end" if self.open => self.row = self.step(None, if k == "home" { 1 } else { -1 }),
            "enter" | "space" if self.open => {
                if let Some(row) = self.row {
                    self.run(self.at, row, window, cx);
                }
            }
            "enter" | "space" => {
                self.open = true;
                self.row = self.step(None, 1);
            }
            // The bar has the keys: nothing reaches the program behind it.
            _ => {}
        }
        cx.notify();
        true
    }

    /// The next item that can be chosen from `from`, going `by` (the first or the last without one).
    fn step(&self, from: Option<usize>, by: isize) -> Option<usize> {
        let rows = &self.menus.get(self.at)?.rows;
        let usable: Vec<usize> = (0..rows.len()).filter(|i| matches!(rows[*i], Row::Item { off: false, action: Some(_), .. } | Row::Item { off: false, window: Some(_), .. })).collect();
        let here = from.and_then(|f| usable.iter().position(|u| *u == f));
        match (here, by) {
            (None, b) if b < 0 => usable.last().copied(),
            (None, _) => usable.first().copied(),
            (Some(i), b) => usable.get((i as isize + b).rem_euclid(usable.len() as isize) as usize).copied(),
        }
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown {
            return self.hide(window, cx);
        }
        // The menus as they can be used now.
        keys::sync(cx);
        self.menus = read(cx);
        self.back = window.focused(cx).filter(|f| *f != self.focus);
        (self.shown, self.open, self.at, self.row) = (true, false, 0, None);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.shown, self.open, self.row) = (false, false, None);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn run(&mut self, menu: usize, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Row::Item { action, window: to, off: false, .. }) = self.menus.get(menu).and_then(|m| m.rows.get(row)) else { return };
        let (action, to) = (action.as_ref().map(|a| a.boxed_clone()), to.clone());
        self.hide(window, cx);
        // The keys are back where they were: the action goes to what has them.
        window.defer(cx, move |window, cx| {
            if let Some(action) = action {
                window.dispatch_action(action, cx);
                return;
            }
            match to {
                Some(Listed::Window(to)) if to == window.window_handle() => come_up(window, false, cx),
                Some(Listed::Window(to)) => _ = to.update(cx, |_, window, cx| come_up(window, false, cx)),
                Some(Listed::Closed(session)) => _ = desk::show(&session, window, cx),
                None => {}
            }
        });
    }
}

/// The menus GPUI holds, and the windows of the app at the end of Window's.
fn read(cx: &mut App) -> Vec<Drop> {
    let window_menu = orbiterm_base::t("menu.title.window");
    let titles = desk::titles(cx);
    let menus = cx.get_menus().unwrap_or_default();
    menus
        .into_iter()
        .map(|m| {
            let mut rows: Vec<Row> = m
                .items
                .into_iter()
                .filter_map(|item| match item {
                    OwnedMenuItem::Separator => Some(Row::Line),
                    OwnedMenuItem::Action { name, action, checked, disabled, .. } => {
                        let keys = keys_of(action.as_ref(), cx);
                        Some(Row::Item { name, keys, action: Some(action), window: None, checked, off: disabled })
                    }
                    _ => None,
                })
                .collect();
            if m.name.as_ref() == window_menu {
                rows.push(Row::Line);
                for (name, window) in &titles {
                    rows.push(Row::Item { name: name.clone(), keys: String::new(), action: None, window: Some(window.clone()), checked: false, off: false });
                }
            }
            Drop { name: m.name.to_string(), rows }
        })
        .collect()
}

/// How the keys of an action read: "Ctrl+Shift+N".
fn keys_of(action: &dyn Action, cx: &App) -> String {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let Some(binding) = keymap.bindings_for_action(action).filter(|b| b.action().partial_eq(action)).last() else { return String::new() };
    let Some(stroke) = binding.keystrokes().first() else { return String::new() };
    let (m, key) = (stroke.modifiers(), stroke.key());
    let mut parts: Vec<String> = Vec::new();
    for (on, name) in [(m.control, "Ctrl"), (m.alt, "Alt"), (m.shift, "Shift")] {
        if on {
            parts.push(name.into());
        }
    }
    parts.push(match key {
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDn".into(),
        "escape" => "Esc".into(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k[..1].to_uppercase() + &k[1..],
    });
    parts.join("+")
}

impl Focusable for MenuBar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MenuBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.shown {
            return div().into_any_element();
        }
        let buttons = if window.is_fullscreen() { 0.0 } else { BUTTONS };
        let titles = self.menus.iter().enumerate().map(|(i, menu)| {
            let on = self.at == i;
            div()
                .id(("menu", i))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .h_full()
                .px(em(0.9))
                .cursor_pointer()
                .text_color(c(if on { "hi" } else { "txt" }))
                .when(on, |d| d.bg(orbiterm_ui::hand::pick(if self.open { 0.26 } else { 0.16 })))
                .hover(|s| s.bg(orbiterm_ui::hand::touch(0.16)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    (this.open, this.at, this.row) = (!(this.open && this.at == i), i, None);
                    cx.notify();
                }))
                // With one open, the pointer on another opens that.
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over && this.open && this.at != i {
                        (this.at, this.row) = (i, None);
                        cx.notify();
                    }
                }))
                .child(menu.name.clone())
                .when(on && self.open, |d| d.child(self.drop(i, cx)))
        });
        // Over the whole window: a click anywhere else only puts the bar away.
        let screen = window.viewport_size();
        div()
            .absolute()
            .top_0()
            .left_0()
            .w(screen.width)
            .h(screen.height)
            .track_focus(&self.focus)
            .occlude()
            .font_family(mono())
            .text_size(em(1.0))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.hide(window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, window, cx| this.hide(window, cx)))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right(px(buttons))
                    .h(em(2.2))
                    .flex()
                    .items_center()
                    .bg(c("panel"))
                    .border_b_1()
                    .border_color(line())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(titles),
            )
            .into_any_element()
    }
}

impl MenuBar {
    fn drop(&self, menu: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let rows = self.menus[menu].rows.iter().enumerate().map(|(i, row)| match row {
            Row::Line => div().h(px(1.0)).my(em(0.35)).bg(orbiterm_ui::hand::rim(0.18)).into_any_element(),
            Row::Item { name, keys, checked, off, action, window } => {
                let picked = self.row == Some(i);
                div()
                    .id(("row", i))
                    .flex()
                    .items_center()
                    .gap(em(1.6))
                    .px(em(0.8))
                    .py(em(0.35))
                    .rounded(em(0.3))
                    .whitespace_nowrap()
                    .text_color(c(if *off { "dim" } else { "txt" }))
                    .when(!*off && (action.is_some() || window.is_some()), |d| {
                        d.cursor_pointer()
                            .when(picked, |d| d.bg(orbiterm_ui::hand::pick(0.22)).text_color(c("hi")))
                            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                                // The row the pointer came to may hear of it before the one it left.
                                if *over {
                                    this.row = Some(i);
                                } else if this.row == Some(i) {
                                    this.row = None;
                                }
                                cx.notify();
                            }))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.run(menu, i, window, cx);
                            }))
                    })
                    .child(div().w(em(0.8)).flex_none().text_color(c("accent")).child(if *checked { "\u{2713}" } else { "" }))
                    .child(div().flex_1().child(name.clone()))
                    .child(div().flex_none().text_color(c("dim")).child(keys.clone()))
                    .into_any_element()
            }
        });
        deferred(
            div()
                .absolute()
                .top_full()
                .left_0()
                .occlude()
                .min_w(em(18.0))
                .p(em(0.35))
                .flex()
                .flex_col()
                .rounded(em(0.5))
                .border_1()
                .border_color(line())
                .bg(c("panel"))
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(rows),
        )
        .with_priority(5)
    }
}
