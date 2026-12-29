//! The display a window opens on.

use gpui::{App, Bounds, DisplayId, Pixels, point, px};

/// The one the top of a window at this place is on. The Mac counts every place from its first display and needs none; Windows
/// counts each in the points of the display it is on, and a window that names none opens on the first.
pub fn at(place: &Bounds<Pixels>, cx: &App) -> Option<DisplayId> {
    if !cfg!(windows) {
        return None;
    }
    let top = point(place.center().x, place.origin.y + px(20.0));
    cx.displays().into_iter().find(|d| d.bounds().contains(&top)).map(|d| d.id())
}
