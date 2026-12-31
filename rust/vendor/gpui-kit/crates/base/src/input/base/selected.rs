//! ORBITERM: what is selected in a field or a text area, painted as a browser does. (An editor paints its own as Monaco does.)

use std::ops::Range;

use gpui::{App, Bounds, Hsla, Pixels, ShapedLine, TextRun, Window, point, px, size};

use super::{InputModeKind, layout::LastLayout, state::InputBaseState};

/// The colours of what is selected in every field whose style sets none: behind the letters, and the letters' own if they change.
pub struct SelectedText(pub fn(&Window) -> (Hsla, Option<Hsla>));

impl gpui::Global for SelectedText {}

impl<M: InputModeKind> InputBaseState<M> {
    /// Whether what is selected in it looks as in a browser's field.
    pub(super) fn is_plain_field(&self) -> bool {
        !self.is_code_editor() && self.beyond.is_none()
    }

    pub(super) fn selected_colors(&self, window: &Window, cx: &App) -> (Hsla, Option<Hsla>) {
        match cx.try_global::<SelectedText>() {
            Some(usual) if self.sets_no_selection() => (usual.0)(window),
            _ => (self.editor_style.selection, None),
        }
    }
}

impl LastLayout {
    /// The boxes behind these bytes: in WebKit as high as the letters, joined from row to row and to the end of a row that isn't
    /// the last; in Chromium as high as the row, and a little wider where the selection goes on in the next one. `letters`: any of the field's, for their height.
    pub(super) fn selected_boxes(&self, range: &Range<usize>, bounds: &Bounds<Pixels>, letters: &ShapedLine, scale: f32) -> Vec<Bounds<Pixels>> {
        let origin = bounds.origin + point(self.text_origin_x, px(0.));
        let (ascent, descent) = letters.whole_metrics(scale);
        let baseline = letters.baseline(self.line_height, scale);
        let mut boxes = Vec::new();
        let mut above = None;
        for ((line, &start), (top, _)) in self.lines.iter().zip(&self.visible_line_byte_offsets).zip(self.row_extents()) {
            let mut from = start;
            for (row, shaped) in line.wrapped_lines.iter().enumerate() {
                let to = from + shaped.len;
                let row_top = top + self.line_height * row as f32;
                let foot = row_top + baseline;
                let (mut head, mut under) = (above.unwrap_or(foot - ascent), foot + descent);
                above = Some(under);
                let ends = row + 1 == line.wrapped_lines.len();
                if range.start <= to && range.end > from && (range.start < to || (ends && range.end > to)) {
                    let x = line.row_x(row, self.content_width);
                    let left = x + shaped.x_for_index(range.start.max(from) - from);
                    let mut right = x + shaped.x_for_index(range.end.min(to) - from);
                    if cfg!(target_os = "macos") {
                        right = self.wrap_width.filter(|_| range.end > to).map_or(right, |area| right.max(area));
                    } else {
                        (head, under) = (row_top, row_top + self.line_height);
                        right += if range.end > to || (!ends && range.end == to) { letters.font_size * 0.25 } else { px(0.) };
                    }
                    boxes.push(Bounds::new(origin + point(left, head), size(right - left, under - head)));
                }
                from = to;
            }
        }
        boxes
    }
}

/// The runs with these bytes in another colour.
pub(super) fn recolored(runs: Vec<TextRun>, parts: &[Range<usize>], color: Hsla) -> Vec<TextRun> {
    let mut out = Vec::with_capacity(runs.len() + 2 * parts.len());
    let mut from = 0;
    for run in runs {
        let to = from + run.len;
        let mut at = from;
        for part in parts {
            let (a, z) = (part.start.clamp(at, to), part.end.clamp(at, to));
            if a < z {
                out.push(TextRun { len: a - at, ..run.clone() });
                out.push(TextRun { len: z - a, color, ..run.clone() });
                at = z;
            }
        }
        out.push(TextRun { len: to - at, ..run });
        from = to;
    }
    out.retain(|run| run.len > 0);
    out
}
