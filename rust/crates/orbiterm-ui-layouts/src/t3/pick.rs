//! Go to and New: a field over the window's top with the cards and screens to go to, or the folders a new tab can start
//! in (`mods/t3-goto`, `mods/t3-new`).

use super::pops::Pop;
use super::T3;
use crate::host::{self, Ask, Part, Place};
use crate::look::{self, Words, ic, ink, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, Input, MoveDown, MoveUp};
use orbiterm_base::t;
use orbiterm_model::inbox::{Card, Kind};
use orbiterm_ui::shape::pointer;

/// One thing the field can lead to.
enum Go {
    Card(Card),
    /// One of the app's screens.
    Place(Place),
    /// The app's own way to a new chat.
    NewChat,
    /// A shell in a folder: its key and name.
    Shell(String, String),
}

impl Go {
    fn words(&self) -> (String, String) {
        match self {
            Go::Card(c) => (c.title.clone(), c.space_name.clone()),
            Go::Place(place) => (place.name.clone(), t("t3.goto.screen")),
            Go::NewChat => (t("t3.new.chat"), t("t3.new.chat.about")),
            Go::Shell(_, name) => (name.clone(), t("t3.new.shell")),
        }
    }
}

impl T3 {
    pub(crate) fn open_pick(&mut self, new: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.pop = Some(Pop::Pick(new));
        self.picked = 0;
        self.pick.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn pick_rows(&self, new: bool, cx: &mut Context<Self>) -> Vec<Go> {
        let query = self.pick.read(cx).value().trim().to_lowercase();
        let mut rows: Vec<Go> = Vec::new();
        if new {
            rows.push(Go::NewChat);
            rows.extend(self.all_spaces(cx).into_iter().map(|(key, name)| Go::Shell(key, name)));
        } else {
            let shelves = orbiterm_model::inbox::shelve(self.cards(cx), &self.kept, orbiterm_base::now_ms());
            rows.extend(shelves.round().into_iter().cloned().map(Go::Card));
            rows.extend(shelves.nap.into_iter().map(|(c, _)| Go::Card(c)));
            rows.extend(shelves.put.into_iter().map(|(c, _)| Go::Card(c)));
            let places = host::host(cx).map(|h| h.places(cx)).unwrap_or_default();
            rows.extend(places.into_iter().map(Go::Place));
        }
        rows.retain(|row| {
            let (title, sub) = row.words();
            query.is_empty() || title.to_lowercase().contains(&query) || sub.to_lowercase().contains(&query)
        });
        rows
    }

    fn go(&mut self, go: Go, window: &mut Window, cx: &mut Context<Self>) {
        self.pop = None;
        match go {
            Go::Card(card) => self.open(&card, window, cx),
            Go::Place(place) => {
                self.map = place.part == Part::Dashboard;
                host::ask(Ask::Place(place.key), window, cx);
            }
            Go::NewChat => host::ask(Ask::NewChat, window, cx),
            Go::Shell(key, _) => {
                self.map = false;
                host::ask(Ask::NewTab(self.folder(&key, cx), None), window, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn pick_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Pop::Pick(new)) = self.pop else { return };
        let mut rows = self.pick_rows(new, cx);
        if self.picked < rows.len() {
            let go = rows.swap_remove(self.picked);
            self.go(go, window, cx);
        }
    }

    fn pick_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(Pop::Pick(new)) = self.pop else { return };
        let count = self.pick_rows(new, cx).len() as isize;
        if count > 0 {
            self.picked = (self.picked as isize + by).rem_euclid(count) as usize;
            cx.notify();
        }
    }

    /// One thing to go to: its mark, its name over where it is, and its state.
    fn pick_row(&self, i: usize, row: &Go, picked: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (title, sub) = row.words();
        let mark = match row {
            Go::Card(c) => look::space_mark(&c.space_name, 20.0).into_any_element(),
            Go::Shell(_, name) => look::space_mark(name, 20.0).into_any_element(),
            Go::Place(place) => look::place_icon(place.icon, 18.0, ink("muted")),
            Go::NewChat => ic(lucide::SQUARE_PEN, 18.0, ink("muted")).into_any_element(),
        };
        let state = match row {
            Go::Card(c) if c.kind != Kind::Saved => look::status_mark(c.state, 16.0),
            _ => None,
        };
        div()
            .id(("t3-pick", i))
            .flex()
            .flex_none()
            .items_center()
            .h(u(48.0))
            .px(u(12.0))
            .gap(u(12.0))
            .rounded(u(8.0))
            .cursor(pointer())
            .role(Role::Button)
            .aria_label(title.clone())
            .when(picked, |d| d.bg(ink("raised")))
            .hover(|s| s.bg(ink("raised")))
            .on_click(cx.listener(move |this, _, window, cx| {
                let Some(Pop::Pick(new)) = this.pop else { return };
                let mut rows = this.pick_rows(new, cx);
                if i < rows.len() {
                    let go = rows.swap_remove(i);
                    this.go(go, window, cx);
                }
            }))
            .child(div().flex().flex_none().items_center().justify_center().size(u(20.0)).child(mark))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::MEDIUM).child(title))
                    .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().words(12.0, 16.0).text_color(ink("dim")).child(sub)),
            )
            .children(state)
    }

    pub(crate) fn pick_layer(&mut self, new: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.pick_rows(new, cx);
        let picked = self.picked.min(rows.len().saturating_sub(1));
        let list: Vec<Stateful<Div>> = rows.iter().enumerate().map(|(i, row)| self.pick_row(i, row, i == picked, cx)).collect();
        let none = list.is_empty().then(|| div().px(u(12.0)).py(u(20.0)).words(12.0, 16.0).text_color(ink("dim")).text_center().child(t("t3.empty.search")));
        let wide = window.viewport_size().width;
        let panel = div()
            .occlude()
            .flex()
            .flex_col()
            .w(u(576.0).min(wide - u(32.0)))
            .max_h(u(420.0))
            .rounded(u(16.0))
            .border_1()
            .border_color(ink("border"))
            .bg(ink("popover"))
            .shadow_lg()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.pick_step(1, cx)))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.pick_step(-1, cx)))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| this.close_pop(window, cx)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(u(52.0))
                    .px(u(16.0))
                    .gap(u(10.0))
                    .border_b_1()
                    .border_color(ink("border"))
                    .child(ic(lucide::SEARCH, 16.0, ink("dim")))
                    .child(div().flex_1().min_w_0().h(u(36.0)).flex().items_center().child(Input::new(&self.pick)))
                    .child(look::keycap("esc")),
            )
            .child(div().id("t3-pick-list").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().p(u(6.0)).children(list).children(none));
        div()
            .id("t3-pick-ground")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .pt(u(96.0))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_pop(window, cx)))
            .child(panel)
            .into_any_element()
    }
}
