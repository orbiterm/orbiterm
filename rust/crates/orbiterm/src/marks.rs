//! The pictures of what stands over a terminal: Apple's own symbols on the Mac, the drawings of the Windows app's pages on Windows.

use crate::ui::scope::cpx;
use crate::ui::{hand, shape};
use gpui::prelude::*;
use gpui::*;
use std::time::Duration;

pub struct Mark {
    symbol: &'static str,
    /// The icon of a theme that has its own.
    own: &'static str,
    /// In a square of 16, drawn with a line (`<svg fill="none" stroke="currentColor">` in the pages).
    lines: &'static str,
}

/// How large, on each system: the text size the symbol goes with and its weight; the drawing's side and the strength of its line.
pub struct Cut {
    pub mac: (f32, FontWeight),
    pub windows: (f32, f32),
}

pub const fn cut(points: f32, weight: FontWeight, side: f32, line: f32) -> Cut {
    Cut { mac: (points, weight), windows: (side, line) }
}

impl Mark {
    pub fn draw(&self, cut: Cut, ink: Hsla) -> Svg {
        if let Some(own) = orbiterm_ui::glyphs::named(self.own) {
            let side = cut.mac.0.max(cut.windows.0);
            return svg().data(own.as_bytes()).cells(orbiterm_ui::glyphs::cells()).flex_none().size(cpx(side)).text_color(ink);
        }
        if let Some(symbol) = orbiterm_ui::symbol::symbol(self.symbol, cut.mac.0, cut.mac.1) {
            return symbol.text_color(ink);
        }
        let ((side, line), lines) = (cut.windows, self.lines);
        let drawing = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="{line}" stroke-linecap="round" stroke-linejoin="round">{lines}</svg>"##);
        svg().data(drawing.as_bytes()).flex_none().size(cpx(side)).text_color(ink)
    }
}

const fn mark(symbol: &'static str, own: &'static str, lines: &'static str) -> Mark {
    Mark { symbol, own, lines }
}

pub const BRANCH: Mark = mark("arrow.triangle.branch", "branch", r#"<circle cx="4.5" cy="3" r="1.6"/><circle cx="4.5" cy="13" r="1.6"/><circle cx="11.5" cy="5" r="1.6"/><path d="M4.5 4.6v6.8M11.5 6.6c0 3.2-7 2.4-7 4.8"/>"#);
pub const PULL: Mark = mark("arrow.triangle.pull", "pull", r#"<circle cx="4" cy="3.4" r="1.6"/><circle cx="4" cy="12.6" r="1.6"/><circle cx="12" cy="12.6" r="1.6"/><path d="M4 5v6M12 11V6.4a2 2 0 0 0-2-2H7.2M8.8 2.8 7.2 4.4 8.8 6"/>"#);
pub const MERGE: Mark = mark("arrow.triangle.merge", "merge", r#"<circle cx="4" cy="3.4" r="1.6"/><circle cx="4" cy="12.6" r="1.6"/><circle cx="12" cy="9" r="1.6"/><path d="M4 5v6M4.6 4.9C5.6 8 7.8 9 10.4 9"/>"#);
pub const TRASH: Mark = mark("trash", "trash", r#"<path d="M2.8 4.4h10.4M6.3 4.4V2.9h3.4v1.5M4.4 4.4l.7 8.6a1 1 0 0 0 1 .9h3.8a1 1 0 0 0 1-.9l.7-8.6M6.9 7v4.4M9.1 7v4.4"/>"#);
pub const OUT: Mark = mark("arrow.up.forward.square", "out", r#"<path d="M9 2.5h4.5V7M13.5 2.5 7.6 8.4M11.5 9.6v2.9a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h2.9"/>"#);
pub const DOWN: Mark = mark("chevron.down", "chev-d", r#"<path d="M3.5 6l4.5 4.5L12.5 6"/>"#);
pub const TICK: Mark = mark("checkmark", "check", r#"<path d="M3.5 8.5l3 3 6-7"/>"#);
pub const CROSS: Mark = mark("xmark", "x", r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#);
pub const CLOCK: Mark = mark("clock", "clock", r#"<circle cx="8" cy="8" r="5.6"/><path d="M8 4.8V8l2.2 1.4"/>"#);
pub const GAUGE: Mark = mark("gauge.with.dots.needle.0percent", "gauge", r#"<path d="M2.5 11.5a5.5 5.5 0 1 1 11 0M8 11.5 5.6 7.4"/>"#);
pub const DONE: Mark = mark("checkmark.circle", "check", r#"<path d="M3.5 8.5l3 3 6-7"/>"#);
pub const TURN: Mark = mark("arrow.triangle.2.circlepath", "sync", r#"<circle cx="8" cy="8" r="5.6"/><path d="M8 4.8V8l2.2 1.4"/>"#);
pub const STAR: Mark = mark("star", "star-o", r#"<path d="M8 1.8l1.9 3.9 4.3.6-3.1 3 .7 4.3L8 11.6l-3.8 2 .7-4.3-3.1-3 4.3-.6z"/>"#);
pub const STAR_FILL: Mark = mark("star.fill", "star", r##"<path fill="#000" d="M8 1.8l1.9 3.9 4.3.6-3.1 3 .7 4.3L8 11.6l-3.8 2 .7-4.3-3.1-3 4.3-.6z"/>"##);

/// A ring with a quarter of it lit that goes round while something works; where motion is reduced three quarters of it, standing still.
/// The two themes with a hand of their own have a character that turns.
pub fn ring(side: f32, faint: Hsla, lit: Hsla, cx: &App) -> Div {
    if hand::own() {
        return hand::turning("turning", lit, cx);
    }
    let still = cx.reduce_motion();
    let half = side / 2.0;
    let r = half - if cfg!(windows) { 0.75 } else { 0.0 };
    // On the Mac the line lies half outside the ring's own square.
    let at = |turn: f32| (half + r * turn.cos(), half + r * turn.sin());
    let (from, to) = if cfg!(windows) { (-0.75, if still { 0.75 } else { -0.25 }) } else { (0.0, if still { 1.5 } else { 0.5 }) };
    let ((x0, y0), (x1, y1)) = (at(from * std::f32::consts::PI), at(to * std::f32::consts::PI));
    let large = u8::from(still);
    let drawn = |body: String| {
        let drawing = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1 -1 {0} {0}" fill="none" stroke="#000" stroke-width="1.5">{body}</svg>"##, side + 2.0);
        svg().data(drawing.as_bytes()).absolute().top(cpx(-1.0)).left(cpx(-1.0)).size(cpx(side + 2.0))
    };
    let arc = drawn(format!(r#"<path d="M{x0} {y0}A{r} {r} 0 {large} 1 {x1} {y1}"/>"#)).text_color(lit);
    let turn = TimedTransformation::rotation(Duration::from_millis(800), Transformation::default()).with_max_fps(60.0);
    div()
        .relative()
        .flex_none()
        .size(cpx(side))
        .child(drawn(format!(r#"<circle cx="{half}" cy="{half}" r="{r}"/>"#)).text_color(faint))
        .child(if still { arc } else { arc.with_timed_transformation(turn) })
}

/// A round light: the AI in a terminal works, or needs the user, and then it goes faint and back once every `turn` milliseconds.
pub fn dot(status: &str, side: f32, turn: u64) -> Option<Svg> {
    const ROUND: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><circle cx="6" cy="6" r="6"/></svg>"##;
    const SQUARE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path d="M0 0h12v12H0z"/></svg>"##;
    let round = svg().data(hand::either(ROUND, SQUARE)).flex_none().size(cpx(side)).text_color(crate::head::status_color(status));
    match status {
        "busy" => Some(round),
        "waiting" => {
            let easing = if cfg!(windows) { Easing::EaseInOut } else { Easing::Linear };
            let faint = TimedTransformation::new(Duration::from_millis(turn)).from(Transformation::alpha(1.0)).to(Transformation::alpha(0.3));
            Some(round.with_timed_transformation(faint.with_alpha_easing(easing).alternate().with_max_fps(30.0)))
        }
        _ => None,
    }
}

/// A line of one point round a rounded box: half out of its edge on the Mac, as Swift strokes one, within it on Windows. Brackets
/// in LuNiZz; their colour is that of the text.
pub fn edge(radius: f32, color: Hsla) -> Div {
    match shape::hand() {
        shape::Hand::Usual => {}
        shape::Hand::Characters => return div().absolute().inset_0().text_color(color).rim(Rim::Brackets(cpx(4.0))),
        shape::Hand::Blocks => return div().absolute().inset_0().border(cpx(1.0)).border_color(color),
    }
    let out = if cfg!(windows) { 0.0 } else { 0.5 };
    div().absolute().inset(cpx(-out)).rounded(cpx(radius + out)).border(cpx(1.0)).border_color(color)
}

/// The same round a button for what is to be done here, which is framed as every other button in the two themes with a hand of their own.
pub fn key_edge(radius: f32, color: Hsla) -> Div {
    use hand::Looks;
    if hand::own() { div().absolute().inset_0().text_color(color).as_key() } else { edge(radius, color) }
}
