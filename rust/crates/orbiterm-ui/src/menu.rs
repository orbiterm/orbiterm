//! The right-click menus.

use super::{backdrop::{self, BackdropExt}, c, ca, em, line, mono, TEXT};
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

pub enum Item {
    Action { label: SharedString, danger: bool, act: Act },
    /// One of several, with what there is to know of it under its name.
    Choice { label: SharedString, detail: SharedString, on: bool, act: Act },
    /// Shown, but not to be chosen now.
    Off(SharedString),
    Separator,
}

impl Item {
    pub fn new(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Action { label: label.into(), danger: false, act: Rc::new(act) }
    }

    pub fn danger(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Action { label: label.into(), danger: true, act: Rc::new(act) }
    }

    pub fn choice(label: impl Into<SharedString>, detail: impl Into<SharedString>, on: bool, act: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Choice { label: label.into(), detail: detail.into(), on, act: Rc::new(act) }
    }
}

/// An open menu. The view that opened it keeps it and drops it on `DismissEvent`.
pub struct Menu {
    items: Vec<Item>,
    at: Point<Pixels>,
    focus: FocusHandle,
    /// What had the keys: they go back to it.
    before: Option<FocusHandle>,
    picked: Option<usize>,
    /// The chat window's menu: its own look, in this font.
    chat: Option<SharedString>,
}

impl EventEmitter<DismissEvent> for Menu {}

impl Menu {
    pub fn open(items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
        let before = window.focused(cx);
        let menu = cx.new(|cx| Menu { items, at, focus: cx.focus_handle(), before, picked: None, chat: None });
        window.focus(&menu.read(cx).focus.clone(), cx);
        // Else the click that opens it gives the keys to the view it lies over.
        window.prevent_default();
        menu
    }

    /// The look of the chat window's menus (`.mb-menu`): a plain panel, rows of 26 px, in the page's own font.
    pub fn chat_look(&mut self, font: SharedString) {
        self.chat = Some(font);
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window)
            && let Some(before) = self.before.take()
        {
            window.focus(&before, cx);
        }
        cx.emit(DismissEvent);
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let actions: Vec<usize> = (0..self.items.len()).filter(|i| matches!(self.items[*i], Item::Action { .. } | Item::Choice { .. })).collect();
        if actions.is_empty() {
            return;
        }
        let now = self.picked.and_then(|p| actions.iter().position(|a| *a == p));
        let next = match now {
            None if by < 0 => actions.len() - 1,
            None => 0,
            Some(i) => (i as isize + by).rem_euclid(actions.len() as isize) as usize,
        };
        self.picked = Some(actions[next]);
        cx.notify();
    }

    fn row(&self, i: usize, color: Hsla, cx: &mut Context<Self>) -> Stateful<Div> {
        let chat = self.chat.is_some();
        let danger = color == c("red");
        div()
            .id(i)
            .when(!chat, |d| d.px(em(0.8)).py(em(0.35)).rounded(em(0.3)))
            .when(chat, |d| d.flex().items_center().gap(em(6.0 / TEXT)).min_h(em(26.0 / TEXT)).px(em(10.0 / TEXT)).rounded(em(3.0 / TEXT)))
            .cursor_pointer()
            .whitespace_nowrap()
            .text_color(color)
            .when(self.picked == Some(i) && !chat, |d| d.bg(ca("accent", 0.22)).text_color(c("hi")))
            .when(self.picked == Some(i) && chat, |d| if danger { d.bg(ca("red", 0.18)).text_color(c("red-soft")) } else { d.bg(ca("accent", 0.2)).text_color(c("hi")) })
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                // The row the pointer came to may hear of it before the one it left.
                if *over {
                    this.picked = Some(i);
                } else if this.picked == Some(i) {
                    this.picked = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.run(i, window, cx)))
    }

    fn run(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Item::Action { act, .. } | Item::Choice { act, .. }) = self.items.get(i) else { return };
        let act = act.clone();
        self.leave(window, cx);
        window.defer(cx, move |window, cx| act(window, cx));
    }
}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = self.items.iter().enumerate().map(|(i, item)| match item {
            Item::Off(label) => div().px(em(0.8)).py(em(0.35)).whitespace_nowrap().text_color(c("dim")).child(label.clone()).into_any_element(),
            Item::Separator if self.chat.is_some() => div().w_full().h(px(1.0)).my(em(4.0 / TEXT)).bg(ca("dim2", 0.9)).into_any_element(),
            Item::Separator => div().h(px(1.0)).my(em(0.35)).bg(ca("accent", 0.18)).into_any_element(),
            Item::Action { label, danger, .. } => self.row(i, if *danger { c("red") } else { c("txt") }, cx).child(label.clone()).into_any_element(),
            Item::Choice { label, detail, on, .. } => self
                .row(i, c("txt"), cx)
                .flex()
                .gap(em(0.6))
                .child(div().w(em(0.8)).flex_none().text_color(c("accent")).child(if *on { "✓" } else { "" }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(label.clone())
                        .when(!detail.is_empty(), |d| d.child(div().text_size(em(0.85)).text_color(c("dim")).child(detail.clone()))),
                )
                .into_any_element(),
        }).collect();
        if let Some(font) = self.chat.clone() {
            let list = chat_list(self, window, cx).font_family(font).text_size(em(13.0 / TEXT)).line_height(em(13.0 * 1.3 / TEXT)).children(rows);
            return deferred(anchored().position(self.at).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2);
        }
        let list = div()
            .track_focus(&self.focus)
            .key_context("Menu")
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
            .id("menu")
            .max_h(window.viewport_size().height - px(16.0))
            .overflow_y_scroll()
            .min_w(em(14.0))
            .p(em(0.35))
            .flex()
            .flex_col()
            .rounded(em(0.5))
            .border_1()
            .border_color(line())
            .bg(ca("surface", 0.92))
            .shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.2)).blur_radius(px(18.0)), BoxShadow::new(px(0.0), px(14.0), black().opacity(0.6)).blur_radius(px(36.0))])
            .font_family(mono())
            .text_size(em(1.0))
            .children(rows);
        deferred(anchored().position(self.at).snap_to_window_with_margin(px(8.0)).child(list.backdrop(backdrop::MENU.0, backdrop::MENU.1, em(0.5)))).with_priority(2)
    }
}

/// The chat window's menu box: the keys, and the plain panel with its border and shadow.
fn chat_list(menu: &mut Menu, window: &mut Window, cx: &mut Context<Menu>) -> Stateful<Div> {
    div()
        .track_focus(&menu.focus)
        .key_context("Menu")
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
        .id("menu")
        .max_h(window.viewport_size().height - px(16.0))
        .overflow_y_scroll()
        .min_w(em(170.0 / TEXT))
        .max_w(em(260.0 / TEXT))
        .p(em(4.0 / TEXT))
        .flex()
        .flex_col()
        .rounded(em(4.0 / TEXT))
        .border_1()
        .border_color(ca("accent", 0.3))
        .bg(c("panel"))
        .shadow(vec![BoxShadow::new(px(0.0), px(10.0), ca("deep", 0.85)).blur_radius(em(32.0 / TEXT).to_pixels(window.rem_size()))])
}
