//! The lines under and through a row's text, as the terminals of today draw them.
use super::*;

/// Under the cells `from..to` of row `y`: an underline in its style and colour, a strikethrough in the text's colour.
pub(super) fn paint((from, to): (usize, usize), y: usize, underline: Option<(vt::Underline, Hsla)>, strike: Option<Hsla>, place: Place, metrics: CellMetrics, window: &mut Window) {
    let width = place.cell.width * (to - from) as f32;
    let line = |offset: Pixels, thickness: Pixels| place.snap_box(Bounds::new(place.at(from, y) + point(px(0.0), offset), size(width, thickness)));
    let (top, thick) = (metrics.underline, metrics.underline_thickness);
    // Its pieces in pixels of the screen, from the first cell's edge: where one starts, how long and how much lower it is.
    let pieces = |pieces: Vec<[f32; 3]>, color: Hsla, window: &mut Window| {
        let corner = place.at(from, y) + point(px(0.0), top);
        for [start, len, lower] in pieces {
            let at = corner + point(px(start / place.scale), px(lower / place.scale));
            window.paint_quad(fill(place.snap_box(Bounds::new(at, size(px(len / place.scale), thick))), color));
        }
    };
    let (cell, line_px) = (f32::from(place.cell.width) * place.scale, f32::from(thick) * place.scale);
    match underline {
        None => {}
        Some((vt::Underline::Single, color)) => window.paint_quad(fill(line(top, thick), color)),
        Some((vt::Underline::Double, color)) => {
            window.paint_quad(fill(line(top, thick), color));
            window.paint_quad(fill(line(top + thick + if cfg!(windows) { thick } else { px(1.0) }, thick), color));
        }
        Some((vt::Underline::Curly, color)) => pieces(wave(cell, to - from, line_px, place.scale), color, window),
        Some((vt::Underline::Dotted, color)) => pieces((from..to).flat_map(|x| dots(cell, x, from, line_px, place.scale)).collect(), color, window),
        Some((vt::Underline::Dashed, color)) => pieces((0..to - from).flat_map(|x| dashes(cell, x, line_px, place.scale)).collect(), color, window),
    }
    if let Some(color) = strike {
        window.paint_quad(fill(line(metrics.strike, metrics.strike_thickness), color));
    }
}

/// A wave a column of pixels at a time: as high as the line is thick to each side, one in each cell on Windows and four times the
/// line long on the Mac.
fn wave(cell: f32, cells: usize, line: f32, scale: f32) -> Vec<[f32; 3]> {
    let point = scale.max(1.0);
    let (high, long) = if cfg!(windows) { (line, cell) } else { (line.max(point), (line * 4.0).max(4.0 * point)) };
    let down = if cfg!(windows) { line } else { 0.0 };
    let y = |x: f32| (x / long * std::f32::consts::TAU).sin() * high;
    (0..(cell * cells as f32).round() as usize).map(|x| [x as f32, 1.0, down - y(x as f32 + 0.5)]).collect()
}

/// The dots of the cell in column `x`: on Windows as far from each other as they are wide, all along the row; on the Mac each cell has
/// its own, rounder and wider apart.
fn dots(cell: f32, x: usize, from: usize, line: f32, scale: f32) -> Vec<[f32; 3]> {
    let left = (x - from) as f32 * cell;
    if cfg!(windows) {
        let (start, end) = (x as f32 * cell, (x + 1) as f32 * cell);
        let first = (start / (2.0 * line)).floor() * 2.0 * line;
        let dots = std::iter::successors(Some(first), |at| Some(at + 2.0 * line)).take_while(|at| *at < end);
        return dots.map(|at| (at.max(start), (at + line).min(end))).filter(|(a, b)| b > a).map(|(a, b)| [left + a - start, b - a, 0.0]).collect();
    }
    let dot = line.max(scale);
    (0..).map(|n| n as f32 * 3.0 * dot).take_while(|at| *at < cell).map(|at| [left + at - line / 2.0, dot + line, 0.0]).collect()
}

/// The dashes of the `x`th cell: they begin anew in each.
fn dashes(cell: f32, x: usize, line: f32, scale: f32) -> Vec<[f32; 3]> {
    let left = x as f32 * cell;
    if cfg!(windows) {
        let (dash, gap) = ((cell * 0.6).floor(), (cell * 0.3).floor());
        return vec![[left, dash, 0.0], [left + dash + gap, cell - dash - gap, 0.0]];
    }
    let dash = (2.0 * line).max(2.0 * scale);
    (0..).map(|n| n as f32 * 2.0 * dash).take_while(|at| *at < cell).map(|at| [left + at, dash.min(cell - at), 0.0]).collect()
}
