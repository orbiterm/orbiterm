//! The parts of one hit's cracks, in the order cracks.js draws its numbers for them: rays, bridges, rings, the crater, glints; then
//! long straight runs get a kink.

use super::*;

/// The longest fractures: which of the rays, and the angle each left at.
type Prim = Vec<(usize, f64)>;

impl Builder<'_> {
    /// Everything, and what lies inside the pane is entered into the grid by the caller (`entered`).
    pub(super) fn all(mut self) -> Geometry {
        let prim = self.rays();
        self.bridges(&prim);
        self.rings(&prim);
        self.crater();
        self.glints();
        self.kinks();
        self.g
    }

    /// The fractures from the crater outwards; a strong hit has some that reach the pane's edges.
    fn rays(&mut self) -> Prim {
        let (cx, cy, w, h, u, s, core_r) = (self.cx, self.cy, self.w, self.h, self.u, self.s, self.g.core_r);
        let diag = w.hypot(h);
        let n = round(9.0 + s * 8.0) as usize;
        let reach = if s > 0.8 { 1.0 } else { 0.35 + clamp((s - 0.55) / 0.05, 0.0, 1.0) * 0.15 };
        let base = self.rnd.next() * TAU;
        let sp = TAU / n as f64;
        let base_len = diag * reach;
        let mut prim: Prim = Vec::new();
        for i in 0..n {
            let a = base + i as f64 * sp + (self.rnd.next() - 0.5) * sp * 1.2;
            let tier = self.rnd.next();
            let len = base_len
                * if tier < 0.34 {
                    0.22 + 0.14 * self.rnd.next()
                } else if tier < 0.67 {
                    0.55 + 0.15 * self.rnd.next()
                } else {
                    0.9 + 0.2 * self.rnd.next()
                };
            let r0 = core_r * (0.3 + self.rnd.next() * 0.4);
            let before = self.g.rays.len();
            let w0 = u * (3.6 + self.rnd.next() * 1.8) * (0.65 + 0.45 * s);
            self.walk(cx + a.cos() * r0, cy + a.sin() * r0, a, len, w0, 0, u * 900.0 * (0.5 + s));
            for k in (before..self.g.rays.len()).rev() {
                if self.g.rays[k].depth == 0 {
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
                let a = (tg[1] - cy).atan2(tg[0] - cx) + (self.rnd.next() - 0.5) * 0.12;
                let d = (tg[0] - cx).hypot(tg[1] - cy);
                let r0 = core_r * (0.5 + self.rnd.next() * 0.5);
                self.pass_p = 0.92;
                let w0 = u * (3.2 + self.rnd.next());
                self.walk(cx + a.cos() * r0, cy + a.sin() * r0, a, d * 1.1, w0, 1, u * 1400.0);
                self.pass_p = 0.5;
            }
        }
        let n_stray = round(8.0 + s * 12.0) as usize;
        for _ in 0..n_stray {
            let a = self.rnd.next() * TAU;
            let r0 = core_r * (0.8 + self.rnd.next() * 1.4);
            let th = a + (self.rnd.next() - 0.5) * 0.4;
            let len = u * (70.0 + self.rnd.next() * 260.0) * (0.6 + s);
            let w0 = u * (1.6 + self.rnd.next() * 1.2);
            self.walk(cx + a.cos() * r0, cy + a.sin() * r0, th, len, w0, 1, u * 200.0);
        }
        prim.sort_by(|p, q| p.1.total_cmp(&q.1));
        prim
    }

    /// Bridging cracks between neighbours, and the facets between them.
    fn bridges(&mut self, prim: &Prim) {
        let (s, core_r, diag) = (self.s, self.g.core_r, self.w.hypot(self.h));
        let mut rb = Vec::new();
        let mut rr = core_r * 1.7;
        while rr < diag {
            rb.push(rr);
            rr *= 1.22 + self.rnd.next() * 0.22;
        }
        for i in 0..prim.len() {
            let (ra, rbi) = (prim[i].0, prim[(i + 1) % prim.len()].0);
            let (mut prev_a, mut prev_b): (Option<Pt>, Option<Pt>) = (None, None);
            for (k, &rk) in rb.iter().enumerate() {
                let pa = self.pt_at(ra, rk);
                let jit = 0.9 + self.rnd.next() * 0.2;
                let pb = self.pt_at(rbi, rk * jit);
                if let (Some(pa), Some(pb), Some(qa), Some(qb)) = (pa, pb, prev_a, prev_b) {
                    if self.rnd.next() < 0.5 {
                        let a = 0.012 + self.rnd.next() * 0.035;
                        let tone = self.rnd.next();
                        self.g.cells.push(Cell { p: [qa, pa, pb, qb], a, tone });
                    }
                }
                if let (Some(pa), Some(pb)) = (pa, pb) {
                    if k < 7 && self.rnd.next() < 0.38_f64.max(0.8 * (-(k as f64) / (3.0 + 3.0 * s)).exp()) {
                    self.bridge(pa, pb);
                    }
                }
                prev_a = pa;
                prev_b = pb;
            }
        }
    }

    /// One of them: it bends a little, never towards the crater, and ends at a crack of an earlier hit.
    fn bridge(&mut self, pa: Pt, pb: Pt) {
        let (cx, cy, u) = (self.cx, self.cy, self.u);
            let chord = (pb.x - pa.x).hypot(pb.y - pa.y);
            if chord >= 900.0 * u || chord <= 8.0 * u {
            return;
        }
            let m = 1 + (chord / (140.0 * u)).floor() as usize;
            let mut pts = vec![Pt { x: pa.x, y: pa.y, w: 0.0 }];
            let nx = -(pb.y - pa.y) / chord;
            let ny = (pb.x - pa.x) / chord;
            let wb = (pa.w + pb.w) * 0.42 + 0.6 * u;
            let rlow = (pa.x - cx).hypot(pa.y - cy).min((pb.x - cx).hypot(pb.y - cy));
            for q in 1..=m {
                let f = q as f64 / (m + 1) as f64;
                let off = (self.rnd.next() - 0.5) * chord * 0.05;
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
                let t = self.grid.hit(o.x, o.y, pts[q].x, pts[q].y);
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
                self.g.bridges.push(Line { pts: out, depth: 0, w0: wb });
            }
    }

    /// Short pieces of rings round the crater.
    fn rings(&mut self, prim: &Prim) {
        let (u, core_r) = (self.u, self.g.core_r);
        for fk in [1.5, 2.0, 2.5] {
            let rad = core_r * fk;
            let cap = 0.35 * TAU * rad;
            let mut covered = 0.0;
            let mut i = 0;
            while i < prim.len() && covered < cap {
                let cur = i;
                i += 1;
                if self.rnd.next() < 0.5 {
                    continue;
                }
                let (ra, rbi) = (prim[cur].0, prim[(cur + 1) % prim.len()].0);
                let ja = 1.0 + (self.rnd.next() - 0.5) * 0.3;
                let pa = self.pt_at(ra, rad * ja);
                let jb = 1.0 + (self.rnd.next() - 0.5) * 0.3;
                let pb = self.pt_at(rbi, rad * jb);
                let (Some(pa), Some(pb)) = (pa, pb) else { continue };
                let chord = (pb.x - pa.x).hypot(pb.y - pa.y);
                if chord < 40.0 * u || covered + chord > cap {
                    continue;
                }
                covered += chord;
                self.g.rings.push(Line { pts: vec![Pt { x: pa.x, y: pa.y, w: u * 0.9 }, Pt { x: pb.x, y: pb.y, w: u * 0.9 }], depth: 0, w0: u });
            }
        }
    }

    /// The crushed crater: shards and micro cracks.
    fn crater(&mut self) {
        let (cx, cy, u, s, core_r) = (self.cx, self.cy, self.u, self.s, self.g.core_r);
        let n_shards = round(150.0 + s * 400.0) as usize;
        for _ in 0..n_shards {
            let r = core_r * 1.35 * self.rnd.next().powf(0.75);
            let a = self.rnd.next() * TAU;
            let sz = u * (2.0 + self.rnd.next() * 7.0) * (0.5 + 0.7 * (1.0 - r / (core_r * 1.4)));
            let (x, y) = (cx + a.cos() * r, cy + a.sin() * r);
            let o = self.rnd.next() * TAU;
            let mut p = [[0.0; 2]; 3];
            for (k, pk) in p.iter_mut().enumerate() {
                let aa = o + k as f64 * (TAU / 3.0) + (self.rnd.next() - 0.5);
                let sc = sz * (0.6 + self.rnd.next() * 0.8);
                *pk = [x + aa.cos() * sc, y + aa.sin() * sc];
            }
            let tone = self.rnd.next();
            let a = 0.12 + self.rnd.next() * 0.4;
            self.g.shards.push(Shard { p, tone, a });
        }
        let nm = round(30.0 + s * 50.0) as usize;
        for _ in 0..nm {
            let a = self.rnd.next() * TAU;
            let l = core_r * (0.5 + self.rnd.next() * 1.1);
            let (mut x, mut y, mut th, mut d) = (cx, cy, a, 0.0);
            let mut pts = vec![Pt { x, y, w: u * 0.9 }];
            while d < l {
                let ds = u * (2.0 + self.rnd.next() * 3.0);
                th += (self.rnd.next() - 0.5) * 0.7;
                x += th.cos() * ds;
                y += th.sin() * ds;
                d += ds;
                pts.push(Pt { x, y, w: (0.3 * u).max(u * 0.9 * (1.0 - d / l)) });
            }
            self.g.micro.push(Line { pts, depth: 0, w0: u });
        }
    }

    /// Points of light on the cracks.
    fn glints(&mut self) {
        let (u, s) = (self.u, self.s);
        let n_all = self.g.rays.len() + self.g.bridges.len();
        let n_g = round(16.0 + s * 36.0) as usize;
        for _ in 0..n_g {
            if n_all == 0 {
                break;
            }
            let li = (self.rnd.next() * n_all as f64).floor() as usize;
            let line = if li < self.g.rays.len() { &self.g.rays[li] } else { &self.g.bridges[li - self.g.rays.len()] };
            let pt = line.pts[(self.rnd.next() * line.pts.len() as f64).floor() as usize];
            let x = pt.x + (self.rnd.next() - 0.5) * u * 3.0;
            let y = pt.y + (self.rnd.next() - 0.5) * u * 3.0;
            let size = u * (2.0 + self.rnd.next() * 4.0) * if self.rnd.next() < 0.12 { 2.0 } else { 1.0 };
            let ph = self.rnd.next() * TAU;
            let f = 0.004 + self.rnd.next() * 0.007;
            self.g.glints.push(Glint { x, y, s: size, ph, f });
        }
    }

    /// No ruler-straight runs on any crack.
    fn kinks(&mut self) {
        let u = self.u;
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
                0 => &mut self.g.rays,
                1 => &mut self.g.bridges,
                _ => &mut self.g.rings,
            };
            for l in lines.iter_mut() {
                break_axis(&mut self.rnd, l);
            }
        }
    }
}

/// The box and the reach of the cracks, which are entered into the grid for the next hit.
pub(super) fn entered(mut g: Geometry, w: f64, h: f64, u: f64, grid: &mut Grid) -> Geometry {
    let (cx, cy, core_r) = (g.cx, g.cy, g.core_r);
    let (mut x0, mut y0, mut x1, mut y1) = (1e9f64, 1e9f64, -1e9f64, -1e9f64);
    let mut max_r = 0.0f64;
    for l in g.rays.iter().chain(&g.bridges).chain(&g.rings) {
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
    g.max_r = max_r;
    g.box_ = [bx, by, (w.min((x1 + pad).ceil()) as i64) - bx, (h.min((y1 + pad).ceil()) as i64) - by];
    for l in g.rays.iter().chain(&g.bridges).chain(&g.rings) {
        for k in 0..l.pts.len() - 1 {
            grid.insert(l.pts[k].x, l.pts[k].y, l.pts[k + 1].x, l.pts[k + 1].y);
        }
    }
    g
}
