//! How the scroll bars look; GPUI draws and moves them (`gpui::ScrollBars`).
//!
//! On the Mac they are the system's own, over the page or beside it as the user has it in System Settings. WebKit draws them in
//! the light look, since main's pages have no `color-scheme`: a dark knob, also on a dark page. A page's own colour
//! (`scrollbar-color`) is the knob's as it is. On Windows `preload.js` gives every box a thin bar in the theme's `dim2`; its form
//! is Chromium's `native_theme_fluent`. The sizes were measured (Mac) and read in Chromium's source (Windows).

use crate::c;
use gpui::*;

/// css's `scrollbar-width: none`.
pub const NONE: ScrollBar = ScrollBar::None;

/// css's `scrollbar-width: thin; scrollbar-color: var(--dim2) transparent`, as most of the lists have it.
pub fn thin() -> ScrollBar {
    thin_in(c("dim2"))
}

/// A thin bar in a colour of its own.
pub fn thin_in(color: Hsla) -> ScrollBar {
    ScrollBar::Shown { thin: true, color: Some(color) }
}

/// css's `scrollbar-width: thin` alone.
pub fn slim() -> ScrollBar {
    if cfg!(windows) { thin() } else { ScrollBar::Shown { thin: true, color: crate::hand::own().then(crate::line) } }
}

/// The bar of main's own (Swift) views, which are in the dark look on the Mac.
pub fn light() -> ScrollBar {
    if cfg!(windows) || crate::hand::own() { slim() } else { ScrollBar::Shown { thin: false, color: Some(white().opacity(0.55)) } }
}

pub fn init(cx: &mut App) {
    cx.set_global(look(cfg!(windows)));
}

pub fn look(windows: bool) -> ScrollBars {
    if windows {
        ScrollBars {
            over: Some(false),
            chromium: true,
            usual: thin,
            shape: fluent,
            thumb: black(),
            track: transparent_black(),
            lit: stands_out,
            stripes,
        }
    } else {
        ScrollBars {
            over: None,
            chromium: false,
            usual: || if crate::hand::own() { slim() } else { ScrollBar::Shown { thin: false, color: None } },
            shape: aqua,
            thumb: black().opacity(0.5),
            track: black().opacity(0.05),
            lit: |color| if crate::hand::own() { crate::hand::on() } else { color },
            stripes,
        }
    }
}

/// The two themes with a hand of their own type their thumbs: ≡.
fn stripes() -> Option<(Pixels, Pixels)> {
    crate::hand::own().then_some((px(2.0), px(3.0)))
}

fn aqua(thin: bool, over: bool) -> ScrollBarShape {
    let (room, thumb, wide, least) = match (over, thin) {
        (true, false) => (17.0, 6.0, 11.0, 26.0),
        (true, true) => (15.0, 4.0, 9.0, 26.0),
        (false, false) => (17.0, 11.0, 11.0, 20.0),
        (false, true) => (13.0, 7.0, 7.0, 16.0),
    };
    ScrollBarShape { room: px(room), thumb: px(thumb), wide: px(wide), edge: px(3.0), end: px(3.0), least: px(least), arrow: px(0.0) }
}

/// Two thirds of the usual 15 px: every bar here is a thin one.
fn fluent(_: bool, _: bool) -> ScrollBarShape {
    ScrollBarShape { room: px(10.0), thumb: px(6.0), wide: px(6.0), edge: px(2.0), end: px(0.0), least: px(11.0), arrow: px(12.0) }
}

/// Chromium's `BlendForMinContrast` of a thumb with itself: towards white (or grey, from a light colour) until it has a contrast
/// of 1.8 to what it was.
fn stands_out(color: Hsla) -> Hsla {
    let luminance = |color: Hsla| {
        let color = Rgba::from(color);
        let part = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b)
    };
    let own = luminance(color);
    let to = if own < 0.2117 { white() } else { rgb(0x202124).into() };
    let contrast = |other: f32| (own.max(other) + 0.05) / (own.min(other) + 0.05);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..8 {
        let middle = (low + high) / 2.0;
        if contrast(luminance(crate::mix(color, to, middle))) < 1.8 { low = middle } else { high = middle }
    }
    crate::mix(color, to, high)
}
