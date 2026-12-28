//! Flames for the tiers (fire.js, the API's fire.ts): a glyph, and a row of still tongues that burn along the bottom edge of a
//! card behind its text. Nothing here moves: today's WebGL fire runs without end; a still picture costs nothing, and the page
//! only draws it when its row is on the screen.
//!
//! Tier 1 is the orange flame of the day's top fifth, tier 2 the blue-white hottest one (five fire days in a week).

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{em, tip};

/// fire.js's LOOKS: the back tongues' edge and inside, the front ones' edge and inside, the hot line.
struct Look {
    back: u32,
    back_in: u32,
    front: u32,
    front_in: u32,
    hot: u32,
    /// How much taller than asked the tongues rise.
    tall: f32,
}

fn look(fire: i64) -> Look {
    if fire >= 2 {
        // blue
        Look { back: 0x297aff, back_in: 0x6bb8ff, front: 0xa8dbff, front_in: 0xf2faff, hot: 0xc7e6ff, tall: 1.45 }
    } else {
        Look { back: 0xeb2400, back_in: 0xff7805, front: 0xffa30f, front_in: 0xfff5bd, hot: 0xffd166, tall: 1.0 }
    }
}

/// The glyph's text colour: .bd-flame is #ff9a1f, f2 #9fd0ff.
pub fn color(fire: i64) -> Hsla {
    rgb(if fire >= 2 { 0x9fd0ff } else { 0xff9a1f }).into()
}

const GLYPH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 14"><path fill="#000" d="M6.3.5c.6 2.3 4.2 4.1 4.2 7.8a4.5 4.5 0 1 1-9 0c0-1.9.9-3.1 1.9-3.8-.1 1.4.5 2.4 1.3 2.8-.4-2.4.4-4.7 1.6-6.8z"/></svg>"##;
const INNER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 14"><path fill="#000" d="M6.2 6.2c.3 1.3 2.3 2.1 2.3 4.1a2.5 2.5 0 1 1-5 0c0-1 .5-1.7 1.1-2.1 0 .8.3 1.3.8 1.5-.2-1.3.2-2.3.8-3.5z"/></svg>"##;

/// The small flame beside a name: orange, or blue for the hottest; `tier` 0 draws nothing but keeps no room. Its tooltip and
/// VoiceOver name say what it is (`leaderboard.fire.todayLong` / `hottestShort`).
pub fn flame(fire: i64, height_em: f32) -> impl IntoElement {
    let label = orbiterm_base::t(if fire >= 2 { "leaderboard.fire.hottestShort" } else { "leaderboard.fire.todayLong" });
    let l = look(fire);
    div()
        .id("flame")
        .relative()
        .flex_none()
        .w(em(height_em * 12.0 / 14.0))
        .h(em(height_em))
        .aria_label(label.clone())
        .tooltip(tip(label))
        .when(fire > 0, |d| {
            d.child(svg().data(GLYPH.as_bytes()).absolute().inset_0().size_full().text_color(color(fire)))
                .child(svg().data(INNER.as_bytes()).absolute().inset_0().size_full().text_color(rgb(l.front_in)))
        })
}

/// A row of still flame tongues rising from the bottom edge of the box it is put in (the box must be `relative`, with the
/// flames behind its content: add this first). `height_em`: how high they reach. `seed` shifts the pattern so neighbouring
/// rows don't look alike (the row's place is enough). `strength` 0..1 fades the whole fire (.9 in rows, .85 on the podium).
pub fn tongues(fire: i64, height_em: f32, seed: u32, strength: f32) -> impl IntoElement {
    let l = look(fire);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let rem = window.rem_size();
            let reach = (rem * height_em * l.tall).min(bounds.size.height);
            let width = bounds.size.width;
            // A tongue each ~0.8 rem wide, never fewer than three.
            let count = ((width / (rem * 0.8)).round() as usize).clamp(3, 120);
            let step = width / count as f32;
            let bottom = bounds.bottom();
            let hash = |i: u32, salt: u32| -> f32 {
                let mut x = i.wrapping_mul(0x9E37_79B1) ^ seed.wrapping_mul(0x85EB_CA6B) ^ salt.wrapping_mul(0xC2B2_AE35);
                x ^= x >> 15;
                x = x.wrapping_mul(0x2C1B_3C6D);
                x ^= x >> 12;
                (x & 0xffff) as f32 / 65535.0
            };
            // Behind: wide and red-orange; in front: narrower, yellow-white, a little shorter.
            for (layer, colors, k, narrow) in [(0u32, (l.back, l.back_in), 0.9f32, 1.0f32), (1, (l.front, l.front_in), 0.62, 0.62)] {
                for i in 0..count {
                    let h = reach * k * (0.35 + 0.65 * hash(i as u32, layer + 1));
                    let cx = bounds.left() + step * (i as f32 + 0.5) + step * 0.35 * (hash(i as u32, layer + 7) - 0.5);
                    let half = step * 0.62 * narrow;
                    let lean = step * 0.45 * (hash(i as u32, layer + 13) - 0.5);
                    for (shrink, color, alpha) in [(1.0f32, colors.0, 0.9f32), (0.55, colors.1, 1.0)] {
                        let (hh, hw) = (h * shrink, half * shrink);
                        let mut p = PathBuilder::fill();
                        p.move_to(point(cx - hw, bottom));
                        p.curve_to(point(cx + lean, bottom - hh), point(cx - hw * 0.15, bottom - hh * 0.45));
                        p.curve_to(point(cx + hw, bottom), point(cx + hw * 0.15, bottom - hh * 0.45));
                        p.close();
                        if let Ok(path) = p.build() {
                            window.paint_path(path, rgb(color).opacity(alpha * strength));
                        }
                    }
                }
            }
            // The hot line along the edge.
            window.paint_quad(fill(Bounds { origin: point(bounds.left(), bottom - px(1.5)), size: size(width, px(1.5)) }, rgb(l.hot).opacity(0.5 * strength)));
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
