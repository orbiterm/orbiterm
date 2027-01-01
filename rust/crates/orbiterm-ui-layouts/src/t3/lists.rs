//! The two lists in the Inbox's place: the folders, and the agents and terminals in them (`mods/t3-lists`).

use super::T3;
use crate::look::{self, Words, ic, ink, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t};
use orbiterm_model::inbox::{Card, Kind, Shelves, State};
use orbiterm_ui::shape::pointer;

fn heading(name: String) -> Div {
    div().flex().flex_none().items_center().h(u(32.0)).px(u(10.0)).words(12.0, 16.0).font_weight(FontWeight::MEDIUM).text_color(ink("dim")).child(name)
}

impl T3 {
    fn space_row(&self, key: &str, name: &str, count: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.spaces.iter().any(|s| s == key);
        let toggled = key.to_owned();
        div()
            .id(SharedString::from(format!("t3-space:{key}")))
            .flex()
            .flex_none()
            .items_center()
            .h(u(32.0))
            .px(u(10.0))
            .gap(u(10.0))
            .rounded(u(8.0))
            .words(13.0, 18.0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink(if on { "foreground" } else { "muted" }))
            .cursor(pointer())
            .role(Role::Button)
            .aria_label(name.to_owned())
            .when(on, |d| d.bg(ink("selected")))
            .when(!on, |d| d.hover(|s| s.bg(ink("hover")).text_color(ink("foreground"))))
            .on_click(cx.listener(move |this, _, _, cx| {
                let was = this.spaces.iter().any(|s| *s == toggled);
                this.spaces.clear();
                if !was {
                    this.spaces.push(toggled.clone());
                }
                cx.notify();
            }))
            .child(look::space_mark(name, 16.0))
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(name.to_owned()))
            .child(div().flex_none().words(12.0, 16.0).font_weight(FontWeight::NORMAL).text_color(ink("dim")).child(count.to_string()))
    }

    fn agent_row(&self, card: &Card, viewed: bool, now: f64, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = card.clone();
        let mark = look::status_mark(card.state, 16.0).unwrap_or_else(|| div().flex().flex_none().items_center().justify_center().size(u(16.0)).child(look::program_mark(&card.program, 14.0, ink("dim"))).into_any_element());
        let time = match card.state {
            State::Working => super::card::took(now - card.begun),
            _ if card.since > 0.0 => super::card::took(now - card.since),
            _ => String::new(),
        };
        div()
            .id(SharedString::from(format!("t3-agent:{}", card.id)))
            .flex()
            .flex_none()
            .items_center()
            .h(u(36.0))
            .px(u(10.0))
            .gap(u(10.0))
            .rounded(u(6.0))
            .cursor(pointer())
            .role(Role::Button)
            .aria_label(card.title.clone())
            .text_color(ink(if viewed { "foreground" } else { "muted" }))
            .when(viewed, |d| d.bg(ink("selected")))
            .when(!viewed, |d| d.hover(|s| s.bg(ink("hover")).text_color(ink("foreground"))))
            .on_click(cx.listener(move |this, _, window, cx| this.open(&open, window, cx)))
            .child(mark)
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(card.title.clone()))
            .child(div().flex_none().words(12.0, 16.0).text_color(ink("dim")).child(time))
    }

    pub(crate) fn lists_view(&mut self, shelves: &Shelves, viewed: Option<&str>, cx: &mut Context<Self>) -> Div {
        let now = now_ms();
        let all = self.cards(cx);
        let spaces = self.all_spaces(cx);
        let rows: Vec<Stateful<Div>> = spaces.iter().map(|(key, name)| self.space_row(key, name, all.iter().filter(|c| c.space == *key && c.kind != Kind::Saved).count(), cx)).collect();
        let live = shelves.pinned.iter().chain(&shelves.out).chain(&shelves.work).chain(shelves.nap.iter().map(|(c, _)| c)).chain(shelves.put.iter().map(|(c, _)| c).filter(|c| c.kind != Kind::Saved));
        let agents: Vec<Stateful<Div>> = live.map(|card| self.agent_row(card, viewed == Some(card.id.as_str()), now, cx)).collect();
        let none = agents.is_empty().then(|| div().px(u(10.0)).py(u(12.0)).words(12.0, 16.0).text_color(ink("dim")).child(t("t3.empty")));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(u(8.0))
            .child(heading(t("t3.spaces")))
            .child(div().id("t3-spaces").flex().flex_col().flex_1().min_h(u(90.0)).overflow_y_scroll().children(rows))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(heading(t("t3.agents")).flex_1())
                    .child(ic(lucide::LAYERS, 14.0, ink("dim")).mr(u(10.0))),
            )
            .child(div().id("t3-agents").flex().flex_col().flex_1().min_h(u(90.0)).overflow_y_scroll().children(agents).children(none))
    }
}
