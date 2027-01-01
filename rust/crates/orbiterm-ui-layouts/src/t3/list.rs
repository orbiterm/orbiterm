//! The Inbox: its search and buttons, the cards to look at, and at its foot the shelves of the ones at work, asleep and
//! settled (`mods/t3-inbox/filter.js`, `list-view.js`).

use super::pops::Pop;
use super::{Shelf, T3};
use crate::host::{self, Ask};
use crate::look::{self, On, Size, Words, ic, ink, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::Input;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_model::inbox::{self, Shelves};
use orbiterm_ui::shape::pointer;

impl T3 {
    /// The search field with the three buttons beside it.
    fn filter(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let clear = (!self.query.is_empty()).then(|| {
            look::icon_button("t3-clear", lucide::X, t("t3.search.clear"), Size::Micro, On::Chrome).on_click(cx.listener(|this, _, window, cx| {
                this.search.update(cx, |s, cx| s.set_value("", window, cx));
                this.query.clear();
                cx.notify();
            }))
        });
        let picked = !self.spaces.is_empty();
        let by_space = look::icon_button("t3-by-space", lucide::LIST_FILTER, t("t3.filter"), Size::Sm, On::Chrome).on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
            this.pop = Some(Pop::Filter(ev.position()));
            cx.notify();
        }));
        let _ = window;
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(u(32.0))
            .mx(u(8.0))
            .gap(u(4.0))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h(u(32.0))
                    .px(u(8.0))
                    .gap(u(8.0))
                    .rounded(u(6.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(ic(lucide::SEARCH, 16.0, ink("dim")))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.search)))
                    .children(clear),
            )
            .child(if picked { look::lit(by_space, On::Chrome) } else { by_space })
            .child(look::icon_button("t3-new-space", lucide::FOLDER_PLUS, t("t3.space.new"), Size::Sm, On::Chrome).on_click(|_, window, cx| host::ask(Ask::NewChat, window, cx)))
            .child(look::icon_button("t3-new-tab", lucide::SQUARE_PEN, t("t3.tab.new"), Size::Sm, On::Chrome).on_click(cx.listener(|this, _, window, cx| this.open_pick(true, window, cx))))
    }

    /// A shelf's head: its name, how many it holds, and whether it is open.
    fn shelf_head(&self, shelf: Shelf, name: String, count: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.open[shelf as usize];
        div()
            .id(("t3-shelf", shelf as usize))
            .flex()
            .flex_none()
            .items_center()
            .h(u(32.0))
            .mx(u(2.0))
            .px(u(8.0))
            .gap(u(8.0))
            .rounded(u(6.0))
            .words(12.0, 16.0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink("dim"))
            .cursor(pointer())
            .role(Role::Button)
            .aria_label(name.clone())
            .hover(|s| s.text_color(ink("foreground")))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_shelf(shelf, cx)))
            .child(name)
            .child(div().font_weight(FontWeight::NORMAL).child(count.to_string()))
            .child(div().flex_1())
            .child(ic(if open { lucide::CHEVRON_DOWN } else { lucide::CHEVRON_RIGHT }, 12.0, ink("dim")))
    }

    /// What an empty list says, with the way back out of a choice that emptied it.
    fn nothing(&self, cx: &mut Context<Self>) -> Div {
        let only = match self.spaces.as_slice() {
            [one] => self.all_spaces(cx).into_iter().find(|(key, _)| key == one).map(|(_, name)| name),
            _ => None,
        };
        let says = if !self.query.trim().is_empty() {
            t("t3.empty.search")
        } else if let Some(name) = &only {
            tp("t3.empty.space", &[("space", name)])
        } else if !self.spaces.is_empty() {
            t("t3.empty.search")
        } else {
            t("t3.empty")
        };
        let all = (!self.spaces.is_empty()).then(|| {
            look::button("t3-all-spaces", Size::Xs, On::Chrome).mt(u(8.0)).child(t("t3.empty.all")).on_click(cx.listener(|this, _, _, cx| {
                this.spaces.clear();
                cx.notify();
            }))
        });
        div().flex().flex_col().items_center().px(u(8.0)).py(u(24.0)).words(12.0, 16.0).text_color(ink("dim")).child(div().text_center().child(says)).children(all)
    }

    pub(crate) fn inbox(&mut self, shelves: &Shelves, viewed: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let now = now_ms();
        let is = |id: &str| viewed == Some(id);
        let mut top: Vec<AnyElement> = Vec::new();
        for card in shelves.pinned.iter().chain(&shelves.out) {
            top.push(self.card(card, is(&card.id), now, cx));
        }
        let mut foot: Vec<AnyElement> = Vec::new();
        if !shelves.work.is_empty() {
            foot.push(self.shelf_head(Shelf::Working, t("t3.shelf.working"), shelves.work.len(), cx).into_any_element());
            if self.open[Shelf::Working as usize] {
                foot.push(div().flex().flex_col().gap(u(5.0)).children(shelves.work.iter().map(|card| self.card(card, is(&card.id), now, cx)).collect::<Vec<_>>()).into_any_element());
            }
        }
        if !shelves.nap.is_empty() {
            foot.push(self.shelf_head(Shelf::Snoozed, t("t3.shelf.snoozed"), shelves.nap.len(), cx).into_any_element());
            if self.open[Shelf::Snoozed as usize] {
                foot.extend(shelves.nap.iter().map(|(card, until)| self.slim(card, 0.0, Some(*until), now, cx)));
            }
        }
        if !shelves.put.is_empty() {
            foot.push(self.shelf_head(Shelf::Settled, t("t3.shelf.settled"), shelves.put.len(), cx).into_any_element());
            if self.open[Shelf::Settled as usize] {
                foot.extend(shelves.put.iter().take(self.limit).map(|(card, at)| self.slim(card, *at, None, now, cx)));
                let more = shelves.put.len().saturating_sub(self.limit).min(inbox::MORE);
                if more > 0 {
                    foot.push(
                        div()
                            .id("t3-more")
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(u(36.0))
                            .px(u(8.0))
                            .gap(u(10.0))
                            .rounded(u(6.0))
                            .text_color(ink("dim"))
                            .cursor(pointer())
                            .role(Role::Button)
                            .hover(|s| s.bg(ink("hover")).text_color(ink("foreground")))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.limit += inbox::MORE;
                                cx.notify();
                            }))
                            .child(ic(lucide::CHEVRON_DOWN, 16.0, ink("dim")))
                            .child(super::counted("t3.more", more))
                            .into_any_element(),
                    );
                }
            }
        }
        // As theirs: only a list with nothing at all says so.
        let empty = (top.is_empty() && foot.is_empty()).then(|| self.nothing(cx));
        div().flex().flex_col().flex_1().min_h_0().child(self.filter(window, cx)).child(
            div().id("t3-list").flex_1().min_h_0().overflow_y_scroll().child(
                div()
                    .flex()
                    .flex_col()
                    .min_h_full()
                    .px(u(8.0))
                    .pt(u(8.0))
                    .pb(u(4.0))
                    .child(div().flex().flex_col().gap(u(5.0)).children(top))
                    .children(empty)
                    .child(div().flex_1().min_h(u(8.0)))
                    .children(foot),
            ),
        )
    }
}
