//! ORBITERM: what CSS gives the letters of a field and GPUI doesn't: `letter-spacing` and `text-shadow`.

use std::sync::Arc;

use gpui::{Hsla, Pixels, Point, ShapedLine, Window, point, px};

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

/// `text-shadow: 0 0 <blur> <color>` of `line`, whose own colours don't count: a light behind each of its letters.
pub fn paint_glow(line: &ShapedLine, at: Point<Pixels>, blur: Pixels, color: Hsla, line_height: Pixels, window: &mut Window) {
    let down = line.baseline(line_height, window.scale_factor());
    for run in &line.runs {
        for glyph in run.glyphs.iter().filter(|glyph| !glyph.is_emoji) {
            let pen = at + point(glyph.position.x, down + glyph.position.y);
            let _ = window.paint_glyph_light(pen, run.font_id, glyph.id, line.font_size, blur, color);
        }
    }
}
