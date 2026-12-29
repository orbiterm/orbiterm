//! The notes' moving lights, as notes.css has them: a header's light sweep, the ember that runs round an AI's face while it works,
//! the ring that runs out while it waits for the user to stop typing, and the light through "is working".
//! Where the system asks for less motion they stand still (the ember at the top, the words in one colour), and nothing is drawn
//! again for them while they stand.

use crate::{c, ca, pt};
use gpui::prelude::*;
use gpui::*;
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

/// The light twice, with as much as the header's width between them: the one goes out at the right as the next comes in.
const LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 40"><defs><linearGradient id="l"><stop offset="0" stop-opacity="0"/><stop offset=".5"/><stop offset="1" stop-opacity="0"/></linearGradient></defs><rect width="100" height="40" fill="url(#l)"/><rect x="200" width="100" height="40" fill="url(#l)"/></svg>"##;

/// The light that crosses a header every 7 s (`.panel > header::after`). Only while the window is the one in front, as the earlier
/// app's page rested behind others; the header must be `relative`. The window moves it by itself: the page isn't drawn again for a
/// light that never stops.
pub(crate) fn sweep(window: &Window, cx: &App) -> Option<AnyElement> {
    if cx.reduce_motion() || !window.is_window_active() {
        return None;
    }
    let color = ca("accent-soft", 0.18);
    let light = canvas(
        move |b, window, cx| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            // It is drawn 300 x 40 and stretched to three headers' width and one's height, about its middle.
            let pose = |middle: f32| Transformation::scale(size(w / 100.0, h / 40.0)).with_translation(point(px(middle - 150.0), px(h / 2.0 - 20.0)));
            let across = TimedTransformation::new(Duration::from_secs(7)).from(pose(-0.5 * w)).to(pose(1.5 * w)).with_max_fps(30.0);
            let light = svg().data(LIGHT.as_bytes()).absolute().top_0().left_0().w(px(300.0)).h(px(40.0)).text_color(color).with_timed_transformation(across);
            let mut light = div().relative().size_full().overflow_hidden().child(light).into_any_element();
            light.prepaint_as_root(b.origin, b.size.map(AvailableSpace::Definite), window, cx);
            light
        },
        |_, mut light, window, cx| light.paint(window, cx),
    );
    Some(light.absolute().inset_0().size_full().into_any_element())
}

/// The ember and the ring, over an AI's face of `side` (in the style sheet's pixels): both lie 0.25rem outside it.
pub(crate) fn mark(sign: Sign, side: f32, id: u32, cx: &App) -> Vec<AnyElement> {
    const OUT: f32 = 3.125;
    let (mid, round) = (side / 2.0, side / 2.0 + OUT);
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

/// "Claude is working": the words in a dim colour with a light running through them (`.np-shim`, 1.8 s).
pub(crate) fn shimmer(text: String, id: impl Into<ElementId>, cx: &App) -> AnyElement {
    let dim = c("txt2");
    let base = div().min_w_0().overflow_hidden().text_ellipsis().text_color(dim);
    if cx.reduce_motion() || text.is_empty() {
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
