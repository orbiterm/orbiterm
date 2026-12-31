//! ORBITERM: a look of square corners and no light round anything, for the whole app at once: while it is on, every box, picture,
//! ring and backdrop is painted without its corners' radii, and no shadow with a blur is painted. What must stay round is painted
//! inside [`keep_round`].

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
thread_local!(static KEPT: Cell<bool> = const { Cell::new(false) });

/// Turns the look on or off. The windows have to be drawn again after it.
pub fn draw_square(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Whether what is painted now gets square corners.
pub fn is_square() -> bool {
    ON.load(Ordering::Relaxed) && !KEPT.get()
}

/// What `paint` paints keeps its round corners and its light.
pub fn keep_round<R>(paint: impl FnOnce() -> R) -> R {
    let before = KEPT.replace(true);
    let result = paint();
    KEPT.set(before);
    result
}
