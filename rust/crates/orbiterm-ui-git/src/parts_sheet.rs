//! What the worktree sheets are drawn with (worktree.css): the card with its head, notes, steps and buttons, and the texts of
//! the catalogs that hold `<b>` and `<code>`.

use crate::flow::{Line, Piece, flow, spaced};
use crate::look::{cpx, u, zoom};
use crate::sheet_own;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::InputEditorStyle;
use orbiterm_base::tp;
use orbiterm_git::worktrees::StepState;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::gradient::{self, Far};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::scope::{self, At};
use orbiterm_ui::{c, ca, ease, edge, icon, layer, line, mix, mono, motion, shape, tip};
use std::{cell::Cell, rc::Rc, time::Duration};

/// `ship`: as the pull request's, merge and delete sheets draw them. `new`: the New sheet's own, with their ends cut off.
macro_rules! art {
    ($name:ident, $width:literal, $body:literal) => {
        art!($name, $width, "round", "round", $body);
    };
    (new $name:ident, $width:literal, $body:literal) => {
        art!($name, $width, "butt", "miter", $body);
    };
    ($name:ident, $width:literal, $cap:literal, $join:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"", $cap, "\" stroke-linejoin=\"", $join, "\">", $body, "</svg>"
        );
    };
    // One for the head too, where the lines are thicker.
    ($name:ident, $big:ident, $body:literal) => {
        art!($name, "1.5", $body);
        art!($big, "1.8", $body);
    };
}
art!(BRANCH, BRANCH_HEAD, r#"<circle cx="4.5" cy="3" r="1.6"/><circle cx="4.5" cy="13" r="1.6"/><circle cx="11.5" cy="5" r="1.6"/><path d="M4.5 4.6v6.8M11.5 6.6c0 3.2-7 2.4-7 4.8"/>"#);
art!(TRASH, TRASH_HEAD, r#"<path d="M2.8 4.4h10.4M6.3 4.4V2.9h3.4v1.5M4.4 4.4l.7 8.6a1 1 0 0 0 1 .9h3.8a1 1 0 0 0 1-.9l.7-8.6M6.9 7v4.4M9.1 7v4.4"/>"#);
art!(PULL, "1.8", r#"<circle cx="4" cy="3.4" r="1.6"/><circle cx="4" cy="12.6" r="1.6"/><circle cx="12" cy="12.6" r="1.6"/><path d="M4 5v6M12 11V6.4a2 2 0 0 0-2-2H7.2M8.8 2.8 7.2 4.4 8.8 6"/>"#);
art!(MERGE, "1.8", r#"<circle cx="4" cy="3.4" r="1.6"/><circle cx="4" cy="12.6" r="1.6"/><circle cx="12" cy="9" r="1.6"/><path d="M4 5v6M4.6 4.9C5.6 8 7.8 9 10.4 9"/>"#);
art!(DOWN, "2", r#"<path d="M3.5 6l4.5 4.5L12.5 6"/>"#);
art!(CHECK, "2.2", r#"<path d="M3.5 8.5l3 3 6-7"/>"#);
art!(CROSS, "2.2", r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#);
art!(FIELD_OK, "2", r#"<path d="M3.5 8.5l3 3 6-7"/>"#);
art!(FIELD_BAD, "2", r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#);
art!(DONE, "2.4", r#"<path d="M3.5 8.5l3 3 6-7"/>"#);
art!(INFO, "1.5", r#"<circle cx="8" cy="8" r="6"/><path d="M8 7.2v3.6M8 5v.1"/>"#);
art!(WARN, "1.5", r#"<path d="M8 2.2l6.2 11H1.8z"/><path d="M8 6.6v3M8 11.4v.1"/>"#);
art!(PUSH, "1.5", r#"<path d="M8 11.5V3M4.6 6.4 8 3l3.4 3.4M3 13.5h10"/>"#);
art!(COMMIT, "1.5", r#"<circle cx="8" cy="8" r="2.4"/><path d="M1.5 8h4.1M10.4 8h4.1"/>"#);
art!(CHAT, "1.5", r#"<path d="M2.5 4A1.5 1.5 0 0 1 4 2.5h8A1.5 1.5 0 0 1 13.5 4v5.5A1.5 1.5 0 0 1 12 11H7.2L4.4 13.4V11H4A1.5 1.5 0 0 1 2.5 9.5z"/>"#);
art!(OUT, "1.5", r#"<path d="M9 2.5h4.5V7M13.5 2.5 7.6 8.4M11.5 9.6v2.9a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h2.9"/>"#);
// The corner a text area is pulled by, as WebKit draws it.
art!(CORNER, "1.1", r#"<path d="M10.6 1.3 2.1 9.8M10.6 6.1 6.9 9.8"/>"#);
art!(new COPY, "1.4", r#"<rect x="5" y="5" width="8.5" height="8.5" rx="1.6"/><path d="M3 10.5V3.6A1.1 1.1 0 0 1 4.1 2.5H11"/>"#);
art!(new DIRTY, "1.4", r#"<circle cx="8" cy="8" r="6"/><path d="M8 7.2v3.6M8 5v.1"/>"#);
art!(new ALERT, "1.5", r#"<path d="M8 2.2l6.2 11H1.8z"/><path d="M8 6.6v3M8 11.4v.1"/>"#);
art!(new BAD, "1.5", r#"<circle cx="8" cy="8" r="6"/><path d="M8 4.8v3.8M8 11v.1"/>"#);
art!(new RIGHT, "1.5", r#"<path d="M2.5 8h10M9 4.5 12.5 8 9 11.5"/>"#);
/// `border-width: 0 0 2px 2px` of a box of 7.2 by 4, turned by 45 degrees.
const STEP_CROSS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 5 5" fill="none" stroke="#000" stroke-width="0.85"><path d="M0.55 0.55l3.9 3.9M4.45 0.55l-3.9 3.9"/></svg>"##;
pub const TICK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none" stroke="#000" stroke-width="2" stroke-linejoin="miter"><path d="M1.33 5.62L4.87 9.16L10.67 3.36"/></svg>"##;
/// The lit quarter of a ring of 16, and of one of 12.8 with a thicker line.
const ARC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.5"><path d="M2.874 2.874A7.25 7.25 0 0 1 13.126 2.874"/></svg>"##;
const ARC_SMALL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12.8 12.8" fill="none" stroke="#000" stroke-width="2"><path d="M2.582 2.582A5.4 5.4 0 0 1 10.218 2.582"/></svg>"##;

/// How high the page makes a line of a text of this size: whole pixels, what is over is dropped.
pub fn high(size: f32, lines: f32) -> Pixels {
    px((size * zoom() * lines + 0.001).floor())
}

pub fn art(svg: &'static str, size: f32, color: Hsla) -> Svg {
    icon(svg, size / orbiterm_ui::TEXT, color)
}

/// A ring that turns while something runs: a step's, a check's. Still where motion is reduced.
pub fn ring(id: impl Into<ElementId>, color: Hsla, cx: &App) -> Div {
    if hand::own() {
        return hand::turning(id, color, cx).text_size(u(12.0));
    }
    wheel(id, 16.0, 1.5, ARC, color, cx)
}

/// The same in a button.
pub fn button_ring(cx: &App) -> Div {
    if hand::own() {
        return hand::turning("button-ring", hand::main_ink(), cx).text_size(u(12.0));
    }
    wheel("button-ring", 12.8, 2.0, ARC_SMALL, faded(), cx)
}

fn wheel(id: impl Into<ElementId>, size: f32, line: f32, arc: &'static str, color: Hsla, cx: &App) -> Div {
    let arc = art(arc, size, color);
    let turning = if cx.reduce_motion() {
        arc.into_any_element()
    } else {
        arc.with_animation(id, Animation::new(Duration::from_millis(800)).repeat(), |s, d| s.with_transformation(Transformation::rotate(percentage(d)))).into_any_element()
    };
    div().relative().flex_none().size(u(size)).child(div().absolute().inset_0().rounded_full().border(cpx(line)).border_color(color.opacity(0.3))).child(turning)
}

/// A catalog text with its marks: bold in `strong`, code in the pages' code font. The values given are shown as they are.
pub fn rich(key: &str, values: &[(&str, &str)], strong: Hsla) -> Rich {
    let safe: Vec<(&str, String)> = values.iter().map(|(k, v)| (*k, plain(v))).collect();
    let safe: Vec<(&str, &str)> = safe.iter().map(|(k, v)| (*k, v.as_str())).collect();
    Rich { text: tp(key, &safe), strong, code: false }
}

/// A name or a message as it is, in a text with marks.
pub fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

/// A text that has its marks already.
pub fn rich_of(text: String) -> Rich {
    Rich { text, strong: c("hi"), code: false }
}

/// "**Title** text", as the boxes say what went wrong.
pub fn titled(title: &str, text: &str) -> Rich {
    rich_of(format!("<b>{}</b> {}", plain(title), plain(text)))
}

/// Text that holds only `<b>`, `<code>` and `<sm>` (what is said quietly behind it).
#[derive(IntoElement)]
pub struct Rich {
    text: String,
    strong: Hsla,
    /// What is bold is written as code (the field's error).
    code: bool,
}

impl Rich {
    /// More after it: plain, or a catalog's other text.
    pub fn then(mut self, more: &str) -> Self {
        if !self.text.ends_with(' ') {
            self.text.push(' ');
        }
        self.text.push_str(more);
        self
    }

    pub fn quietly(self, more: String) -> Self {
        self.then(&format!("<sm>{more}</sm>"))
    }

    pub fn then_code(self, more: &str) -> Self {
        self.then(&format!("<code>{}</code>", plain(more)))
    }

    pub fn as_code(self) -> Self {
        Rich { code: true, ..self }
    }

    fn pieces(&self) -> Vec<Piece> {
        let mut out = vec![];
        let (mut bold, mut code, mut quiet) = (false, false, false);
        let mut rest = self.text.as_str();
        while !rest.is_empty() {
            if let Some(end) = rest.find('>').filter(|_| rest.starts_with('<')) {
                match &rest[..=end] {
                    "<b>" => bold = true,
                    "</b>" => bold = false,
                    "<code>" => code = true,
                    "</code>" => code = false,
                    "<sm>" => quiet = true,
                    "</sm>" => quiet = false,
                    _ => {}
                }
                rest = &rest[end + 1..];
                continue;
            }
            let (piece, after) = rest.split_at(rest.find('<').filter(|i| *i > 0).unwrap_or(rest.len()));
            rest = after;
            let as_code = code || bold && self.code;
            out.push(Piece {
                text: piece.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"),
                color: if bold { Some(self.strong) } else if code { Some(c("txt2")) } else { quiet.then(|| c("dim")) },
                weight: bold.then_some(FontWeight::SEMIBOLD),
                family: as_code.then(mono),
                scale: as_code.then_some(0.92),
            });
        }
        out
    }
}

impl RenderOnce for Rich {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        flow(self.pieces())
    }
}

/// The page the sheets are in isn't zoomed: the text size setting leaves them as they are.
pub fn unzoomed<V: 'static>(draw: fn(&mut V, &mut Window, &mut Context<V>) -> AnyElement, cx: &Context<V>) -> At {
    let view = cx.entity();
    scope::at(1.0, move |window, cx| view.update(cx, |view, cx| draw(view, window, cx)))
}

/// Where a sheet stands.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// In the middle of the window, with an edge that turns.
    Alone,
    /// Hanging from the top of this, which lies under the head of what it was asked from; only that is dimmed.
    Under(Bounds<Pixels>),
    /// The same in a terminal: it may be low, so the text goes on behind the buttons, which fade it out.
    Hanging(Bounds<Pixels>),
}

/// A sheet over what it dims, its card in place. `shut` runs on a press beside it: not on a click, which Enter is too, and
/// so is text of the card that is selected until out here.
pub fn stage(place: Place, card: Stateful<Div>, shut: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    let inside = Rc::new(Cell::new(false));
    let on_card = inside.clone();
    let veil = |color: Hsla| div().absolute().inset_0().bg(color);
    let on = div().absolute().flex().justify_center().px(u(24.0));
    let on = match place {
        Place::Alone => on.inset_0().items_center().py(u(24.0)).child(veil(sheet_own::veil(black().opacity(0.32), true)).backdrop(3.0, 1.0, px(0.0))),
        Place::Under(at) | Place::Hanging(at) => {
            let veil = veil(sheet_own::veil(ca("deep", 0.55), false)).with_animation("wt-fade", Animation::new(Duration::from_millis(200)), |d, t| d.opacity(t));
            on.left(at.left()).top(at.top()).w(at.size.width).h(at.size.height).overflow_hidden().items_start().pb(u(16.0)).child(veil.backdrop(2.0, 0.8, px(0.0)))
        }
    };
    div()
        .id("wt-stage")
        .key_context("WorktreeSheet")
        .relative()
        .size_full()
        .font_family(shape::sans())
        .text_size(u(13.0))
        .line_height(high(13.0, 1.45))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !inside.replace(false) {
                shut(window, cx);
            }
        })
        .child(on.child(card.on_mouse_down(MouseButton::Left, move |_, _, _| on_card.set(true)).with_animation(
            "wt-pop",
            Animation::new(Duration::from_millis(if place == Place::Alone { 280 } else { 260 })).with_easing(ease::rest),
            |d, t| d.opacity(t).top(u(-12.0 * (1.0 - t))),
        )))
}

/// How high the buttons are.
const BUTTON: f32 = 32.0;

/// The card: `body` scrolls when the window is low, `foot` (its buttons) always shows; a light runs over its top while it works.
pub fn card(place: Place, title: &str, width: f32, busy: bool, scroll: &ScrollHandle, body: Vec<AnyElement>, foot: Option<AnyElement>, cx: &App) -> Stateful<Div> {
    let run = (busy && !cx.reduce_motion()).then(|| {
        let edge = || linear_color_stop(ca("accent-soft", 0.0), 0.0);
        let half = |angle: f32| div().h_full().flex_1().when(hand::own(), |d| d.bg(hand::on())).when(!hand::own(), |d| d.bg(linear_gradient(angle, edge(), linear_color_stop(c("accent-soft"), 1.0))));
        div().absolute().top_0().left_0().right_0().h(cpx(2.0)).overflow_hidden().child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(0.4))
                .flex()
                .child(half(90.0))
                .child(half(270.0))
                .with_animation("wt-run", Animation::new(Duration::from_millis(1100)).repeat().with_easing(ease::rest), |d, t| d.left(relative(-0.4 + 1.4 * t))),
        )
    });
    let alone = place == Place::Alone;
    let hangs = matches!(place, Place::Hanging(_));
    let high = if foot.is_some() { BUTTON } else { 0.0 };
    let under = if hangs { 30.0 + high + 16.0 } else { 4.0 };
    let buttons = div().flex_none().px(u(20.0)).pb(u(16.0)).map(|d| {
        if !hangs {
            return d.pt(u(14.0));
        }
        if hand::own() {
            return d.absolute().bottom_0().left_0().right_0().pt(u(12.0)).bg(hand::over_page(c("bg")));
        }
        let fade = linear_gradient(180.0, linear_color_stop(ca("bg", 0.0), 0.0), linear_color_stop(ca("bg", 0.97), 0.35));
        d.absolute().bottom_0().left_0().right_0().pt(u(12.0)).bg(fade).rounded_b(u(13.0))
    });
    // Under a head its upper corners are straight: they lie above the card, which cuts them off.
    let ground = gradient::ground(170.0, &[(ca("glass-top", 0.97), 0.0), (ca("surface", 0.98), 0.55), (ca("bg", 0.98), 1.0)], u(13.0)).when(!alone, |d| d.top(u(-14.0)));
    div()
        .id("wt-card")
        .role(Role::Dialog)
        .aria_label(title.to_owned())
        .relative()
        .flex()
        .flex_col()
        .w(u(sheet_own::wider(width)))
        .max_w_full()
        .max_h_full()
        .overflow_hidden()
        .map(|d| if alone { d.rounded(u(14.0)).border_1() } else { d.rounded_b(u(14.0)).border_l_1().border_r_1().border_b_1() })
        .border_color(hand::rim(0.42))
        .text_color(c("txt"))
        .map(|d| {
            if hand::own() {
                return sheet_own::card(d).text_size(u(12.0));
            }
            d.shadow(vec![light(black().opacity(0.62), 26.0, 60.0), light(ca("accent", 0.2), 0.0, 32.0), inner_light(0.05)]).child(ground)
        })
        // Its rows keep their height and scroll: straight in the scroller, a field would be pressed flat in a low window.
        .child(div().id("wt-body").flex_1().min_h_0().overflow_y_scroll().contain_scroll().track_scroll(scroll).flex().flex_col().px(u(20.0)).pt(u(18.0)).pb(u(under)).child(div().flex().flex_none().flex_col().children(body)))
        .child(buttons.children(foot))
        .children(run)
        .when(alone && !hand::own(), |d| d.child(div().absolute().inset_0().child(edge::turning(5.0, 14.0, 2.0))))
}

/// css's shadow and glow, their sizes with the text.
fn light(color: Hsla, down: f32, blur: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), cpx(down)), blur_radius: cpx(blur), spread_radius: px(0.0), inset: false }
}

/// The white line along an upper edge, from the inside.
fn inner_light(strength: f32) -> BoxShadow {
    BoxShadow { color: white().opacity(strength), offset: point(px(0.0), px(1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true }
}

/// The light of a field that is written in.
fn halo(color: Hsla) -> BoxShadow {
    BoxShadow { spread_radius: cpx(3.0), ..light(color, 0.0, 0.0) }
}

/// `svg`: drawn for a head (`…_HEAD`).
pub fn head(svg: &'static str, title: String, sub: Option<Line>) -> Div {
    if hand::own() {
        return sheet_own::head(svg, title, sub);
    }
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
                .shadow(vec![light(ca("accent", 0.35), 4.0, 16.0)])
                .child(gradient::ground(155.0, &[(c("accent-pale"), 0.0), (c("accent-soft"), 0.32), (c("accent"), 0.68), (mix(c("accent"), black(), 0.38), 1.0)], u(11.2)))
                .child(div().absolute().inset_0().rounded(u(11.2)).shadow(vec![inner_light(0.35)]))
                .child(art(svg, 19.2, c("ink"))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(spaced(title, -0.005).text_color(c("hi")).text_size(u(15.0)).line_height(high(15.0, 1.45)).font_weight(FontWeight(650.0)))
                .child(div().mt(u(1.6)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c("txt3")).children(sub)),
        )
}

/// What a head says of where: "repo · from ⎇ branch → ⎇ base".
pub fn sub(repo: &str, words: &str, branches: &[&str]) -> Line {
    let piece = |text: String| Piece { text, ..Piece::default() };
    let mut out = vec![Piece { color: Some(c("txt2")), weight: Some(FontWeight::SEMIBOLD), ..piece(repo.to_owned()) }, piece(format!(" {words}"))];
    for (i, b) in branches.iter().enumerate() {
        out.push(piece(if i > 0 { " \u{2192} ".to_owned() } else { " ".to_owned() }));
        out.push(branch(b));
    }
    Line(out)
}

/// A branch as the sheets write it.
pub fn branch(name: &str) -> Piece {
    Piece { text: format!("\u{2387} {name}"), color: Some(c(hand::either("accent-soft", "violet"))), ..Piece::default() }
}

/// What stands over a field, or before it on its line.
pub fn label(text: String) -> Div {
    if hand::own() {
        return sheet_own::label(text);
    }
    spaced(text, 0.02).flex_none().text_color(c("txt2")).text_size(u(12.0)).line_height(high(12.0, 1.45)).font_weight(FontWeight::SEMIBOLD)
}

/// A line of small text under a field.
pub fn hint(text: impl IntoElement) -> Div {
    div().mt(u(6.4)).text_size(u(12.0)).line_height(high(12.0, 1.5)).text_color(c("txt3")).child(text)
}

/// The frame of a text field, lit while it is written in, red when what it holds can't be used.
#[track_caller]
pub fn field(focused: bool, bad: bool) -> Div {
    let color = if bad { c("red") } else { c("accent") };
    if hand::own() {
        let color = if focused && !bad { hand::on() } else if bad { color } else { line() };
        return div().relative().flex().items_center().text_color(c("hi")).border_1().border_color(color).as_field();
    }
    div()
        .relative()
        .flex()
        .items_center()
        .rounded(u(8.0))
        .border_1()
        .border_color(if bad || focused { color } else { ca("accent", 0.38) })
        .transition(motion::ms(150).calm())
        .bg(hand::well(0.34))
        .text_color(c("hi"))
        .when(focused || bad, |d| d.shadow(vec![halo(color.opacity(if bad { 0.2 } else { 0.24 }))]))
}

/// What is typed into it. A field that is off is faded as a whole, by who draws it.
pub fn typed() -> InputEditorStyle {
    hand::typed(InputEditorStyle { caret: c("accent"), selection: ca("accent", 0.45), off_alpha: 1.0, ..InputEditorStyle::default() })
}

/// The sheet's notes, under a hairline.
pub fn notes(rows: Vec<AnyElement>) -> AnyElement {
    under_line().children(rows).into_any_element()
}

fn under_line() -> Div {
    if hand::own() {
        let dashes = div().absolute().top_0().left_0().right_0().child(hand::dashes());
        return div().relative().flex().flex_col().gap(u(6.0)).mt(u(16.0)).pt(u(12.0)).text_size(u(12.0)).child(dashes);
    }
    div().flex().flex_col().gap(u(6.0)).mt(u(16.0)).pt(u(12.0)).border_t_1().border_color(hand::rim(0.18))
}

pub fn note(svg: &'static str, text: impl IntoElement) -> AnyElement {
    note_in(svg, c(hand::either("accent-soft", "sky")), c("txt3"), text)
}

pub fn note_warn(text: impl IntoElement) -> AnyElement {
    let color = c(hand::either("amber", "warn"));
    note_in(WARN, color, color, text)
}

pub fn note_in(svg: &'static str, mark: Hsla, color: Hsla, text: impl IntoElement) -> AnyElement {
    note_marked(art(svg, hand::either(14.0, 16.0), mark).mt(u(hand::either(1.6, 1.0))), color, text)
}

/// A note with a mark of its own before it.
pub fn note_marked(mark: impl IntoElement, color: Hsla, text: impl IntoElement) -> AnyElement {
    div().flex().items_start().gap(u(8.0)).text_size(u(12.0)).line_height(high(12.0, 1.45)).text_color(color).child(mark).child(div().flex_1().min_w_0().child(text)).into_any_element()
}

/// The box that says what stands in the way (red) or what is left to do (amber).
pub fn call(bad: bool, svg: &'static str, content: impl IntoElement) -> AnyElement {
    let (frame, text, line) = if bad { ("red", c("red-soft"), 0.4) } else { ("amber", c("amber"), 0.45) };
    if hand::own() {
        let (frame, text) = if bad { ("red", text) } else { ("warn", c("warn")) };
        let row = sheet_own::said(ca(frame, 0.8)).flex().items_start().gap(u(8.0)).mt(u(12.0)).line_height(high(12.0, 1.5)).text_size(u(12.0)).text_color(text);
        return row.child(art(svg, 16.0, text).mt(u(1.0))).child(div().flex_1().min_w_0().child(content)).into_any_element();
    }
    div()
        .flex()
        .items_start()
        .gap(u(8.0))
        .mt(u(12.0))
        .px(u(12.0))
        .py(u(10.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(ca(frame, line))
        .bg(ca(frame, 0.08))
        .text_size(u(12.0))
        .line_height(high(12.0, 1.5))
        .text_color(text)
        .child(art(svg, 14.0, text).mt(u(1.6)))
        .child(div().flex_1().min_w_0().child(content))
        .into_any_element()
}

/// The same for a title, a text and what git said.
pub fn call_said(svg: &'static str, title: &str, text: &str, git: String) -> AnyElement {
    let git = (!git.is_empty()).then(|| div().mt(u(4.0)).text_color(c("txt3")).font_family(mono()).text_size(u(11.0)).line_height(high(11.0, 1.4)).child(git));
    call(true, svg, div().child(titled(title, text)).children(git))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Step(StepState),
    Bad,
}

/// The list of what the sheet does, with where it is.
pub fn steps(list: Vec<(String, String, Mark)>, cx: &App) -> AnyElement {
    let sign = |text: &'static str, size: f32, weight: f32| div().text_size(u(size)).line_height(line::normal(&shape::sans(), size)).font_weight(FontWeight(weight)).child(text);
    let rows = list.into_iter().enumerate().map(|(i, (text, detail, mark))| {
        let dot = |color: Hsla| div().flex().flex_none().items_center().justify_center().size(u(16.0)).rounded_full().border(cpx(1.5)).border_color(color).text_color(color);
        let (color, dot) = match mark {
            Mark::Step(StepState::Done) => (c("txt2"), dot(c("accent-soft")).bg(c("accent-soft")).text_color(c("ink")).child(sign("\u{2713}", 9.6, 700.0))),
            Mark::Step(StepState::Now) => (c("hi"), ring(("step", i), c("accent"), cx)),
            Mark::Step(StepState::Todo) => (c("dim"), dot(c("dim2"))),
            Mark::Step(StepState::Warn) => (c("amber"), dot(c("amber")).child(sign("!", 9.6, 800.0))),
            Mark::Bad => (c("red-soft"), dot(c("red")).child(art(STEP_CROSS, 5.0, c("red")).relative().left(u(-0.25)).top(u(0.75)))),
        };
        let (color, dot) = match hand::own() {
            true => (if mark == Mark::Step(StepState::Now) { hand::on() } else { color }, sheet_own::step(i, mark, cx)),
            false => (color, dot),
        };
        let now = mark == Mark::Step(StepState::Now);
        let piece = |text: String| Piece { text, ..Piece::default() };
        let said = vec![piece(format!("{text}{}", if now { "\u{2026}" } else { "" })), piece(" ".into()), Piece { color: Some(c("txt2")), weight: Some(FontWeight::NORMAL), family: Some(mono()), scale: Some(0.92), ..piece(detail) }];
        div().flex().items_center().gap(u(8.0)).text_color(color).when(now, |d| d.font_weight(FontWeight::SEMIBOLD)).child(dot).child(flow(said).flex_1())
    });
    under_line().children(rows).into_any_element()
}

/// `outline: 2px solid; outline-offset: 2px`, the gap in the card's own dark.
pub fn focus_ring() -> Vec<BoxShadow> {
    [("accent-soft", 4.0), ("surface", 2.0)].map(|(color, wide)| BoxShadow { spread_radius: cpx(wide), ..light(c(color), 0.0, 0.0) }).into()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    /// The one thing to do here: Enter does it.
    Go,
    Glass,
    Danger,
}

/// The letters of a main button that is off.
fn faded() -> Hsla {
    mix(c("bg"), c("ink"), 0.42)
}

/// `mark`: what stands before its text.
pub fn btn(id: &'static str, kind: Btn, mark: Option<AnyElement>, text: String, focus: &FocusHandle, off: bool) -> Stateful<Div> {
    let lit = |strength: f32, blur: f32| vec![light(ca("accent", strength), 4.0, blur)];
    div()
        .id(id)
        .role(Role::Button)
        .track_focus(focus)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(7.2))
        .h(u(BUTTON))
        .px(u(14.0))
        .rounded(u(8.0))
        .border_1()
        .whitespace_nowrap()
        .font_weight(FontWeight::SEMIBOLD)
        .aria_label(text.clone())
        .transition(motion::ms(150).only(&[Fading::Background, Fading::Border, Fading::Shadow, Fading::Opacity]).calm())
        .map(|d| match kind {
            _ if hand::own() => sheet_own::btn(d, kind, off),
            // Faded as one picture: its ground doesn't shine through its frame and its letters.
            Btn::Go if off => d.border_color(mix(c("bg"), c("accent"), 0.42)).bg(linear_gradient(180.0, linear_color_stop(ca("accent-soft", 0.42), 0.0), linear_color_stop(ca("accent", 0.42), 1.0))).text_color(faded()),
            Btn::Go => d.border_color(c("accent")).bg(linear_gradient(180.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0))).text_color(c("ink")).shadow(lit(0.3, 16.0)).hover(|s| s.shadow(lit(0.5, 20.0))).child(div().absolute().inset_0().rounded(u(7.0)).shadow(vec![inner_light(0.35)])),
            Btn::Glass => d.border_color(hand::rim(0.32)).bg(white().opacity(0.04)).text_color(c("txt")).when(!off, |d| d.hover(|s| s.border_color(c("accent-soft")).text_color(c("hi")))),
            Btn::Danger => d.border_color(c("red")).bg(ca("red", 0.12)).text_color(c("red-soft")).when(!off, |d| d.hover(|s| s.bg(ca("red", 0.22)).text_color(c("hi")))),
        })
        .focus_visible(|s| s.shadow(focus_ring()))
        .map(|d| if off { d.when(!hand::own() && kind != Btn::Go, |d| d.opacity(0.42)) } else { d.cursor(shape::pointer()) })
        .children(mark)
        .child(text)
}

/// The sign for Enter on the main button.
pub fn enter_key() -> Div {
    div().font_family(mono()).font_weight(FontWeight::NORMAL).text_size(u(12.0)).line_height(line::normal(&mono(), 12.0)).opacity(0.7).child("\u{21a9}")
}

/// Keys and what they do, at the left of the buttons: "⌘1–⌘4 pick the AI".
pub fn keys(list: &[String], text: String) -> Div {
    let key = |k: &String| if hand::own() { div().flex_none().text_color(c("amber")).child(k.clone()) } else { div().flex_none().mt(u(2.0)).px(u(4.0)).rounded(u(3.2)).border_1().border_color(c("dim2")).text_color(c("txt3")).font_family(mono()).text_size(u(10.0)).line_height(line::normal(&mono(), 10.0)).child(k.clone()) };
    let list = list.iter().enumerate().map(|(i, k)| div().flex().items_start().when(i > 0, |d| d.child("\u{2013}")).child(key(k)));
    div().flex().flex_1().min_w_0().items_start().text_size(u(11.0)).line_height(high(11.0, 1.45)).text_color(c("dim")).children(list).child(div().min_w_0().child(format!(" {text}")))
}

pub fn link(id: &'static str, text: String, focus: &FocusHandle) -> Stateful<Div> {
    let tone = hand::either("accent-soft", "sky");
    div().id(id).role(Role::Button).track_focus(focus).focus_visible(|s| s.rounded(px(1.0)).shadow(focus_ring())).aria_label(text.clone()).flex_none().text_color(c(tone)).underline().text_decoration_color(ca(tone, hand::either(0.45, 1.0))).cursor(shape::pointer()).hover(|s| s.text_color(c("hi")).underline().text_decoration_color(c("hi"))).child(text)
}

/// Files as small framed names, `max` of them; how many are left out is said in `quiet`.
pub fn names(all: &[String], max: usize, frame: Hsla, color: Hsla, quiet: Hsla) -> Div {
    if hand::own() {
        let one = |name: &String| div().max_w_full().overflow_hidden().text_ellipsis().text_color(c("sky")).child(name.clone());
        let more = all.len().saturating_sub(max);
        let more = (more > 0).then(|| div().text_color(quiet).child(tp("ship.andMoreBare", &[("count", &more.to_string())])));
        return div().flex().flex_wrap().items_start().gap_x(u(14.0)).gap_y(u(2.0)).children(all.iter().take(max).map(one)).children(more);
    }
    let one = |name: &String| div().px(u(6.0)).max_w_full().overflow_hidden().text_ellipsis().rounded(u(4.0)).border_1().border_color(frame).text_color(color).font_family(mono()).text_size(u(11.0)).line_height(u(20.0)).child(name.clone());
    let more = all.len().saturating_sub(max);
    let more = (more > 0).then(|| div().text_color(quiet).child(tp("ship.andMoreBare", &[("count", &more.to_string())])));
    div().flex().flex_wrap().items_start().gap(u(4.0)).children(all.iter().take(max).map(one)).children(more)
}

/// It worked: what is there now. The lit ring comes up with a glow, and its check is drawn.
pub fn done(title: String, lines: Vec<AnyElement>, cx: &App) -> AnyElement {
    if hand::own() {
        return sheet_own::done(title, lines);
    }
    let ring = |size: f32, glow: f32, drawn: f32| {
        // `radial-gradient(circle at 35% 30%, …)`, out to the farthest corner.
        let far = Far::Parts(0.955, 0.955);
        let check = div().absolute().top(u(9.2)).left(u(9.2)).h(u(17.6)).w(u(17.6 * drawn)).overflow_hidden().child(art(DONE, 17.6, c("ink")));
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(u(36.0))
            .child(
                div()
                    .relative()
                    .size(u(36.0 * size))
                    .rounded_full()
                    .shadow(vec![BoxShadow { spread_radius: cpx(12.0 * glow), ..light(ca("accent", 0.7 * (1.0 - glow)), 0.0, 0.0) }])
                    .child(gradient::radial((0.35, 0.3), far, vec![(0.0, c("accent-pale")), (0.45, c("accent-soft")), (1.0, c("accent"))], 18.0 * size)),
            )
            .child(check)
    };
    let beat = if cx.reduce_motion() {
        ring(1.0, 1.0, 1.0).into_any_element()
    } else {
        div()
            .with_animation("wt-done", Animation::new(Duration::from_millis(1000)), move |d, t| {
                let part = |from: f32, long: f32| ((t - from) / long).clamp(0.0, 1.0);
                let size = if t < 0.595 { 0.6 + 0.46 * ease::rest(part(0.1, 0.495)) } else { 1.06 - 0.06 * ease::rest(part(0.595, 0.405)) };
                d.child(ring(size, ease::rest(part(0.1, 0.9)), ease::rest(part(0.18, 0.32))))
            })
            .into_any_element()
    };
    // Its light stands behind the ring, out to seven tenths of the way to the farthest corner.
    let ground = gradient::radial((0.0388, 0.5), Far::Corner, vec![(0.0, ca("accent", 0.22)), (0.7, ca("accent", 0.0))], 9.0);
    div()
        .relative()
        .flex()
        .items_center()
        .gap(u(12.0))
        .p(u(14.0))
        .rounded(u(10.0))
        .border_1()
        .border_color(ca("accent-soft", 0.45))
        .bg(hand::well(0.22))
        .child(ground)
        .child(beat)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_color(c("hi")).text_size(u(15.0)).line_height(high(15.0, 1.45)).font_weight(FontWeight(650.0)).child(title))
                .children(lines.into_iter().map(|l| div().mt(u(1.6)).text_color(c("txt3")).text_size(u(12.0)).line_height(high(12.0, 1.45)).child(l))),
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

    /// The next stop of Tab; one that is off isn't one.
    pub fn get(&mut self, name: &'static str, on: bool, cx: &App) -> FocusHandle {
        let handle = self.find(name, cx);
        if on {
            self.add(handle.clone());
        }
        handle
    }

    pub fn find(&mut self, name: &'static str, cx: &App) -> FocusHandle {
        let found = self.all.iter().find(|(n, _)| *n == name).map(|(_, h)| h.clone());
        found.unwrap_or_else(|| {
            let h = cx.focus_handle();
            self.all.push((name, h.clone()));
            h
        })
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
pub fn close<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
    let view = cx.entity_id();
    window.defer(cx, move |window, cx| layer::close_view(view, window, cx));
}

pub fn with_tip(d: Stateful<Div>, text: &str) -> Stateful<Div> {
    if text.is_empty() { d } else { d.tooltip(tip(text.to_string())) }
}
