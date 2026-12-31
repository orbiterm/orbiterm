//! ORBITERM: a scrolling box on its way to a place, with the durations and curves of the browsers: WebKit's
//! `ScrollAnimationSmooth` on the Mac, Chromium's `ScrollOffsetAnimationCurve` on Windows.

use crate::{Pixels, Point, point, px};
use scheduler::Instant;
use std::time::Duration;

/// What sends the box on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Way {
    /// A press in the bar, a wheel's notch.
    Step,
    Key,
    /// The program: `behavior: 'smooth'`.
    Smooth,
}

/// css's `cubic-bezier()`.
#[derive(Clone, Copy, Debug)]
struct Curve(f32, f32, f32, f32);

const EASE_IN_OUT: Curve = Curve(0.42, 0.0, 0.58, 1.0);
const EASE_OUT: Curve = Curve(0.0, 0.0, 0.58, 1.0);
const CHROMIUM_SMOOTH: Curve = Curve(0.4, 0.0, 0.0, 1.0);

impl Curve {
    fn time(self, x: f32) -> f32 {
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let middle = (low + high) / 2.0;
            if Self::along(self.0, self.2, middle) < x { low = middle } else { high = middle }
        }
        (low + high) / 2.0
    }

    fn along(a: f32, b: f32, t: f32) -> f32 {
        let s = 1.0 - t;
        3.0 * s * s * t * a + 3.0 * s * t * t * b + t * t * t
    }

    fn at(self, x: f32) -> f32 {
        Self::along(self.1, self.3, self.time(x))
    }

    fn slope(self, x: f32) -> f32 {
        let (t, by) = (self.time(x), 0.001);
        let (from, to) = ((t - by).max(0.0), (t + by).min(1.0));
        let way = |a, b| Self::along(a, b, to) - Self::along(a, b, from);
        way(self.1, self.3) / way(self.0, self.2).max(1e-6)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Glide {
    from: Point<Pixels>,
    pub(crate) to: Point<Pixels>,
    began: Instant,
    lasts: Duration,
    curve: Curve,
    pub(crate) last: Point<Pixels>,
}

/// The longer way of the two.
fn longer(way: Point<Pixels>) -> f32 {
    if way.x.abs() > way.y.abs() { way.x.0 } else { way.y.0 }
}

impl Glide {
    /// `before` is the way the box is on now: it turns off from there.
    pub(crate) fn new(from: Point<Pixels>, to: Point<Pixels>, way: Way, chromium: bool, before: Option<Glide>) -> Self {
        let now = Instant::now();
        let far = longer(to - from);
        let before = before.filter(|before| now < before.began + before.lasts);
        let (mut seconds, mut curve);
        if chromium {
            seconds = match way {
                Way::Step => (12.0 - (far.abs() - 120.0) / 60.0).clamp(6.0, 12.0) / 60.0,
                Way::Key => 9.0 / 60.0,
                Way::Smooth => (far.abs().sqrt() / 60.0).min(1.5),
            };
            curve = if way == Way::Smooth { CHROMIUM_SMOOTH } else { EASE_IN_OUT };
            if let Some(before) = before {
                let speed = before.speed(now);
                let bound = far / speed * 2.5;
                if speed.abs() > 0.01 && bound > 0.0 {
                    seconds = seconds.min(bound);
                }
                if far.abs() > 0.01 {
                    curve.1 = curve.0 * (speed * seconds / far).clamp(-1000.0, 1000.0);
                }
            }
        } else {
            let way = to - from;
            seconds = (way.x.0.hypot(way.y.0) / 1000.0).min(0.2);
            curve = if before.is_some() { EASE_OUT } else { EASE_IN_OUT };
        }
        Self { from, to, began: now, lasts: Duration::from_secs_f32(seconds), curve, last: from }
    }

    fn part(&self, now: Instant) -> f32 {
        if self.lasts.is_zero() { 1.0 } else { ((now - self.began).as_secs_f32() / self.lasts.as_secs_f32()).min(1.0) }
    }

    /// Pixels in a second.
    fn speed(&self, now: Instant) -> f32 {
        self.curve.slope(self.part(now)) * longer(self.to - self.from) / self.lasts.as_secs_f32()
    }

    /// The content has moved under the box.
    pub(crate) fn shift(&mut self, by: Point<Pixels>) {
        for place in [&mut self.from, &mut self.to, &mut self.last] {
            *place += by;
        }
    }

    /// Where the box is now, how far that is from the last time, and whether it is there.
    pub(crate) fn step(&mut self) -> (Point<Pixels>, Point<Pixels>, bool) {
        let part = self.part(Instant::now());
        let there = part >= 1.0;
        let done = if there { 1.0 } else { self.curve.at(part) };
        let between = |from: Pixels, to: Pixels| px(from.0 + (to.0 - from.0) * done);
        let place = point(between(self.from.x, self.to.x), between(self.from.y, self.to.y));
        let by = place - self.last;
        self.last = place;
        (place, by, there)
    }
}
