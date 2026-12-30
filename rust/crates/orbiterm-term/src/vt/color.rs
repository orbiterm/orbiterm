//! Colours, and text that stays readable on what is behind it.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl From<GhosttyColorRgb> for Rgb {
    fn from(c: GhosttyColorRgb) -> Self {
        Rgb(c.r, c.g, c.b)
    }
}

impl Rgb {
    /// WCAG relative luminance. Each cell asks for it up to thirty times: the powers are made once.
    fn luminance(self) -> f32 {
        static LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
            std::array::from_fn(|v| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            })
        });
        let ch = |v: u8| LINEAR[usize::from(v)];
        0.2126 * ch(self.0) + 0.7152 * ch(self.1) + 0.0722 * ch(self.2)
    }
}

fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Ghostty's graphics ranges retain intentional low contrast, as do our sprites.
pub(super) fn preserves_graphics_color(text: &str) -> bool {
    crate::sprites::is_sprite(text)
        || text.chars().next().is_some_and(|c| matches!(c as u32,
            0x2500..=0x259f | 0xe0b0..=0xe0d7 | 0x1fb00..=0x1fbff | 0x1cc00..=0x1cebf))
}

/// Text never fades into what is behind it: WCAG AA.
pub(super) const LEAST_CONTRAST: f32 = 4.5;

/// `fg`, moved away from `bg` just far enough to be read on it: to the side it is on already, or to the other one when there is no room.
pub(super) fn readable(fg: Rgb, bg: Rgb, least: f32) -> Rgb {
    if contrast(fg, bg) >= least {
        return fg;
    }
    let (black, white) = (Rgb(0, 0, 0), Rgb(255, 255, 255));
    let (near, far) = if fg.luminance() <= bg.luminance() { (black, white) } else { (white, black) };
    let (first, reached) = toward(fg, near, bg, least);
    if reached {
        return first;
    }
    let (second, _) = toward(fg, far, bg, least);
    if contrast(first, bg) >= contrast(second, bg) { first } else { second }
}

/// `fg` on its way to black or white, as far as it takes, and whether it got there: on the Mac the least mix that does (SwiftTerm), on
/// Windows a tenth of what is left at a time (xterm.js).
fn toward(fg: Rgb, end: Rgb, bg: Rgb, least: f32) -> (Rgb, bool) {
    if cfg!(windows) {
        let step = |from: u8, to: u8| {
            let part = (f32::from(from.abs_diff(to)) * 0.1).ceil() as u8;
            if to > from { from + part } else { from - part }
        };
        let mut at = fg;
        while contrast(at, bg) < least && at != end {
            at = Rgb(step(at.0, end.0), step(at.1, end.1), step(at.2, end.2));
        }
        return (at, contrast(at, bg) >= least);
    }
    if contrast(end, bg) < least {
        return (end, false);
    }
    let (mut little, mut enough) = (0.0, 1.0);
    for _ in 0..12 {
        let middle = (little + enough) / 2.0;
        if contrast(mix(fg, end, middle), bg) >= least { enough = middle } else { little = middle }
    }
    (mix(fg, end, enough), true)
}

/// So much of the way from one colour to another.
pub fn mix(from: Rgb, to: Rgb, part: f32) -> Rgb {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * part).round() as u8;
    Rgb(mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2))
}

#[derive(Clone, PartialEq)]
pub struct Theme {
    pub fg: Rgb,
    pub bg: Rgb,
    pub cursor: Rgb,
    /// The letter under a block cursor.
    pub cursor_text: Rgb,
    pub selection_bg: Rgb,
    pub selection_fg: Rgb,
    /// The link under the pointer, on the Mac.
    pub link: Rgb,
    /// Behind what a search found, and round it.
    pub accent: Rgb,
    pub hi: Rgb,
    pub palette16: [Rgb; 16],
}

/// The terminal's colours, from the app's theme.
pub fn theme() -> Theme {
    let t = orbiterm_base::themes::current();
    let get = |token: &str| {
        let (r, g, b) = t.rgb(token).bytes();
        Rgb(r, g, b)
    };
    Theme {
        fg: get("code-fg"),
        bg: get("code-bg"),
        cursor: get("code-cursor"),
        cursor_text: get("caret-text"),
        selection_bg: get("selection"),
        selection_fg: get("selection-text"),
        link: get("accent-soft"),
        accent: get("accent"),
        hi: get("hi"),
        palette16: std::array::from_fn(|i| get(&format!("a{i}"))),
    }
}
