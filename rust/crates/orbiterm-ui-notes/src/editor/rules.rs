//! The lines drawn along a text: under a link, under what was hidden by hand, through a task that is done. GPUI has one strength
//! for all of them; a browser's grows with the letters, and the one under a link is open where a letter reaches through it.

use super::shape::{Look, Shaped};
use gpui::{Font, FontId, Hsla, Pixels, Window, WindowTextSystem, px};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Link,
    /// Dots.
    Hidden,
    Done,
}

/// A piece of such a line in one row, from the text's top left.
pub struct Rule {
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: Hsla,
}

/// `along`: the stretches of the shown text (bytes) that have a line.
pub(super) fn rules_of(s: &Shaped, along: &[(usize, usize, Kind)], font: &Font, look: &Look, window: &Window) -> Vec<Rule> {
    let text = window.text_system();
    let (id, size, scale) = (text.resolve_font(font), px(look.font_px), window.scale_factor());
    // As strong as WebKit makes it (whole pixels, rounded up) or Chromium (rounded to the nearest).
    let h = if cfg!(windows) { ((look.font_px / 10.0).max(look.unit) * scale).round() / scale } else { ((look.font_px / 16.0).max(1.0) * scale).ceil() / scale };
    let mut out = Vec::new();
    for &(from, to, kind) in along {
        let (under, color) = match kind {
            Kind::Link => (2.0 * look.unit, crate::ink::link().opacity(0.5 * look.color.a)),
            Kind::Hidden => (3.0 * look.unit, crate::ca("accent", 0.55 * look.color.a)),
            Kind::Done => (-f32::from(text.ascent(id, size)).round() / 3.0, look.color),
        };
        for &(top, start, end) in &s.rows {
            let (a, z) = (from.max(start), to.min(end));
            if a >= z {
                continue;
            }
            let base = f32::from(s.lines[s.line_of(start)].unwrapped_layout.baseline(px(look.line_h), scale));
            let mut piece = |x: f32, to: f32| {
                // (Not the sliver between two letters that both reach through.)
                if to - x > h / 2.0 {
                    out.push(Rule { kind, x, y: top + base + under, w: to - x, h, color });
                }
            };
            let mut x = s.along(start, a);
            if kind == Kind::Link {
                for (i, ch) in s.shown[a..z].char_indices() {
                    if let Some((left, right)) = reach(text, id, size, ch, under) {
                        let at = s.along(start, a + i);
                        piece(x, at + left - h);
                        x = x.max(at + right + h);
                    }
                }
            }
            piece(x, s.along(start, z));
        }
    }
    out
}

/// Where a letter goes through a line `under` the base line: from and to, along the letter. Its ink as a whole, but for those that
/// cross with one stroke at a side.
fn reach(text: &WindowTextSystem, id: FontId, size: Pixels, ch: char, under: f32) -> Option<(f32, f32)> {
    // (Counted up from the base line.)
    let ink = text.typographic_bounds(id, size, ch).ok().filter(|b| -f32::from(b.origin.y) > under)?;
    let (left, wide) = (f32::from(ink.origin.x), f32::from(ink.size.width));
    let (a, z) = match ch {
        'p' => (0.0, 0.22),
        'q' => (0.78, 1.0),
        '/' => (0.0, 0.4),
        '\\' => (0.6, 1.0),
        'y' => (0.0, 0.6),
        _ => (0.0, 1.0),
    };
    Some((left + wide * a, left + wide * z))
}
