//! The parts of the chats panel that the two themes with a hand of their own put together otherwise: a part's name, a chat's row in a
//! tree, and a chat's card as a trade.

use super::*;
use orbiterm_ui::hand;
use orbiterm_ui::shape::{self, Hand};

/// How far a chat's row stands from its folder's left edge: the tree's branch lies there.
pub(super) const BRANCH: f32 = 24.0;

/// One of the theme's own icons by its name, `side` px large.
pub(super) fn drawn(name: &str, side: f32, color: Hsla) -> Option<Svg> {
    ui::glyphs::named(name).map(|own| svg().data(own.as_bytes()).cells(ui::glyphs::cells()).flex_none().size(cpx(side)).text_color(color))
}

/// Where a part of the list begins: `── ON THE MAP 4 ─────`, or a violet square before white letters far apart. `end` stands at the right.
pub(super) fn part(name: &str, count: Option<String>, end: Option<AnyElement>) -> Div {
    let characters = shape::hand() == Hand::Characters;
    let name = shape::upper(name);
    let mark = match characters {
        true => div().flex_none().text_color(ui::hair()).child("\u{2500}\u{2500}"),
        false => div().flex_none().size(cpx(6.0)).bg(c("violet")),
    };
    let rest = div().flex_1().h(cpx(1.0));
    div()
        .flex()
        .items_center()
        .gap(em(if characters { 0.43 } else { 0.77 }))
        .pt(em(0.86))
        .pb(em(0.34))
        .text_size(em(0.86))
        .text_color(hand::heading(c("txt3")))
        .child(mark)
        .child(div().flex_none().font_weight(FontWeight::BOLD).child(shape::spaced(&name, if characters { 0.04 } else { 0.3 })))
        .when_some(count, |d, n| d.child(div().flex_none().text_color(c("txt3")).child(shape::spaced(&n, 0.04))))
        .child(if characters { rest.bg(ui::hair()) } else { rest })
        .children(end)
}

/// A row in LuNiZz's tree: down the folder's left side, one across to each row, the last one closing the corner.
pub(super) fn branch(row: AnyElement, last: bool) -> AnyElement {
    if shape::hand() != Hand::Characters {
        return row;
    }
    let down = div().absolute().left(cpx(4.0)).top_0().w(cpx(1.0)).bg(hand::tree());
    let down = if last { down.h(relative(0.5)) } else { down.bottom_0() };
    let across = div().absolute().left(cpx(4.0)).top(relative(0.5)).w(cpx(11.0)).h(cpx(1.0)).bg(hand::tree());
    div().relative().child(row).child(down).child(across).into_any_element()
}

/// The ground of a row, and what tells that it is in front.
pub(super) fn ground(row: Stateful<Div>, selected: bool, front: bool) -> Stateful<Div> {
    if selected {
        return row.bg(ca("accent", 0.16));
    }
    if !front {
        return row.hover(|s| s.bg(hand::touch(0.07)));
    }
    let edge = div().absolute();
    row.bg(hand::pick(0.3)).child(match shape::hand() {
        Hand::Blocks => edge.inset_0().border_1().border_color(hand::on().opacity(0.7)),
        _ => edge.right_0().top_0().bottom_0().w(cpx(2.0)).bg(hand::on()),
    })
}

/// The state in words: a plain word in its colour, or a filled tag.
pub(super) fn state_word(word: &str, color: Hsla) -> Div {
    let word = div().flex_none().text_size(em(0.8)).line_height(relative(1.5)).font_weight(FontWeight::BOLD).child(shape::upper(word));
    if shape::hand() == Hand::Blocks { word.px(cpx(5.0)).bg(color).text_color(c("ink")) } else { word.text_color(color) }
}

/// Which AI, where it isn't Claude: `codex`, `[codex]`.
pub(super) fn ai_word(name: &str) -> Div {
    let name = name.to_lowercase();
    let word = div().flex_none().text_size(em(0.86));
    if shape::hand() == Hand::Blocks { word.text_color(c("violet")).child(format!("[{name}]")) } else { word.text_color(c("txt3")).child(name) }
}

impl ChatsView {
    /// A card in Marcus7z: its letter, its name, how it stands and since when; its money and its numbers, what it is on, its chart and
    /// how full it is; its warnings and its folder.
    pub(super) fn trade(&self, s: &SessionView, hub: &Hub, clash: Option<&Vec<String>>, shown: bool, fav: bool, cx: &Context<Self>) -> Div {
        let color = cards::stripe(&s.status);
        let folded = self.collapsed.contains(&s.id);
        let letter = s.name.trim().chars().next().map(|l| shape::upper(&l.to_string())).unwrap_or_default();
        let small = |d: Div| d.flex_none().font_weight(FontWeight::BOLD).text_color(c("ink")).bg(color);
        let since = (s.status != "ended").then(|| fmt::clock(Hub::since(s)));
        let head = div()
            .flex()
            .items_center()
            .gap(cpx(7.0))
            .child(small(div().flex().items_center().justify_center().w(cpx(18.0)).h(cpx(16.0)).text_size(cpx(11.0)).line_height(cpx(16.0))).child(letter))
            .child(one_line(s.name.clone()).text_color(c("hi")).font_weight(FontWeight::BOLD))
            .when(fav, |d| d.child(self.star()))
            .child(small(div().px(cpx(6.0)).py(cpx(1.0)).text_size(em(0.82)).whitespace_nowrap()).child(shape::spaced(&t(&format!("app.status.{}", s.status)), 0.06)))
            .child(div().flex_1())
            .children(since.map(|text| div().flex_none().text_color(c("txt3")).text_size(em(0.9)).child(text)))
            .child(self.lights(s, cx).gap(cpx(3.0)).mr(cpx(-2.0)).opacity(0.6).group_hover("card", |s| s.opacity(1.0)));
        let card = div().flex().flex_col().gap(cpx(4.0)).child(head);
        if folded {
            return card;
        }
        let kind = self.place(s, shown);
        let folder = div()
            .flex()
            .items_center()
            .gap(cpx(7.0))
            .child(self.path_line(s).flex_1())
            .when(!kind.is_empty(), |d| d.child(div().flex_none().text_color(c("txt3")).text_size(em(0.88)).child(kind)));
        card.child(self.figures(s))
            .child(self.title_line(s))
            .child(self.action_line(s))
            .child(div().h(cpx(20.0)).mt(cpx(4.0)).child(hand::dots(s.spark.iter().map(|v| *v as f64).collect(), hub.hue(&s.id), false)))
            .child(self.context_line(s))
            .children(self.agents_line(s))
            .children(self.flags(s, clash, cx))
            .children(self.changes_chip(s, cx))
            .child(folder)
    }
}
