//! A small picture of the main window in a layout and a theme. Its parts are the layout's own, what is in them is made up: bars
//! for words, so nobody's chats, folders or spending are ever in it.

use super::Area;
use crate::{TEXT, c_of, em, mono, shape};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::layouts::{Board, Worn};
use orbiterm_base::t;
use orbiterm_base::themes::{self, Theme};
use std::sync::Arc;

/// The parts' sizes before anybody changed them, as shares of the window.
const CHATS: f64 = 0.21;
const RIGHT: f64 = 0.23;
const BOTTOM: f64 = 0.27;
/// What the strip of icons takes of the width, and the bars over and under the rest of the height.
const ICONS: f64 = 0.03;
const BARS: f64 = 0.13;

/// What it is drawn with.
struct Pen {
    theme: Arc<Theme>,
    size: f32,
}

/// The picture of the ready layout `of`, as large as its parent. `size`: how large its lines and names are; 1 for a picture some
/// 300 px wide.
pub fn mini(of: &str, worn: &Worn, size: f32) -> Div {
    let theme = themes::all().iter().find(|t| t.spec.id == worn.theme).unwrap_or(&themes::all()[0]).clone();
    let pen = Pen { theme, size };
    if of == "t3" {
        return pen.t3(&worn.board);
    }
    let body = div()
        .flex_1()
        .min_h_0()
        .flex()
        .gap(pen.u(2.5))
        .child(pen.icons())
        .child(div().flex().flex_none().w(relative(worn.board.chats_w.unwrap_or(CHATS) as f32)).child(pen.chats()))
        .child(pen.work(&worn.board));
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(pen.u(2.5))
        .p(pen.u(3.5))
        .overflow_hidden()
        .bg(pen.c("bg"))
        .font_family(mono())
        .child(pen.top())
        .child(body)
        .child(pen.foot())
}

impl Pen {
    fn c(&self, token: &str) -> Hsla {
        c_of(&self.theme, token)
    }

    fn u(&self, css_px: f32) -> Rems {
        em(css_px * self.size / TEXT)
    }

    fn line(&self) -> Hsla {
        self.c("accent").opacity(0.3)
    }

    /// Words: a bar of this share of the width.
    fn words(&self, wide: f32, token: &str) -> Div {
        div().flex_none().w(relative(wide)).h(self.u(1.8)).rounded(self.u(0.9)).bg(self.c(token).opacity(0.75))
    }

    fn row(&self, parts: Vec<Div>) -> Div {
        div().flex().flex_none().items_center().gap(self.u(2.5)).children(parts)
    }

    fn dot(&self, size: f32, token: &str) -> Div {
        div().flex_none().size(self.u(size)).rounded_full().bg(self.c(token))
    }

    fn panel(&self, name: String, rows: Vec<Div>) -> Div {
        let tag = div().flex_none().h_full().px(self.u(2.5)).flex().items_center().bg(self.c("accent")).text_color(self.c("ink")).font_weight(FontWeight::BOLD).text_size(self.u(4.8)).whitespace_nowrap().child(name);
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .border_1()
            .border_color(self.line())
            .bg(self.c("panel"))
            .child(div().flex().flex_none().h(self.u(7.5)).overflow_hidden().border_b_1().border_color(self.line()).child(tag))
            .child(div().flex().flex_col().flex_1().min_h_0().overflow_hidden().gap(self.u(3.0)).px(self.u(3.5)).pt(self.u(4.0)).children(rows))
    }

    fn top(&self) -> Div {
        let figure = |wide: f32| div().flex().flex_col().flex_none().gap(self.u(1.5)).w(self.u(wide)).child(self.words(1.0, "dim")).child(self.words(0.55, "hi"));
        let button = |on: bool| div().flex_none().size(self.u(6.0)).border_1().border_color(self.line()).when(on, |d| d.bg(self.c("accent")));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(self.u(8.0))
            .h(self.u(13.0))
            .px(self.u(5.0))
            .overflow_hidden()
            .border_1()
            .border_color(self.line())
            .bg(self.c("panel"))
            .child(shape::spaced("ORBITERM", 0.12).flex_none().text_color(self.c("title")).font_weight(FontWeight::BOLD).text_size(self.u(6.0)))
            .children([14.0, 16.0, 12.0].map(figure))
            .child(div().flex_1())
            .child(div().flex().flex_none().gap(self.u(2.5)).children([true, false, false].map(button)))
    }

    fn icons(&self) -> Div {
        let icon = |on: bool| div().flex_none().size(self.u(3.5)).rounded(self.u(1.0)).bg(if on { self.c("accent") } else { self.c("dim").opacity(0.5) });
        div().flex().flex_col().flex_none().items_center().gap(self.u(5.5)).w(relative(ICONS as f32)).pt(self.u(5.0)).overflow_hidden().border_1().border_color(self.line()).bg(self.c("panel")).children([true, false, false, false, false, false].map(icon))
    }

    fn foot(&self) -> Div {
        div().flex().flex_none().items_center().justify_between().h(self.u(7.0)).px(self.u(4.0)).border_1().border_color(self.line()).bg(self.c("panel")).child(self.words(0.16, "dim")).child(self.words(0.1, "dim"))
    }

    /// Five chats, the first one waiting for its person.
    fn chats(&self) -> Div {
        let chats = [(0.3, 0.34, "red", 0.7), (0.24, 0.3, "accent", 0.55), (0.34, 0.3, "accent", 0.6), (0.28, 0.26, "cyan", 0.45), (0.32, 0.2, "dim", 0.5)];
        let rows = chats.into_iter().enumerate().map(|(i, (name, state, color, about))| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(self.u(2.5))
                .p(self.u(3.0))
                .border_1()
                .border_color(if i == 0 { self.c("red").opacity(0.7) } else { self.line().opacity(0.18) })
                .child(self.row(vec![self.words(name, "hi"), self.words(state, color)]))
                .child(self.words(about, "dim"))
        });
        self.panel(t("chats.tag"), rows.collect()).size_full()
    }

    /// The map with the right column beside it and the bottom row under both, as `home` draws them.
    fn work(&self, board: &Board) -> Div {
        let wide = 1.0 - ICONS - board.chats_w.unwrap_or(CHATS);
        let right = (board.right_w.unwrap_or(RIGHT) / wide).min(0.9) as f32;
        let bottom = (board.bottom_h.unwrap_or(BOTTOM) / (1.0 - BARS)).min(0.9) as f32;
        let area = |area: Area| {
            let shown = board.shown(area);
            (!shown.is_empty()).then(|| {
                let parts = shown.into_iter().map(|id| {
                    let share = board.share(id, area);
                    let part = self.panel(t(&format!("app.panel.{}", id.trim_start_matches("p-"))), self.inside(id));
                    if share > 0.0 { part.flex_grow(share).flex_basis(px(0.0)) } else { part.flex_none().h(self.u(20.0)) }
                });
                div().flex().flex_none().gap(self.u(2.5)).children(parts)
            })
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(self.u(2.5))
            .child(div().flex_1().min_h_0().flex().gap(self.u(2.5)).child(self.map()).children(area(Area::Right).map(|d| d.flex_col().h_full().w(relative(right)))))
            .children(area(Area::Bottom).map(|d| d.w_full().h(relative(bottom))))
    }

    /// The star with its two rings, and the kinds of calls round it in their colours.
    fn map(&self) -> Div {
        let middle = |d: Div| div().absolute().inset_0().flex().items_center().justify_center().child(d);
        let ring = |size: f32, seen: f32| middle(div().flex_none().size(self.u(size)).rounded_full().border_1().border_color(self.c("green").opacity(seen)));
        let star = self.dot(13.0, "green").shadow(vec![BoxShadow::new(px(0.0), px(0.0), self.c("green").opacity(0.75)).blur_radius(px(18.0 * self.size))]);
        let stations = [(0.5, 0.17, "sky"), (0.78, 0.3, "green"), (0.84, 0.6, "lime"), (0.64, 0.82, "amber"), (0.34, 0.82, "red"), (0.15, 0.6, "magenta"), (0.21, 0.3, "violet")].map(|(x, y, color)| {
            self.dot(4.0, color).absolute().left(relative(x)).top(relative(y)).shadow(vec![BoxShadow::new(px(0.0), px(0.0), self.c(color).opacity(0.8)).blur_radius(px(6.0 * self.size))])
        });
        div().relative().flex_1().min_w_0().h_full().overflow_hidden().border_1().border_color(self.line()).bg(self.c("deep")).child(ring(62.0, 0.16)).child(ring(30.0, 0.4)).child(middle(star)).children(stations)
    }

    /// Orbiterm T3 (Herdr T3's own small picture, `layouts/herdr-t3.svg`, in a window's shape): the list at the left with the
    /// one card that needs its person lit and the shelves at its foot, a tab and its terminal.
    fn t3(&self, board: &Board) -> Div {
        let line = self.c("dock-border");
        let bar = |wide: f32, color: Hsla| div().flex_none().w(relative(wide)).h(self.u(3.0)).rounded(self.u(1.5)).bg(color);
        let card = div().flex().flex_col().flex_none().gap(self.u(3.5)).p(self.u(5.0)).rounded(self.u(4.0)).bg(self.c("dock-selected")).child(bar(0.3, self.c("amber"))).child(bar(0.76, self.c("txt")));
        let shelves = div().flex().flex_col().flex_none().gap(self.u(4.5)).px(self.u(5.0)).children([0.5, 0.62, 0.45].map(|wide| bar(wide, self.c("a8"))));
        let list = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(relative(board.chats_w.map_or(0.38, |w| (w as f32).clamp(0.2, 0.5))))
            .h_full()
            .p(self.u(5.0))
            .border_r_1()
            .border_color(line)
            .bg(self.c("dock-chrome"))
            .child(card)
            .child(div().flex_1())
            .child(shelves);
        let tab = div().flex_none().w(relative(0.3)).h(self.u(7.0)).rounded(self.u(2.5)).bg(self.c("dock-raised"));
        let work = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(self.c("dock-chrome"))
            .child(div().flex().flex_none().items_center().h(self.u(15.0)).px(self.u(5.0)).border_b_1().border_color(line).child(tab))
            .child(div().flex_1().min_h_0().p(self.u(5.0)).child(div().size_full().rounded(self.u(3.5)).border_1().border_color(line).bg(self.c("code-bg"))));
        div().size_full().flex().overflow_hidden().bg(self.c("dock-chrome")).child(list).child(work)
    }

    fn inside(&self, id: &str) -> Vec<Div> {
        match id {
            "p-log" => [("accent", 0.4), ("cyan", 0.55), ("violet", 0.3), ("accent", 0.5), ("green", 0.38), ("cyan", 0.44)].map(|(who, wide)| self.row(vec![self.words(0.14, "dim2"), self.words(0.12, who), self.words(wide, "txt2")])).into(),
            "p-workers" => [(0.45, "accent"), (0.5, "accent")].map(|(wide, color)| self.row(vec![self.words(wide, "txt2"), self.words(0.24, color)])).into(),
            "p-spend" => {
                let sum = self.words(0.4, "amber").h(self.u(4.0));
                [sum].into_iter().chain([0.36, 0.28, 0.42].map(|w| self.row(vec![self.words(w, "txt2"), div().flex_1(), self.words(0.16, "dim")]))).collect()
            }
            "p-call" => vec![self.words(0.24, "red"), self.words(0.7, "txt2"), self.words(0.2, "cyan"), self.words(0.55, "txt2")],
            "p-notes" => [self.words(0.45, "hi").h(self.u(2.6))].into_iter().chain([0.5, 0.62, 0.4, 0.55].map(|w| self.row(vec![div().flex_none().size(self.u(2.6)).border_1().border_color(self.c("accent-soft")), self.words(w, "txt2")]))).collect(),
            "p-files" => [(0.4, 4), (0.32, 3), (0.46, 2)].map(|(w, heat)| self.row([self.words(w, "txt2")].into_iter().chain((0..heat).map(|_| div().flex_none().size(self.u(2.2)).bg(self.c("accent")))).collect())).into(),
            "p-mix" => vec![div().flex().flex_none().h(self.u(3.5)).children([(4.0, "green"), (3.0, "amber"), (2.0, "accent"), (1.0, "sky")].map(|(w, color)| div().flex_grow(w).h_full().bg(self.c(color).opacity(0.8))))],
            _ => vec![self.words(0.66, "sky"), self.words(0.42, "dim"), self.words(0.58, "sky"), self.words(0.36, "dim")],
        }
    }
}
