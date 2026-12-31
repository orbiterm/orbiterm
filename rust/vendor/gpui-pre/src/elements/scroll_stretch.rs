//! ORBITERM: a scrolling box that fingers pull past its end on the Mac follows them a little and springs back, and one a momentum
//! drives against its end bounces (WebKit's `ScrollingEffectsController`, with AppKit's rubber band). Only the box the gesture is
//! moving does; a wheel's notches never do.

use crate::{Along, Axis, Pixels, Point, Window, point, px};
use scheduler::Instant;
use std::time::Duration;

/// `_NSElasticDeltaForReboundDelta` and `_NSElasticDeltaForTimeDelta`, as AppKit answers.
const STIFFNESS: f32 = 20.0;
const AMPLITUDE: f32 = 0.31;
const PERIOD: f32 = 1.6;
/// Fingers that rest this long have no speed any more.
const PAUSE: Duration = Duration::from_millis(100);
/// The trackpad's own pace: what comes faster has waited somewhere.
const PACE: Duration = Duration::from_millis(8);

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Stretch {
    /// Added to the box's offset.
    by: Point<Pixels>,
    /// How far the fingers went for that.
    pulled: Point<Pixels>,
    /// Theirs, in pixels a second.
    speed: Point<f32>,
    at: Option<Instant>,
    /// Let go: since when and from where.
    free: Option<(Instant, Point<Pixels>)>,
    /// What is left of the momentum comes too late.
    is_over: bool,
}

impl Stretch {
    /// Whether the box is still out from the last time.
    pub(crate) fn begin(&mut self) -> bool {
        *self = Self { by: self.by, pulled: self.by.map(|by| by * STIFFNESS), ..Self::default() };
        self.by != Point::default()
    }

    /// The fingers have left the trackpad, or the momentum has met the end.
    pub(crate) fn let_go(&mut self) -> bool {
        if self.free.is_some() || self.by == Point::default() {
            return false;
        }
        if self.at.is_none_or(|at| at.elapsed() >= PAUSE) {
            self.speed = Point::default();
        }
        self.free = Some((Instant::now(), self.by));
        self.is_over = true;
        true
    }

    /// `delta` of a gesture for a box at `place`. `None` when it scrolls as usual, else whether the box is drawn elsewhere now.
    pub(crate) fn pull(&mut self, delta: Point<Pixels>, place: Point<Pixels>, max: Point<Pixels>, fingers: bool) -> Option<bool> {
        if self.is_over && !fingers {
            return Some(false);
        }
        let now = Instant::now();
        let since = self.at.replace(now).map(|at| now - at).filter(|since| *since < PAUSE);
        let axis = if delta.x.abs() > delta.y.abs() { Axis::Horizontal } else { Axis::Vertical };
        let (delta, by) = (delta.along(axis), self.by.along(axis));
        let speed = since.map_or(0.0, |since| delta.0 / since.max(PACE).as_secs_f32());
        self.speed = Point::default().apply_along(axis, |_| speed);
        if by.0 == 0.0 {
            let (place, max) = (place.along(axis), max.along(axis));
            let is_beyond = if delta.0 > 0.0 { place.0 >= 0.0 } else { place <= -max };
            if delta.0 == 0.0 || max.0 <= 0.0 || !is_beyond {
                return None;
            }
        }
        // Back towards its place they aren't held up.
        let to = if by.0 * delta.0 < 0.0 {
            let to = by + delta;
            if to.0 * by.0 < 0.0 { px(0.0) } else { to }
        } else {
            (self.pulled.along(axis) + delta) / STIFFNESS
        };
        self.by = self.by.apply_along(axis, |_| to);
        self.pulled = self.by.map(|by| by * STIFFNESS);
        if !fingers {
            self.let_go();
        }
        Some(true)
    }

    /// Where it is in this frame; the next one is asked for while it springs back.
    pub(crate) fn now(&mut self, window: &Window) -> Point<Pixels> {
        if let Some((since, from)) = self.free {
            let time = since.elapsed().as_secs_f32();
            let calm = (-time * STIFFNESS / PERIOD).exp();
            let at = |from: Pixels, speed: f32| {
                let at = (from + px(speed * time * AMPLITUDE)) * calm;
                if at.abs() < px(0.5) { px(0.0) } else { at }
            };
            self.by = point(at(from.x, self.speed.x), at(from.y, self.speed.y));
            // It may only just have left the end.
            if self.by == Point::default() && time > 0.024 {
                self.free = None;
            } else {
                window.request_animation_frame();
            }
        }
        self.by
    }
}
