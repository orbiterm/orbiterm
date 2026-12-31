//! css's gradients that GPUI's straight ones of two colours can't draw: more colours, and `radial-gradient()`, worked out once for a
//! box's shape as a small picture that is stretched over it.

use crate::ease::frames;
use crate::pt;
use gpui::prelude::*;
use gpui::*;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

/// `linear-gradient(<angle>deg, color at, …)` as a ground: the first child of a `relative` box whose inner corners have this radius.
/// Each further colour lies over those before it, from nothing at the last one's place to all of itself at its own.
pub fn ground(angle: f32, stops: &[(Hsla, f32)], radius: impl Into<AbsoluteLength>) -> Div {
    let radius = radius.into();
    let layer = |from: LinearColorStop, to: LinearColorStop| div().absolute().inset_0().rounded(radius).bg(linear_gradient(angle, from, to));
    let first = stops.get(..2).map(|s| layer(linear_color_stop(s[0].0, s[0].1), linear_color_stop(s[1].0, s[1].1)));
    let rest = stops.windows(2).skip(1).map(|s| layer(linear_color_stop(s[1].0.opacity(0.0), s[0].1), linear_color_stop(s[1].0, s[1].1)));
    div().absolute().inset_0().children(first).children(rest)
}

/// How far out the last colour's 100 % is.
#[derive(Clone, Copy)]
pub enum Far {
    /// `circle`: as far as the corner farthest from its middle.
    Corner,
    /// An ellipse: its radii as parts of the box.
    Parts(f32, f32),
}

/// `radial-gradient(… at x y, stops)` on the whole of the box it stands in, whose corners are `round` css pixels round. `at`:
/// the middle, in parts of the box.
pub fn radial(at: (f32, f32), far: Far, stops: Vec<(f32, Hsla)>, round: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let (w, h) = (b.size.width.as_f32(), b.size.height.as_f32());
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let (rx, ry) = match far {
            Far::Parts(x, y) => (x, y),
            Far::Corner => {
                // The box's shape in few steps, so that a window being resized doesn't make a picture for every pixel.
                let tall = (h / w * 64.0).round().max(1.0) / 64.0;
                let r = at.0.max(1.0 - at.0).hypot(at.1.max(1.0 - at.1) * tall);
                (r, r / tall)
            }
        };
        let Some(image) = picture(at, (rx, ry), &stops) else { return };
        // The picture has a row more on every side, which stays outside: at its very edge it would mix with others in memory.
        let more = point(b.size.width / SIDE as f32, b.size.height / SIDE as f32);
        let whole = Bounds::from_corners(b.origin - more, b.bottom_right() + more);
        let _ = window.paint_image(b, whole, Corners::all(pt(round).to_pixels(window.rem_size())), image, 0, false);
    })
    .absolute()
    .inset_0()
    .size_full()
}

/// One colour going out: `radial-gradient(rx ry at x y, colour, transparent stop)`.
pub fn spot(color: Hsla, at: (f32, f32), far: Far, stop: f32) -> impl IntoElement {
    radial(at, far, vec![(0.0, color), (stop, color.opacity(0.0))], 0.0)
}

const SIDE: usize = 64;

fn picture(at: (f32, f32), far: (f32, f32), stops: &[(f32, Hsla)]) -> Option<Arc<RenderImage>> {
    static KEPT: LazyLock<parking_lot::Mutex<HashMap<Vec<u32>, Arc<RenderImage>>>> = LazyLock::new(Default::default);
    let numbers = [at.0, at.1, far.0, far.1].into_iter().chain(stops.iter().flat_map(|(p, c)| [*p, c.h, c.s, c.l, c.a]));
    let key: Vec<u32> = numbers.map(f32::to_bits).collect();
    let mut kept = KEPT.lock();
    if let Some(image) = kept.get(&key) {
        return Some(image.clone());
    }
    // css mixes two colours by how strong each is seen.
    let places: Vec<(f32, [f32; 4])> = stops.iter().map(|(p, c)| { let c = Rgba::from(*c); (*p, [c.r * c.a, c.g * c.a, c.b * c.a, c.a]) }).collect();
    let all = SIDE + 2;
    let mut pixels = Vec::with_capacity(all * all * 4);
    for i in 0..all * all {
        let part = |v: usize| (v as f32 - 0.5) / SIDE as f32;
        let out = ((part(i % all) - at.0) / far.0).hypot((part(i / all) - at.1) / far.1);
        let [r, g, b, a] = frames(&places, |t| t, out);
        let byte = |v: f32| (v / a.max(0.0001) * 255.0).round().clamp(0.0, 255.0) as u8;
        pixels.extend([byte(b), byte(g), byte(r), (a * 255.0).round() as u8]);
    }
    let image = image::RgbaImage::from_raw(all as u32, all as u32, pixels)?;
    let image = Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(image), 1)));
    if kept.len() > 200 {
        kept.clear();
    }
    kept.insert(key, image.clone());
    Some(image)
}
