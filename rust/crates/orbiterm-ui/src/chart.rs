//! Small charts, drawn straight onto the window.

use gpui::prelude::*;
use gpui::*;

/// A line with what is under it tinted, as high as its box.
pub fn area(values: Vec<f64>, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            if values.len() < 2 {
                return;
            }
            let max = values.iter().copied().fold(1e-9, f64::max);
            let step = b.size.width / (values.len() - 1) as f32;
            let (h, floor) = (b.size.height, b.bottom());
            let at = |i: usize| point(b.left() + step * i as f32, floor - px(2.0) - (h - px(5.0)) * (values[i] / max) as f32);
            let mut under = PathBuilder::fill();
            let mut line = PathBuilder::stroke(px(1.4));
            under.move_to(point(b.left(), floor));
            line.move_to(at(0));
            for i in 0..values.len() {
                under.line_to(at(i));
                if i > 0 {
                    line.line_to(at(i));
                }
            }
            under.line_to(point(b.right(), floor));
            under.close();
            if let Ok(p) = under.build() {
                window.paint_path(p, color.opacity(0.14));
            }
            if let Ok(p) = line.build() {
                window.paint_path(p, color);
            }
        },
    )
    .size_full()
}

/// A bar for each place, its parts on top of each other: `parts` is a colour and its value in every bar.
pub fn stacked(parts: Vec<(Hsla, Vec<f64>)>, totals: &[f64]) -> impl IntoElement {
    let max = totals.iter().copied().fold(1e-9, f64::max);
    let n = totals.len().max(1);
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let w = b.size.width / n as f32;
            let gap = px(2.0).min(w * 0.25);
            for i in 0..n {
                let mut y = b.bottom();
                for (color, series) in &parts {
                    let v = series.get(i).copied().unwrap_or(0.0);
                    if v > 0.0 {
                        let h = (b.size.height - px(2.0)) * (v / max) as f32;
                        y -= h;
                        window.paint_quad(fill(Bounds::new(point(b.left() + w * i as f32 + gap / 2.0, y), size(w - gap, h)), *color));
                    }
                }
            }
        },
    )
    .size_full()
}
