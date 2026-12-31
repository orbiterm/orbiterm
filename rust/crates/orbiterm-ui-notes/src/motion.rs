//! The notes' moving lights, as notes.css has them: the ember that runs round an AI's face while it works,
//! the ring that runs out while it waits for the user to stop typing, and the light through "is working".
//! Where the system asks for less motion they stand still (the ember at the top, the words in one colour), and nothing is drawn
//! again for them while they stand.

use crate::{c, ca, pt};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::hand;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

/// What an AI's face wears.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Sign {
    /// Nothing: it is done.
    Still,
    /// An ember on its orbit: it works.
    Orbit,
    /// A ring that runs out: its change waits for the user's pause; this much of it is left (0 to 1).
    Wait(f32),
}

/// How long a change waits for the user to stop typing at most (agentApply in notes.js).
pub(crate) const WAIT: Duration = Duration::from_secs(10);

/// The ember and the ring, over an AI's face of `side` (in the style sheet's pixels): both lie 0.25rem outside it.
pub(crate) fn mark(sign: Sign, side: f32, id: u32, cx: &App) -> Vec<AnyElement> {
    const OUT: f32 = 4.0;
    // (The ember's middle is half a pixel inside its orbit's edge.)
    let (mid, round) = (side / 2.0, side / 2.0 + OUT - 0.5);
    if hand::own() {
        return stepped(sign, side, id, cx);
    }
    let glow = |color: Hsla, blur: f32, spread: f32| BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(blur), spread_radius: px(spread), inset: false };
    match sign {
        Sign::Still => Vec::new(),
        Sign::Orbit => {
            let spark = |turn: f32| {
                let a = TAU * turn;
                div()
                    .absolute()
                    .left(pt(mid + round * a.sin() - 1.5))
                    .top(pt(mid - round * a.cos() - 1.5))
                    .size(pt(3.0))
                    .rounded_full()
                    .bg(rgb(0xfff3cf))
                    .shadow(vec![glow(rgb(0xffd23f).into(), 3.0, 1.0), glow(rgba(0xf88008d9).into(), 7.0, 2.0)])
            };
            if cx.reduce_motion() {
                return vec![spark(0.0).into_any_element()];
            }
            vec![spark(0.0)
                .with_animation(("ember", id), Animation::new(Duration::from_millis(1600)).repeat().with_max_fps(30.0), move |d, t| {
                    let a = TAU * t;
                    d.left(pt(mid + round * a.sin() - 1.5)).top(pt(mid - round * a.cos() - 1.5))
                })
                .into_any_element()]
        }
        Sign::Wait(left) => {
            let p = left.clamp(0.0, 1.0);
            vec![
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        let r = f32::from(b.size.width) / 2.0 - 0.75;
                        let mid = b.center();
                        let at = |a: f32| mid + point(px(r * a.cos()), px(r * a.sin()));
                        let mut ring = |from: f32, sweep: f32, color: Hsla| {
                            let mut path = PathBuilder::stroke(px(1.5));
                            path.move_to(at(from));
                            let halves = if sweep > TAU * 0.5 { 2.0 } else { 1.0 };
                            for k in 1..=halves as usize {
                                path.arc_to(point(px(r), px(r)), px(0.0), false, true, at(from + sweep * k as f32 / halves));
                            }
                            if let Ok(p) = path.build() {
                                window.paint_path(p, color);
                            }
                        };
                        ring(-FRAC_PI_2, TAU * 0.9999, ca("amber", 0.16));
                        if p > 0.0 {
                            ring(-FRAC_PI_2, TAU * p.min(0.9999), c("amber"));
                        }
                    },
                )
                .absolute()
                .left(pt(-OUT))
                .top(pt(-OUT))
                .size(pt(side + 2.0 * OUT))
                .into_any_element(),
            ]
        }
    }
}

/// The same in the two themes: a square that steps round it in eight, and a bar over it that runs out.
fn stepped(sign: Sign, side: f32, id: u32, cx: &App) -> Vec<AnyElement> {
    const DOT: f32 = 3.0;
    let (mid, round) = (side / 2.0, side / 2.0 + 2.0);
    let dot = || div().absolute().size(pt(DOT)).bg(c("amber"));
    let at = move |d: Div, turn: f32| {
        let a = TAU * turn;
        d.left(pt(mid + round * a.sin() - DOT / 2.0)).top(pt(mid - round * a.cos() - DOT / 2.0))
    };
    match sign {
        Sign::Still => Vec::new(),
        Sign::Orbit if cx.reduce_motion() => vec![at(dot(), 0.0).into_any_element()],
        Sign::Orbit => {
            let walk = Animation::new(Duration::from_millis(1600)).repeat().with_max_fps(10.0);
            vec![dot().with_animation(("ember", id), walk, move |d, t| at(d, (t * 8.0).floor() / 8.0)).into_any_element()]
        }
        Sign::Wait(left) => vec![div().absolute().left_0().top(pt(-3.0)).h(pt(2.0)).w(pt(side * left.clamp(0.0, 1.0))).bg(c("amber")).into_any_element()],
    }
}

/// A ring with a lit quarter that turns, once in 0.9 s: something is on its way.
pub(crate) fn turning(side: f32, color: Hsla, cx: &App) -> AnyElement {
    let ring = move |turn: f32| {
        canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let r = f32::from(b.size.width) / 2.0 - f32::from(pt(0.75));
                let at = |a: f32| b.center() + point(px(r * a.cos()), px(r * a.sin()));
                let mut arc = |from: f32, sweep: f32, color: Hsla| {
                    let mut path = PathBuilder::stroke(pt(1.5));
                    path.move_to(at(from));
                    path.arc_to(point(px(r), px(r)), px(0.0), sweep > TAU * 0.5, true, at(from + sweep));
                    if let Ok(p) = path.build() {
                        window.paint_path(p, color);
                    }
                };
                // The lit side is css's top border: the quarter around the top.
                let from = TAU * turn - FRAC_PI_2 - FRAC_PI_2 * 0.5;
                arc(from, FRAC_PI_2, color);
                arc(from + FRAC_PI_2, TAU * 0.75, color.opacity(0.3));
            },
        )
        .size(pt(side))
        .flex_none()
    };
    if cx.reduce_motion() {
        return ring(0.0).into_any_element();
    }
    let spin = Animation::new(Duration::from_millis(900)).repeat().with_max_fps(30.0);
    div().flex_none().with_animation("turning", spin, move |d, t| d.child(ring(t))).into_any_element()
}

/// "Claude is working": the words in a dim colour with a light running through them (`.np-shim`, 1.8 s).
pub(crate) fn shimmer(text: String, id: impl Into<ElementId>, cx: &App) -> AnyElement {
    let dim = c("txt2");
    let base = div().min_w_0().overflow_hidden().text_ellipsis().text_color(dim);
    if hand::own() || cx.reduce_motion() || text.is_empty() {
        return base.child(text).into_any_element();
    }
    let pale = c("accent-pale");
    let n = text.chars().count().max(1) as f32;
    base.with_animation(id, Animation::new(Duration::from_millis(1800)).repeat().with_max_fps(30.0), move |d, t| {
        // The light's middle goes from before the words to past their end; it is 0.75 of their length wide.
        let middle = -0.25 + 3.75 * t;
        let marks = text.char_indices().enumerate().map(|(i, (at, ch))| {
            let near = 1.0 - ((i as f32 + 0.5) / n - middle).abs() / 0.375;
            let color = dim.blend(pale.opacity(near.clamp(0.0, 1.0)));
            (at..at + ch.len_utf8(), HighlightStyle { color: Some(color), ..Default::default() })
        });
        d.child(StyledText::new(text.clone()).with_highlights(marks))
    })
    .into_any_element()
}
