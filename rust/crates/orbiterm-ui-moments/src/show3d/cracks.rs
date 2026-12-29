//! The crack network of one impact: fractures with forks, bridging cracks, rings round the crater, shards, micro cracks and glints.
//! Bit for bit what cracks.js builds from the same seed (same generator, same order of every draw).

mod build;

use super::math::*;
use std::collections::HashMap;

const CELL: f64 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
    pub w: f64,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub pts: Vec<Pt>,
    pub depth: u32,
    pub w0: f64,
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub p: [Pt; 4],
    pub a: f64,
    pub tone: f64,
}

#[derive(Clone, Debug)]
pub struct Shard {
    pub p: [[f64; 2]; 3],
    pub tone: f64,
    pub a: f64,
}

#[derive(Clone, Debug)]
pub struct Glint {
    pub x: f64,
    pub y: f64,
    pub s: f64,
    pub ph: f64,
    pub f: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub rays: Vec<Line>,
    pub bridges: Vec<Line>,
    pub rings: Vec<Line>,
    pub micro: Vec<Line>,
    pub shards: Vec<Shard>,
    pub cells: Vec<Cell>,
    pub glints: Vec<Glint>,
    pub core_r: f64,
    pub cx: f64,
    pub cy: f64,
    pub max_r: f64,
    /// The box the cracks live in (x, y, w, h), whole pixels.
    pub box_: [i64; 4],
}

/// Segments of the cracks already laid down, so a new crack stops where it meets an old one.
#[derive(Default)]
pub struct Grid(HashMap<i64, Vec<f64>>);

impl Grid {
    fn insert(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (ax, bx) = ((x0.min(x1) / CELL).floor() as i64, (x0.max(x1) / CELL).floor() as i64);
        let (ay, by) = ((y0.min(y1) / CELL).floor() as i64, (y0.max(y1) / CELL).floor() as i64);
        for i in ax..=bx {
            for j in ay..=by {
                self.0.entry(i * 100003 + j).or_default().extend_from_slice(&[x0, y0, x1, y1]);
            }
        }
    }

    /// Nearest crossing of p->q with a stored segment, as t in (0, 1], or -1.
    fn hit(&self, px: f64, py: f64, qx: f64, qy: f64) -> f64 {
        let (ax, bx) = ((px.min(qx) / CELL).floor() as i64, (px.max(qx) / CELL).floor() as i64);
        let (ay, by) = ((py.min(qy) / CELL).floor() as i64, (py.max(qy) / CELL).floor() as i64);
        let mut best = -1.0;
        let (rx, ry) = (qx - px, qy - py);
        for i in ax..=bx {
            for j in ay..=by {
                let Some(a) = self.0.get(&(i * 100003 + j)) else { continue };
                for k in a.chunks_exact(4) {
                    let (sx, sy) = (k[2] - k[0], k[3] - k[1]);
                    let den = rx * sy - ry * sx;
                    if den.abs() < 1e-9 {
                        continue;
                    }
                    let t = ((k[0] - px) * sy - (k[1] - py) * sx) / den;
                    let v = ((k[0] - px) * ry - (k[1] - py) * rx) / den;
                    if t > 0.02 && t <= 1.0 && (0.0..=1.0).contains(&v) && (best < 0.0 || t < best) {
                        best = t;
                    }
                }
            }
        }
        best
    }
}

fn wrap(mut a: f64) -> f64 {
    while a > std::f64::consts::PI {
        a -= TAU;
    }
    while a < -std::f64::consts::PI {
        a += TAU;
    }
    a
}

fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

struct Builder<'a> {
    rnd: Rng,
    g: Geometry,
    grid: &'a Grid,
    pass_p: f64,
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
    u: f64,
    s: f64,
}

impl Builder<'_> {
    fn inside(&self, x: f64, y: f64) -> bool {
        let m = 6.0 * self.u;
        x > -m && y > -m && x < self.w + m && y < self.h + m
    }

    /// One fracture: radially monotone, slowly curving, kinked, forking.
    fn walk(&mut self, mut x: f64, mut y: f64, mut th: f64, len: f64, w0: f64, depth: u32, w_decay: f64) {
        let u = self.u;
        let mut pts = vec![Pt { x, y, w: w0 }];
        let mut dist = 0.0;
        let mut curv = (self.rnd.next() - 0.5) * 0.03;
        let mut guard = 0;
        while dist < len && {
            guard += 1;
            guard - 1 < 260
        } {
            let ds = u * (12.0 + self.rnd.next() * 12.0) * (1.0 + dist / (520.0 * u));
            curv = curv * 0.9 + (self.rnd.next() - 0.5) * 0.04;
            th += curv + (self.rnd.next() + self.rnd.next() - 1.0) * 0.07;
            if self.rnd.next() < 0.13 {
                let side = if self.rnd.next() < 0.5 { -1.0 } else { 1.0 };
                th += side * (0.14 + self.rnd.next() * 0.34);
            }
            let ra = (y - self.cy).atan2(x - self.cx);
            th = ra + clamp(wrap(th - ra), -1.0, 1.0);
            let mut nx = x + th.cos() * ds;
            let mut ny = y + th.sin() * ds;
            let mut stop = false;
            let t = self.grid.hit(x, y, nx, ny);
            if t > 0.0 && !(self.s > 0.8 && depth < 2 && self.rnd.next() < self.pass_p) {
                nx = x + (nx - x) * t;
                ny = y + (ny - y) * t;
                stop = true;
            }
            if !self.inside(nx, ny) {
                let tx = if nx < 0.0 { (0.0 - x) / (nx - x) } else if nx > self.w { (self.w - x) / (nx - x) } else { 1.0 };
                let ty = if ny < 0.0 { (0.0 - y) / (ny - y) } else if ny > self.h { (self.h - y) / (ny - y) } else { 1.0 };
                let tt = tx.min(ty);
                nx = x + (nx - x) * tt;
                ny = y + (ny - y) * tt;
                stop = true;
            }
            dist += (nx - x).hypot(ny - y);
            x = nx;
            y = ny;
            pts.push(Pt { x, y, w: (0.8 * u).max(w0 * (-dist / w_decay).exp()) });
            if stop {
                break;
            }
            if depth < 3 && dist > 50.0 * u && dist < len * 0.8 && self.rnd.next() < if depth == 0 { 0.1 } else { 0.07 } {
                let side = if self.rnd.next() < 0.5 { -1.0 } else { 1.0 };
                let bl = (len - dist) * (0.25 + self.rnd.next() * 0.4);
                if bl > 40.0 * u {
                    let a = th + side * (0.35 + self.rnd.next() * 0.5);
                    self.walk(x, y, a, bl, w0 * (0.6 - depth as f64 * 0.12), depth + 1, w_decay * 0.6);
                }
            }
        }
        if pts.len() > 1 {
            self.g.rays.push(Line { pts, depth, w0 });
        }
    }

    fn pt_at(&self, ray: usize, rad: f64) -> Option<Pt> {
        let p = &self.g.rays[ray].pts;
        for i in 1..p.len() {
            let d0 = (p[i - 1].x - self.cx).hypot(p[i - 1].y - self.cy);
            let d1 = (p[i].x - self.cx).hypot(p[i].y - self.cy);
            if d1 >= rad && d1 > d0 {
                let dd = d1 - d0;
                let t = (rad - d0) / if dd == 0.0 { 1.0 } else { dd };
                return Some(Pt { x: lerp(p[i - 1].x, p[i].x, t), y: lerp(p[i - 1].y, p[i].y, t), w: lerp(p[i - 1].w, p[i].w, t) });
            }
        }
        None
    }
}

/// Builds the cracks of one hit at (cx, cy) in a W x H pane; `u` is the scale (W / 1920), `s` the strength.
pub fn build(rnd: Rng, cx: f64, cy: f64, w: f64, h: f64, u: f64, s: f64, grid: &mut Grid) -> Geometry {
    let g = Geometry { core_r: u * (30.0 + 46.0 * s), cx, cy, ..Default::default() };
    // The builder reads the grid as it was before this hit (the hit's own cracks are entered at the end).
    let g = Builder { rnd, g, grid: &*grid, pass_p: 0.5, cx, cy, w, h, u, s }.all();
    build::entered(g, w, h, u, grid)
}
