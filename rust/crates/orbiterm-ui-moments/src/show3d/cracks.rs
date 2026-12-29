//! The crack network of one impact: fractures with forks, bridging cracks, rings round the crater, shards, micro cracks and glints.
//! Bit for bit what cracks.js builds from the same seed (same generator, same order of every draw).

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
    let diag = w.hypot(h);
    let core_r = u * (30.0 + 46.0 * s);
    let g = Geometry { core_r, cx, cy, ..Default::default() };
    // The builder reads the grid as it was before this hit (the hit's own cracks are registered at the end).
    let mut b = Builder { rnd, g, grid: &*grid, pass_p: 0.5, cx, cy, w, h, u, s };

    let n = round(9.0 + s * 8.0) as usize;
    let reach = if s > 0.8 { 1.0 } else { 0.35 + clamp((s - 0.55) / 0.05, 0.0, 1.0) * 0.15 };
    let base = b.rnd.next() * TAU;
    let sp = TAU / n as f64;
    let base_len = diag * reach;
    let mut prim: Vec<(usize, f64)> = Vec::new();
    for i in 0..n {
        let a = base + i as f64 * sp + (b.rnd.next() - 0.5) * sp * 1.2;
        let tier = b.rnd.next();
        let len = base_len
            * if tier < 0.34 {
                0.22 + 0.14 * b.rnd.next()
            } else if tier < 0.67 {
                0.55 + 0.15 * b.rnd.next()
            } else {
                0.9 + 0.2 * b.rnd.next()
            };
        let r0 = core_r * (0.3 + b.rnd.next() * 0.4);
        let before = b.g.rays.len();
        let w0 = u * (3.6 + b.rnd.next() * 1.8) * (0.65 + 0.45 * s);
        b.walk(cx + a.cos() * r0, cy + a.sin() * r0, a, len, w0, 0, u * 900.0 * (0.5 + s));
        for k in (before..b.g.rays.len()).rev() {
            if b.g.rays[k].depth == 0 {
                prim.push((k, a));
                break;
            }
        }
    }
    if s > 0.8 {
        let targets = [
            [0.0, 0.0], [w, 0.0], [0.0, h], [w, h], [w * 0.5, 0.0], [w * 0.5, h], [0.0, h * 0.5], [w, h * 0.5],
            [w * 0.2, 0.0], [w * 0.8, h], [w * 0.85, 0.0], [w * 0.15, h], [0.0, h * 0.2], [w, h * 0.8],
        ];
        for tg in targets {
            let a = (tg[1] - cy).atan2(tg[0] - cx) + (b.rnd.next() - 0.5) * 0.12;
            let d = (tg[0] - cx).hypot(tg[1] - cy);
            let r0 = core_r * (0.5 + b.rnd.next() * 0.5);
            b.pass_p = 0.92;
            let w0 = u * (3.2 + b.rnd.next());
            b.walk(cx + a.cos() * r0, cy + a.sin() * r0, a, d * 1.1, w0, 1, u * 1400.0);
            b.pass_p = 0.5;
        }
    }
    let n_stray = round(8.0 + s * 12.0) as usize;
    for _ in 0..n_stray {
        let a = b.rnd.next() * TAU;
        let r0 = core_r * (0.8 + b.rnd.next() * 1.4);
        let th = a + (b.rnd.next() - 0.5) * 0.4;
        let len = u * (70.0 + b.rnd.next() * 260.0) * (0.6 + s);
        let w0 = u * (1.6 + b.rnd.next() * 1.2);
        b.walk(cx + a.cos() * r0, cy + a.sin() * r0, th, len, w0, 1, u * 200.0);
    }
    prim.sort_by(|p, q| p.1.partial_cmp(&q.1).unwrap());

    // bridging cracks between neighbours + facet cells
    let mut rb = Vec::new();
    let mut rr = core_r * 1.7;
    while rr < diag {
        rb.push(rr);
        rr *= 1.22 + b.rnd.next() * 0.22;
    }
    for i in 0..prim.len() {
        let (ra, rbi) = (prim[i].0, prim[(i + 1) % prim.len()].0);
        let (mut prev_a, mut prev_b): (Option<Pt>, Option<Pt>) = (None, None);
        for (k, &rk) in rb.iter().enumerate() {
            let pa = b.pt_at(ra, rk);
            let jit = 0.9 + b.rnd.next() * 0.2;
            let pb = b.pt_at(rbi, rk * jit);
            if let (Some(pa), Some(pb), Some(qa), Some(qb)) = (pa, pb, prev_a, prev_b) {
                if b.rnd.next() < 0.5 {
                    let a = 0.012 + b.rnd.next() * 0.035;
                    let tone = b.rnd.next();
                    b.g.cells.push(Cell { p: [qa, pa, pb, qb], a, tone });
                }
            }
            if let (Some(pa), Some(pb)) = (pa, pb) {
                if k < 7 && b.rnd.next() < 0.38_f64.max(0.8 * (-(k as f64) / (3.0 + 3.0 * s)).exp()) {
                    let chord = (pb.x - pa.x).hypot(pb.y - pa.y);
                    if chord < 900.0 * u && chord > 8.0 * u {
                        let m = 1 + (chord / (140.0 * u)).floor() as usize;
                        let mut pts = vec![Pt { x: pa.x, y: pa.y, w: 0.0 }];
                        let nx = -(pb.y - pa.y) / chord;
                        let ny = (pb.x - pa.x) / chord;
                        let wb = (pa.w + pb.w) * 0.42 + 0.6 * u;
                        let rlow = (pa.x - cx).hypot(pa.y - cy).min((pb.x - cx).hypot(pb.y - cy));
                        for q in 1..=m {
                            let f = q as f64 / (m + 1) as f64;
                            let off = (b.rnd.next() - 0.5) * chord * 0.05;
                            let mut x = lerp(pa.x, pb.x, f) + nx * off;
                            let mut y = lerp(pa.y, pb.y, f) + ny * off;
                            let d = (x - cx).hypot(y - cy);
                            if d < rlow {
                                x = cx + (x - cx) * rlow / d;
                                y = cy + (y - cy) * rlow / d;
                            }
                            pts.push(Pt { x, y, w: wb });
                        }
                        pts.push(Pt { x: pb.x, y: pb.y, w: 0.0 });
                        let mut out = vec![pts[0]];
                        for q in 1..pts.len() {
                            let o = *out.last().unwrap();
                            let t = b.grid.hit(o.x, o.y, pts[q].x, pts[q].y);
                            if t > 0.0 {
                                out.push(Pt { x: o.x + (pts[q].x - o.x) * t, y: o.y + (pts[q].y - o.y) * t, w: 0.0 });
                                break;
                            }
                            out.push(pts[q]);
                        }
                        let last = out.len() - 1;
                        for (q, p) in out.iter_mut().enumerate() {
                            if q > 0 && q < last {
                                p.w = wb;
                            }
                        }
                        if out.len() > 1 {
                            b.g.bridges.push(Line { pts: out, depth: 0, w0: wb });
                        }
                    }
                }
            }
            prev_a = pa;
            prev_b = pb;
        }
    }
    for fk in [1.5, 2.0, 2.5] {
        let rad = core_r * fk;
        let cap = 0.35 * TAU * rad;
        let mut covered = 0.0;
        let mut i = 0;
        while i < prim.len() && covered < cap {
            let cur = i;
            i += 1;
            if b.rnd.next() < 0.5 {
                continue;
            }
            let (ra, rbi) = (prim[cur].0, prim[(cur + 1) % prim.len()].0);
            let ja = 1.0 + (b.rnd.next() - 0.5) * 0.3;
            let pa = b.pt_at(ra, rad * ja);
            let jb = 1.0 + (b.rnd.next() - 0.5) * 0.3;
            let pb = b.pt_at(rbi, rad * jb);
            let (Some(pa), Some(pb)) = (pa, pb) else { continue };
            let chord = (pb.x - pa.x).hypot(pb.y - pa.y);
            if chord < 40.0 * u || covered + chord > cap {
                continue;
            }
            covered += chord;
            b.g.rings.push(Line { pts: vec![Pt { x: pa.x, y: pa.y, w: u * 0.9 }, Pt { x: pb.x, y: pb.y, w: u * 0.9 }], depth: 0, w0: u });
        }
    }
    // crushed crater
    let n_shards = round(150.0 + s * 400.0) as usize;
    for _ in 0..n_shards {
        let r = core_r * 1.35 * b.rnd.next().powf(0.75);
        let a = b.rnd.next() * TAU;
        let sz = u * (2.0 + b.rnd.next() * 7.0) * (0.5 + 0.7 * (1.0 - r / (core_r * 1.4)));
        let (x, y) = (cx + a.cos() * r, cy + a.sin() * r);
        let o = b.rnd.next() * TAU;
        let mut p = [[0.0; 2]; 3];
        for (k, pk) in p.iter_mut().enumerate() {
            let aa = o + k as f64 * (TAU / 3.0) + (b.rnd.next() - 0.5);
            let sc = sz * (0.6 + b.rnd.next() * 0.8);
            *pk = [x + aa.cos() * sc, y + aa.sin() * sc];
        }
        let tone = b.rnd.next();
        let a = 0.12 + b.rnd.next() * 0.4;
        b.g.shards.push(Shard { p, tone, a });
    }
    let nm = round(30.0 + s * 50.0) as usize;
    for _ in 0..nm {
        let a = b.rnd.next() * TAU;
        let l = core_r * (0.5 + b.rnd.next() * 1.1);
        let (mut x, mut y, mut th, mut d) = (cx, cy, a, 0.0);
        let mut pts = vec![Pt { x, y, w: u * 0.9 }];
        while d < l {
            let ds = u * (2.0 + b.rnd.next() * 3.0);
            th += (b.rnd.next() - 0.5) * 0.7;
            x += th.cos() * ds;
            y += th.sin() * ds;
            d += ds;
            pts.push(Pt { x, y, w: (0.3 * u).max(u * 0.9 * (1.0 - d / l)) });
        }
        b.g.micro.push(Line { pts, depth: 0, w0: u });
    }
    // glints
    let n_all = b.g.rays.len() + b.g.bridges.len();
    let n_g = round(16.0 + s * 36.0) as usize;
    for _ in 0..n_g {
        if n_all == 0 {
            break;
        }
        let li = (b.rnd.next() * n_all as f64).floor() as usize;
        let line = if li < b.g.rays.len() { &b.g.rays[li] } else { &b.g.bridges[li - b.g.rays.len()] };
        let pt = line.pts[(b.rnd.next() * line.pts.len() as f64).floor() as usize];
        let x = pt.x + (b.rnd.next() - 0.5) * u * 3.0;
        let y = pt.y + (b.rnd.next() - 0.5) * u * 3.0;
        let size = u * (2.0 + b.rnd.next() * 4.0) * if b.rnd.next() < 0.12 { 2.0 } else { 1.0 };
        let ph = b.rnd.next() * TAU;
        let f = 0.004 + b.rnd.next() * 0.007;
        b.g.glints.push(Glint { x, y, s: size, ph, f });
    }
    // no ruler-straight runs on any crack
    let break_axis = |rnd: &mut Rng, l: &mut Line| {
        let p = l.pts.clone();
        let mut i = 0;
        let mut out = vec![p[0]];
        let lim = (4.2 * std::f64::consts::PI / 180.0).sin();
        while i < p.len() - 1 {
            let mut j = i + 1;
            while j < p.len() - 1 && (p[j].x - p[i].x).hypot(p[j].y - p[i].y) < 60.0 * u {
                j += 1;
            }
            let (dx, dy) = (p[j].x - p[i].x, p[j].y - p[i].y);
            let len = dx.hypot(dy);
            let len = if len == 0.0 { 1.0 } else { len };
            if len >= 60.0 * u && ((dy / len).abs() < lim || (dx / len).abs() < lim) {
                let off = len * 0.16 * if rnd.next() < 0.5 { -1.0 } else { 1.0 };
                out.push(Pt { x: (p[i].x + p[j].x) / 2.0 - dy / len * off, y: (p[i].y + p[j].y) / 2.0 + dx / len * off, w: (p[i].w + p[j].w) / 2.0 });
            } else {
                for q in i + 1..j {
                    out.push(p[q]);
                }
            }
            out.push(p[j]);
            i = j;
        }
        l.pts = out;
    };
    for set in 0..3 {
        let lines = match set {
            0 => &mut b.g.rays,
            1 => &mut b.g.bridges,
            _ => &mut b.g.rings,
        };
        for l in lines.iter_mut() {
            break_axis(&mut b.rnd, l);
        }
    }
    // bounds, reach, register in the grid
    let (mut x0, mut y0, mut x1, mut y1) = (1e9f64, 1e9f64, -1e9f64, -1e9f64);
    let mut max_r = 0.0f64;
    for l in b.g.rays.iter().chain(&b.g.bridges).chain(&b.g.rings) {
        for p in &l.pts {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
            max_r = max_r.max((p.x - cx).hypot(p.y - cy));
        }
    }
    x0 = x0.min(cx - core_r * 2.5);
    y0 = y0.min(cy - core_r * 2.5);
    x1 = x1.max(cx + core_r * 2.5);
    y1 = y1.max(cy + core_r * 2.5);
    let pad = 10.0 * u;
    let bx = (x0 - pad).floor().max(0.0) as i64;
    let by = (y0 - pad).floor().max(0.0) as i64;
    let mut g = b.g;
    g.max_r = max_r;
    g.box_ = [bx, by, (w.min((x1 + pad).ceil()) as i64) - bx, (h.min((y1 + pad).ceil()) as i64) - by];
    for l in g.rays.iter().chain(&g.bridges).chain(&g.rings) {
        for k in 0..l.pts.len() - 1 {
            grid.insert(l.pts[k].x, l.pts[k].y, l.pts[k + 1].x, l.pts[k + 1].y);
        }
    }
    g
}
