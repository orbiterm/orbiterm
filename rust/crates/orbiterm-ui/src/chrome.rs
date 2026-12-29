//! Pieces of window chrome that several screens share.

use crate::ca;
use gpui::*;
use std::sync::OnceLock;
use std::time::Instant;

/// `repeating-linear-gradient(90deg, glow .07 0 1px, transparent 1px 18px)` of a title bar (`.pk-title`, `.cw-title`):
/// a line every 18 px, moving right once in 3 s (`cw-grid`) while the bar is drawn; still with reduced motion.
/// Put it as the first child of a `relative` bar.
pub fn title_grid() -> impl IntoElement {
    static START: OnceLock<Instant> = OnceLock::new();
    canvas(
        |_, _, _| (),
        |bounds, _, window, cx| {
            let still = cx.reduce_motion();
            let shift = if still { 0.0 } else { START.get_or_init(Instant::now).elapsed().as_secs_f32() % 3.0 / 3.0 * 18.0 };
            let line = ca("accent", 0.07);
            let mut x = bounds.left() + px(shift - 18.0);
            while x < bounds.right() {
                if x >= bounds.left() {
                    window.paint_quad(fill(Bounds::new(point(x, bounds.top()), size(px(1.0), bounds.size.height)), line));
                }
                x += px(18.0);
            }
            if !still {
                window.request_animation_frame();
            }
        },
    )
    .absolute()
    .inset_0()
}
