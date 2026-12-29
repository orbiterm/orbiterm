//! The hit feel on a friend's card, for the one who fired (attack.js `track`, `blast`): a thin line that fills until the blast,
//! two marks on their picture, then the card flashes, shakes and burns, and cracks in the glass that seal after a while.
//! The page draws the cracks out from the impact, but as each stretch of them starts at once they are all there within a few
//! milliseconds: what one sees, and what this does, is that they fade in.

use crate::attack::{Button, hit_ms};
use crate::model::Moments;
use crate::ease::{along, ease_in};
use crate::screen::Dice;
use crate::words::{Pose, lay, radial};
use crate::{hex, sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::notice;
use std::f32::consts::TAU;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock};

const SHAKE: f32 = 280.0;
/// The glass's amber tint, out from the impact.
static TINT: LazyLock<Option<Arc<RenderImage>>> = LazyLock::new(|| radial(&[(0.0, hex(0xffbe6e).opacity(0.14)), (0.6, hex(0xff963c).opacity(0.04)), (0.8, hex(0xff963c).opacity(0.0))]));
/// The cracks seal at the end.
const FADE: f32 = hit_ms::SEAL as f32;

pub struct Strike {
    /// Drawn over the card, which is `relative` and lets every click through it.
    pub over: AnyElement,
    /// How far the card is off its place now, in the pages' pixels.
    pub shake: (f32, f32),
    /// How strongly the card burns, 0 to 1.
    pub burn: f32,
}

/// Their button is locking on: what it stands in stays in sight without the pointer, so it can be taken back.
pub fn locking(id: &str, cx: &App) -> bool {
    Moments::global(cx).is_some_and(|m| m.read(cx).button(id) == Button::Locking)
}

/// Their page (a profile) is on the screen: a hit on them is a toast then, not the plate on the screen (attack.js `spots`). Put it
/// inside the card; it draws nothing.
pub fn watching(id: &str, cx: &App) -> Option<AnyElement> {
    let moments = Moments::global(cx)?;
    let id = id.to_owned();
    Some(
        canvas(
            move |b, window, cx| {
                if window.content_mask().bounds.intersects(&b) {
                    moments.update(cx, |m, _| m.in_sight(&id));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

/// The light under the fire of a card that burns this strongly (`Strike::burn`), in the fire's own room.
pub fn firelight(burn: f32) -> Div {
    static LIGHT: LazyLock<Option<Arc<RenderImage>>> = LazyLock::new(|| radial(&[(0.0, hex(0xff7014).opacity(0.3)), (0.55, hex(0xff540a).opacity(0.11)), (0.76, hex(0xff540a).opacity(0.0))]));
    let drawn = canvas(|_, _, _| {}, |b, _, window, _| {
        let Some(light) = &*LIGHT else { return };
        let foot = b.bottom_left() + point(b.size.width / 2.0, px(0.0));
        // `ellipse 50% 72% at 50% 100%`, as far as its last colour.
        let whole = Bounds::centered_at(foot, size(b.size.width * 0.76, b.size.height * 1.44 * 0.76));
        window.with_content_mask(Some(ContentMask { bounds: b, ..Default::default() }), |window| lay(window, light, whole, foot, &Pose::default(), None, true));
    });
    div().absolute().inset_0().opacity(burn).child(drawn.size_full())
}

/// `picture`: where their picture is on the card (left, top, side).
pub fn strike(id: &str, picture: (f32, f32, f32), cx: &App) -> Option<Strike> {
    let moments = Moments::global(cx)?;
    let flight = moments.read(cx).attacks.flights.get(id)?;
    let now = flight.t0.elapsed().as_millis() as f32;
    let calm = cx.reduce_motion();
    let (launch, boom, end) = (hit_ms::LAUNCH as f32, hit_ms::BOOM as f32, hit_ms::CRACK as f32);
    if now < launch || now > end {
        return None;
    }
    let hit = now - boom;
    let marks = hit_ms::MARKS.iter().filter(|ms| now >= **ms as f32).count();
    let seed = {
        let mut h = DefaultHasher::new();
        (id, flight.t0).hash(&mut h);
        h.finish()
    };
    let (left, top, side) = picture;
    let places = [(0.36, 0.30), (0.62, 0.58)];
    let marks = places.into_iter().take(marks).flat_map(|(x, y)| {
        let cross = move |down: f32, color: Hsla| {
            div()
                .absolute()
                .left(u(left + side * x - 8.0))
                .top(u(top + side * y - 8.0 + down))
                .size(u(16.0))
                .flex()
                .items_center()
                .justify_center()
                .font_family(sans())
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_size(u(14.0))
                .line_height(relative(1.0))
                .text_color(color)
                .child("\u{2715}")
        };
        let dark = div()
            .absolute()
            .left(u(left + side * x))
            .top(u(top + side * y))
            .size(u(0.2))
            .rounded_full()
            .shadow(vec![BoxShadow { spread_radius: px(4.0), ..notice::light(black().opacity(0.55), 5.0) }]);
        [dark, cross(1.0, black().opacity(0.8)), cross(0.0, hex(if hit >= 0.0 { 0xffb020 } else { 0xfff1de }))]
    });
    let flash = if hit < 0.0 || calm { 0.0 } else { 0.75 * (1.0 - (hit - hit_ms::FLASH as f32) / 180.0).clamp(0.0, 1.0) };
    // Between their coming and their sealing the card stands still and nothing is drawn again for the cracks.
    let since = hit - hit_ms::FLASH as f32;
    let shown = if calm { (since / 400.0).min((end - now) / 400.0) } else { (since / 120.0).min(1.0 - ease_in(1.0 - ((end - now) / FADE).clamp(0.0, 1.0))) }.clamp(0.0, 1.0);
    let burn = if hit < 0.0 || calm { 0.0 } else { along(&[(0.0, 0.0), (0.1, 1.0), (0.5, 1.0), (1.0, 0.0)], (hit / hit_ms::BURN as f32).min(1.0)) };
    let moves = if calm { hit > -100.0 && hit < 600.0 || end - now < 500.0 } else { hit < hit_ms::BURN as f32 || end - now < FADE + 50.0 };
    let shake = if hit < 0.0 || hit > SHAKE || calm {
        (0.0, 0.0)
    } else {
        let p = hit / SHAKE;
        let path = |v: [f32; 6]| along(&[(0.0, v[0]), (0.2, v[1]), (0.4, v[2]), (0.6, v[3]), (0.8, v[4]), (1.0, v[5])], p);
        (path([0.0, -4.0, 4.0, -3.0, 2.0, 0.0]), path([0.0, 1.0, -1.0, 0.0, 1.0, 0.0]))
    };
    let filled = (!calm && hit < 0.0).then(|| (now - launch) / (boom - launch));
    let over = div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .when(flash > 0.0, |d| d.child(div().absolute().inset_0().bg(hex(0xffeccc).opacity(0.85 * flash))))
        .children(marks)
        .children(filled.map(|p| div().absolute().left_0().bottom_0().h(u(2.0)).w(relative(p.clamp(0.0, 1.0))).bg(hex(0xffb020)).shadow(vec![notice::light(hex(0xff8c14).opacity(0.6), 6.0)])))
        .child(
            canvas(
                move |_, window, _| {
                    if moves {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .when(shown > 0.0, |d| {
            let glass = canvas(|_, _, _| {}, move |b, _, window, _| glass(b, seed, window));
            d.child(div().absolute().inset_0().opacity(shown).child(glass.size_full()))
        });
    Some(Strike { over: over.into_any_element(), shake, burn })
}

/// Cracks running out from a point of the glass: a dark edge under a warm cream line, a small ring of splinters round the impact
/// and an amber tint out from it.
fn glass(b: Bounds<Pixels>, seed: u64, window: &mut Window) {
    let em = u(1.0).to_pixels(window.rem_size()).as_f32();
    let (w, h) = (b.size.width.as_f32() / em, b.size.height.as_f32() / em);
    let mut dice = Dice::new(seed);
    let mut roll = |from: f32, to: f32| from + (to - from) * dice.roll();
    let (ix, iy) = (roll(0.3, 0.7) * w, roll(0.3, 0.7) * h);
    let at = |x: f32, y: f32| point(b.origin.x + px(x * em), b.origin.y + px(y * em));

    let mut lines: Vec<[(f32, f32); 2]> = Vec::new();
    let rays = 7 + roll(0.0, 3.99) as usize;
    for k in 0..rays {
        let mut a = (k as f32 + roll(-0.3, 0.3)) / rays as f32 * TAU;
        let len = roll(0.35, 0.9) * w.max(h);
        let parts = 3 + roll(0.0, 2.99) as usize;
        let mut here = (ix, iy);
        for _ in 0..parts {
            let step = len / parts as f32 * roll(0.7, 1.2);
            let next = (here.0 + a.cos() * step, here.1 + a.sin() * step);
            lines.push([here, next]);
            here = next;
            a += roll(-0.35, 0.35);
            if roll(0.0, 1.0) < 0.35 {
                let side = a + if roll(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 } * roll(0.5, 0.9);
                let long = step * roll(0.5, 1.1);
                lines.push([here, (here.0 + side.cos() * long, here.1 + side.sin() * long)]);
            }
        }
    }
    let ring: Vec<(f32, f32)> = (0..9)
        .map(|k| {
            let (a, r) = (k as f32 / 9.0 * TAU + roll(-0.2, 0.2), roll(10.0, 20.0));
            (ix + a.cos() * r, iy + a.sin() * r)
        })
        .collect();
    window.with_content_mask(Some(ContentMask { bounds: b, ..Default::default() }), |window| {
        // css `radial-gradient(circle, …)` reaches as far as the farthest corner.
        let far = px(ix.max(w - ix).hypot(iy.max(h - iy)) * 0.8 * em);
        if let Some(tint) = &*TINT {
            lay(window, tint, Bounds::centered_at(at(ix, iy), size(far * 2.0, far * 2.0)), at(ix, iy), &Pose::default(), None, true);
        }
        for (width, color, more) in [(3.0, hex(0x0a0401).opacity(0.85), false), (1.1, hex(0xffe9cc), true)] {
            let mut path = PathBuilder::stroke(px(width * em));
            for [a, z] in &lines {
                path.move_to(at(a.0, a.1));
                path.line_to(at(z.0, z.1));
            }
            for k in (0..9).filter(|_| more) {
                let (a, z) = (ring[k], ring[(k + 1) % 9]);
                path.move_to(at(a.0, a.1));
                path.line_to(at(z.0, z.1));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    });
}
