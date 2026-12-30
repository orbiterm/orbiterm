//! What the worktree sheets are drawn with (worktree.css): the card with its head, notes, steps and buttons, and the texts of
//! the catalogs that hold `<b>` and `<code>`.

use crate::look::{code_font, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::InputEditorStyle;
use orbiterm_base::tp;
use orbiterm_git::worktrees::StepState;
use orbiterm_ui::{c, ca, ease, gradient, icon, layer, mix, motion, shape, tip};
use std::{cell::Cell, rc::Rc, time::Duration};

macro_rules! art {
    ($name:ident, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
        );
    };
}
art!(BRANCH, "1.5", r#"<circle cx="4.5" cy="3" r="1.6"/><circle cx="4.5" cy="13" r="1.6"/><circle cx="11.5" cy="5" r="1.6"/><path d="M4.5 4.6v6.8M11.5 6.6c0 3.2-7 2.4-7 4.8"/>"#);
art!(PULL, "1.5", r#"<circle cx="4" cy="3.4" r="1.6"/><circle cx="4" cy="12.6" r="1.6"/><circle cx="12" cy="12.6" r="1.6"/><path d="M4 5v6M12 11V6.4a2 2 0 0 0-2-2H7.2M8.8 2.8 7.2 4.4 8.8 6"/>"#);
art!(MERGE, "1.5", r#"<circle cx="4" cy="3.4" r="1.6"/><circle cx="4" cy="12.6" r="1.6"/><circle cx="12" cy="9" r="1.6"/><path d="M4 5v6M4.6 4.9C5.6 8 7.8 9 10.4 9"/>"#);
art!(TRASH, "1.5", r#"<path d="M2.8 4.4h10.4M6.3 4.4V2.9h3.4v1.5M4.4 4.4l.7 8.6a1 1 0 0 0 1 .9h3.8a1 1 0 0 0 1-.9l.7-8.6M6.9 7v4.4M9.1 7v4.4"/>"#);
art!(DOWN, "2", r#"<path d="M3.5 6l4.5 4.5L12.5 6"/>"#);
art!(CHECK, "2.2", r#"<path d="M3.5 8.5l3 3 6-7"/>"#);
art!(CROSS, "2.2", r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#);
art!(INFO, "1.5", r#"<circle cx="8" cy="8" r="6"/><path d="M8 7.2v3.6M8 5v.1"/>"#);
art!(BAD, "1.5", r#"<circle cx="8" cy="8" r="6"/><path d="M8 4.8v3.8M8 11v.1"/>"#);
art!(WARN, "1.5", r#"<path d="M8 2.2l6.2 11H1.8z"/><path d="M8 6.6v3M8 11.4v.1"/>"#);
art!(PUSH, "1.5", r#"<path d="M8 11.5V3M4.6 6.4 8 3l3.4 3.4M3 13.5h10"/>"#);
art!(COMMIT, "1.5", r#"<circle cx="8" cy="8" r="2.4"/><path d="M1.5 8h4.1M10.4 8h4.1"/>"#);
art!(CHAT, "1.5", r#"<path d="M2.5 4A1.5 1.5 0 0 1 4 2.5h8A1.5 1.5 0 0 1 13.5 4v5.5A1.5 1.5 0 0 1 12 11H7.2L4.4 13.4V11H4A1.5 1.5 0 0 1 2.5 9.5z"/>"#);
art!(OUT, "1.5", r#"<path d="M9 2.5h4.5V7M13.5 2.5 7.6 8.4M11.5 9.6v2.9a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h2.9"/>"#);
art!(COPY, "1.4", r#"<rect x="5" y="5" width="8.5" height="8.5" rx="1.6"/><path d="M3 10.5V3.6A1.1 1.1 0 0 1 4.1 2.5H11"/>"#);
art!(RIGHT, "1.5", r#"<path d="M2.5 8h10M9 4.5 12.5 8 9 11.5"/>"#);
art!(ARC, "2", r#"<path d="M8 2a6 6 0 0 1 6 6"/>"#);

pub fn art(svg: &'static str, size: f32, color: Hsla) -> Svg {
    icon(svg, size / orbiterm_ui::TEXT, color)
}

/// A ring that turns while something runs (three quarters of one, still, where motion is reduced).
pub fn ring(id: impl Into<ElementId>, size: f32, color: Hsla, cx: &App) -> Div {
    let arc = art(ARC, size, color);
    let turning = if cx.reduce_motion() {
        arc.into_any_element()
    } else {
        arc.with_animation(id, Animation::new(Duration::from_millis(800)).repeat(), |s, d| s.with_transformation(Transformation::rotate(percentage(d)))).into_any_element()
    };
    div().relative().flex_none().size(u(size)).child(div().absolute().inset(u(size * 0.12)).rounded_full().border_1().border_color(color.opacity(0.3))).child(turning)
}

/// A catalog text with its marks: bold in `strong`, code in the code's font. The values given are shown as they are.
pub fn rich(key: &str, values: &[(&str, &str)], strong: Hsla) -> Rich {
    let safe: Vec<(&str, String)> = values.iter().map(|(k, v)| (*k, v.replace('&', "&amp;").replace('<', "&lt;"))).collect();
    let safe: Vec<(&str, &str)> = safe.iter().map(|(k, v)| (*k, v.as_str())).collect();
    Rich { text: tp(key, &safe), strong }
}

/// Text that holds only `<b>` and `<code>`.
#[derive(IntoElement)]
pub struct Rich {
    text: String,
    strong: Hsla,
}

impl Rich {
    /// More after it: plain, or a catalog's other text.
    pub fn then(mut self, more: &str) -> Self {
        self.text.push(' ');
        self.text.push_str(more);
        self
    }
}

impl RenderOnce for Rich {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let style = window.text_style();
        let (mut out, mut runs): (String, Vec<TextRun>) = (String::new(), vec![]);
        let (mut bold, mut code) = (false, false);
        let mut rest = self.text.as_str();
        while !rest.is_empty() {
            let (piece, after) = match rest.find('<') {
                Some(0) => {
                    let end = rest.find('>').map_or(rest.len(), |i| i + 1);
                    match &rest[..end] {
                        "<b>" => bold = true,
                        "</b>" => bold = false,
                        "<code>" => code = true,
                        "</code>" => code = false,
                        _ => {}
                    }
                    rest = &rest[end..];
                    continue;
                }
                Some(i) => rest.split_at(i),
                None => (rest, ""),
            };
            rest = after;
            let piece = piece.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
            let mut font = style.font();
            if bold {
                font.weight = FontWeight::SEMIBOLD;
            }
            if code {
                font.family = code_font();
            }
            runs.push(TextRun { len: piece.len(), font, color: if bold || code { self.strong } else { style.color }, background_color: None, underline: None, strikethrough: None });
            out.push_str(&piece);
        }
        StyledText::new(out).with_runs(runs)
    }
}

/// The dimmed window with a sheet's card in the middle. `shut` runs on a press beside it: not on a click, which Enter is too, and
/// so is text of the card that is selected until out here.
pub fn stage(card: Stateful<Div>, shut: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    let inside = Rc::new(Cell::new(false));
    let on_card = inside.clone();
    div()
        .id("wt-stage")
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p(u(24.0))
        .bg(black().opacity(0.32))
        .font_family(shape::sans())
        .text_size(u(13.0))
        .line_height(relative(1.45))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !inside.replace(false) {
                shut(window, cx);
            }
        })
        .child(card.on_mouse_down(MouseButton::Left, move |_, _, _| on_card.set(true)).with_animation(
            "wt-pop",
            Animation::new(Duration::from_millis(280)).with_easing(|t| ease::bezier(0.22, 1.0, 0.36, 1.0, t)),
            |d, t| d.opacity(t).top(u(-12.0 * (1.0 - t))),
        ))
}

/// The card: `body` scrolls when the window is low, `foot` (its buttons) always shows; a light runs over its top while it works.
pub fn card(width: f32, busy: bool, scroll: &ScrollHandle, body: Vec<AnyElement>, foot: Option<AnyElement>, cx: &App) -> Stateful<Div> {
    let run = (busy && !cx.reduce_motion()).then(|| {
        let edge = || linear_color_stop(ca("accent-soft", 0.0), 0.0);
        let half = |angle: f32| div().h_full().flex_1().bg(linear_gradient(angle, edge(), linear_color_stop(c("accent-soft"), 1.0)));
        div().absolute().top_0().left_0().right_0().h(px(2.0)).overflow_hidden().child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(0.4))
                .flex()
                .child(half(90.0))
                .child(half(270.0))
                .with_animation("wt-run", Animation::new(Duration::from_millis(1100)).repeat().with_easing(ease_in_out), |d, t| d.left(relative(-0.4 + 1.4 * t))),
        )
    });
    div()
        .id("wt-card")
        .relative()
        .flex()
        .flex_col()
        .w(u(width))
        .max_w_full()
        .max_h_full()
        .overflow_hidden()
        .rounded(u(14.0))
        .border_1()
        .border_color(ca("accent", 0.42))
        .shadow(vec![
            BoxShadow { color: black().opacity(0.62), offset: point(px(0.0), px(26.0)), blur_radius: px(60.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: ca("accent", 0.2), offset: point(px(0.0), px(0.0)), blur_radius: px(32.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: white().opacity(0.05), offset: point(px(0.0), px(1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true },
        ])
        .text_color(c("txt"))
        .child(gradient::ground(170.0, &[(ca("glass-top", 0.97), 0.0), (ca("surface", 0.98), 0.55), (ca("bg", 0.98), 1.0)], u(13.0)))
        // Its rows keep their height and scroll: straight in the scroller, a field would be pressed flat in a low window.
        .child(div().id("wt-body").flex_1().min_h_0().overflow_y_scroll().contain_scroll().track_scroll(scroll).flex().flex_col().px(u(20.0)).pt(u(18.0)).pb(u(4.0)).child(div().flex().flex_none().flex_col().children(body)))
        .child(div().flex_none().px(u(20.0)).pb(u(16.0)).children(foot.map(|f| div().pt(u(14.0)).child(f))))
        .children(run)
}

pub fn head(svg: &'static str, title: String, sub: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(12.0))
        .mb(u(16.0))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .relative()
                .size(u(36.0))
                .rounded(u(11.2))
                .shadow(vec![
                    BoxShadow { color: ca("accent", 0.35), offset: point(px(0.0), px(4.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false },
                    BoxShadow { color: white().opacity(0.35), offset: point(px(0.0), px(1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true },
                ])
                .child(gradient::ground(155.0, &[(c("accent-pale"), 0.0), (c("accent-soft"), 0.32), (c("accent"), 0.68), (mix(c("accent"), black(), 0.38), 1.0)], u(11.2)))
                .child(art(svg, 19.0, c("ink"))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_color(c("hi")).text_size(u(15.0)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().flex().gap(u(4.0)).overflow_hidden().whitespace_nowrap().text_color(c("txt3")).child(sub)),
        )
        .into_any_element()
}

pub fn strong(text: impl Into<SharedString>) -> Div {
    div().flex_none().text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// A branch as the sheets write it.
pub fn branch(name: impl std::fmt::Display) -> Div {
    div().min_w_0().overflow_hidden().text_ellipsis().text_color(c("accent-soft")).child(format!("\u{2387} {name}"))
}

pub fn label(text: String) -> Div {
    div().flex_none().text_color(c("txt2")).text_size(u(12.0)).font_weight(FontWeight::SEMIBOLD).child(text)
}

/// The frame of a text field, lit while it is written in, red when what it holds can't be used.
#[track_caller]
pub fn field(focused: bool, bad: bool) -> Div {
    let color = if bad { c("red") } else { c("accent") };
    div()
        .relative()
        .flex()
        .items_center()
        .rounded(u(8.0))
        .border_1()
        .border_color(if bad || focused { color } else { ca("accent", 0.38) })
        .transition(motion::ms(150).calm())
        .bg(black().opacity(0.34))
        .text_color(c("hi"))
        .when(focused || bad, |d| d.shadow(vec![BoxShadow { color: color.opacity(0.22), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(3.0), inset: false }]))
}

/// What is typed into it.
pub fn typed() -> InputEditorStyle {
    InputEditorStyle { caret: c("accent"), selection: ca("accent", 0.45), ..InputEditorStyle::default() }
}

/// The sheet's notes, under a hairline.
pub fn notes(rows: Vec<AnyElement>) -> AnyElement {
    div().flex().flex_col().gap(u(6.0)).mt(u(16.0)).pt(u(12.0)).border_t_1().border_color(ca("accent", 0.18)).children(rows).into_any_element()
}

pub fn note(svg: &'static str, text: impl IntoElement) -> AnyElement {
    note_in(svg, c("accent-soft"), c("txt3"), text)
}

pub fn note_warn(text: impl IntoElement) -> AnyElement {
    note_in(WARN, c("amber"), c("amber"), text)
}

fn note_in(svg: &'static str, mark: Hsla, color: Hsla, text: impl IntoElement) -> AnyElement {
    note_marked(art(svg, 14.0, mark).mt(u(2.0)), color, text)
}

/// A note with a mark of its own before it.
pub fn note_marked(mark: impl IntoElement, color: Hsla, text: impl IntoElement) -> AnyElement {
    div().flex().items_start().gap(u(8.0)).text_size(u(12.0)).text_color(color).child(mark).child(div().flex_1().min_w_0().child(text)).into_any_element()
}

/// The box that says what stands in the way (red) or what is left to do (amber).
pub fn call(bad: bool, svg: &'static str, content: impl IntoElement) -> AnyElement {
    let (frame, text) = if bad { ("red", c("red-soft")) } else { ("amber", c("amber")) };
    div()
        .flex()
        .items_start()
        .gap(u(8.0))
        .mt(u(12.0))
        .px(u(12.0))
        .py(u(10.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(ca(frame, 0.42))
        .bg(ca(frame, 0.08))
        .text_size(u(12.0))
        .text_color(text)
        .child(art(svg, 14.0, text).mt(u(2.0)))
        .child(div().flex_1().min_w_0().child(content))
        .into_any_element()
}

/// The same for a title, a text and what git said.
pub fn call_said(title: String, text: String, git: String) -> AnyElement {
    let body = div()
        .child(div().flex().flex_wrap().gap(u(4.0)).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(title)).when(!text.is_empty(), |d| d.child(div().child(text))))
        .when(!git.is_empty(), |d| d.child(div().mt(u(4.0)).text_color(c("txt3")).font_family(code_font()).text_size(u(11.0)).child(git)));
    call(true, BAD, body)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Step(StepState),
    Bad,
}

/// The list of what the sheet does, with where it is.
pub fn steps(list: Vec<(String, String, Mark)>, cx: &App) -> AnyElement {
    let rows = list.into_iter().enumerate().map(|(i, (text, detail, mark))| {
        let dot = |color: Hsla| div().flex().flex_none().items_center().justify_center().size(u(16.0)).rounded_full().border_1().border_color(color).text_size(u(10.0)).font_weight(FontWeight::BOLD);
        let (color, dot) = match mark {
            Mark::Step(StepState::Done) => (c("txt2"), dot(c("accent-soft")).bg(c("accent-soft")).child(art(CHECK, 10.0, c("ink")))),
            Mark::Step(StepState::Now) => (c("hi"), div().flex().flex_none().child(ring(("step", i), 16.0, c("accent"), cx))),
            Mark::Step(StepState::Todo) => (c("dim"), dot(c("dim2"))),
            Mark::Step(StepState::Warn) => (c("amber"), dot(c("amber")).child("!")),
            Mark::Bad => (c("red-soft"), dot(c("red")).child(art(CROSS, 9.0, c("red")))),
        };
        let now = mark == Mark::Step(StepState::Now);
        div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .text_color(color)
            .when(now, |d| d.font_weight(FontWeight::SEMIBOLD))
            .child(dot)
            .child(div().child(if now { format!("{text}\u{2026}") } else { text }))
            .when(!detail.is_empty(), |d| d.child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(c("txt2")).font_family(code_font()).text_size(u(12.0)).child(detail)))
    });
    div().flex().flex_col().gap(u(6.0)).mt(u(16.0)).pt(u(12.0)).border_t_1().border_color(ca("accent", 0.18)).children(rows).into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    /// The one thing to do here: Enter does it.
    Go,
    Glass,
    Danger,
}

pub fn btn(id: &'static str, kind: Btn, text: String, focus: &FocusHandle, off: bool) -> Stateful<Div> {
    div()
        .id(id)
        .track_focus(focus)
        .flex()
        .flex_none()
        .items_center()
        .gap(u(7.0))
        .h(u(32.0))
        .px(u(14.0))
        .rounded(u(8.0))
        .border_1()
        .whitespace_nowrap()
        .font_weight(FontWeight::SEMIBOLD)
        .aria_label(text.clone())
        .focus_visible(|s| s.border_color(c("hi")))
        .transition(motion::ms(150).only(&[Fading::Background, Fading::Border, Fading::Shadow, Fading::Opacity]).calm())
        .map(|d| match kind {
            Btn::Go => d.border_color(c("accent")).bg(linear_gradient(180.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0))).text_color(c("ink")),
            Btn::Glass => d.border_color(ca("accent", 0.32)).bg(white().opacity(0.04)).text_color(c("txt")).when(!off, |d| d.hover(|s| s.border_color(c("accent-soft")).text_color(c("hi")))),
            Btn::Danger => d.border_color(c("red")).bg(ca("red", 0.12)).text_color(c("red-soft")).when(!off, |d| d.hover(|s| s.bg(ca("red", 0.22)).text_color(c("hi")))),
        })
        .map(|d| if off { d.opacity(0.42) } else { d.cursor(shape::pointer()) })
        .child(text)
}

/// The sign for Enter on the main button.
pub fn enter_key() -> Div {
    div().text_size(u(12.0)).opacity(0.7).child("\u{21a9}")
}

pub fn link(id: &'static str, text: String) -> Stateful<Div> {
    div().id(id).flex_none().text_color(c("accent-soft")).underline().cursor(shape::pointer()).hover(|s| s.text_color(c("hi"))).child(text)
}

/// A row of small framed names (files).
pub fn names(list: &[String], more: Option<String>, frame: Hsla, color: Hsla) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(u(4.0))
        .mt(u(4.0))
        .children(list.iter().map(|n| div().px(u(6.0)).max_w_full().overflow_hidden().text_ellipsis().rounded(u(4.0)).border_1().border_color(frame).text_color(color).font_family(code_font()).text_size(u(11.0)).child(n.clone())))
        .children(more.map(|m| div().text_color(c("dim")).child(m)))
}

/// It worked: what is there now.
pub fn done(title: String, lines: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(u(12.0))
        .p(u(14.0))
        .rounded(u(10.0))
        .border_1()
        .border_color(ca("accent-soft", 0.45))
        .bg(ca("accent", 0.1))
        .child(div().flex().flex_none().items_center().justify_center().size(u(36.0)).rounded_full().bg(c("accent-soft")).child(art(CHECK, 18.0, c("ink"))))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_color(c("hi")).text_size(u(15.0)).font_weight(FontWeight::SEMIBOLD).child(title))
                .children(lines.into_iter().map(|l| div().text_color(c("txt3")).text_size(u(12.0)).child(l))),
        )
        .into_any_element()
}

/// The parts of a sheet the Tab key goes through, in the order they are drawn, kept from one drawing to the next.
#[derive(Default)]
pub struct Stops {
    all: Vec<(&'static str, FocusHandle)>,
    order: Vec<FocusHandle>,
}

impl Stops {
    pub fn begin(&mut self) {
        self.order.clear();
    }

    pub fn get(&mut self, name: &'static str, cx: &App) -> FocusHandle {
        let found = self.all.iter().find(|(n, _)| *n == name).map(|(_, h)| h.clone());
        let handle = found.unwrap_or_else(|| {
            let h = cx.focus_handle();
            self.all.push((name, h.clone()));
            h
        });
        self.add(handle.clone());
        handle
    }

    pub fn add(&mut self, handle: FocusHandle) {
        self.order.push(handle);
    }

    /// Whether the keyboard is on that button.
    pub fn on(&self, name: &str, window: &Window) -> bool {
        self.all.iter().any(|(n, h)| *n == name && h.is_focused(window))
    }

    pub fn any(&self, window: &Window) -> bool {
        self.all.iter().any(|(_, h)| h.is_focused(window))
    }

    pub fn go_round(&self, back: bool, window: &mut Window, cx: &mut App) {
        let n = self.order.len();
        if n == 0 {
            return;
        }
        let next = match self.order.iter().position(|h| h.is_focused(window)) {
            Some(i) => (i + if back { n - 1 } else { 1 }) % n,
            None if back => n - 1,
            None => 0,
        };
        window.focus(&self.order[next], cx);
    }
}

/// Closes the sheet once this event is done with (a view can't close the sheet it is in while it is being changed).
pub fn close(window: &mut Window, cx: &mut App) {
    window.defer(cx, layer::close_sheet);
}

pub fn with_tip(d: Stateful<Div>, text: &str) -> Stateful<Div> {
    if text.is_empty() { d } else { d.tooltip(tip(text.to_string())) }
}
