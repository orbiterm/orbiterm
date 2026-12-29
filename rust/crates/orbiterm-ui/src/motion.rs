//! Looping motion that main's pages never switch off (marquee, shimmer, beacon, blink): `with_animation` stands still with
//! reduced motion, this does not. It asks for the next frame only while it is built. The Mac stops a window's frames while it is
//! hidden, minimised or covered; on Windows a covered window (or one on another virtual desktop) is asked about once a second
//! instead, and the loop starts again when it shows.

use gpui::*;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Where a loop of this length stands now, 0 to 1. All loops share one clock, so the same one stays in step across rebuilds.
pub fn phase(period: Duration) -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    let at = START.get_or_init(Instant::now).elapsed().as_secs_f32();
    (at / period.as_secs_f32()).fract()
}

/// An element built from the loop's phase, redrawn every frame.
#[derive(IntoElement)]
pub struct Looping<F: FnOnce(f32) -> AnyElement + 'static> {
    period: Duration,
    build: F,
}

pub fn looping<F: FnOnce(f32) -> AnyElement + 'static>(period: Duration, build: F) -> Looping<F> {
    Looping { period, build }
}

impl<F: FnOnce(f32) -> AnyElement + 'static> RenderOnce for Looping<F> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if window.is_covered() {
            look_again(window.current_view(), cx);
        } else {
            window.request_animation_frame();
        }
        (self.build)(phase(self.period))
    }
}

/// Draws the view once more in a second, to see whether its window shows again. One timer for each view.
fn look_again(view: EntityId, cx: &mut App) {
    static WAITING: Mutex<Option<HashSet<EntityId>>> = Mutex::new(None);
    if !WAITING.lock().map_or(false, |mut w| w.get_or_insert_with(HashSet::new).insert(view)) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        if let Ok(mut w) = WAITING.lock() {
            w.get_or_insert_with(HashSet::new).remove(&view);
        }
        cx.update(|cx| cx.notify(view));
    })
    .detach();
}
