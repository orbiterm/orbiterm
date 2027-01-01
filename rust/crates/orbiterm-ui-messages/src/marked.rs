//! What is selected of a message, painted behind its letters as a browser does: in WebKit as high as the letters, joined from row
//! to row and to the end of a row that isn't the last; in Chromium as high as the row, with the letters in a colour of their own.

use gpui::*;
use std::ops::Range;

/// What of one text is selected.
#[derive(Clone)]
pub struct Marked {
    pub range: Range<usize>,
    /// It goes on in the text under this one.
    pub on: bool,
    pub back: Hsla,
    pub letters: Option<Hsla>,
}

/// A row on the screen: how far down it and its letters' foot are, and the letters over and under the foot.
#[derive(Clone, Copy)]
pub struct Row {
    pub top: Pixels,
    pub height: Pixels,
    pub foot: Pixels,
    pub letters: (Pixels, Pixels),
}

impl Marked {
    /// Paints the part of it in a row, from `left` to `right`, or to the row's end at `edge` if it goes on in the next one.
    /// `above`: where the letters of the row before it end.
    pub fn paint(&self, row: Row, above: Option<Pixels>, (left, right): (Pixels, Pixels), next: Option<Pixels>, window: &mut Window) {
        let (top, bottom, right) = if cfg!(target_os = "macos") {
            (above.unwrap_or(row.foot - row.letters.0), row.foot + row.letters.1, next.map_or(right, |edge| right.max(edge)))
        } else {
            let more = if next.is_some() { window.text_style().font_size.to_pixels(window.rem_size()) * 0.25 } else { px(0.0) };
            (row.top, row.top + row.height, right + more)
        };
        if right > left {
            window.paint_quad(fill(Bounds::from_corners(point(left, top), point(right, bottom)), self.back));
        }
    }

    /// Lies under a plain text, in a box as wide as its rows can be.
    pub fn under(self, text: SharedString, layout: TextLayout) -> impl IntoElement {
        canvas(|_, _, _| (), move |room, _, window, _| self.paint_text(&text, &layout, room, window)).absolute().inset_0()
    }

    fn paint_text(&self, text: &str, layout: &TextLayout, room: Bounds<Pixels>, window: &mut Window) {
        let (Some(a), Some(z)) = (layout.position_for_index(self.range.start), layout.position_for_index(self.range.end)) else { return };
        let style = window.text_style();
        let shaped = window.text_system().shape_line("x".into(), style.font_size.to_pixels(window.rem_size()), &[style.to_run(1)], None);
        let (scale, height, left) = (window.scale_factor(), layout.line_height(), layout.bounds().left());
        let (letters, down) = (shaped.whole_metrics(scale), shaped.baseline(height, scale));
        let rows = ((z.y - a.y) / height).round() as usize;
        for n in 0..=rows {
            let top = a.y + height * n as f32;
            let foot = top + down;
            let above = (top > layout.bounds().top() + px(0.5)).then_some(foot - height + letters.1);
            let from = if n == 0 { a.x } else { left };
            let goes_on = n < rows || self.on;
            // A line that is wider than its box and scrolls in it.
            let end = if goes_on { self.line_end(text, layout, top).max(from) } else { z.x };
            self.paint(Row { top, height, foot, letters }, above, (from, end), goes_on.then_some(room.right()), window);
        }
    }

    /// Where the letters of the line that begins on this row end, if they do on the same row.
    fn line_end(&self, text: &str, layout: &TextLayout, top: Pixels) -> Pixels {
        let ends = text.match_indices('\n').map(|(i, _)| i).chain([text.len()]);
        let at = ends.skip_while(|i| *i < self.range.start).filter_map(|i| layout.position_for_index(i)).find(|p| p.y >= top - px(0.5));
        at.filter(|p| (p.y - top).abs() < px(0.5)).map_or(px(0.0), |p| p.x)
    }
}
