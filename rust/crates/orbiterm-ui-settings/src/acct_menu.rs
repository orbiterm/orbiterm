//! The little menu under an account's "..." button in Settings > Claude: rename, the four colours, take it out.

use crate::accounts_pop::badge;
use crate::kit::{sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{c, ca, shape};
use serde_json::{Value, json};
use std::rc::Rc;

pub struct Row {
    pub label: String,
    /// The account with this colour, drawn in front of the label.
    pub swatch: Option<Value>,
    pub bad: bool,
    pub act: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl Row {
    pub fn swatch(account: &Value, hue: &str, initial: &str) -> Value {
        json!({ "hue": hue, "initial": initial, "label": account["label"] })
    }
}

pub struct AcctMenu {
    rows: Vec<Row>,
    /// The menu's top right corner: under the button, at its right edge.
    at: Point<Pixels>,
    focus: FocusHandle,
    before: Option<FocusHandle>,
    picked: Option<usize>,
}

impl EventEmitter<DismissEvent> for AcctMenu {}

impl Focusable for AcctMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AcctMenu {
    pub fn open(rows: Vec<Row>, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<AcctMenu> {
        let before = window.focused(cx);
        let menu = cx.new(|cx| AcctMenu { rows, at, focus: cx.focus_handle(), before, picked: None });
        window.focus(&menu.read(cx).focus.clone(), cx);
        window.prevent_default();
        menu
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window)
            && let Some(before) = self.before.take()
        {
            window.focus(&before, cx);
        }
        cx.emit(DismissEvent);
    }

    fn run(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(i) else { return };
        let act = row.act.clone();
        self.leave(window, cx);
        window.defer(cx, move |window, cx| act(window, cx));
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.rows.len() as isize;
        self.picked = Some(((self.picked.map_or(if by > 0 { -1 } else { 0 }, |p| p as isize) + by).rem_euclid(n)) as usize);
        cx.notify();
    }
}

impl Render for AcctMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows.iter().enumerate().map(|(i, row)| {
            div()
                .id(i)
                .flex()
                .items_center()
                .w_full()
                .line_height(u(12.0))
                .py(u(5.0))
                .px(u(10.0))
                .rounded(u(5.0))
                .cursor(shape::pointer())
                .role(Role::MenuItem)
                .aria_label(row.label.clone())
                .text_color(if row.bad { c("red-soft") } else { c("txt") })
                .when(self.picked == Some(i), |d| d.bg(ca("accent", 0.14)).text_color(if row.bad { c("red-soft") } else { c("hi") }))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over {
                        this.picked = Some(i);
                    } else if this.picked == Some(i) {
                        this.picked = None;
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.run(i, window, cx)))
                .children(row.swatch.as_ref().map(|a| div().mr(u(6.0)).child(badge(a, 13.6, 10.1))))
                .child(row.label.clone())
        });
        let list = div()
            .id("account-menu")
            .track_focus(&self.focus)
            .key_context("Menu")
            .role(Role::Menu)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                match ev.keystroke.key.as_str() {
                    "down" => this.step(1, cx),
                    "up" => this.step(-1, cx),
                    "enter" | "space" => {
                        if let Some(i) = this.picked {
                            this.run(i, window, cx);
                        }
                    }
                    "escape" => this.leave(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.leave(window, cx)))
            .occlude()
            .min_w(u(176.0))
            .p(u(4.0))
            .flex()
            .flex_col()
            .rounded(u(8.0))
            .border_1()
            .border_color(ca("accent", 0.45))
            .bg(ca("surface", 0.97))
            .shadow(vec![BoxShadow { color: black().opacity(0.55), offset: point(px(0.0), px(10.0)), blur_radius: px(28.0), spread_radius: px(0.0), inset: false }])
            .font_family(sans())
            .text_size(u(13.0))
            .children(rows);
        deferred(anchored().position(self.at).anchor(Anchor::TopRight).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2)
    }
}
