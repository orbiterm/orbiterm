//! A leaning band of light over a box.

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::pt;

/// A band of white light that leans over the box it stands in, as css `skewX(-20deg)` makes it: `from` is its left edge at half
/// the box's height and `wide` its width, in parts of the box, `strength` its middle's. The box's corners, `round` css pixels
/// round, cut it off.
pub fn band(from: f32, wide: f32, strength: f32, round: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let rows = rows(b.size.height, pt(round).to_pixels(window.rem_size()));
        let (sin, cos) = 20f32.to_radians().sin_cos();
        let (lean, half) = (b.size.height * (sin / cos), b.size.width * (wide / 2.0));
        for (i, ends) in [(0.0, strength), (strength, 0.0)].into_iter().enumerate() {
            let x = b.left() + b.size.width * from + half * i as f32;
            let mut path = PathBuilder::fill();
            let side = |more: Pixels| {
                rows.iter().map(move |(down, away)| {
                    let at = x + more + lean * (0.5 - *down / b.size.height);
                    // Beside the corners the box itself cuts it off.
                    let at = if *away > px(0.0) { at.max(b.left() + *away).min(b.right() - *away) } else { at };
                    point(at, b.top() + *down)
                })
            };
            path.add_polygon(&side(px(0.0)).chain(side(half).rev()).collect::<Vec<_>>(), true);
            // From end to end without an area: the gradient is measured over the band as it is without the corners.
            path.add_polygon(&[point(x + half + lean / 2.0, b.top()), point(x - lean / 2.0, b.bottom())], true);
            // The gradient's line reaches the corners of the box round the path: the band begins and ends inside it.
            let edge = b.size.height * sin / ((half + lean) * cos + b.size.height * sin);
            if let Ok(path) = path.build() {
                window.paint_path(path, linear_gradient(110.0, linear_color_stop(white().opacity(ends.0), edge), linear_color_stop(white().opacity(ends.1), 1.0 - edge)));
            }
        }
    })
    .absolute()
    .inset_0()
    .size_full()
}

/// Heights from the top of a box `tall` high, and how far its corners, `round`, reach in from its sides there.
fn rows(tall: Pixels, round: Pixels) -> Vec<(Pixels, Pixels)> {
    const STEPS: usize = 6;
    let corner = |i: usize| {
        let (sin, cos) = (i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
        (round * (1.0 - cos), if i < STEPS { round * (1.0 - sin) } else { px(0.0) })
    };
    (0..=STEPS).map(corner).chain((0..=STEPS).rev().map(|i| { let (down, away) = corner(i); (tall - down, away) })).collect()
}
