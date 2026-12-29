//! ORBITERM: what CSS gives the letters of a field and GPUI doesn't: `letter-spacing` and `text-shadow`.

use std::sync::Arc;

use gpui::{App, Pixels, Point, ShapedLine, TextAlign, Window, point, px};

/// Moves the letters of `line` apart, `by` after each, the last one too. The caret and the selection read the same places.
pub(crate) fn space_letters(line: &mut ShapedLine, by: Pixels) {
    if by == px(0.) || line.len() == 0 {
        return;
    }
    let mut layout = gpui::LineLayout::clone(line);
    let (mut before, mut last) = (px(0.), None);
    for glyph in layout.runs.iter_mut().flat_map(|run| &mut run.glyphs) {
        if last.is_some_and(|at| at != glyph.index) {
            before += by;
        }
        last = Some(glyph.index);
        glyph.position.x += before;
    }
    layout.width += before + by;
    **line = Arc::new(layout);
}

/// How many copies of a text its glow of `blur` px (the CSS blur radius) is made of: a wide blur needs more to be smooth, and each
/// stays above one level of the 8-bit target.
pub fn glow_copies(blur: f32) -> usize {
    ((blur * 6.) as usize).clamp(48, 144)
}

/// `text-shadow: 0 0 <blur> <colour>`: `line`, shaped in the colour with its alpha divided by `glow_copies`, laid many times
/// around `at` as the blur spreads it, a Gaussian whose sigma is half the CSS radius.
pub fn paint_glow(line: &ShapedLine, at: Point<Pixels>, blur: f32, line_height: Pixels, window: &mut Window, cx: &mut App) {
    // Whole pixels of the screen apart, so that every copy of a letter is the same picture and it is drawn once, not four times.
    let scale = window.scale_factor();
    let whole = |v: f32| px((v * scale).round() / scale);
    let copies = glow_copies(blur);
    for i in 0..copies {
        let r = blur * 0.5 * (-2. * ((i as f32 + 0.5) / copies as f32).ln()).sqrt();
        let turn = i as f32 * 2.399_963;
        let _ = line.paint(at + point(whole(r * turn.cos()), whole(r * turn.sin())), line_height, TextAlign::Left, None, window, cx);
    }
}
