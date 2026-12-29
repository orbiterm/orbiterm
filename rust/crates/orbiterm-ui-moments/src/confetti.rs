//! The level-up's confetti (messages.js `confetti`).

use crate::screen::{Dice, STEP_MS, bars};
use gpui::*;

/// A piece of the confetti.
struct Bit {
    at: (f32, f32),
    v: (f32, f32),
    size: (f32, f32),
    turn: f32,
    spin: f32,
    sway: f32,
    color: usize,
}

/// Confetti from the top of the screen, in the rank's colour and the app's, in four waves.
pub struct Confetti {
    bits: Vec<Bit>,
    dice: Dice,
    at: f32,
    wave: usize,
}

impl Confetti {
    pub fn new(seed: u64) -> Confetti {
        Confetti { bits: Vec::new(), dice: Dice::new(seed), at: 0.0, wave: 0 }
    }

    /// Moves on to `ms`.
    pub fn go(&mut self, ms: f32, w: f32, h: f32) {
        // When a wave comes, and one piece for this many points of width.
        const WAVES: [(f32, f32); 4] = [(0.0, 8.0), (600.0, 12.0), (1700.0, 16.0), (3000.0, 22.0)];
        while self.at < ms {
            let dt = ((ms - self.at) / STEP_MS).min(1.0);
            self.at += dt * STEP_MS + 0.001;
            while let Some((_, per)) = WAVES.get(self.wave).filter(|x| x.0 <= self.at) {
                self.wave += 1;
                for _ in 0..(w / per).round() as usize {
                    let d = &mut self.dice;
                    self.bits.push(Bit {
                        at: (d.roll() * w, -(10.0 + d.roll() * h * 0.3)),
                        v: ((d.roll() - 0.5) * 2.2, 2.0 + d.roll() * 3.0),
                        size: (5.0 + d.roll() * 6.0, 8.0 + d.roll() * 9.0),
                        turn: d.roll() * std::f32::consts::TAU,
                        spin: (d.roll() - 0.5) * 0.3,
                        sway: d.roll() * std::f32::consts::TAU,
                        color: (d.roll() * 7.0) as usize,
                    });
                }
            }
            for b in &mut self.bits {
                b.v.1 = (b.v.1 + 0.05 * dt).min(7.0);
                b.sway += 0.08 * dt;
                b.at.0 += (b.v.0 + b.sway.sin() * 0.9) * dt;
                b.at.1 += b.v.1 * dt;
                b.turn += b.spin * dt;
            }
            self.bits.retain(|b| b.at.1 < h + 20.0);
        }
    }

    pub fn paint(&self, origin: Point<Pixels>, colors: &[Hsla; 7], window: &mut Window) {
        for (i, color) in colors.iter().enumerate() {
            let pieces = self.bits.iter().filter(|b| b.color == i).map(|b| {
                let (sin, cos) = b.turn.sin_cos();
                let (w, h) = (b.size.0 / 2.0, (b.size.1 * (b.turn * 1.7).cos().abs()).max(1.0));
                let corner = |x: f32, y: f32| origin + point(px(b.at.0 + x * cos - y * sin), px(b.at.1 + x * sin + y * cos));
                let top = -b.size.1 / 2.0;
                [corner(-w, top), corner(w, top), corner(w, top + h), corner(-w, top + h)]
            });
            bars(window, *color, pieces);
        }
    }

    pub fn over(&self) -> bool {
        self.wave == 4 && self.bits.is_empty()
    }
}
