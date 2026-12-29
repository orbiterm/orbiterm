//! The lines under and through a row's text, as Ghostty draws them.
use super::*;

/// Under the cells `from..to` of row `y`: an underline in its style and colour, a strikethrough in the text's colour.
pub(super) fn paint((from, to): (usize, usize), y: usize, underline: Option<(vt::Underline, Hsla)>, strike: Option<Hsla>, place: Place, metrics: CellMetrics, window: &mut Window) {
    let width = place.cell.width * (to - from) as f32;
    let line = |offset: Pixels, thickness: Pixels| place.snap_box(Bounds::new(place.at(from, y) + point(px(0.0), offset), size(width, thickness)));
    let (top, thick) = (metrics.underline, metrics.underline_thickness);
    match underline {
        None => {}
        Some((vt::Underline::Single, color)) => window.paint_quad(fill(line(top, thick), color)),
        Some((vt::Underline::Double, color)) => {
            // A line above and a line below where the single one is, as Ghostty draws it.
            let top = top.min(place.cell.height - thick * 2.0);
            window.paint_quad(fill(line(top - thick, thick), color));
            window.paint_quad(fill(line(top + thick, thick), color));
        }
        Some((vt::Underline::Curly, color)) => {
            // GPUI's wave is three thicknesses tall, around its middle.
            let offset = (top - thick).min(place.cell.height - thick * 3.0);
            let style = UnderlineStyle { thickness: thick, color: Some(color), wavy: true };
            window.paint_underline(place.at(from, y) + point(px(0.0), offset), width, &style);
        }
        Some((vt::Underline::Dotted, color)) => {
            // Dots wider than the line and about a dot apart, at least one a cell, as Ghostty draws them.
            let (width, radius) = (f32::from(place.cell.width) * place.scale, std::f32::consts::FRAC_1_SQRT_2 * f32::from(thick) * place.scale);
            let count = (width / (4.0 * radius)).ceil().min((width / (3.0 * radius)).floor()).min((width / (2.0 * radius + 1.0)).floor()).max(1.0);
            let (step, dot) = (place.cell.width / count, px(2.0 * radius / place.scale));
            let offset = (top + (thick - dot) / 2.0).min(place.cell.height - dot);
            for i in 0..(to - from) * count as usize {
                let b = Bounds::new(place.at(from, y) + point(step * (i as f32 + 0.5) - dot / 2.0, offset), size(dot, dot));
                window.paint_quad(fill(b, color).corner_radii(dot / 2.0));
            }
        }
        Some((vt::Underline::Dashed, color)) => {
            // In every cell a dash, a gap, and the start of the next dash, as Ghostty draws it.
            let width = f32::from(place.cell.width) * place.scale;
            let dash = (width / 3.0).floor() + 1.0;
            for x in from..to {
                for (start, len) in [(0.0, dash.min(width)), (2.0 * dash, (width - 2.0 * dash).max(0.0))] {
                    let b = Bounds::new(place.at(x, y) + point(px(start / place.scale), top), size(px(len / place.scale), thick));
                    window.paint_quad(fill(place.snap_box(b), color));
                }
            }
        }
    }
    if let Some(color) = strike {
        window.paint_quad(fill(line(metrics.strike, metrics.strike_thickness), color));
    }
}
