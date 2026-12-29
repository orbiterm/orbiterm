//! The hit feel on a friend's card, for the one who fired (attack.js `track`, `blast`): a thin line that fills until the blast,
//! two marks on their picture, then the card flashes, shakes and burns, and cracks in the glass that seal after a while.

use crate::attack::{Button, hit_ms};
use crate::model::Moments;
use crate::screen::{Dice, along};
use crate::{hex, sans, u};
use gpui::prelude::*;
use gpui::*;
use std::f32::consts::TAU;
use std::hash::{DefaultHasher, Hash, Hasher};

const SHAKE: f32 = 280.0;
/// The cracks draw out from the impact, and seal at the end.
const CRACK: f32 = 220.0;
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
    let marks = places.into_iter().take(marks).map(|(x, y)| {
        div()
            .absolute()
            .left(u(left + side * x - 8.0))
            .top(u(top + side * y - 8.0))
            .size(u(16.0))
            .flex()
            .items_center()
            .justify_center()
            .font_family(sans())
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_size(u(14.0))
            .line_height(relative(1.0))
            .text_color(hex(if hit >= 0.0 { 0xffb020 } else { 0xfff1de }))
            .child("\u{2715}")
    });
    let flash = if hit < 0.0 || calm { 0.0 } else { 0.75 * (1.0 - (hit - hit_ms::FLASH as f32) / 180.0).clamp(0.0, 1.0) };
    // The cracks still draw out, or seal; between the two the card stands still and nothing is drawn again for them.
    let (grown, shown) = if hit < 0.0 {
        (0.0, 0.0)
    } else if calm {
        (1.0, (hit / 400.0).min((end - now) / 400.0).clamp(0.0, 1.0))
    } else {
        let h = hit - hit_ms::FLASH as f32;
        ((h / CRACK).clamp(0.0, 1.0), (h / 120.0).min((end - now) / FADE).clamp(0.0, 1.0))
    };
    let burn = if hit < 0.0 || calm { 0.0 } else { along(&[(0.0, 0.0), (0.1, 1.0), (0.5, 1.0), (1.0, 0.0)], (hit / hit_ms::BURN as f32).min(1.0)) };
    let moves = if calm { hit > -100.0 && hit < 500.0 || end - now < 500.0 } else { hit < hit_ms::BURN as f32 || end - now < FADE + 50.0 };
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
        .children(filled.map(|p| div().absolute().left_0().bottom_0().h(u(2.0)).w(relative(p.clamp(0.0, 1.0))).bg(hex(0xffb020))))
        .child(
            canvas(
                move |_, window, _| {
                    if moves {
                        window.request_animation_frame();
                    }
                },
                move |b, _, window, _| {
                    if shown > 0.0 {
                        glass(b, seed, grown, shown, window);
                    }
                },
            )
            .absolute()
            .inset_0(),
        );
    Some(Strike { over: over.into_any_element(), shake, burn })
}

/// Cracks running out from a point of the glass, `grown` of their length: a dark edge under a warm cream line, and a small ring
/// of splinters round the impact.
fn glass(b: Bounds<Pixels>, seed: u64, grown: f32, shown: f32, window: &mut Window) {
    let em = u(1.0).to_pixels(window.rem_size()).as_f32();
    let (w, h) = (b.size.width.as_f32() / em, b.size.height.as_f32() / em);
    let mut dice = Dice::new(seed);
    let mut roll = |from: f32, to: f32| from + (to - from) * dice.roll();
    let (ix, iy) = (roll(0.3, 0.7) * w, roll(0.3, 0.7) * h);
    let at = |x: f32, y: f32| point(b.origin.x + px(x * em), b.origin.y + px(y * em));
    window.paint_quad(fill(b, hex(0xffaa55).opacity(0.05 * shown)));

    let mut lines: Vec<[(f32, f32); 2]> = Vec::new();
    // A stretch of a crack from `from` to `to` of its length, as far as it has grown.
    let mut stretch = |a: (f32, f32), z: (f32, f32), from: f32, to: f32| {
        let part = ((grown - from) / (to - from)).clamp(0.0, 1.0);
        if part > 0.0 {
            lines.push([a, (a.0 + (z.0 - a.0) * part, a.1 + (z.1 - a.1) * part)]);
        }
    };
    let rays = 7 + roll(0.0, 3.99) as usize;
    for k in 0..rays {
        let mut a = (k as f32 + roll(-0.3, 0.3)) / rays as f32 * TAU;
        let len = roll(0.35, 0.9) * w.max(h);
        let parts = 3 + roll(0.0, 2.99) as usize;
        let mut here = (ix, iy);
        for q in 0..parts {
            let step = len / parts as f32 * roll(0.7, 1.2);
            let next = (here.0 + a.cos() * step, here.1 + a.sin() * step);
            let (from, to) = (q as f32 / parts as f32, (q + 1) as f32 / parts as f32);
            stretch(here, next, from, to);
            here = next;
            a += roll(-0.35, 0.35);
            if roll(0.0, 1.0) < 0.35 {
                let side = a + if roll(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 } * roll(0.5, 0.9);
                let long = step * roll(0.5, 1.1);
                stretch(here, (here.0 + side.cos() * long, here.1 + side.sin() * long), to, to + 0.2);
            }
        }
    }
    let ring: Vec<(f32, f32)> = (0..9)
        .map(|k| {
            let (a, r) = (k as f32 / 9.0 * TAU + roll(-0.2, 0.2), roll(10.0, 20.0));
            (ix + a.cos() * r, iy + a.sin() * r)
        })
        .collect();
    let splinters = if grown >= 1.0 { (0..9).map(|k| [ring[k], ring[(k + 1) % 9]]).collect() } else { Vec::new() };
    window.with_content_mask(Some(ContentMask { bounds: b, ..Default::default() }), |window| {
        for (width, color, more) in [(3.0, hex(0x0a0401).opacity(0.85 * shown), false), (1.1, hex(0xffe9cc).opacity(shown), true)] {
            let mut path = PathBuilder::stroke(px(width * em));
            for [a, z] in lines.iter().chain(splinters.iter().filter(|_| more)) {
                path.move_to(at(a.0, a.1));
                path.line_to(at(z.0, z.1));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    });
}
