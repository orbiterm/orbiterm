//! The pages' movements: how far one is, and their curves.

use gpui::{Context, Task};
use std::time::{Duration, Instant};

/// Draws a view again in a thirtieth of a second, for what only turns slowly: a frame for each of the screen's would cost four
/// times as much. Hold the task; dropped, nothing runs.
pub fn slowly<V: 'static>(cx: &mut Context<V>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_millis(33)).await;
        let _ = this.update(cx, |_, cx| cx.notify());
    })
}

/// How far a movement of `ms` that began `delay` ms after `since` is, 0 to 1.
pub fn part(since: Instant, delay: f32, ms: f32) -> f32 {
    ((since.elapsed().as_secs_f32() * 1000.0 - delay) / ms).clamp(0.0, 1.0)
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at `x`.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let at = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..16 {
        let t = (lo + hi) / 2.0;
        if at(x1, x2, t) < x { lo = t } else { hi = t }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

/// `ease-out` and `ease-in`.
pub fn out(x: f32) -> f32 {
    bezier(0.0, 0.0, 0.58, 1.0, x)
}
pub fn into(x: f32) -> f32 {
    bezier(0.42, 0.0, 1.0, 1.0, x)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A scattered number from 0 to 1, the same for the same `i` and `k`.
pub fn scatter(i: usize, k: f32) -> f32 {
    ((i as f32 * 12.9898 + k * 78.233).sin() * 43_758.547).rem_euclid(1.0)
}
