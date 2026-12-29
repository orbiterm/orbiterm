//! A new badge's reveal, as CS:GO shows an item (messages.js `showReveal`): the screen darkens while the impact's sound builds,
//! light is pulled to the middle where only a shadow stands; on the burst the badge is there, with a flash, two rings, sparks in
//! its own colours and rays turning behind it, then its name and tier. A grand one gets more of everything.

use crate::levelup::{Badge, FADE_MS, Takeover, impact_ms};
use crate::rgb;
use crate::screen::{Dice, STEP_MS, along, bars, glow, hint, light};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::shape::{spaced, upper};
use orbiterm_ui::mono;
use std::cell::{Cell, RefCell};
use std::f32::consts::TAU;
use std::rc::Rc;

/// One spark, in points of the screen and the page's frames.
struct Bit {
    at: (f32, f32),
    was: (f32, f32),
    v: (f32, f32),
    drag: f32,
    grav: f32,
    /// Pulled to the middle, harder every frame.
    pull: Option<f32>,
    life: f32,
    max: f32,
    size: f32,
    /// main, soft, soft, white.
    color: usize,
    twinkle: Option<f32>,
}

/// Sparks pulled in from all around until the burst, then out of it, then embers rising around the badge.
pub struct Sparks {
    bits: Vec<Bit>,
    dice: Dice,
    at: f32,
    burst: u8,
    inward: f32,
    ember: f32,
}

impl Sparks {
    pub fn new(seed: u64) -> Sparks {
        Sparks { bits: Vec::new(), dice: Dice::new(seed), at: 0.0, burst: 0, inward: 0.0, ember: 0.0 }
    }

    fn throw(&mut self, n: usize, power: f32, mid: (f32, f32), r: f32) {
        for _ in 0..n {
            let d = &mut self.dice;
            let (a, v) = (d.roll() * TAU, (3.0 + d.roll() * 13.0) * power);
            let at = (mid.0 + a.cos() * r * 0.5, mid.1 + a.sin() * r * 0.5);
            self.bits.push(Bit {
                at,
                was: at,
                v: (a.cos() * v, a.sin() * v),
                drag: 0.94 + d.roll() * 0.03,
                grav: 0.12,
                pull: None,
                life: 0.0,
                max: 50.0 + d.roll() * 70.0,
                size: 1.0 + d.roll() * 2.4,
                color: (d.roll() * 4.0) as usize,
                twinkle: None,
            });
        }
    }

    /// Moves on to `ms`; the burst is (or was) at `impact`. `r`: the badge's radius, `side`: the screen's shorter one.
    fn go(&mut self, ms: f32, impact: f32, grand: bool, mid: (f32, f32), r: f32, side: f32) {
        while self.at < ms {
            let dt = ((ms - self.at) / STEP_MS).min(1.0);
            self.at += dt * STEP_MS + 0.001;
            let age = self.at;
            if age < impact - 60.0 && age > impact * 0.15 {
                self.inward += dt * (if grand { 4.0 } else { 2.6 }) * (0.3 + 1.4 * (age / impact));
                while self.inward >= 1.0 {
                    self.inward -= 1.0;
                    let d = &mut self.dice;
                    let (a, far) = (d.roll() * TAU, (0.35 + d.roll() * 0.35) * side);
                    let at = (mid.0 + a.cos() * far, mid.1 + a.sin() * far);
                    self.bits.push(Bit { at, was: at, v: (0.0, 0.0), drag: 1.0, grav: 0.0, pull: Some(0.0), life: 0.0, max: 60.0, size: 1.0 + d.roll() * 1.6, color: (d.roll() * 4.0) as usize, twinkle: None });
                }
            }
            if self.burst == 0 && age >= impact {
                self.burst = 1;
                self.throw(if grand { 260 } else { 150 }, 1.0, mid, r);
            }
            if grand && self.burst == 1 && age >= impact + 260.0 {
                self.burst = 2;
                self.throw(140, 0.7, mid, r);
            }
            if age >= impact {
                self.ember += dt * if grand { 0.9 } else { 0.5 };
                while self.ember >= 1.0 {
                    self.ember -= 1.0;
                    let d = &mut self.dice;
                    let (a, far) = (d.roll() * TAU, r * (0.6 + d.roll() * 0.9));
                    let at = (mid.0 + a.cos() * far, mid.1 + a.sin() * far);
                    self.bits.push(Bit {
                        at,
                        was: at,
                        v: ((d.roll() - 0.5) * 0.5, -(0.4 + d.roll() * 1.1)),
                        drag: 1.0,
                        grav: 0.0,
                        pull: None,
                        life: 0.0,
                        max: 90.0 + d.roll() * 90.0,
                        size: 0.8 + d.roll() * 1.8,
                        color: (d.roll() * 4.0) as usize,
                        twinkle: Some(d.roll() * TAU),
                    });
                }
            }
            self.bits.retain_mut(|b| {
                b.life += dt;
                b.was = b.at;
                if let Some(pull) = b.pull.as_mut() {
                    *pull += 0.012 * dt;
                    let k = (*pull * *pull * 3.0 * dt).min(1.0);
                    b.at.0 += (mid.0 - b.at.0) * k;
                    b.at.1 += (mid.1 - b.at.1) * k;
                    return age < impact && (mid.0 - b.at.0).hypot(mid.1 - b.at.1) >= r * 0.3;
                }
                let drag = b.drag.powf(dt);
                b.v = (b.v.0 * drag, b.v.1 * drag + b.grav * dt);
                b.at.0 += b.v.0 * dt;
                b.at.1 += b.v.1 * dt;
                b.life < b.max
            });
        }
    }

    fn paint(&self, origin: Point<Pixels>, main: Hsla, soft: Hsla, window: &mut Window) {
        const SHADES: usize = 6;
        let shade = |b: &Bit| {
            let fade = if b.pull.is_some() { (b.life / 10.0).min(1.0) } else { 1.0 - b.life / b.max };
            (fade.clamp(0.0, 1.0) * SHADES as f32).ceil() as usize
        };
        for (color, of) in [(main, [0, 0]), (soft, [1, 2]), (white(), [3, 3])] {
            for s in 1..=SHADES {
                let streaks = self.bits.iter().filter(|b| b.twinkle.is_none() && of.contains(&b.color) && shade(b) == s).map(|b| {
                    let (dx, dy) = (b.at.0 - b.was.0, b.at.1 - b.was.1);
                    let long = dx.hypot(dy).max(0.01);
                    let (dx, dy) = (dx / long, dy / long);
                    let half = b.size / 2.0;
                    let (tail, tip) = ((b.was.0 - dx * half, b.was.1 - dy * half), (b.at.0 + dx * (long * 0.6 + half), b.at.1 + dy * (long * 0.6 + half)));
                    [(tail, 1.0), (tip, 1.0), (tip, -1.0), (tail, -1.0)].map(|((x, y), side)| origin + point(px(x - dy * half * side), px(y + dx * half * side)))
                });
                bars(window, color.opacity(s as f32 / SHADES as f32), streaks);
            }
        }
        for b in &self.bits {
            let Some(twinkle) = b.twinkle else { continue };
            let color = [main, soft, soft, white()][b.color.min(3)];
            let k = (1.0 - b.life / b.max).max(0.0) * (0.5 + 0.5 * (twinkle + b.life * 0.25).sin());
            let r = px(b.size);
            window.paint_quad(fill(Bounds::new(origin + point(px(b.at.0) - r, px(b.at.1) - r), size(r * 2.0, r * 2.0)), color.opacity(k)).corner_radii(r));
        }
    }
}

/// CSS's `cubic-bezier(x1, y1, x2, y2)` at time `t` (0..1).
pub(crate) fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let at = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

/// The badge's white-hot slam on the burst (`rv-reveal`, 0.6 s, each of its two steps on the page's curve): its scale and how
/// much brighter it is, both settling at 1.
fn slam(after: f32) -> (f32, f32) {
    let p = after / 600.0;
    if p >= 1.0 {
        return (1.0, 1.0);
    }
    let (from, to, local) = if p < 0.45 { ((1.22, 2.6), (0.94, 1.3), p / 0.45) } else { ((0.94, 1.3), (1.0, 1.0), (p - 0.45) / 0.55) };
    let e = bezier(0.2, 0.9, 0.3, 1.3, local);
    (from.0 + (to.0 - from.0) * e, from.1 + (to.1 - from.1) * e)
}

/// How far the gleam has crossed the badge (0..1): it crosses at 0.45 s and again at 3.2 s, 1.1 s each, ease-in-out.
fn gleam_at(after: f32) -> Option<f32> {
    [450.0, 3200.0].into_iter().find(|at| (*at..*at + 1100.0).contains(&after)).map(|at| bezier(0.42, 0.0, 0.58, 1.0, (after - at) / 1100.0))
}

/// Rays turning behind the badge, each one fading out along its length.
fn rays(window: &mut Window, mid: Point<Pixels>, radius: f32, wide: f32, every: f32, turn: f32, color: Hsla) {
    let (from, upto) = (0.12 * radius, 0.62 * radius);
    let n = (360.0 / every).round() as usize;
    for i in 0..n {
        let deg = turn + i as f32 * every;
        let (a, b) = (deg.to_radians(), (deg + wide).to_radians());
        // Clockwise from the top, as CSS turns.
        let at = |angle: f32, far: f32| point(mid.x + px(angle.sin() * far), mid.y - px(angle.cos() * far));
        let mut p = PathBuilder::fill();
        p.move_to(at(a, from));
        p.line_to(at(a, upto));
        p.line_to(at(b, upto));
        p.line_to(at(b, from));
        p.close();
        if let Ok(p) = p.build() {
            window.paint_path(p, linear_gradient(deg + wide / 2.0, linear_color_stop(color, 0.0), linear_color_stop(color.opacity(0.0), 1.0)));
        }
    }
}

/// The screen's edges lit, as far in as CSS's inset shadow of this blur.
fn edges(window: &mut Window, b: Bounds<Pixels>, blur: Pixels, color: Hsla) {
    window.paint_inset_shadows(b, Corners::default(), &[BoxShadow { inset: true, ..glow(color, blur) }]);
}

pub fn view(tk: &Takeover, badge: &Badge, quiet: bool, left: usize, cont: bool, grand: bool, sparks: Rc<RefCell<Sparks>>, calm: bool, screen: Size<Pixels>) -> AnyElement {
    let hooks = crate::badges();
    let (w, h) = (screen.width.as_f32(), screen.height.as_f32());
    let ms = tk.t0.elapsed().as_secs_f32() * 1000.0;
    let ((r, g, b), (r2, g2, b2)) = hooks.glow(&badge.id, badge.tier);
    let (main, soft) = (rgb(r, g, b), rgb(r2, g2, b2));
    // The burst is when it landed: a key may have brought it forward.
    let after = tk.landed.map(|l| l.elapsed().as_secs_f32() * 1000.0);
    let impact = after.map_or((impact_ms() as f32).max(ms + 1.0), |a| ms - a);
    let build = (ms / impact.max(1.0)).clamp(0.0, 1.0);
    let hit = after.is_some();
    let after = after.unwrap_or(0.0);
    let out = tk.out.map_or(0.0, |o| (o.elapsed().as_millis() as f32 / FADE_MS as f32).min(1.0));
    let side = if grand { (h * 0.40).min(w * 0.34) } else { (h * 0.34).min(w * 0.30) };

    // ---------- the words ----------
    let kicker = t(if badge.id.starts_with("service-") {
        "messages.reveal.medal"
    } else if badge.tier > 1 {
        "messages.reveal.upgraded"
    } else {
        "messages.reveal.unlocked"
    });
    let tier = match badge.no {
        Some(no) => tp("messages.reveal.founder", &[("no", &no.to_string())]),
        None => hooks.tier_name(&badge.id, badge.tier, badge.tier),
    };
    let come = |at: f32| if !hit { 0.0 } else { ((after - if tk.fast { 0.0 } else { at }) / 450.0).clamp(0.0, 1.0) };
    let word = |at: f32, top: f32| {
        let k = come(at);
        div().opacity(k).mt(px(h * (top + 0.016 * (1.0 - k)))).whitespace_nowrap()
    };
    let (s1, s2, s3, s4) = (px((w * 0.016).min(h * 0.024)), px((w * 0.064).min(h * 0.095)), px((w * 0.022).min(h * 0.033)), px((w * 0.011).min(h * 0.018)));
    // filter: brightness(1.35), channel by channel.
    let bright: Hsla = { let c = Rgba::from(main); Rgba { r: (c.r * 1.35).min(1.0), g: (c.g * 1.35).min(1.0), b: (c.b * 1.35).min(1.0), a: c.a }.into() };
    let light_behind = canvas(|_, _, _| {}, move |b, _, window, _| {
        let bar = Bounds::new(point(b.left(), b.top() + b.size.height * 0.25), size(b.size.width, b.size.height * 0.5));
        window.paint_drop_shadows(bar, Corners::all(bar.size.height / 2.0), &[glow(main.opacity(0.3), s2 * 0.7)]);
    });
    let mut words = div()
        .flex()
        .flex_col()
        .items_center()
        .child(word(220.0, 0.0).text_size(s1).text_color(soft).font_weight(FontWeight::EXTRA_BOLD).child(spaced(&kicker, 0.55, s1)))
        .child(word(340.0, 0.014).relative().text_size(s2).line_height(relative(1.05)).text_color(white()).font_weight(FontWeight::EXTRA_BOLD).child(light_behind.absolute().inset_0()).child(div().relative().child(hooks.name(&badge.id))));
    if !tier.is_empty() {
        words = words.child(word(460.0, 0.012).text_size(s3).text_color(bright).font_weight(FontWeight::EXTRA_BOLD).child(spaced(&upper(&tier), 0.4, s3)));
    }
    if quiet {
        words = words.child(word(700.0, 0.03).text_size(s4).text_color(white().opacity(0.6)).child(t("messages.reveal.note")));
    }

    // ---------- the stage ----------
    let shake = if calm || !hit {
        (0.0, 0.0)
    } else {
        let p = after / 500.0;
        (along(&[(0.0, 0.0), (0.15, -0.01), (0.3, 0.009), (0.45, -0.006), (0.6, 0.004), (0.8, -0.0015), (1.0, 0.0)], p), along(&[(0.0, 0.016), (0.15, -0.008), (0.3, 0.006), (0.45, -0.003), (0.6, 0.002), (0.8, 0.0), (1.0, 0.0)], p))
    };
    let float = if calm || after < 600.0 { 0.0 } else { -0.012 * (0.5 - 0.5 * ((after - 600.0) / 4500.0 * TAU).cos()) };
    // Where the badge stands, for the sparks that are drawn over everything after it.
    let middle = Rc::new(Cell::new(point(px(w / 2.0), px(h * 0.4))));
    let stands = middle.clone();
    let medal = badge.id.starts_with("service-") || badge.id.starts_with("season-");
    let behind = canvas(|_, _, _| {}, move |b, _, window, _| {
        let (mid, art) = (b.center(), b.size.width.as_f32());
        stands.set(mid);
        if hit {
            let come = (after / 800.0).min(1.0);
            let turn = if calm { 0.0 } else { after / 1000.0 * 360.0 };
            let (wide, every, k, round) = if grand { (6.0, 18.0, 0.32, 16.0) } else { (5.0, 20.0, 0.2, 28.0) };
            rays(window, mid, art * 1.838, wide, every, turn / round, soft.opacity(k * come));
            rays(window, mid, art * 1.556, 1.5, 11.0, 7.0 - turn / 40.0, main.opacity(0.22 * come));
            let pulse = if calm { 0.0 } else { 0.5 - 0.5 * ((after - 300.0).max(0.0) / 2600.0 * TAU).cos() };
            // The slam's own glow (drop-shadow 0 0 4vh, whose blur is twice as wide as a box-shadow's) fading over its first steps.
            if !calm && after < 270.0 {
                let r = px(art / 2.0 * slam(after).0);
                window.paint_drop_shadows(Bounds::new(point(mid.x - r, mid.y - r), size(r * 2.0, r * 2.0)), Corners::all(r), &[glow(soft.opacity(1.0 - after / 270.0), px(h * 0.08))]);
            }
            // The picture's own halo, `.badge-art`'s drop-shadow 0 0 2.2vh in its colour (a medal's disc sits lower).
            let (centre, r) = if medal { (point(mid.x, mid.y + px(art * 0.12)), px(art * 0.34)) } else { (mid, px(art * 0.48)) };
            window.paint_drop_shadows(Bounds::new(point(centre.x - r, centre.y - r), size(r * 2.0, r * 2.0)), Corners::all(r), &[glow(main.opacity(0.75), px(h * 0.044))]);
            light(window, mid, px(art * 0.85 * (0.95 + 0.11 * pulse)), main.opacity(0.42 + 0.1 * pulse));
            light(window, mid, px(art * 0.5), soft.opacity(0.35));
            for (delay, long, line) in [(0.0, 750.0, 0.005), (120.0, 1000.0, 0.0025)] {
                let p = (after - delay) / long;
                if !calm && (0.0..1.0).contains(&p) {
                    let e = 1.0 - (1.0 - p).powi(3);
                    let r = px(art / 2.0 * (0.6 + 2.8 * e));
                    let ring = Bounds::new(point(mid.x - r, mid.y - r), size(r * 2.0, r * 2.0));
                    let (grow, fade) = (0.6 + 2.8 * e, 1.0 - e);
                    // box-shadow: 0 0 3vh, inset 0 0 3vh.
                    let blur = px(h * 0.03 * grow);
                    window.paint_box_shadows(ring, Corners::all(r), &[glow(main.opacity(0.8 * fade), blur)]);
                    window.paint_inset_shadows(ring, Corners::all(r), &[BoxShadow { inset: true, ..glow(main.opacity(0.6 * fade), blur) }]);
                    window.paint_quad(quad(ring, r, transparent_black(), px(h * line * grow), soft.opacity(0.9 * fade), BorderStyle::default()));
                }
            }
        } else {
            light(window, mid, px(art * 0.85 * (0.3 + 0.45 * build * build)), main.opacity(0.5 * build * build));
        }
    });
    let tremble = if calm || hit { 0.0 } else { along(&[(0.86, 0.0), (0.9, -0.0035), (0.94, 0.0035), (0.97, -0.002), (1.0, 0.0)], build.max(0.86)) };
    let art = if hit {
        // It slams in big, white-hot and settles; a gleam crosses its face twice.
        let (scale, bright) = if calm { (1.0, 1.0) } else { slam(after) };
        let shown = side * scale;
        let gleam = if calm { None } else { gleam_at(after) };
        div().size_full().child(div().absolute().left(px((side - shown) / 2.0)).top(px((side - shown) / 2.0)).child(hooks.art_fx(&badge.id, badge.tier, px(side), px(shown), bright, gleam)))
    } else {
        // Only its shadow; the badge itself is drawn unseen, so its picture is there for the burst.
        let shown = along(&[(0.0, 0.0), (0.35, 0.85), (1.0, 1.0)], build);
        let small = along(&[(0.0, 0.72), (0.86, 0.94), (1.0, 0.96)], build);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(div().absolute().inset_0().opacity(0.0).child(hooks.art(&badge.id, badge.tier, px(side))))
            .child(div().opacity(shown).child(hooks.shadow(&badge.id, badge.tier, px((side * small).round()))))
    };
    let stage = div()
        .relative()
        .flex_none()
        .size(px(side))
        .mb(px(h * 0.04))
        .left(px(h * shake.0))
        .top(px(h * shake.1))
        .child(behind.absolute().inset_0())
        .child(art.absolute().left(px(h * tremble)).top(px(h * float)));

    // ---------- the ground, and the light over everything ----------
    let dark = if hit || cont { 1.0 } else { build };
    let veil = canvas(|_, _, _| {}, move |b, _, window, _| {
        window.paint_quad(fill(b, rgb(6, 6, 9).opacity(0.9 * dark)));
        light(window, point(b.center().x, b.top() + b.size.height * 0.42), px(h * if grand { 0.75 } else { 0.65 }), main.opacity(dark * if grand { 0.42 } else { 0.28 }));
    });
    let over = canvas(|_, _, _| {}, move |b, _, window, _| {
        let v = |n: f32| px(h * n / 100.0);
        let k = if !hit {
            if calm { build * 0.7 } else { along(&[(0.0, 0.0), (0.45, 0.35), (0.55, 0.15), (0.7, 0.5), (0.78, 0.25), (0.88, 0.7), (0.93, 0.4), (1.0, 0.9)], build) }
        } else if after < 900.0 || calm {
            1.0 - 0.25 * (after / 900.0).min(1.0)
        } else {
            0.75 - 0.35 * (0.5 - 0.5 * ((after - 900.0) / 2600.0 * TAU).cos())
        };
        edges(window, b, v(14.0), main.opacity(0.6 * k));
        edges(window, b, v(2.5), soft.opacity(0.55 * k));
        if hit && !calm && after < 500.0 {
            edges(window, b, v(26.0), soft.opacity(0.95 * (1.0 - after / 500.0)));
            edges(window, b, v(5.0), white().opacity(0.9 * (1.0 - after / 500.0)));
        }
        // The corners of a frame close in, and a line of light runs along its top and its bottom.
        let e = 1.0 - (1.0 - build).powi(3);
        let (aside, long, thick, shown) = (v(8.0) * (1.0 - e), v(8.0), v(0.5), if hit { 1.0 } else { along(&[(0.0, 0.0), (0.5, 0.9), (1.0, 1.0)], build) });
        let long = if hit && !calm && after < 600.0 { long * (1.0 + 0.6 * (1.0 - after / 600.0).powi(2)) } else { long };
        let f = b.dilate(-v(2.4) + aside);
        for (x, y, sx, sy) in [(f.left(), f.top(), 1.0, 1.0), (f.right(), f.top(), -1.0, 1.0), (f.left(), f.bottom(), 1.0, -1.0), (f.right(), f.bottom(), -1.0, -1.0)] {
            let bar = |w: Pixels, h: Pixels| Bounds::from_corners(point(x.min(x + w * sx), y.min(y + h * sy)), point(x.max(x + w * sx), y.max(y + h * sy)));
            for part in [bar(long, thick), bar(thick, long)] {
                window.paint_drop_shadows(part, Corners::default(), &[glow(main.opacity(0.95 * shown), v(2.0))]);
                window.paint_quad(fill(part, soft.opacity(shown)));
            }
        }
        if hit {
            let p = after / 1300.0;
            let (wide, k) = if calm { (1.0, 0.3) } else { ((p / 0.35).min(1.0), along(&[(0.0, 1.0), (0.35, 1.0), (1.0, 0.3)], p)) };
            let half = (f.size.width / 2.0 - v(9.0)) * wide;
            let clear = soft.opacity(0.0);
            for y in [f.top() + v(0.1), f.bottom() - v(0.4)] {
                let mid = f.center().x;
                window.paint_quad(fill(Bounds::new(point(mid - half, y), size(half, v(0.3))), linear_gradient(90.0, linear_color_stop(clear, 0.0), linear_color_stop(soft.opacity(k), 1.0))));
                window.paint_quad(fill(Bounds::new(point(mid, y), size(half, v(0.3))), linear_gradient(90.0, linear_color_stop(soft.opacity(k), 0.0), linear_color_stop(clear, 1.0))));
            }
        }
        if calm {
            return;
        }
        let badge = middle.get();
        let mid = ((badge.x - b.left()).as_f32(), (badge.y - b.top()).as_f32());
        let mut sparks = sparks.borrow_mut();
        sparks.go(ms, impact, grand, mid, side / 2.0, b.size.width.min(b.size.height).as_f32());
        sparks.paint(b.origin, main, soft, window);
        if hit && after < 400.0 {
            let k = along(&[(0.0, 0.0), (0.1, 0.8), (1.0, 0.0)], after / 400.0);
            light(window, badge, px(h * 0.9), main.opacity(0.3 * k));
            light(window, badge, px(h * 0.5), soft.opacity(0.7 * k));
            light(window, badge, px(h * 0.25), white().opacity(k));
        }
    });
    let next = if left > 0 { tp("messages.reveal.next", &[("left", &left.to_string())]) } else { t("messages.takeover.hint") };
    div()
        .absolute()
        .inset_0()
        .opacity(1.0 - out)
        .font_family(mono())
        .child(veil.absolute().inset_0().size_full())
        .child(div().absolute().inset_0().pb(px(h * 0.04)).flex().flex_col().items_center().justify_center().child(stage).child(words))
        .child(over.absolute().inset_0().size_full())
        .when(tk.free, |d| d.child(hint(next, soft.opacity(0.8), ms, h, w)))
        .into_any_element()
}
