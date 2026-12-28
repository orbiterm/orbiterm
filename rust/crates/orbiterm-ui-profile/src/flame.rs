//! Flames for the tiers (fire.js, the API's fire.ts): the mark beside a name, and the tongues that burn along the foot of a card
//! behind its text. Tier 1 is the orange flame of the day's top fifth, tier 2 the blue-white hottest one (five fire days in a
//! week).
//!
//! The tongues are drawn once, as shapes the window sways by itself without drawing the page again. They stand still in a
//! window behind others and where less motion is asked for.

use crate::common::u;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_ui::{mono, tip};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;
use std::time::Duration;

/// fire.js's LOOKS: the back tongues' edge and inside, the front ones' edge and inside, the hot line, the embers; how much
/// taller they rise and how many embers fly.
struct Look {
    tongues: [u32; 4],
    hot: u32,
    ember: u32,
    tall: f32,
    embers: f32,
}

const ORANGE: Look = Look { tongues: [0xeb2400, 0xff7805, 0xffa30f, 0xfff5bd], hot: 0xffd166, ember: 0xffd973, tall: 1.0, embers: 1.0 };
const BLUE: Look = Look { tongues: [0x297aff, 0x6bb8ff, 0xa8dbff, 0xf2faff], hot: 0xc7e6ff, ember: 0xd1edff, tall: 1.45, embers: 1.8 };

pub const GLYPH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 12"><path fill="#000" d="M5 0c.4 2.2 3.8 3.6 3.8 7.2A3.8 3.8 0 0 1 1.2 7.2c0-1.6.8-2.6 1.6-3.2-.1 1.2.4 2 1.1 2.4C3.6 4.2 4.2 2 5 0z"/></svg>"##;
const EMBER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><circle cx="2" cy="2" r="1.5" fill="#000"/></svg>"##;

/// What a tier says: its tooltip and its words for VoiceOver.
pub fn words(fire: i64) -> String {
    t(if fire >= 2 { "leaderboard.fire.hottestShort" } else { "leaderboard.fire.todayLong" })
}

/// The small flame beside a name: orange, or blue with a 5 for the hottest.
pub fn mark(fire: i64) -> Stateful<Div> {
    let color = rgb(if fire >= 2 { 0x9fd0ff } else { 0xff9a1f });
    div()
        .id("flame")
        .flex()
        .flex_none()
        .items_center()
        .gap(u(2.0))
        .role(Role::Image)
        .aria_label(words(fire))
        .tooltip(tip(words(fire)))
        .child(svg().data(GLYPH.as_bytes()).w(u(11.5)).h(u(14.0)).text_color(color))
        .when(fire >= 2, |d| d.child(div().text_color(color).font_family(mono()).font_weight(FontWeight::EXTRA_BOLD).text_size(u(11.0)).line_height(u(14.0)).child("5")))
}

/// How wide one drawing of flames is, in CSS pixels; a wider box repeats it.
const TILE: f32 = 480.0;
/// Every layer burns twice, each drawing at its own pace.
const GROUPS: u32 = 2;

fn hash(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65535.0
}

/// Smooth noise 0 to 1 along the tile, `cells` bumps wide and meeting itself at the ends.
fn noise(x: f32, cells: u32, salt: u32) -> f32 {
    let at = x / TILE * cells as f32;
    let (i, k) = (at.floor() as u32, at.fract());
    let k = k * k * (3.0 - 2.0 * k);
    hash(i % cells, salt) * (1.0 - k) + hash((i + 1) % cells, salt) * k
}

/// One layer's flames: the outline of a fire `high` CSS pixels tall. `layer`: 0 and 1 the back ones and their insides, 2 and 3
/// the front ones and theirs.
fn drawing(seed: u32, layer: u32, group: u32, high: u32) -> Rc<str> {
    type Kept = HashMap<(u32, u32, u32, u32), Rc<str>>;
    thread_local!(static KEPT: RefCell<Kept> = RefCell::default());
    let key = (seed, layer, group, high);
    if let Some(found) = KEPT.with_borrow(|k| k.get(&key).cloned()) {
        return found;
    }
    let salt = seed * 31 + layer / 2 * 7 + group * 13;
    // An inside follows its edge, lower.
    let (tall, lower) = [(1.0, 0.0), (0.92, 0.1), (0.62, 0.0), (0.55, 0.13)][layer as usize];
    let foot = high as f32;
    let step = 2.0;
    let mut out = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {TILE} {high}"><path fill="#000" d="M0 {foot}"##);
    for i in 0..=(TILE / step) as u32 {
        let x = i as f32 * step;
        // Where a slow wave is high the fast one makes tall narrow tips; elsewhere it only licks at the foot.
        let slow = noise(x, 34, salt + 1);
        let fast = 1.0 - (2.0 * noise(x, 80, salt + 2) - 1.0).abs();
        let rough = noise(x, 170, salt + 3);
        let h = (0.16 + 0.42 * slow + 0.62 * slow * fast + 0.2 * (rough - 0.5) - lower).clamp(0.04, 1.0);
        let _ = write!(out, "L{x} {:.1}", foot * (1.0 - tall * h));
    }
    let _ = write!(out, r##"L{TILE} {foot}Z"/></svg>"##);
    let made: Rc<str> = out.into();
    KEPT.with_borrow_mut(|k| k.insert(key, made.clone()));
    made
}

/// Flame tongues rising from the lower edge of the box it is put in (which must be `relative`, with the flames behind its
/// content: add this first). `height_em`: how high the tallest reach. `seed`: neighbours that differ in it don't burn alike
/// (a row's place is enough). `strength` 0 to 1 fades the whole fire.
pub fn tongues(fire: i64, height_em: f32, seed: u32, strength: f32) -> impl IntoElement {
    let look = if fire >= 2 { &BLUE } else { &ORANGE };
    let seed = seed % 4;
    canvas(
        move |bounds, window, cx| {
            let px1 = u(1.0).to_pixels(window.rem_size());
            let high = (height_em * 12.5 * look.tall).min(bounds.size.height / px1).max(4.0).round();
            let tiles = (bounds.size.width / px1 / TILE).ceil().clamp(1.0, 12.0) as u32;
            let still = cx.reduce_motion() || !window.is_window_active();
            // A tongue stands on the edge while it grows and shrinks: it is scaled about its middle and moved by the difference.
            let pose = |tall: f32, side: f32| Transformation::scale(size(1.0, tall)).with_translation(point(px1 * side, px1 * high * (1.0 - tall) / 2.0));
            let sway = |group: u32, front: bool| {
                let ms = [620, 890][group as usize] - if front { 150 } else { 0 };
                let side = if group.is_multiple_of(2) { 1.2 } else { -1.2 };
                TimedTransformation::new(Duration::from_millis(ms * 2)).from(pose(1.0, side)).to(pose(0.62, -side)).with_easing(Easing::EaseInOut).alternate().with_max_fps(15.0)
            };
            let burning = (0..tiles).flat_map(|tile| (0..4u32).flat_map(move |layer| (0..GROUPS).map(move |group| (tile, layer, group)))).map(|(tile, layer, group)| {
                let alpha = if layer == 0 { 0.9 } else { 1.0 };
                svg()
                    .data(drawing(seed, layer, group, high as u32).as_bytes())
                    .absolute()
                    .left(u(TILE * tile as f32))
                    .bottom_0()
                    .w(u(TILE))
                    .h(u(high))
                    .text_color(rgb(look.tongues[layer as usize]).opacity(alpha * strength))
                    .when(!still, |s| s.with_timed_transformation(sway(group, layer >= 2)))
            });
            let count = if still { 0 } else { (bounds.size.width / px1 / 60.0 * look.embers) as u32 };
            let embers = (0..count).map(|i| {
                let rise = Transformation::translate(point(px1 * 6.0 * (hash(i, seed + 40) - 0.5), px1 * -(high * 1.5 + 6.0))).with_alpha(0.0);
                let ms = 1100 + (1400.0 * hash(i, seed + 41)) as u64;
                svg()
                    .data(EMBER.as_bytes())
                    .absolute()
                    .left(relative(hash(i, seed + 42)))
                    .bottom(u(1.0 + 5.0 * hash(i, seed + 43)))
                    .size(u(2.5))
                    .text_color(rgb(look.ember).opacity(strength))
                    .with_timed_transformation(TimedTransformation::new(Duration::from_millis(ms)).to(rise).with_max_fps(15.0))
            });
            let hot = div().absolute().left_0().right_0().bottom_0().h(u(1.5)).bg(rgb(look.hot).opacity(0.6 * strength));
            let mut fire = div().relative().size_full().overflow_hidden().child(hot).children(burning).children(embers).into_any_element();
            fire.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
            fire
        },
        |_, mut fire, window, cx| fire.paint(window, cx),
    )
    .absolute()
    .inset_0()
    .size_full()
}
