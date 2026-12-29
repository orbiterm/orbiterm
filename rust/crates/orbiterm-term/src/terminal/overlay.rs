//! What lies over the grid: the cursor, a text that is still composed, and the scrollbar.
use super::*;

pub(super) fn paint_cursor(cur: vt::Cursor, frame: &vt::Frame, place: Place, focused: bool, metrics: CellMetrics, window: &mut Window, cx: &mut App) {
    let (x, y) = (cur.x as usize, cur.y as usize);
    // The cursor stays on its logical cell, wherever that shows.
    let shown = visual_row(frame, y);
    let (x, row) = match &shown {
        Some(BidiRow { cells, map, .. }) => (map.iter().position(|&l| l == x).unwrap_or(x), Some(cells.as_slice())),
        None => (x, frame.rows.get(y).map(|r| r.as_slice())),
    };
    let wide = row.and_then(|r| r.get(x)).is_some_and(|c| c.wide);
    let w = place.cell.width * if wide { 2.0 } else { 1.0 };
    let color = hsla(cur.color);
    let p = place.at(x, y);
    match (focused, cur.shape) {
        (true, CursorShape::Block) => {
            window.paint_quad(fill(place.snap_box(Bounds::new(p, size(w, place.cell.height))), color));
            if let Some(c) = row.and_then(|r| r.get(x)).filter(|c| !c.text.is_empty()) {
                let run = TextRun {
                    len: c.text.len(),
                    font: cell_font(c.bold, c.italic),
                    color: hsla(frame.bg),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().shape_line(c.text.clone().into(), px(crate::settings::font_size()), &[run], None);
                paint_cell_text(&line, p, metrics, window, cx);
            }
        }
        (true, CursorShape::Bar) => window.paint_quad(fill(place.snap_box(Bounds::new(p, size(px(2.0), place.cell.height))), color)),
        (true, CursorShape::Underline) => window.paint_quad(fill(
            place.snap_box(Bounds::new(p + point(px(0.0), place.cell.height - px(2.0)), size(w, px(2.0)))),
            color,
        )),
        _ => window.paint_quad(outline(place.snap_box(Bounds::new(p, size(w, place.cell.height))), color, BorderStyle::Solid)),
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

/// The scrollbar, and where it can be grabbed.
pub(super) fn paint_scrollbar(g: &mut Grid, bounds: Bounds<Pixels>, place: Place, window: &mut Window) {
    // Hidden on the alternate screen and below five columns.
    g.thumb = None;
    g.track = None;
    let sb = g.vt.scrollbar();
    let track = f32::from(place.cell.height) * f32::from(g.vt.rows);
    if crate::settings::get().pane_scrollbars
        && !g.vt.alt_screen()
        && g.vt.cols > 4
        && let Some((top, len)) = scrollbar_thumb(sb.total, sb.offset, sb.len, track, f32::from(place.cell.height))
    {
        let lane = scrollbar_lane(bounds, place.origin, place.cell.width * f32::from(g.vt.cols), px(track));
        let w = px(4.0);
        let x = lane.origin.x + lane.size.width - w - px(2.0);
        let color = crate::settings::color("muted");
        let rail = Bounds::new(point(x + w / 2.0 - px(0.5), place.origin.y), size(px(1.0), px(track)));
        window.paint_quad(fill(place.snap_box(rail), color.opacity(0.35)));
        let thumb = Bounds::new(point(x, place.origin.y + px(top)), size(w, px(len)));
        window.paint_quad(fill(place.snap_box(thumb), color).corner_radii(w / 2.0));
        g.thumb = Some(Bounds::new(point(lane.origin.x, thumb.origin.y), size(lane.size.width, thumb.size.height)));
        g.track = Some(lane);
    }
}
