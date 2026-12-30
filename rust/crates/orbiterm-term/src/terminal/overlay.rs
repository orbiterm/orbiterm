//! What lies over the grid: the cursor and a text that is still composed.
use super::*;

/// The cursor, as strongly as its beat has it now.
pub(super) fn paint_cursor(cur: vt::Cursor, light: f32, frame: &vt::Frame, place: Place, focused: bool, metrics: CellMetrics, window: &mut Window, cx: &mut App) {
    // xterm.js's lines are a point thin; SwiftTerm's two, and one and a half of its frame's three show.
    let (thin, frame_line) = if cfg!(windows) { (px(1.0), px(1.0)) } else { (px(2.0), px(1.5)) };
    let (x, y) = (cur.x as usize, cur.y as usize);
    // The cursor stays on its logical cell, wherever that shows.
    let shown = visual_row(frame, y);
    let (x, row) = match &shown {
        Some(BidiRow { cells, map, .. }) => (map.iter().position(|&l| l == x).unwrap_or(x), Some(cells.as_slice())),
        None => (x, frame.rows.get(y).map(|r| r.as_slice())),
    };
    let wide = row.and_then(|r| r.get(x)).is_some_and(|c| c.wide);
    let w = place.cell.width * if wide { 2.0 } else { 1.0 };
    let color = hsla(cur.color).opacity(light);
    let p = place.at(x, y);
    match (focused, cur.shape) {
        (true, CursorShape::Block) => {
            window.paint_quad(fill(place.snap_box(Bounds::new(p, size(w, place.cell.height))), color));
            if let Some(c) = row.and_then(|r| r.get(x)).filter(|c| !c.text.is_empty()) {
                let run = TextRun {
                    len: c.text.len(),
                    font: cell_font(c.bold, c.italic),
                    color: hsla(vt::theme().cursor_text).opacity(light),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let (size, right) = fitted(c, &run.font, place.cell.width, window.text_system()).unwrap_or((px(crate::settings::font_size()), px(0.0)));
                let text = as_text(&c.text).into_owned();
                let line = window.text_system().shape_line(text.clone().into(), size, &[TextRun { len: text.len(), ..run }], None);
                paint_cell_text(&line, p + point(right, px(0.0)), metrics, window, cx);
            }
        }
        (true, CursorShape::Bar) => window.paint_quad(fill(place.snap_box(Bounds::new(p, size(thin, place.cell.height))), color)),
        (true, CursorShape::Underline) => window.paint_quad(fill(
            place.snap_box(Bounds::new(p + point(px(0.0), place.cell.height - thin), size(w, thin))),
            color,
        )),
        _ => window.paint_quad(outline(place.snap_box(Bounds::new(p, size(w, place.cell.height))), color, BorderStyle::Solid).border_widths(frame_line)),
    }
}

/// What an input method is composing, at `p`: underlined, on the terminal's background so the cells under it don't show through.
pub(super) fn paint_composed(text: &str, p: Point<Pixels>, bg: Hsla, place: Place, metrics: CellMetrics, window: &mut Window, cx: &mut App) {
    let fg = hsla(vt::theme().fg);
    // One line at the cursor: dictation can put line breaks into it.
    let text = text.replace(['\n', '\r'], " ");
    let run = TextRun {
        len: text.len(),
        font: cell_font(false, false),
        color: fg,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(text.into(), px(crate::settings::font_size()), &[run], None);
    window.paint_quad(fill(place.snap_box(Bounds::new(p, size(line.width, place.cell.height))), bg));
    paint_cell_text(&line, p, metrics, window, cx);
    let underline = Bounds::new(p + point(px(0.0), metrics.underline), size(line.width, metrics.underline_thickness));
    window.paint_quad(fill(place.snap_box(underline), fg));
}
