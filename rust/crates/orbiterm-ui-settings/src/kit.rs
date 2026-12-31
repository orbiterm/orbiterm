//! The parts Settings' panes are made of: a group's heading and box, a line of settings, its controls, the notes, the fold. Sizes are
//! the page's own (settings.css), in its pixels; labels and hints stand in the system's font, headings and values in the app's.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_ui::hand;
use orbiterm_ui::notice::light;
use orbiterm_ui::scope::{cpx, zoom};
use orbiterm_ui::motion::{ms, toward};
use orbiterm_ui::shape::Hand;
use orbiterm_ui::{c, ca, em, layer, mono, shape};
use std::rc::Rc;
use std::time::Duration;

pub(crate) mod own;

/// A size in the page's pixels, larger with the app's text.
pub fn u(size: f32) -> Rems {
    em(size / orbiterm_ui::TEXT)
}

pub use crate::links::{linked, sentence};
pub use orbiterm_ui::shape::sans;

/// The hints and notes: `0.78rem`.
const SMALL: f32 = 12.48;

/// A group: its heading over a box with its rows.
pub fn group(title: impl Into<SharedString>, rows: Vec<AnyElement>) -> Div {
    group_of(title, bx(rows))
}

pub fn group_of(title: impl Into<SharedString>, bx: Div) -> Div {
    if hand::own() {
        return own::group(&title.into(), bx, None);
    }
    div().flex().flex_col().mt(u(20.0)).child(heading(title)).child(bx)
}

/// The group at the end of a page that deletes something: red, and with more room over it.
pub fn group_danger(title: impl Into<SharedString>, bx: Div) -> Div {
    if hand::own() {
        return own::group(&title.into(), bx, Some(c("red")));
    }
    div().flex().flex_col().mt(u(30.0)).child(heading(title).text_color(c("red"))).child(bx.border_color(ca("red", 0.4)).bg(ca("red", 0.05)))
}

/// The rounded box around rows, a hairline between two of them.
pub fn bx(rows: Vec<AnyElement>) -> Div {
    bx_of(52.0, rows)
}

/// The same for rows of another least height, the hairline over them counted in.
pub fn bx_of(least: f32, rows: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .px(u(16.0))
        .rounded(u(10.0))
        .border_1()
        .border_color(hand::rim(0.2))
        .bg(hand::well(0.24))
        .when(hand::own(), own::ground)
        .children(rows.into_iter().enumerate().map(|(i, r)| {
            let row = div().relative().flex().flex_col().min_h(u(least));
            row.when(i > 0, |d| if hand::own() { d.children(hand::parting()) } else { d.border_t_1().border_color(hand::rim(0.11)) }).child(r)
        }))
}

fn heading(title: impl Into<SharedString>) -> Div {
    caps(&title.into()).mb(u(8.0)).ml(u(2.0))
}

/// Small spaced capitals in the accent: what a heading is written in.
pub fn caps(title: &str) -> Div {
    caps_plain(title).text_color(c("accent"))
}

/// `caps` in the colour of what it stands in.
fn caps_plain(title: &str) -> Div {
    let size = u(11.0);
    shape::spaced(&shape::upper(title), 0.16).font_family(mono()).font_weight(FontWeight::BOLD).text_size(size).line_height(relative(1.2))
}

/// The smaller words under a line's name.
pub fn hint(text: impl Into<SharedString>) -> Div {
    div().text_color(c("txt3")).font_weight(FontWeight::NORMAL).text_size(u(SMALL)).line_height(relative(1.4)).child(text.into())
}

/// What a line is, with the hint under it.
pub fn label(title: impl IntoElement, words: impl Into<SharedString>) -> Div {
    let words: SharedString = words.into();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(u(3.0))
        .font_family(sans())
        .font_weight(match shape::hand() {
            Hand::Usual => FontWeight::MEDIUM,
            Hand::Characters => FontWeight::NORMAL,
            Hand::Blocks => FontWeight::BOLD,
        })
        .child(div().text_color(c("txt")).text_size(u(14.0)).line_height(relative(1.45)).child(title))
        .when(!words.is_empty(), |d| d.child(hint(words)))
}

/// One line: its label at the left, its control at the right.
pub fn line_of(label: Div, control: impl IntoElement) -> Div {
    div().flex().flex_1().items_center().gap(u(20.0)).py(u(10.0)).child(label).child(div().flex_none().flex().items_center().gap(u(12.0)).child(control))
}

pub fn line(title: impl IntoElement, hint: impl Into<SharedString>, control: impl IntoElement) -> Div {
    line_of(label(title, hint), control)
}

/// A line that belongs to the one above: its label a step in, behind a thin rule.
pub fn sub(title: impl IntoElement, hint: impl Into<SharedString>, control: impl IntoElement) -> Div {
    if hand::own() {
        return line_of(own::branch(label(title, hint)), control);
    }
    line_of(label(title, hint).pl(u(14.0)).border_l_2().border_color(hand::rim(0.3)), control)
}

/// A small note under a box.
pub fn note(text: impl IntoElement) -> Div {
    div().mt(u(10.0)).mx(u(2.0)).font_family(sans()).text_color(c("txt3")).text_size(u(SMALL)).line_height(relative(1.45)).child(text)
}

/// The pane's name and its first sentence.
pub fn title(name: impl Into<SharedString>, lead: impl Into<SharedString>) -> Div {
    let (name, lead): (SharedString, SharedString) = (name.into(), lead.into());
    let name = if hand::own() { own::title(&name) } else { shape::spaced(&name, 0.03).text_color(c("hi")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(20.0)).line_height(relative(1.25)) };
    div()
        .flex()
        .flex_col()
        .gap(u(4.0))
        .child(name)
        .when(!lead.is_empty(), |d| d.child(div().text_color(c("txt3")).text_size(u(13.0)).line_height(relative(1.45)).child(lead)))
}

/// A value beside its control ("Atalay", "0.41.0").
pub fn value(text: impl Into<SharedString>) -> Div {
    div().flex_none().text_color(c(hand::either("hi", "sky"))).font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_size(u(13.0)).line_height(relative(1.0)).child(text.into())
}

/// The same beside a flexed title: no higher than its letters.
pub fn tag_low(text: impl Into<SharedString>) -> Div {
    tag(text).h(u(15.0)).line_height(u(13.0))
}

/// A small framed word beside a title ("rtk").
pub fn tag(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    let tag = div()
        .flex_none()
        .px(u(6.0))
        .rounded(u(4.0))
        .border_1()
        .border_color(hand::rim(0.35))
        .text_color(c("accent-soft"))
        .font_family(mono())
        .font_weight(FontWeight::MEDIUM)
        .text_size(u(11.0))
        // As high as the font's own letters, not its line: the page's tag stands in a line of text.
        .h(u(17.0))
        .line_height(u(hand::either(15.0, 17.0)));
    if hand::own() { own::tag(tag, text) } else { tag.child(text) }
}

/// A fold: a title with a small "what's inside" that opens the rest. `toggle` is told the new state.
pub fn fold(id: &'static str, title: impl Into<SharedString>, what: impl Into<SharedString>, open: bool, toggle: impl Fn(bool, &mut Window, &mut App) + 'static, inner: Vec<AnyElement>) -> Div {
    let title: SharedString = title.into();
    // The page's own sign, turned while open: GPUI turns pictures only, so its other half is another sign.
    let sign = div().w(u(8.4)).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(relative(1.2)).child(if open { "\u{25be}" } else { "\u{25b8}" });
    let sign = if hand::own() { hand::fold_sign(open).text_size(u(11.0)) } else { sign };
    div()
        .flex()
        .flex_col()
        .items_start()
        .mt(u(20.0))
        .child(
            div()
                .id(id)
                .flex()
                .items_baseline()
                .gap(u(10.0))
                .py(u(6.0))
                .px(u(2.0))
                .ml(u(2.0))
                .mb(u(8.0))
                .cursor(shape::pointer())
                .text_color(c(hand::either("accent", "amber")))
                .hover(|s| s.text_color(c("hi")))
                .tab_index(0)
                .rounded(u(4.0))
                .focus_visible(|s| s.text_color(c("hi")).shadow(ring_in("accent", 2.0)))
                .role(Role::Button)
                .aria_label(title.clone())
                .aria_expanded(open)
                .on_click(move |_, window, cx| toggle(!open, window, cx))
                .child(sign)
                .child(caps_plain(&title))
                .child(div().font_family(sans()).text_size(u(SMALL)).line_height(relative(1.2)).text_color(c("txt3")).child(what.into())),
        )
        .when(open, |d| d.child(bx(inner).w_full()))
}

/// The keyboard's ring drawn inside what has it.
pub(crate) fn ring_in(color: &str, width: f32) -> Vec<BoxShadow> {
    vec![BoxShadow { spread_radius: px(width), inset: true, ..light(c(color), 0.0) }]
}

/// On or off: green with the knob at the right when on. `change` gets the new state; `able` false: shown, not to be used now.
pub fn switch(id: impl Into<ElementId>, on: bool, able: bool, label: impl Into<SharedString>, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    switch_in(38.4, 22.4, id, on, able, label, change)
}

/// The lower one among the shortcuts; its knob is as big as the others'.
pub(crate) fn switch_low(id: impl Into<ElementId>, on: bool, label: impl Into<SharedString>, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    switch_in(34.0, 18.0, id, on, true, label, change).bg(black().opacity(0.4))
}

fn switch_in(w: f32, h: f32, id: impl Into<ElementId>, on: bool, able: bool, label: impl Into<SharedString>, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let label: SharedString = label.into();
    if hand::own() {
        let switch = div().id(id).flex_none().role(Role::Switch).aria_label(label.clone()).aria_toggled(if on { Toggled::True } else { Toggled::False }).tooltip(orbiterm_ui::tip(label));
        let switch = own::switch(switch, h, on, able);
        return if able { switch.cursor(shape::pointer()).tab_index(0).focus_visible(|s| s.shadow(ring_in("hi", 1.0))).on_click(move |_, window, cx| change(!on, window, cx)) } else { switch };
    }
    let color = if on { c("green") } else { ca("accent", 0.45) };
    let knob = div().absolute().top(u(h / 2.0 - 9.2)).size(u(16.4)).rounded_full().transition(ms(180).only(&[Fading::Background]).calm());
    let knob = if on { knob.bg(color).shadow(vec![light(ca("green", 0.7), 8.0)]) } else { knob.bg(c("dim")) };
    let knob = toward("knob", if on { 18.0 } else { 2.0 }, Duration::from_millis(180), move |x| knob.left(u(x)).into_any_element()).calm();
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(u(w))
        .h(u(h))
        .rounded_full()
        .border_1()
        .border_color(color)
        .bg(if on { ca("green", 0.18) } else { black().opacity(0.45) })
        .role(Role::Switch)
        .aria_label(label.clone())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .tooltip(orbiterm_ui::tip(label))
        .child(knob)
        .map(|d| {
            if !able {
                return d.opacity(0.4);
            }
            d.cursor(shape::pointer())
                .tab_index(0)
                .hover(move |s| s.border_color(if on { color } else { c("accent") }))
                .focus_visible(|s| s.border_color(c("hi")))
                .on_click(move |_, window, cx| change(!on, window, cx))
        })
}

/// A switch that only keeps a preference and tells the app.
pub fn pref(key: &'static str, usual: bool, able: bool, label: impl Into<SharedString>) -> Stateful<Div> {
    switch(key, prefs::bool(key, usual), able, label, move |on, _, cx| {
        prefs::set(key, on);
        crate::changed(crate::Changed::Pref(key), cx);
    })
}

/// A choice of a few, side by side, the picked one filled.
pub fn segments<T: Clone + PartialEq + 'static>(id: &'static str, now: Option<&T>, all: &[(T, SharedString)], able: bool, pick: impl Fn(&T, &mut Window, &mut App) + 'static) -> Div {
    segments_in(|_| sans(), id, now, all, able, pick)
}

/// `segments` with each choice written in its own font.
pub fn segments_in<T: Clone + PartialEq + 'static>(face: impl Fn(&T) -> SharedString, id: &'static str, now: Option<&T>, all: &[(T, SharedString)], able: bool, pick: impl Fn(&T, &mut Window, &mut App) + 'static) -> Div {
    let pick = Rc::new(pick);
    let last = all.len() - 1;
    div()
        .flex()
        .flex_none()
        .rounded(u(8.0))
        .border_1()
        .border_color(hand::rim(0.45))
        .when(hand::own(), |d| d.border_0())
        .when(!able, |d| d.opacity(0.4))
        .children(all.iter().enumerate().map(|(i, (value, label))| {
            let (value, pick, on) = (value.clone(), pick.clone(), now == Some(value));
            div()
                .id((id, i))
                .flex()
                .items_center()
                .justify_center()
                .h(u(32.0))
                .min_w(u(54.4))
                .px(u(12.0))
                .when(i > 0, |d| d.border_l_1().border_color(hand::rim(0.2)))
                // The frame's corners don't cut what is in it.
                .when(i == 0, |d| d.rounded_l(u(7.0)))
                .when(i == last, |d| d.rounded_r(u(7.0)))
                .font_family(face(&value))
                .font_weight(FontWeight::BOLD)
                .text_size(u(13.0))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .map(|d| if on { d.bg(c("accent")).text_color(c("ink")) } else { d.text_color(c("dim")) })
                .when(hand::own(), |d| own::segment(d, on, i == 0))
                .when(able, |d| {
                    d.cursor(shape::pointer())
                        .tab_index(0)
                        .when(!on, |d| d.hover(|s| s.bg(hand::touch(0.16)).text_color(if hand::own() { hand::on() } else { c("hi") })))
                        .focus_visible(move |s| {
                            let s = s.shadow(ring_in("hi", 1.5));
                            if on { s } else { s.bg(hand::touch(0.16)).text_color(c("hi")) }
                        })
                        .on_click(move |_, window, cx| pick(&value, window, cx))
                })
                .child(shape::spaced(label, 0.02))
        }))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    /// The one thing to do here.
    Main,
    /// Deletes: red, and never the prominent one.
    Danger,
}

/// A button; `able` false: shown, not to be pressed now.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, look: Look, able: bool, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let label: SharedString = label.into();
    button_bare(id, label.clone(), look, able, press).child(label)
}

/// `button` with nothing in it yet, for one with a picture; `label` is its name for a screen reader.
pub fn button_bare(id: impl Into<ElementId>, label: SharedString, look: Look, able: bool, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let main = look == Look::Main;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(u(6.0))
        .h(u(32.0))
        .px(u(14.0))
        .rounded(u(7.0))
        .border_1()
        .font_family(sans())
        .text_size(u(13.0))
        .line_height(relative(1.0))
        .whitespace_nowrap()
        .role(Role::Button)
        .aria_label(label)
        .when(look != Look::Danger, |d| d.transition(ms(120).only(&[Fading::Background, Fading::Border, Fading::Text])))
        .map(|d| {
            if main && able {
                d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD)
            } else if main {
                d.border_color(hand::rim(0.45)).text_color(c("accent-soft")).font_weight(FontWeight::BOLD)
            } else if look == Look::Danger {
                d.border_color(ca("red", 0.55)).text_color(c("red")).font_weight(FontWeight::MEDIUM)
            } else {
                d.border_color(hand::rim(0.45)).bg(hand::wash(0.07)).text_color(c("accent-pale")).font_weight(FontWeight::MEDIUM)
            }
        })
        .when(hand::own(), |d| own::key(d, look))
        .map(|d| {
            if !able {
                return if hand::own() { own::resting(d) } else { d.opacity(0.4) };
            }
            d.cursor(shape::pointer())
                .tab_index(0)
                .hover(move |s| match look {
                    _ if hand::own() => own::key_over(s, look),
                    Look::Main => s.shadow(vec![light(ca("accent", 0.5), 14.0)]),
                    Look::Danger => s.bg(ca("red", 0.16)).shadow(vec![light(ca("red", 0.35), 12.0)]),
                    Look::Plain => s.border_color(c("accent")).bg(hand::touch(0.18)).text_color(c("hi")),
                })
                .focus_visible(|s| s.border_color(c("hi")))
                .on_click(press)
        })
}

/// The ground of a sheet of ours: the rest of the window dimmed, the sheet in the middle. A click beside it or Esc closes it;
/// `free` false: nothing does. For `layer::sheet_bare`.
pub fn over(free: bool, focus: &FocusHandle) -> Stateful<Div> {
    over_dimmed(free, focus, 0.5)
}

/// `over` with the dimming of your own page: its alpha (the blur goes on the result with `.backdrop(blur, 1.0, px(0.0))`).
pub fn over_dimmed(free: bool, focus: &FocusHandle, alpha: f32) -> Stateful<Div> {
    div()
        .id("sheet-ground")
        .key_context("Sheet")
        .track_focus(focus)
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(hand::dimmed(black().opacity(alpha)))
        .children(hand::veil())
        .on_key_down(move |ev, window, cx| {
            if ev.keystroke.key == "escape" && free {
                layer::close_sheet(window, cx);
                cx.stop_propagation();
            }
        })
        .when(free, |d| d.on_mouse_down(MouseButton::Left, |_, window, cx| layer::close_sheet(window, cx)))
}

/// The glass of a dialog: dark from the top, the accent's glow in the top two fifths.
pub fn glass(d: Div) -> Div {
    orbiterm_ui::layer::dialog_ground(d, cpx(12.0))
}

/// The sheet itself, as wide as asked where there is room.
pub fn sheet(width: Rems) -> Stateful<Div> {
    sheet_on(orbiterm_ui::layer::dialog_ground_solid(div(), cpx(12.0)), width)
}

/// `sheet` on a ground of its own.
pub fn sheet_on(ground: Div, width: Rems) -> Stateful<Div> {
    ground
        .id("sheet-frame")
        .role(Role::Dialog)
        .relative()
        .flex()
        .flex_col()
        .w(width)
        .max_w(relative(0.94))
        .max_h(relative(0.9))
        .rounded(u(12.0))
        .shadow(vec![
            BoxShadow { color: black().opacity(0.6), offset: point(px(0.0), px(30.0)), blur_radius: px(90.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: ca("accent", 0.3), offset: point(px(0.0), px(0.0)), blur_radius: px(40.0), spread_radius: px(0.0), inset: false },
        ])
        .text_color(c("txt"))
        .font_family(mono())
        .text_size(u(12.0))
        .line_height(relative(1.4))
        // A click inside is the sheet's.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The sheet's lit edge (`.pk-border`), laid over the content: its last child.
pub fn sheet_edge() -> Div {
    let z = zoom();
    orbiterm_ui::edge::over_border_turning(5.0, 12.0 * z, 2.0 * z, 0.0)
}

/// A window's three lights: the red one closes the sheet on top, the other two are dim.
pub fn lights() -> Div {
    let light = || div().flex_none().size(u(12.0)).rounded_full().bg(white().opacity(0.16));
    div()
        .flex()
        .gap(u(8.0))
        .mr(u(4.0))
        .child(div().id("sheet-close").flex_none().size(u(12.0)).rounded_full().bg(rgb(0xff5f57)).cursor(shape::pointer()).aria_label(orbiterm_base::t("common.close")).tooltip(orbiterm_ui::tip(orbiterm_base::t("cheatsheet.close"))).on_click(|_, window, cx| layer::close_sheet(window, cx)))
        .child(light())
        .child(light())
}

/// The title bar of a sheet: the logo and the name, with the window's lights where today's page has them.
pub fn sheet_title(title: impl Into<SharedString>, with_lights: bool) -> Div {
    if hand::own() {
        let close = with_lights.then(|| hand::window_close("sheet-close").aria_label(orbiterm_base::t("common.close")).tooltip(orbiterm_ui::tip(orbiterm_base::t("cheatsheet.close"))).on_click(|_, window, cx| layer::close_sheet(window, cx)));
        return hand::window_title(close, None, &title.into(), None);
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(9.0))
        .h(u(34.0))
        .px(u(14.0))
        .rounded_t(u(12.0))
        .relative()
        .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.0), 1.0)))
        .child(orbiterm_ui::chrome::title_grid(cpx(1.0)))
        .when(with_lights, |d| d.child(lights()))
        .children(orbiterm_ui::pictures::title_logo(16.0, u))
        .child(shape::spaced(&title.into(), 0.14).text_color(c("hi")).font_weight(FontWeight::BOLD).line_height(relative(1.4)))
}

/// The bar at a sheet's bottom: a note, then its buttons (`foot_button`).
pub fn sheet_foot(note: impl Into<SharedString>) -> Div {
    // `.pk-sel`: clipped, not shortened with dots.
    let note = div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_color(c(hand::either("dim", "txt3"))).child(note.into());
    if hand::own() {
        return hand::window_foot().child(note);
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(8.0))
        .h(u(44.0))
        .px(u(14.0))
        .border_t_1()
        .border_color(hand::rim(0.3))
        .bg(hand::well(0.3))
        .rounded_b(u(12.0))
        .child(note)
}

pub fn foot_button(id: impl Into<ElementId>, label: impl Into<SharedString>, look: Look, able: bool, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let label: SharedString = label.into();
    let main = look == Look::Main;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(u(24.0))
        .px(u(9.0))
        .border_1()
        .whitespace_nowrap()
        .role(Role::Button)
        .aria_label(label.clone())
        .map(|d| if main { d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD) } else { d.border_color(hand::rim(0.35)).text_color(c("txt")) })
        .when(hand::own(), |d| hand::foot_key(d, main))
        .map(|d| {
            if !able && hand::own() {
                return own::resting(d);
            }
            if !able {
                // Only the filled one is drawn weaker while it can't be pressed.
                return if main { orbiterm_ui::faded(d, c("accent"), c("ink"), c("panel"), 0.35).border_color(hand::rim(0.35)) } else { d };
            }
            d.cursor(shape::pointer())
                .tab_index(0)
                .hover(move |s| {
                    if hand::own() {
                        return hand::foot_key_over(s, main);
                    }
                    let s = s.border_color(c("accent")).text_color(c("hi")).shadow(vec![light(ca("accent", 0.45), 10.0)]);
                    if main { s.bg(c("accent-soft")) } else { s }
                })
                .focus_visible(|s| s.border_color(c("accent-soft")))
                .on_click(press)
        })
        .child(label)
}
