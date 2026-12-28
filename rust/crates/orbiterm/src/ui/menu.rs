//! The right-click menus.

use super::{c, ca, em, line, mono};
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

pub enum Item {
    Action { label: SharedString, danger: bool, act: Act },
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
}

/// An open menu. The view that opened it keeps it and drops it on `DismissEvent`.
pub struct Menu {
    items: Vec<Item>,
    at: Point<Pixels>,
    focus: FocusHandle,
    picked: Option<usize>,
}

impl EventEmitter<DismissEvent> for Menu {}

impl Menu {
    pub fn open(items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
        let menu = cx.new(|cx| Menu { items, at, focus: cx.focus_handle(), picked: None });
        window.focus(&menu.read(cx).focus.clone(), cx);
        menu
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let actions: Vec<usize> = (0..self.items.len()).filter(|i| matches!(self.items[*i], Item::Action { .. })).collect();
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

    fn run(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Item::Action { act, .. }) = self.items.get(i) else { return };
        let act = act.clone();
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| act(window, cx));
    }
}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.items.iter().enumerate().map(|(i, item)| match item {
            Item::Off(label) => div().px(em(0.8)).py(em(0.35)).whitespace_nowrap().text_color(c("dim")).child(label.clone()).into_any_element(),
            Item::Separator => div().h(px(1.0)).my(em(0.35)).bg(ca("accent", 0.18)).into_any_element(),
            Item::Action { label, danger, .. } => div()
                .id(i)
                .px(em(0.8))
                .py(em(0.35))
                .rounded(em(0.3))
                .cursor_pointer()
                .whitespace_nowrap()
                .text_color(if *danger { c("red") } else { c("txt") })
                .when(self.picked == Some(i), |d| d.bg(ca("accent", 0.22)).text_color(c("hi")))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    this.picked = over.then_some(i);
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.run(i, window, cx)))
                .child(label.clone())
                .into_any_element(),
        });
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
                    "escape" => cx.emit(DismissEvent),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .occlude()
            .min_w(em(14.0))
            .p(em(0.35))
            .flex()
            .flex_col()
            .rounded(em(0.5))
            .border_1()
            .border_color(line())
            .bg(c("panel"))
            .shadow_lg()
            .font_family(mono())
            .text_size(em(1.0))
            .children(rows);
        deferred(anchored().position(self.at).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2)
    }
}
