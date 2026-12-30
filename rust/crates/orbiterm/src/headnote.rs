//! The line under a terminal's head with something to say, and its buttons after it (the Mac's AccountNoteBar and WorktreeNudgeBar,
//! Windows' `#acctnote`).

use crate::marks::{self, Mark, cut};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, shape};
use gpui::prelude::*;
use gpui::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// A limit is reached.
    Limit,
    /// Little of one is left.
    Low,
    /// The chat went on with another account.
    Went,
    Switching,
    /// Another AI works in the same folder.
    Nudge,
}

impl Kind {
    fn mark(self) -> (Mark, Hsla) {
        match self {
            Kind::Limit => (marks::GAUGE, if cfg!(windows) { c("red-soft") } else { rgb(0xff8a8a).into() }),
            Kind::Low => (marks::GAUGE, c("amber")),
            Kind::Went => (marks::DONE, c("accent-soft")),
            Kind::Switching => (marks::TURN, c("accent-soft")),
            Kind::Nudge => (marks::BRANCH, c("accent-soft")),
        }
    }

    /// The colours of its ground and of the lines over and under it.
    fn grounds(self) -> [Hsla; 3] {
        let tint = match self {
            // Windows has these two in fixed colours.
            Kind::Limit => if cfg!(windows) { rgb(0xff4d4d).into() } else { c("red") },
            Kind::Low => if cfg!(windows) { rgb(0xffc040).into() } else { c("amber") },
            _ => c("accent"),
        };
        let strengths = match self {
            Kind::Limit => [0.08, 0.2, 0.4],
            Kind::Nudge => [0.08, 0.18, 0.35],
            Kind::Went | Kind::Switching if cfg!(windows) => [0.08, 0.2, 0.42],
            _ => [0.06, 0.2, 0.42],
        };
        strengths.map(|k| tint.opacity(k))
    }
}

/// `width`: of the window, in points. The part after the main one is left out where there is little room.
pub fn line(kind: Kind, main: String, rest: &str, spoken: String, width: f32) -> Stateful<Div> {
    let [ground, over, under] = kind.grounds();
    let (mark, ink) = kind.mark();
    let icon = mark.draw(cut(if kind == Kind::Nudge { 12.0 } else { 13.0 }, FontWeight::NORMAL, 13.0, 1.4), ink);
    let rest = if width < 420.0 { "" } else { rest.trim() };
    let id = ElementId::from(SharedString::from(format!("note-{main}")));
    let strong = 0..main.len();
    let whole = if rest.is_empty() { main } else { format!("{main} {rest}") };
    let look = if kind == Kind::Switching && !cfg!(windows) {
        HighlightStyle { color: Some(c("accent-soft")), ..Default::default() }
    } else {
        HighlightStyle { color: Some(c("hi")), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() }
    };
    let text = div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_color(c("txt2")).child(StyledText::new(whole).with_highlights([(strong, look)]));
    let rule = |color: Hsla| div().absolute().left_0().right_0().h(cpx(1.0)).bg(color);
    let bar = div().id(id).relative().flex().flex_none().items_center().w_full().px(cpx(12.0)).bg(ground).font_family(shape::family_of("system")).text_size(cpx(12.0)).aria_label(SharedString::from(spoken));
    let bar = if cfg!(windows) {
        bar.gap(cpx(10.0)).min_h(cpx(34.0)).py(cpx(6.0)).child(icon).child(text.whitespace_nowrap())
    } else {
        // Two lines of text fit in it, three in the higher one of a narrow window.
        let (high, lines) = if width < 700.0 { (50.0, 3) } else { (34.0, 2) };
        bar.gap(cpx(8.0)).h(cpx(high)).child(icon).child(text.line_height(cpx(17.0)).line_clamp(lines))
    };
    bar.child(rule(over).top_0()).child(rule(under).bottom_0())
}

fn button(id: impl Into<ElementId>, title: String, help: Option<String>) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(cpx(6.0))
        .h(cpx(24.0))
        .px(cpx(10.0))
        .rounded(cpx(6.0))
        .cursor_pointer()
        .whitespace_nowrap()
        .aria_label(SharedString::from(title))
        .when_some(help, |d, h| d.tooltip(ui::tip(h)))
}

/// The one that does what the line is about; `disc`: of the account it goes on with.
pub fn go(id: impl Into<ElementId>, title: String, help: Option<String>, disc: Option<Div>) -> Stateful<Div> {
    let to = disc.is_some();
    let button = button(id, title.clone(), help).text_color(c("accent-soft"));
    let button = if cfg!(windows) {
        button.hover(|s| s.bg(ca("accent", 0.14)))
    } else {
        let button = button.font_weight(FontWeight::SEMIBOLD).hover(|s| s.bg(ca("accent", 0.14)).text_color(c("hi")));
        if to { button.pl(cpx(6.0)).bg(ca("accent", 0.12)) } else { button }
    };
    button.children(disc).child(title).child(marks::edge(6.0, c("accent")))
}

/// The one that sends the line away.
pub fn quiet(id: impl Into<ElementId>, title: String, help: Option<String>) -> Stateful<Div> {
    let button = button(id, title.clone(), help).text_color(c("txt3")).child(title);
    if cfg!(windows) { button.hover(|s| s.text_color(c("txt"))) } else { button.px(cpx(6.0)).hover(|s| s.text_color(c("hi"))) }
}
