//! What a frame draws besides the planets: glow points and lines, collected as plain vertices for the batches.
use super::base::TAU;
use orbiterm_gpu::glam::Vec3;
use orbiterm_gpu::scene::Color;

#[derive(Clone, Copy, Debug)]
pub struct GlowPt {
    pub p: Vec3,
    pub col: Color,
    pub bright: f32,
    pub size: f32,
}

/// One end of a line segment; `d` is the distance along a dashed path (negative: solid).
#[derive(Clone, Copy, Debug)]
pub struct LineVert {
    pub p: Vec3,
    pub col: Color,
    pub a: f32,
    pub d: f32,
}

#[derive(Default)]
pub struct Fx {
    pub glow: Vec<GlowPt>,
    pub lines: Vec<LineVert>,
}

pub const GLOW_CAP: usize = 8000;
pub const LINE_CAP: usize = 40000;

impl Fx {
    pub fn begin(&mut self) {
        self.glow.clear();
        self.lines.clear();
    }
    pub fn glow(&mut self, p: Vec3, col: Color, bright: f32, size: f32) {
        if self.glow.len() < GLOW_CAP {
            self.glow.push(GlowPt { p, col, bright, size });
        }
    }
    /// A polyline through `pts`; `alpha(t)` is the alpha at fraction `t`; dashed lines flow from start to end.
    pub fn path(&mut self, pts: &[Vec3], col: Color, alpha: impl Fn(f32) -> f32, dashed: bool) {
        if pts.len() < 2 || self.lines.len() + (pts.len() - 1) * 2 > LINE_CAP {
            return;
        }
        let mut d = 0.0;
        let n = (pts.len() - 1) as f32;
        for i in 0..pts.len() - 1 {
            let (a, b) = (pts[i], pts[i + 1]);
            let len = a.distance(b);
            self.lines.push(LineVert { p: a, col, a: alpha(i as f32 / n), d: if dashed { d } else { -1.0 } });
            self.lines.push(LineVert { p: b, col, a: alpha((i + 1) as f32 / n), d: if dashed { d + len } else { -1.0 } });
            d += len;
        }
    }
    /// A circle round `c` in the plane of the unit axes `u` and `v`.
    pub fn circle(&mut self, c: Vec3, radius: f32, u: Vec3, v: Vec3, col: Color, alpha: f32, segments: usize) {
        if self.lines.len() + segments * 2 > LINE_CAP || alpha <= 0.002 {
            return;
        }
        for i in 0..segments {
            let (a0, a1) = (i as f32 / segments as f32 * TAU, (i + 1) as f32 / segments as f32 * TAU);
            let p0 = c + u * (a0.cos() * radius) + v * (a0.sin() * radius);
            let p1 = c + u * (a1.cos() * radius) + v * (a1.sin() * radius);
            self.lines.push(LineVert { p: p0, col, a: alpha, d: -1.0 });
            self.lines.push(LineVert { p: p1, col, a: alpha, d: -1.0 });
        }
    }
}
