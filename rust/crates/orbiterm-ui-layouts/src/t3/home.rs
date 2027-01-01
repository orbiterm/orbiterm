//! Home: what the terminals' column shows when none is in front. The next agent, Go to and a new tab are a key away, and
//! so is the app's own dashboard with its orbit map (`mods/t3-home`).

use super::T3;
use crate::look::{self, ic, ink, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_ui::shape::pointer;

fn row(id: &'static str, icon: &'static str, name: String, keys: Option<Div>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(u(32.0))
        .px(u(10.0))
        .gap(u(10.0))
        .rounded(u(8.0))
        .text_color(ink("muted"))
        .cursor(pointer())
        .role(Role::Button)
        .aria_label(name.clone())
        .hover(|s| s.bg(ink("raised")).text_color(ink("foreground")))
        .child(ic(icon, 16.0, ink("dim")))
        .child(div().flex_1().min_w_0().child(name))
        .children(keys)
}

impl T3 {
    pub(crate) fn home(&mut self, cx: &mut Context<Self>) -> Div {
        let next = row("t3-home-next", lucide::LAYERS, t("t3.next"), Some(look::keys("⌘]", "Ctrl+Alt+Shift+J"))).on_click(cx.listener(|this, _, window, cx| this.step(1, window, cx)));
        let go = row("t3-home-go", lucide::SEARCH, t("t3.goto"), Some(look::keys("⌘P", "Ctrl+Alt+Shift+P"))).on_click(cx.listener(|this, _, window, cx| this.open_pick(false, window, cx)));
        let new = row("t3-home-new", lucide::SQUARE_PEN, t("t3.tab.new"), Some(look::keys("⌘T", "Ctrl+Shift+T"))).on_click(cx.listener(|this, _, window, cx| this.open_pick(true, window, cx)));
        let map = row("t3-home-map", lucide::ORBIT, t("t3.map"), None).on_click(cx.listener(|this, _, _, cx| {
            this.map = true;
            cx.notify();
        }));
        div().size_full().flex().items_center().justify_center().rounded(u(8.0)).bg(ink("background")).child(div().flex().flex_col().w_full().max_w(u(320.0)).px(u(16.0)).gap(u(4.0)).child(next).child(go).child(new).child(map))
    }
}
