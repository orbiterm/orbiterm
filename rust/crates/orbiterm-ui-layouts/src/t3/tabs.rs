//! The row over the terminals: where the one in front is, the tabs of what else is open, and the buttons at its end
//! (`mods/t3-tabs`, `mods/t3-toolbar`).

use super::chrome::{drag, lights};
use super::T3;
use crate::host::{self, Ask, Tab};
use crate::look::{self, On, Size, ink, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;

impl T3 {
    /// "folder / chat" for the terminal in front.
    fn crumbs(&self, front: &Tab, cx: &App) -> Div {
        let viewed = self.viewed(cx);
        let card = viewed.and_then(|id| self.cards(cx).into_iter().find(|c| c.id == id));
        let (space, title) = card.map_or_else(|| (String::new(), front.title.clone()), |c| (c.space_name, c.title));
        let word = |text: String, color: &str| div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(ink(color)).child(text);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(u(12.0))
            .font_weight(FontWeight::MEDIUM)
            .children((!space.is_empty()).then(|| word(space, "muted").flex_none().max_w(u(220.0))))
            .children((!title.is_empty() && front.page.is_none()).then(|| div().flex_none().text_color(ink("dim")).child("/")))
            .child(word(title, "foreground"))
    }

    pub(crate) fn tabs_row(&mut self, front: Option<&Tab>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let tabs = self.tabs(cx);
        let at_home = front.is_none_or(|t| t.home);
        let chips: Vec<Stateful<Div>> = tabs
            .iter()
            .enumerate()
            // The Inbox is the way to the terminals; the lists have a tab for each.
            .filter(|(_, tab)| !tab.home && (self.lists || tab.page.is_some()))
            .map(|(i, tab)| self.chip(i, tab.title.clone(), tab.front, false, cx))
            .collect();
        let lead = if at_home && self.map {
            look::button("t3-back", Size::Sm, On::Chrome)
                .child(look::ic(lucide::ARROW_LEFT, 16.0, ink("dim")))
                .child(t("t3.home"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.map = false;
                    cx.notify();
                }))
                .into_any_element()
        } else {
            match front.filter(|t| !at_home && t.page.is_none() && !self.lists) {
                Some(front) => self.crumbs(front, cx).into_any_element(),
                None => div().into_any_element(),
            }
        };
        let plus = self.lists.then(|| {
            look::icon_button("t3-plus", lucide::PLUS, t("t3.tab.new"), Size::Xs, On::Chrome).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(cx.listener(|this, _, window, cx| this.open_pick(true, window, cx)))
        });
        let ends = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(4.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(look::icon_button("t3-details", lucide::SQUARE_MENU, t("t3.details"), Size::Sm, On::Chrome).on_click(cx.listener(|this, _, window, cx| this.toggle_details(window, cx))))
            .child(look::icon_button("t3-panel", lucide::PANEL_RIGHT, t("t3.review"), Size::Sm, On::Chrome).on_click(|_, window, cx| host::ask(Ask::SourceControl, window, cx)));
        let caption = orbiterm_ui::caption::buttons(window, cx);
        let pad = if self.side { 12.0 } else { lights(window) };
        drag(div().flex().flex_none().items_center().h(u(40.0)).pl(u(pad)).gap(u(8.0)))
            .children((!self.side).then(|| self.side_toggle(cx)))
            .child(div().flex().flex_1().min_w_0().items_center().gap(u(8.0)).child(div().flex().flex_1().min_w_0().items_center().child(lead)).child(div().flex().flex_none().items_center().max_w(relative(0.7)).overflow_hidden().gap(u(2.0)).children(chips).children(plus)))
            .child(ends.mr(u(if caption.is_some() { 4.0 } else { 12.0 })))
            .children(caption)
    }
}
