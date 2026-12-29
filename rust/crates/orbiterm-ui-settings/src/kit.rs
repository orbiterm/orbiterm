//! The parts Settings' panes are made of: a group's heading and box, a line of settings, its controls, the notes, the fold. Sizes are
//! the page's own (settings.css), in its pixels; labels and hints stand in the system's font, headings and values in the app's.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_ui::{c, ca, em, icon, icons, layer, mono, shape};
use std::rc::Rc;

/// A size in the page's pixels, larger with the app's text.
pub fn u(size: f32) -> Rems {
    em(size / orbiterm_ui::TEXT)
}

/// The font of labels and hints: the interface font, and the system's where that is the monospaced one.
pub fn sans() -> SharedString {
    shape::ui_font().unwrap_or_else(|| shape::family_of("system"))
}

/// A group: its heading over a box with its rows.
pub fn group(title: impl Into<SharedString>, rows: Vec<AnyElement>) -> Div {
    div().flex().flex_col().mt(u(20.0)).child(heading(title)).child(bx(rows))
}

/// The rounded box around rows, a hairline between two of them.
pub fn bx(rows: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .px(u(16.0))
        .rounded(u(10.0))
        .border_1()
        .border_color(ca("accent", 0.2))
        .bg(black().opacity(0.24))
        .children(rows.into_iter().enumerate().map(|(i, r)| div().when(i > 0, |d| d.border_t_1().border_color(ca("accent", 0.11))).child(r)))
}

pub fn heading(title: impl Into<SharedString>) -> Div {
    caps(&title.into()).mb(u(8.0)).ml(u(2.0))
}

/// Small spaced capitals in the accent: what a heading is written in.
pub fn caps(title: &str) -> Div {
    let size = u(11.0);
    shape::spaced(&shape::upper(title), 0.16, size).text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(size).line_height(relative(1.2))
}

/// What a line is, with the hint under it.
pub fn label(title: impl IntoElement, hint: impl Into<SharedString>) -> Div {
    let hint: SharedString = hint.into();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(u(3.0))
        .child(div().text_color(c("txt")).text_size(u(14.0)).line_height(relative(1.19)).font_weight(FontWeight::MEDIUM).child(title))
        .when(!hint.is_empty(), |d| d.child(div().text_color(c("txt3")).text_size(u(12.5)).line_height(relative(1.4)).child(hint)))
}

/// One line: its label at the left, its control at the right.
pub fn line_of(label: Div, control: impl IntoElement) -> Div {
    div().flex().items_center().gap(u(20.0)).min_h(u(52.0)).py(u(10.0)).child(label).child(div().flex_none().flex().items_center().gap(u(12.0)).child(control))
}

pub fn line(title: impl IntoElement, hint: impl Into<SharedString>, control: impl IntoElement) -> Div {
    line_of(label(title, hint), control)
}

/// A line that belongs to the one above: its label a step in, behind a thin rule.
pub fn sub(title: impl IntoElement, hint: impl Into<SharedString>, control: impl IntoElement) -> Div {
    line_of(label(title, hint).pl(u(14.0)).border_l_2().border_color(ca("accent", 0.3)), control)
}

/// A small note under a box.
pub fn note(text: impl IntoElement) -> Div {
    div().mt(u(10.0)).mx(u(2.0)).text_color(c("txt3")).text_size(u(12.5)).child(text)
}

/// The pane's name and its first sentence.
pub fn title(name: impl Into<SharedString>, lead: impl Into<SharedString>) -> Div {
    let lead: SharedString = lead.into();
    div()
        .flex()
        .flex_col()
        .gap(u(4.0))
        .child(shape::spaced(&name.into(), 0.03, u(20.0)).text_color(c("hi")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(20.0)).line_height(relative(1.25)))
        .when(!lead.is_empty(), |d| d.child(div().text_color(c("txt3")).text_size(u(13.0)).child(lead)))
}

/// A value beside its control ("Atalay", "0.41.0").
pub fn value(text: impl Into<SharedString>) -> Div {
    div().flex_none().text_color(c("hi")).font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_size(u(13.0)).child(text.into())
}

/// A small framed word beside a title ("rtk").
pub fn tag(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(u(6.0))
        .rounded(u(4.0))
        .border_1()
        .border_color(ca("accent", 0.35))
        .text_color(c("accent-soft"))
        .font_family(mono())
        .font_weight(FontWeight::MEDIUM)
        .text_size(u(11.0))
        .line_height(relative(1.0))
        .py(px(1.0))
        .child(text.into())
}

/// A fold: a title with a small "what's inside" that opens the rest. `toggle` is told the new state.
pub fn fold(id: &'static str, title: impl Into<SharedString>, what: impl Into<SharedString>, open: bool, toggle: impl Fn(bool, &mut Window, &mut App) + 'static, inner: Vec<AnyElement>) -> Div {
    let title: SharedString = title.into();
    div()
        .flex()
        .flex_col()
        .mt(u(20.0))
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(u(10.0))
                .py(u(6.0))
                .px(u(2.0))
                .cursor(shape::pointer())
                .text_color(c("accent"))
                .hover(|s| s.text_color(c("hi")))
                .tab_index(0)
                .focus_visible(|s| s.text_color(c("hi")))
                .role(Role::Button)
                .aria_label(title.clone())
                .aria_expanded(open)
                .on_click(move |_, window, cx| toggle(!open, window, cx))
                .child(icon(if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, 0.75, c("accent")))
                .child(caps(&title))
                .child(div().text_size(u(12.5)).text_color(c("txt3")).child(what.into())),
        )
        .when(open, |d| d.child(bx(inner).mt(u(6.0))))
}

/// On or off: green with the knob at the right when on. `change` gets the new state; `able` false: shown, not to be used now.
pub fn switch(id: impl Into<ElementId>, on: bool, able: bool, label: impl Into<SharedString>, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let label: SharedString = label.into();
    let color = if on { c("green") } else { ca("accent", 0.45) };
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(u(38.4))
        .h(u(22.4))
        .rounded_full()
        .border_1()
        .border_color(color)
        .bg(if on { ca("green", 0.18) } else { black().opacity(0.45) })
        .role(Role::Switch)
        .aria_label(label.clone())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .tooltip(orbiterm_ui::tip(label))
        .child(div().absolute().top(u(2.0)).left(u(if on { 18.0 } else { 2.0 })).size(u(16.4)).rounded_full().bg(if on { c("green") } else { c("dim") }))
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
    let pick = Rc::new(pick);
    let last = all.len() - 1;
    div()
        .flex()
        .flex_none()
        .rounded(u(8.0))
        .border_1()
        .border_color(ca("accent", 0.45))
        .when(!able, |d| d.opacity(0.4))
        .children(all.iter().enumerate().map(|(i, (value, label))| {
            let (value, pick, on) = (value.clone(), pick.clone(), now == Some(value));
            div()
                .id((id, i))
                .flex()
                .items_center()
                .justify_center()
                .h(u(32.0))
                .min_w(u(54.0))
                .px(u(12.0))
                .when(i > 0, |d| d.border_l_1().border_color(ca("accent", 0.2)))
                // The frame's corners don't cut what is in it.
                .when(i == 0, |d| d.rounded_l(u(7.0)))
                .when(i == last, |d| d.rounded_r(u(7.0)))
                .whitespace_nowrap()
                .font_family(mono())
                .font_weight(FontWeight::BOLD)
                .text_size(u(13.0))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .map(|d| if on { d.bg(c("accent")).text_color(c("ink")) } else { d.text_color(c("dim")) })
                .when(able, |d| {
                    d.cursor(shape::pointer())
                        .tab_index(0)
                        .when(!on, |d| d.hover(|s| s.bg(ca("accent", 0.16)).text_color(c("hi"))).focus_visible(|s| s.bg(ca("accent", 0.16)).text_color(c("hi"))))
                        .on_click(move |_, window, cx| pick(&value, window, cx))
                })
                .child(label.clone())
        }))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    /// The one thing to do here.
    Main,
}

/// A button; `able` false: shown, not to be pressed now.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, look: Look, able: bool, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let label: SharedString = label.into();
    let main = look == Look::Main && able;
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
        .whitespace_nowrap()
        .role(Role::Button)
        .aria_label(label.clone())
        .map(|d| {
            if main {
                d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD)
            } else {
                d.border_color(ca("accent", 0.45)).bg(ca("accent", 0.07)).text_color(c("accent-pale")).font_weight(FontWeight::MEDIUM)
            }
        })
        .map(|d| {
            if !able {
                return d.opacity(0.4);
            }
            d.cursor(shape::pointer())
                .tab_index(0)
                .hover(move |s| if main { s.bg(c("accent-soft")) } else { s.border_color(c("accent")).bg(ca("accent", 0.18)).text_color(c("hi")) })
                .focus_visible(|s| s.border_color(c("hi")))
                .on_click(press)
        })
        .child(label)
}

/// A plain sentence with links in it: each `{mark}` of `text` that `links` has becomes that link's words, and `open` is told the mark.
pub fn sentence(id: &'static str, text: &str, links: &[(&'static str, String)], open: impl Fn(&'static str, &mut Window, &mut App) + 'static) -> InteractiveText {
    let mut out = String::new();
    let mut spans: Vec<(std::ops::Range<usize>, &'static str)> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let hit = links.iter().find(|(mark, _)| rest[1..].strip_prefix(mark).is_some_and(|r| r.starts_with('}')));
        let Some((mark, words)) = hit else {
            out.push('{');
            rest = &rest[1..];
            continue;
        };
        let from = out.len();
        out.push_str(words);
        spans.push((from..out.len(), mark));
        rest = &rest[mark.len() + 2..];
    }
    out.push_str(rest);
    linked(id, out, spans.iter().map(|(r, _)| r.clone()).collect(), move |i, window, cx| open(spans[i].1, window, cx))
}

/// A text with some of its ranges as links; `open` gets the place of the one clicked.
pub fn linked(id: impl Into<ElementId>, text: String, ranges: Vec<std::ops::Range<usize>>, open: impl Fn(usize, &mut Window, &mut App) + 'static) -> InteractiveText {
    let style = HighlightStyle { color: Some(c("accent-soft")), ..Default::default() };
    let styled = StyledText::new(text).with_highlights(ranges.iter().map(|r| (r.clone(), style)).collect::<Vec<_>>());
    InteractiveText::new(id, styled).on_click(ranges, open)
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
        .bg(black().opacity(alpha))
        .on_key_down(move |ev, window, cx| {
            match ev.keystroke.key.as_str() {
                "escape" if free => layer::close_sheet(window, cx),
                "tab" if ev.keystroke.modifiers.shift => window.focus_prev(cx),
                "tab" => window.focus_next(cx),
                _ => return,
            }
            cx.stop_propagation();
        })
        .when(free, |d| d.on_mouse_down(MouseButton::Left, |_, window, cx| layer::close_sheet(window, cx)))
}

const LOGO: &[u8] = include_bytes!("../../../../mac/Resources/web/logo.png");

struct Logo(Option<std::sync::Arc<RenderImage>>);
impl Global for Logo {}

/// The app's logo as a picture, decoded once.
pub fn logo(cx: &mut App) -> Option<std::sync::Arc<RenderImage>> {
    if cx.try_global::<Logo>().is_none() {
        let made = orbiterm_ui::pictures::decode(LOGO, 96).ok().map(std::sync::Arc::new);
        cx.set_global(Logo(made));
    }
    cx.global::<Logo>().0.clone()
}

/// The glass of a dialog: dark from the top, the accent's glow in the top two fifths.
pub fn glass(d: Div) -> Div {
    orbiterm_ui::layer::dialog_ground(d)
}

/// The sheet itself, as wide as asked where there is room.
pub fn sheet(width: Rems) -> Stateful<Div> {
    glass(div())
        .id("sheet-frame")
        .role(Role::Dialog)
        .relative()
        .flex()
        .flex_col()
        .w(width)
        .max_w(relative(0.94))
        .max_h(relative(0.9))
        .rounded(px(12.0))
        // `.pk-border` is laid over the content, not beside it: the border takes no room.
        .child(orbiterm_ui::edge::over_border_turning(5.0, 12.0, 2.0, 0.0))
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

/// A window's three lights: the red one closes the sheet on top, the other two are dim.
pub fn lights() -> Div {
    let light = || div().flex_none().size(u(12.0)).rounded_full().bg(white().opacity(0.16));
    div()
        .flex()
        .gap(u(8.0))
        .mr(u(4.0))
        .child(div().id("sheet-close").flex_none().size(u(12.0)).rounded_full().bg(rgb(0xff5f57)).cursor(shape::pointer()).aria_label(orbiterm_base::t("common.close")).on_click(|_, window, cx| layer::close_sheet(window, cx)))
        .child(light())
        .child(light())
}

/// The title bar of a sheet: the logo and the name, with the window's lights where today's page has them.
pub fn sheet_title(title: impl Into<SharedString>, with_lights: bool, cx: &mut App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(9.0))
        .h(u(34.0))
        .px(u(14.0))
        .rounded_t(u(10.0))
        .relative()
        .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.0), 1.0)))
        .child(orbiterm_ui::chrome::title_grid())
        .when(with_lights, |d| d.child(lights()))
        .children(logo(cx).map(|l| img(l).h(u(16.0)).w(u(16.0 * 404.0 / 320.0)).flex_none()))
        .child(shape::spaced(&title.into(), 0.14, u(12.0)).text_color(c("hi")).font_weight(FontWeight::BOLD).line_height(relative(1.4)))
}

/// The bar at a sheet's bottom: a note, then its buttons (`foot_button`).
pub fn sheet_foot(note: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(8.0))
        .h(u(44.0))
        .px(u(14.0))
        .border_t_1()
        .border_color(ca("accent", 0.3))
        .bg(black().opacity(0.3))
        .rounded_b(u(10.0))
        // `.pk-sel`: clipped, not shortened with dots.
        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_color(c("dim")).child(note.into()))
}

pub fn foot_button(id: impl Into<ElementId>, label: impl Into<SharedString>, look: Look, able: bool, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    button(id, label, look, able, press).h(u(24.0)).px(u(9.0)).rounded_none().font_family(mono()).text_size(u(12.0)).when(look == Look::Plain, |d| d.border_color(ca("accent", 0.35)).bg(transparent_black()).text_color(c("txt")))
}
