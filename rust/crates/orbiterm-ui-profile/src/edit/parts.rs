//! The panel's own controls (`.pe-*` of profile.css): buttons, a cross, a field's frame, the lines of text.
use super::*;

/// The words of what is wrong.
pub(super) fn err_ink() -> Hsla {
    if hand::own() { c("red") } else { rgb(0xff8a7a).into() }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Plain,
    Main,
    Danger,
}

/// A button (`.pe-btn`); without `able` it is only shown.
pub(super) fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Kind, able: bool) -> Stateful<Div> {
    let label = label.into();
    let d = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(u(6.0))
        .min_w(u(28.0))
        .h(u(28.0))
        .px(u(12.0))
        .rounded(u(6.0))
        .border_1()
        .text_size(u(13.0))
        .font_weight(if kind == Kind::Main { FontWeight::BOLD } else { FontWeight::MEDIUM })
        .whitespace_nowrap()
        .role(Role::Button)
        .aria_label(label.clone())
        .transition(orbiterm_ui::motion::ms(120).only(&[Fading::Background, Fading::Border, Fading::Text]))
        .child(label);
    if hand::own() {
        let d = d.border_color(transparent_black()).font_weight(FontWeight::BOLD).text_size(u(12.5));
        if !able {
            return hand::resting(d).font_weight(if kind == Kind::Main { FontWeight::NORMAL } else { FontWeight::BOLD });
        }
        let d = match kind {
            Kind::Plain => d.text_color(c("txt2")).as_key(),
            Kind::Main => d.as_main_key(),
            Kind::Danger => d.text_color(c("red")).as_key(),
        };
        return d.cursor(pointer()).tab_index(0).focus_visible(|s| s.shadow(vec![common::around(hand::on())])).hover(move |s| match kind {
            Kind::Plain => s.as_key_over(),
            Kind::Main => s.as_main_key_over(),
            Kind::Danger => s.bg(ca("red", 0.14)),
        });
    }
    let d = match kind {
        Kind::Plain => d.border_color(hand::rim(0.45)).bg(hand::wash(0.07)).text_color(c("accent-pale")),
        Kind::Main if !able => d.border_color(hand::rim(0.45)).text_color(c("accent-soft")),
        Kind::Main => d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")),
        Kind::Danger => d.border_color(ca("red", 0.6)).text_color(c("red")),
    };
    if !able {
        return d.opacity(0.45);
    }
    d.cursor(pointer()).tab_index(0).focus_visible(|s| s.shadow(vec![common::around(c("accent"))])).hover(move |s| match kind {
        Kind::Plain => s.border_color(c("accent")).bg(hand::touch(0.18)).text_color(c("hi")),
        Kind::Main => s.bg(c("accent-soft")),
        Kind::Danger => s.border_color(c("red")).bg(ca("red", 0.14)),
    })
}

/// The buttons at the bottom of the panel and of its questions: a little taller.
pub(super) fn tall(button: Stateful<Div>) -> Stateful<Div> {
    button.h(u(32.0)).px(u(16.0))
}

/// ✕ to close (`.pe-x`) or, with `takes`, to take something away (`.pe-del`).
pub(super) fn cross(id: impl Into<ElementId>, name: String, note: String, takes: bool) -> Stateful<Div> {
    let (size, radius, light, ink) = if hand::own() { (8.0 / 12.5, 0.0, transparent_black(), c("red")) } else if takes { (0.82, 4.0, ca("red", 0.14), c("red")) } else { (0.88, 6.0, ca("accent", 0.14), c("hi")) };
    div()
        .id(id)
        .group("cross")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(28.0))
        .rounded(u(radius))
        .cursor(pointer())
        .role(Role::Button)
        .aria_label(name)
        .tab_index(0)
        .focus_visible(|s| s.shadow(vec![common::around(c("accent"))]))
        .tooltip(tip(note))
        .hover(move |s| s.bg(light))
        .child(icon(orbiterm_ui::icons::CLOSE, size, c("txt3")).group_hover("cross", move |s| s.text_color(ink)))
}

/// The frame of a field (`.pe-field`): lit while it has the keys, red while what is in it is wrong.
#[track_caller]
pub(super) fn field(on: bool, bad: bool) -> Div {
    let edge: Hsla = if bad { err_ink() } else if hand::own() { hand::on() } else { c("accent") };
    div()
        .flex()
        .items_center()
        .gap(u(8.0))
        .h(u(36.0))
        .pl(u(10.0))
        .pr(u(4.0))
        .rounded(u(6.0))
        .border_1()
        .border_color(if on || bad { edge } else if hand::own() { line() } else { ca("accent", 0.4) })
        .transition(orbiterm_ui::motion::ms(120).only(&[Fading::Border]))
        .bg(hand::well(0.35))
        .when(hand::own(), |d| d.pl(u(4.0)))
        .as_field()
        .children(hand::prompt(false).map(|sign| sign.mr_0()))
        .when(on && !hand::own(), |d| d.shadow(vec![BoxShadow { spread_radius: px(3.0), ..light(edge.opacity(0.2), 0.0) }]))
}

pub(super) fn section_head(text: String) -> Div {
    if hand::own() {
        let row = orbiterm_ui::shape::spaced(&common::upper(&text), if hand::blocks() { 0.14 } else { 0.04 }).mb(u(12.0));
        return row.text_color(hand::heading(c("accent"))).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(12.0)).line_height(u(18.0));
    }
    orbiterm_ui::shape::spaced(&common::upper(&text), 0.16).mb(u(12.0)).text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(u(14.0))
}

/// What a field is for, over it.
pub(super) fn label(text: String) -> Div {
    let words = div().mb(u(6.0)).text_color(c("txt")).font_weight(FontWeight::SEMIBOLD).child(text);
    if hand::own() { words.text_color(c("txt2")).font_weight(FontWeight::NORMAL).text_size(u(12.5)) } else { words }
}

/// Small words (12 on 16).
pub(super) fn small() -> Div {
    div().text_size(u(12.0)).line_height(u(16.0))
}

pub(super) fn hint(text: String) -> Div {
    small().mt(u(8.0)).text_color(c("txt3")).child(text)
}

pub(super) fn warn_line(text: String, color: Hsla) -> Div {
    small().flex().items_start().gap(u(6.0)).mt(u(8.0)).text_color(color).child(icon(WARN_SVG, 1.12, color).mt(u(1.0))).child(div().flex_1().min_w_0().child(text))
}
