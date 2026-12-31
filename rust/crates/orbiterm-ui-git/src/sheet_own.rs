//! What LuNiZz and Marcus7z make of the worktree sheets: a float's frame, a title with a line that runs to the edge, notes under
//! dashes, steps with `[ ]` and `[x]`, plain words where the others have small boxes.

use crate::flow::{Line, spaced};
use crate::look::{cpx, u};
use crate::parts_sheet::{Btn, DONE, Mark, art, high};
use gpui::prelude::*;
use gpui::*;
use orbiterm_git::worktrees::StepState;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::{c, ca, line};

/// How wide a sheet is: this face takes more than the others'.
pub fn wider(width: f32) -> f32 {
    if hand::own() { width + 96.0 } else { width }
}

/// The card's frame, whole under a head too.
pub fn card(card: Stateful<Div>) -> Stateful<Div> {
    card.border_1().border_color(line()).as_float()
}

pub fn head(svg: &'static str, title: String, sub: Option<Line>) -> Div {
    let title = div()
        .flex()
        .items_center()
        .gap(u(8.0))
        .text_color(hand::heading(c("hi")))
        .text_size(u(13.0))
        .line_height(high(13.0, 1.45))
        .font_weight(FontWeight::BOLD)
        .child(title)
        .when(hand::characters(), |d| d.child(div().flex_1().min_w(u(8.0)).h(cpx(1.0)).bg(line())));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(12.0))
        .mb(u(16.0))
        .child(art(svg, 24.0, c("orange")))
        .child(div().flex_1().min_w_0().child(title).child(div().mt(u(1.6)).text_size(u(12.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c("txt3")).children(sub)))
}

pub fn label(text: String) -> Div {
    let label = spaced(text, if hand::blocks() { 0.16 } else { 0.0 });
    label.flex_none().text_color(hand::heading(c("hi"))).text_size(u(12.0)).line_height(high(12.0, 1.45)).font_weight(FontWeight::BOLD)
}

/// A box that says something about the whole sheet: between two lines in `color`.
pub fn said(color: Hsla) -> Div {
    div().py(u(9.0)).px(u(if hand::blocks() { 10.0 } else { 2.0 })).border_1().border_color(color).as_field()
}

/// How far a step is: `[ ]` to come, a turning sign now, `[x]` done, `[!]` and `[-]` where it didn't go well.
pub fn step(at: usize, mark: Mark, cx: &App) -> Div {
    let sign = |marks: [&'static str; 2], color: Hsla| div().flex().flex_none().w(cpx(24.0)).justify_center().text_color(color).font_weight(FontWeight::BOLD).child(marks[usize::from(hand::blocks())]);
    match mark {
        Mark::Step(StepState::Now) => div().flex().flex_none().w(cpx(24.0)).justify_center().child(hand::turning(("step", at), hand::on(), cx).text_size(u(12.0))),
        Mark::Step(StepState::Done) => sign(["[x]", "\u{25a0}"], c("accent")),
        Mark::Step(StepState::Todo) => sign(["[ ]", "\u{25a1}"], c("dim")),
        Mark::Step(StepState::Warn) => sign(["[!]", "!"], c("warn")),
        Mark::Bad => sign(["[-]", "\u{d7}"], c("red")),
    }
}

/// A button's look over the sheet's own; what stands in it comes after.
pub fn btn(btn: Stateful<Div>, kind: Btn, off: bool) -> Stateful<Div> {
    let btn = btn.h(u(28.0)).text_size(u(12.0)).font_weight(FontWeight::BOLD).border_color(transparent_black());
    let btn = match kind {
        Btn::Go => btn.as_main_key(),
        Btn::Glass => btn.text_color(c("txt2")).as_key(),
        Btn::Danger => btn.text_color(c("red")).as_key(),
    };
    if off {
        return btn.opacity(0.55);
    }
    btn.hover(move |s| if kind == Btn::Go { s.as_main_key_over() } else { s.as_key_over() })
}

/// It worked: a check between two lines in its colour.
pub fn done(title: String, lines: Vec<AnyElement>) -> AnyElement {
    let title = div().text_color(c("accent")).text_size(u(13.0)).line_height(high(13.0, 1.45)).font_weight(FontWeight::BOLD).child(title);
    let lines = lines.into_iter().map(|l| div().mt(u(1.6)).text_color(c("txt3")).text_size(u(12.0)).line_height(high(12.0, 1.45)).child(l));
    said(c("accent")).flex().items_center().gap(u(12.0)).child(art(DONE, 24.0, c("accent"))).child(div().flex_1().min_w_0().child(title).children(lines)).into_any_element()
}

/// Before a commit as `git log` has it: `*`, or `+` for what isn't one yet.
pub fn commit(new: bool) -> Div {
    let (sign, color) = if new { ("+", "green") } else { ("*", "amber") };
    div().flex_none().font_weight(FontWeight::BOLD).text_color(c(color)).child(sign)
}

/// One of several words to pick from; `hue`: its own colour.
pub fn choice(cell: Stateful<Div>, on: bool, hue: Option<Hsla>) -> Stateful<Div> {
    let cell = cell.flex_none().h(u(24.0)).px(u(10.0)).text_size(u(12.0)).border_1().border_color(transparent_black());
    if on {
        return cell.font_weight(FontWeight::BOLD).as_chosen();
    }
    cell.text_color(hue.unwrap_or(c("txt2")))
}

/// The ground of what is dimmed under a sheet.
pub fn veil(usual: Hsla, alone: bool) -> Hsla {
    hand::either(usual, ca("ink", if alone { 0.4 } else { 0.62 }))
}
