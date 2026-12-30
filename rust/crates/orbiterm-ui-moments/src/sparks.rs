//! The light of a badge's reveal (messages.js `sparks`).

use crate::screen::{Dice, STEP_MS, bars};
use gpui::*;
use std::f32::consts::TAU;

/// One spark, in points of the screen and the page's frames.
struct Bit {
    at: (f32, f32),
    /// Where it was one of the page's frames ago, by how fast it is now: a streak is as long however often the screen draws.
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

impl Bit {
    fn slow(&self) -> bool {
        self.pull.is_none() && (self.at.0 - self.was.0).hypot(self.at.1 - self.was.1) * 1.6 < self.size
    }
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
    pub fn go(&mut self, ms: f32, impact: f32, grand: bool, mid: (f32, f32), r: f32, side: f32) {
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
                let from = b.at;
                if let Some(pull) = b.pull.as_mut() {
                    *pull += 0.012 * dt;
                    let k = (*pull * *pull * 3.0 * dt).min(1.0);
                    b.at.0 += (mid.0 - b.at.0) * k;
                    b.at.1 += (mid.1 - b.at.1) * k;
                    b.was = (b.at.0 - (b.at.0 - from.0) / dt, b.at.1 - (b.at.1 - from.1) / dt);
                    return age < impact && (mid.0 - b.at.0).hypot(mid.1 - b.at.1) >= r * 0.3;
                }
                let drag = b.drag.powf(dt);
                b.v = (b.v.0 * drag, b.v.1 * drag + b.grav * dt);
                b.at.0 += b.v.0 * dt;
                b.at.1 += b.v.1 * dt;
                b.was = (b.at.0 - b.v.0, b.at.1 - b.v.1);
                b.life < b.max
            });
        }
    }

    pub fn paint(&self, origin: Point<Pixels>, main: Hsla, soft: Hsla, window: &mut Window) {
        const SHADES: usize = 6;
        let shade = |b: &Bit| {
            let fade = if b.pull.is_some() { (b.life / 10.0).min(1.0) } else { 1.0 - b.life / b.max };
            (fade.clamp(0.0, 1.0) * SHADES as f32).ceil() as usize
        };
        for (color, of) in [(main, [0, 0]), (soft, [1, 2]), (white(), [3, 3])] {
            for s in 1..=SHADES {
                let streaks = self.bits.iter().filter(|b| b.twinkle.is_none() && !b.slow() && of.contains(&b.color) && shade(b) == s).map(|b| {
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
        for b in self.bits.iter().filter(|b| b.twinkle.is_some() || b.slow()) {
            let color = [main, soft, soft, white()][b.color.min(3)];
            let fade = (1.0 - b.life / b.max).max(0.0);
            // A streak's ends are round: where it hardly moves any more, it is a dot of its width.
            let (r, k) = b.twinkle.map_or((px(b.size / 2.0), fade), |t| (px(b.size), fade * (0.5 + 0.5 * (t + b.life * 0.25).sin())));
            window.paint_quad(fill(Bounds::new(origin + point(px(b.at.0) - r, px(b.at.1) - r), size(r * 2.0, r * 2.0)), color.opacity(k)).corner_radii(r));
        }
    }
}
