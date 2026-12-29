//! The pages' movements: how far one is, and their curves.

use gpui::{Context, Task};
pub use orbiterm_ui::ease::{bezier, ease_in as into, ease_out as out};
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

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A scattered number from 0 to 1, the same for the same `i` and `k`.
pub fn scatter(i: usize, k: f32) -> f32 {
    ((i as f32 * 12.9898 + k * 78.233).sin() * 43_758.547).rem_euclid(1.0)
}
