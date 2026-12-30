//! css `radial-gradient(ellipse …)` inside a round shape, for the two small things of the cards that have one: the flame on the
//! ON FIRE plate and a face without a photo. Drawn as shapes in one another, each a little further in.

use gpui::*;
use std::f32::consts::TAU;

const RINGS: usize = 18;
const CORNERS: usize = 40;

/// Fills the shape whose outline is `edge` away from `mid` in a direction (radians, points of the page) with an ellipse of
/// colours: `far` its two radii, `stops` from the middle out, as far as they are apart. `at` puts a point where it is seen.
pub fn rounds(window: &mut Window, far: (f32, f32), stops: &[(f32, Hsla)], edge: impl Fn(f32) -> f32, at: impl Fn(f32, f32) -> Point<Pixels>) {
    let strong = |c: Hsla| {
        let c = Rgba::from(c);
        [c.r, c.g, c.b, c.a]
    };
    let places: Vec<(f32, [f32; 4])> = stops.iter().map(|(p, c)| (*p, strong(*c))).collect();
    let end = stops.last().map_or(1.0, |s| s.0);
    for i in 0..=RINGS {
        // From the shape's own edge in; each ring has the colour of its middle.
        let out = end * (1.0 - i as f32 / (RINGS + 1) as f32);
        let mut path = PathBuilder::fill();
        for k in 0..CORNERS {
            let angle = TAU * k as f32 / CORNERS as f32;
            let (sin, cos) = angle.sin_cos();
            let ring = if i == 0 { f32::MAX } else { out / ((cos / far.0).powi(2) + (sin / far.1).powi(2)).sqrt() };
            let r = ring.min(edge(angle));
            let p = at(r * cos, r * sin);
            if k == 0 { path.move_to(p) } else { path.line_to(p) }
        }
        path.close();
        let [r, g, b, a] = crate::ease::frames(&places, |t| t, out - end / (RINGS + 1) as f32 / 2.0);
        if let Ok(path) = path.build() {
            window.paint_path(path, Hsla::from(Rgba { r, g, b, a }));
        }
    }
}

/// How far the edge of an ellipse's box corner outline is from a point in it: a box `half` wide each way round the point, its
/// top and bottom corners as round as `border-radius` says (their radii across and down).
pub struct Egg {
    pub left: f32,
    pub right: f32,
    pub up: f32,
    pub down: f32,
    pub top: (f32, f32),
    pub foot: (f32, f32),
}

impl Egg {
    pub fn edge(&self, angle: f32) -> f32 {
        let (sin, cos) = angle.sin_cos();
        // The first place on the way out that isn't in it.
        let (mut near, mut far) = (0.0f32, (self.left + self.right).max(self.up + self.down) * 2.0);
        for _ in 0..14 {
            let mid = (near + far) / 2.0;
            if self.holds(cos * mid, sin * mid) { near = mid } else { far = mid }
        }
        near
    }

    fn holds(&self, x: f32, y: f32) -> bool {
        if x < -self.left || x > self.right || y < -self.up || y > self.down {
            return false;
        }
        let inside = |(rx, ry): (f32, f32), deep: f32| {
            let side = (x + self.left).min(self.right - x);
            deep >= ry || side >= rx || ((rx - side) / rx).powi(2) + ((ry - deep) / ry).powi(2) <= 1.0
        };
        inside(self.top, y + self.up) && inside(self.foot, self.down - y)
    }
}
