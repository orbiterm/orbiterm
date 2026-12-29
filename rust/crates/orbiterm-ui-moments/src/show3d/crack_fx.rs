//! The cracks layer, as cracks.js draws it on its 2D canvas (kit canvas, CPU): baked once per hit, then the growth front,
//! and the sealant's retreat per frame. Glints, warm light and the cockpit extras are off in the show, as in the original.

use super::cracks::{self, Geometry, Grid, Line};
use super::flight::{HIT_DEFS, HITS};
use super::math::*;
use orbiterm_gpu::canvas::{Canvas, Cap, Composite, Join, Paint};

const SEAL: [f64; 2] = [11400.0, 13800.0];
const LD: [f64; 2] = [-0.62, -0.78];

fn sstep(x: f64) -> f64 {
    let x = clamp01(x);
    x * x * (3.0 - 2.0 * x)
}

fn col(r: u8, g: u8, b: u8, a: f64) -> Paint {
    Paint::Color([r, g, b], a.clamp(0.0, 1.0) as f32)
}

struct Chunk {
    i0: usize,
    i1: usize,
    m: f64,
    ds: f64,
    w0: f64,
}

struct Stroke {
    pts: Vec<cracks::Pt>,
    n: Vec<[f64; 2]>,
    chunks: Vec<Chunk>,
    cum: Vec<f64>,
    len: f64,
    prim: bool,
    u: f64,
    fw: Vec<f64>,
}

fn normals(pts: &[cracks::Pt]) -> Vec<[f64; 2]> {
    (0..pts.len())
        .map(|i| {
            let a = pts[i.saturating_sub(1)];
            let b = pts[(i + 1).min(pts.len() - 1)];
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let l = dx.hypot(dy);
            let l = if l == 0.0 { 1.0 } else { l };
            [-dy / l, dx / l]
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn ribbon(c: &mut Canvas, pts: &[cracks::Pt], nrm: &[[f64; 2]], i0: usize, i1: usize, off: f64, wmin: f64, wk: f64, paint: Paint, fw: &[f64]) {
    c.set_fill(paint);
    c.begin_path();
    let w = |i: usize| (wmin * fw[i]).max(pts[i].w * wk * fw[i]) * 0.5;
    for i in i0..=i1 {
        let k = w(i);
        let (x, y) = (pts[i].x + nrm[i][0] * (off + k), pts[i].y + nrm[i][1] * (off + k));
        if i == i0 {
            c.move_to(x as f32, y as f32);
        } else {
            c.line_to(x as f32, y as f32);
        }
    }
    for i in (i0..=i1).rev() {
        let k = w(i);
        c.line_to((pts[i].x + nrm[i][0] * (off - k)) as f32, (pts[i].y + nrm[i][1] * (off - k)) as f32);
    }
    c.close_path();
    c.fill();
}

fn make_line(pts: &[cracks::Pt], prim: bool, k: f64, u: f64, rnd: &mut Rng) -> Stroke {
    let n = normals(pts);
    let line_f = if prim { 0.92 + 0.08 * rnd.next() } else { 0.7 + 0.3 * rnd.next() };
    let ph = rnd.next() * TAU;
    let mut cum = vec![0.0];
    for i in 1..pts.len() {
        cum.push(cum[i - 1] + (pts[i].x - pts[i - 1].x).hypot(pts[i].y - pts[i - 1].y));
    }
    let mut chunks = vec![];
    let (mut i0, mut ci) = (0usize, 0usize);
    while i0 + 1 < pts.len() {
        let i1 = (pts.len() - 1).min(i0 + 4);
        let mi = (pts.len() - 1).min(i0 + 2);
        let facing = n[mi][0] * LD[0] + n[mi][1] * LD[1];
        chunks.push(Chunk { i0, i1, m: k * line_f * (0.8 + 0.2 * (ph + ci as f64 * 0.85).sin()), ds: if facing >= 0.0 { -1.0 } else { 1.0 }, w0: (0.5 * u).max(pts[mi].w) });
        i0 += 4;
        ci += 1;
    }
    let len = *cum.last().unwrap();
    let fw = cum.iter().map(|d| clamp(0.2 + d / (14.0 * u), 0.2, 1.0).min(clamp(0.3 + (len - d) / (10.0 * u), 0.3, 1.0))).collect();
    Stroke { pts: pts.to_vec(), n, chunks, cum, len, prim, u, fw }
}

fn draw_line(c: &mut Canvas, l: &Stroke, frac: f64) {
    let u = l.u;
    let (mut p, mut n, mut fw);
    let (pts, nrm, fws): (&[cracks::Pt], &[[f64; 2]], &[f64]);
    if frac < 1.0 {
        let target = frac * l.len;
        if target <= 0.5 {
            return;
        }
        let mut k = 1;
        while k < l.cum.len() - 1 && l.cum[k] < target {
            k += 1;
        }
        let (a, b) = (l.pts[k - 1], l.pts[k]);
        let d = l.cum[k] - l.cum[k - 1];
        let t = clamp((target - l.cum[k - 1]) / if d == 0.0 { 1.0 } else { d }, 0.0, 1.0);
        p = l.pts[..k].to_vec();
        p.push(cracks::Pt { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, w: mix(a.w, b.w, t) * 0.5 });
        n = l.n[..k].to_vec();
        n.push(l.n[k]);
        fw = l.fw[..k].to_vec();
        fw.push(0.4);
        (pts, nrm, fws) = (&p, &n, &fw);
    } else {
        (pts, nrm, fws) = (&l.pts, &l.n, &l.fw);
    }
    let last = pts.len() - 1;
    for ch in &l.chunks {
        if ch.i0 >= last {
            break;
        }
        let i1 = ch.i1.min(last);
        let (m, ds, w0) = (ch.m, ch.ds, ch.w0);
        if l.prim {
            let wd = (3.4 * u).max(w0 * 0.75);
            ribbon(c, pts, nrm, ch.i0, i1, 0.0, 3.4 * u, 0.75, col(2, 4, 10, (0.82 * m).clamp(0.0, 0.85)), fws);
            ribbon(c, pts, nrm, ch.i0, i1, -ds * (wd * 0.5 + 0.6 * u), 1.4 * u, 0.0, col(228, 235, 248, (0.56 * m).clamp(0.0, 0.58)), fws);
            ribbon(c, pts, nrm, ch.i0, i1, ds * (wd * 0.5 + 0.5 * u), 0.8 * u, 0.0, col(0, 2, 10, (0.16 * m).clamp(0.0, 0.2)), fws);
        } else {
            ribbon(c, pts, nrm, ch.i0, i1, 0.0, 1.7 * u, 0.65, col(3, 5, 12, (0.80 * m).clamp(0.0, 0.85)), fws);
            ribbon(c, pts, nrm, ch.i0, i1, -ds * (w0 * 0.55 + 0.6 * u), 0.7 * u, 0.2, col(226, 233, 246, (0.40 * m).clamp(0.0, 0.48)), fws);
            ribbon(c, pts, nrm, ch.i0, i1, ds * (w0 * 0.45 + 0.5 * u), 0.55 * u, 0.14, col(0, 2, 10, (0.16 * m).clamp(0.0, 0.2)), fws);
        }
    }
}

struct Hit {
    at: f64,
    u: f64,
    cx: f64,
    cy: f64,
    prop: f64,
    max_r: f64,
    ph: [f64; 3],
    ox: f64,
    oy: f64,
    base: Canvas,
    base0: Canvas,
    lines: Vec<Stroke>,
    sched: Option<Vec<(usize, f64, f64)>>,
    pub geo: Geometry,
}

fn bake(geo: &Geometry, u: f64, rnd: &mut Rng) -> (Canvas, Canvas, Vec<Stroke>, f64, f64) {
    let [ox, oy, bw, bh] = geo.box_;
    let mut b = Canvas::new(bw as u32, bh as u32);
    b.translate(-ox as f32, -oy as f32);
    b.set_line_cap(Cap::Round);
    b.set_line_join(Join::Round);
    let (cx, cy, core_r) = (geo.cx, geo.cy, geo.core_r);
    for c in &geo.cells {
        let (mx, my) = ((c.p[0].x + c.p[2].x) / 2.0 - cx, (c.p[0].y + c.p[2].y) / 2.0 - cy);
        let l = mx.hypot(my);
        let l = if l == 0.0 { 1.0 } else { l };
        let face = (mx / l) * LD[0] + (my / l) * LD[1] + (c.tone - 0.5) * 1.3;
        b.set_fill(if face > 0.0 { col(235, 240, 250, c.a * 0.45) } else { col(0, 0, 10, c.a * 0.2) });
        b.begin_path();
        b.move_to(c.p[0].x as f32, c.p[0].y as f32);
        for p in &c.p[1..4] {
            b.line_to(p.x as f32, p.y as f32);
        }
        b.close_path();
        b.fill();
    }
    let cph = [rnd.next() * TAU, rnd.next() * TAU, rnd.next() * TAU, rnd.next() * TAU];
    for k in 0..9 {
        let ang = rnd.next() * TAU;
        let off = core_r * if k > 0 { 0.95 * rnd.next().sqrt() } else { 0.0 };
        let (x, y) = (cx + ang.cos() * off, cy + ang.sin() * off);
        let r = core_r * if k > 0 { 0.8 + 0.7 * rnd.next() } else { 1.5 } * (0.7 + 0.6 * rnd.next());
        let (a0, a1) = if k > 0 { (0.028, 0.02) } else { (0.035, 0.025) };
        b.set_fill(Paint::Radial {
            c0: (x as f32, y as f32),
            r0: 0.0,
            c1: (x as f32, y as f32),
            r1: r as f32,
            stops: vec![(0.0, [206, 213, 226], a0), (0.55, [206, 213, 226], a1), (1.0, [206, 213, 226], 0.0)],
        });
        b.begin_path();
        b.arc(x as f32, y as f32, r as f32, 0.0, TAU as f32, false);
        b.fill();
    }
    b.set_fill(Paint::Radial {
        c0: (cx as f32, cy as f32),
        r0: 0.0,
        c1: (cx as f32, cy as f32),
        r1: (core_r * 0.7) as f32,
        stops: vec![(0.0, [6, 8, 14], 0.30), (1.0, [6, 8, 14], 0.0)],
    });
    b.begin_path();
    b.arc(cx as f32, cy as f32, (core_r * 0.7) as f32, 0.0, TAU as f32, false);
    b.fill();
    b.set_line_cap(Cap::Butt);
    b.set_line_width((0.6f64).max(0.7 * u) as f32);
    for _ in 0..170 {
        let a = rnd.next() * TAU;
        let r = core_r * 1.5 * rnd.next().sqrt() * (1.0 + 0.1 * (3.0 * a + cph[1]).sin());
        let (x, y) = (cx + a.cos() * r, cy + a.sin() * r);
        let o = rnd.next() * TAU;
        let l = u * (3.0 + rnd.next() * 8.0);
        b.set_stroke(if rnd.next() < 0.5 { col(236, 240, 248, 0.075) } else { col(8, 12, 22, 0.085) });
        b.begin_path();
        b.move_to(x as f32, y as f32);
        b.line_to((x + o.cos() * l) as f32, (y + o.sin() * l) as f32);
        b.stroke();
    }
    b.set_line_cap(Cap::Round);
    let mut base0 = Canvas::new(bw as u32, bh as u32);
    base0.draw_canvas(&b, 0.0, 0.0, bw as f32, bh as f32, 0.0, 0.0, bw as f32, bh as f32);
    let mut lines = vec![];
    let mut add = |arr: &[Line], prim: bool, k: f64, rnd: &mut Rng| {
        for r in arr {
            lines.push(make_line(&r.pts, prim && r.depth <= 1, k, u, rnd));
        }
    };
    add(&geo.micro, false, 0.5, rnd);
    add(&geo.rings, false, 0.8, rnd);
    add(&geo.bridges, false, 0.75, rnd);
    let mut rays: Vec<&Line> = geo.rays.iter().collect();
    rays.sort_by(|a, c| a.w0.partial_cmp(&c.w0).unwrap());
    for r in rays {
        lines.push(make_line(&r.pts, r.depth <= 1, if r.depth == 0 { 1.0 } else { 0.8 }, u, rnd));
    }
    for l in &lines {
        draw_line(&mut b, l, 1.0);
    }
    (b, base0, lines, ox as f64, oy as f64)
}

struct St {
    age: f64,
    grow: f64,
    heal: f64,
}

/// The cracks layer for the whole show.
pub struct CrackFx {
    pub w: u32,
    pub h: u32,
    hits: Vec<Hit>,
    pub out: Canvas,
    /// The canvas is empty.
    clear: bool,
}

impl CrackFx {
    pub fn new(w: u32, h: u32) -> CrackFx {
        let (wf, hf) = (w as f64, h as f64);
        let u = wf / 1920.0;
        let mut grid = Grid::default();
        let mut hits = vec![];
        for (i, &(x, y, s)) in HIT_DEFS.iter().enumerate() {
            let seed = ((i as u32).wrapping_mul(7919))
                .wrapping_add(((x * 1000.0).round() as u32).wrapping_mul(131))
                .wrapping_add(((y * 1000.0).round() as u32).wrapping_mul(17))
                .wrapping_add(((s * 100.0).round() as u32).wrapping_mul(3))
                .wrapping_add(4242);
            let (cx, cy) = (x * wf, y * hf);
            let geo = cracks::build(Rng::new(seed), cx, cy, wf, hf, u, s, &mut grid);
            let (base, base0, lines, ox, oy) = bake(&geo, u, &mut Rng::new(seed ^ 0x9e3779b9));
            let mut rr = Rng::new(seed ^ 0x51ed270b);
            let ph = [rr.next() * TAU, rr.next() * TAU, rr.next() * TAU];
            hits.push(Hit { at: HITS[i], u, cx, cy, prop: 36.0 + 14.0 * s, max_r: geo.max_r, ph, ox, oy, base, base0, lines, sched: None, geo });
        }
        CrackFx { w, h, hits, out: Canvas::new(w, h), clear: true }
    }

    /// What the card draws of each hit at `t` (see layers.wgsl): its box, centre, the reach of the soft disc (negative: all of it) and
    /// opacity, and the phases of its edge. `sealing`: the sealant's retreat is already on the canvas, so the card lets go.
    pub fn overlay(&self, t: f64, sealing: bool) -> [[f32; 12]; 3] {
        let mut out = [[0f32; 12]; 3];
        for (i, h) in self.hits.iter().enumerate() {
            let s = state(h, t);
            let on = s.age >= 8.0 && (s.heal == 0.0 || !sealing);
            if !on {
                continue;
            }
            let reach = if s.grow < 1.0 { h.max_r * 1.2 * s.grow } else { -1.0 };
            out[i] = [
                h.ox as f32, h.oy as f32, h.base.width as f32, h.base.height as f32,
                h.cx as f32, h.cy as f32, reach as f32, 1.0,
                h.ph[0] as f32, h.ph[1] as f32, h.ph[2] as f32, h.u as f32,
            ];
        }
        out
    }

    /// Each hit's finished crack picture (straight alpha RGBA8), for the card.
    pub fn pictures(&self) -> Vec<(u32, u32, Vec<u8>)> {
        self.hits.iter().map(|h| (h.base.width, h.base.height, h.base.rgba())).collect()
    }

    pub fn geometry(&self, i: usize) -> &Geometry {
        &self.hits[i].geo
    }

    /// Draws the sealant's retreat at `t`: the growing and the grown cracks are the card's (`overlay`). True when the canvas changed.
    pub fn render(&mut self, t: f64) -> bool {
        let on = |s: &St| s.heal > 0.0 && s.heal < 1.0;
        if self.clear && !self.hits.iter().any(|h| on(&state(h, t))) {
            return false;
        }
        self.out.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        self.out.set_global_alpha(1.0);
        self.out.set_composite(Composite::SourceOver);
        self.out.clear_rect(0.0, 0.0, self.w as f32, self.h as f32);
        self.clear = true;
        for h in &mut self.hits {
            let s = state(h, t);
            if on(&s) {
                retreat(&mut self.out, h, s.heal);
                self.clear = false;
            }
        }
        true
    }
}

fn state(h: &Hit, t: f64) -> St {
    let age = t - h.at;
    let grow = 1.0 - (1.0 - clamp01(age / h.prop)).powf(2.2);
    St { age, grow, heal: clamp01((t - SEAL[0]) / (SEAL[1] - SEAL[0])) }
}

fn retreat(out: &mut Canvas, hh: &mut Hit, hf: f64) {
    if hh.sched.is_none() {
        let mut idx: Vec<usize> = (0..hh.lines.len()).collect();
        idx.sort_by(|&a, &b| hh.lines[a].len.partial_cmp(&hh.lines[b].len).unwrap());
        let n = idx.len();
        hh.sched = Some(
            idx.iter()
                .enumerate()
                .map(|(k, &li)| {
                    let late = k + 9 >= n;
                    let st = if late { 0.46 + 0.12 * ((k + 9 - n) as f64 / 8.0) } else { 0.02 + 0.44 * (k as f64 / (n.saturating_sub(9).max(1)) as f64) };
                    (li, st, if late { 0.12 } else { 0.1 })
                })
                .collect(),
        );
    }
    let (bw, bh) = (hh.base0.width as f32, hh.base0.height as f32);
    out.set_global_alpha((1.0 - sstep((hf - 0.3) / 0.55)) as f32);
    out.draw_canvas(&hh.base0, 0.0, 0.0, bw, bh, hh.ox as f32, hh.oy as f32, bw, bh);
    for &(li, st, du) in hh.sched.as_ref().unwrap() {
        let p = clamp01((hf - st) / du);
        if p >= 1.0 {
            continue;
        }
        out.set_global_alpha((1.0 - sstep((p - 0.8) / 0.2)) as f32);
        draw_line(out, &hh.lines[li], 1.0 - 0.65 * p);
    }
    out.set_global_alpha(1.0);
}

/// The cracks' last act, the sealant's retreat, takes a long while to draw and changes every frame, and it is slow enough for a few
/// frames' delay not to show: so it is drawn on a thread of its own, the newest finished picture taken by whoever draws the show.
pub struct Tail {
    shared: std::sync::Arc<(std::sync::Mutex<Slot>, std::sync::Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default)]
struct Slot {
    want: Option<f64>,
    done: Option<Vec<u8>>,
    quit: bool,
}

impl Tail {
    pub fn start(fx: std::sync::Arc<std::sync::Mutex<CrackFx>>) -> Tail {
        let shared = std::sync::Arc::new((std::sync::Mutex::new(Slot::default()), std::sync::Condvar::new()));
        let theirs = shared.clone();
        let thread = std::thread::Builder::new()
            .name("cracks".into())
            .spawn(move || {
                let (lock, cv) = &*theirs;
                loop {
                    let t = {
                        let mut s = lock.lock().unwrap();
                        while s.want.is_none() && !s.quit {
                            s = cv.wait(s).unwrap();
                        }
                        if s.quit {
                            return;
                        }
                        s.want.take().unwrap()
                    };
                    let rgba = {
                        let mut fx = fx.lock().unwrap();
                        fx.render(t).then(|| fx.out.rgba())
                    };
                    if let Some(r) = rgba {
                        lock.lock().unwrap().done = Some(r);
                    }
                }
            })
            .ok();
        Tail { shared, thread }
    }

    /// Asks for the picture at `t` (the one before it, if not started yet, is dropped).
    pub fn want(&self, t: f64) {
        let (lock, cv) = &*self.shared;
        lock.lock().unwrap().want = Some(t);
        cv.notify_one();
    }

    /// The newest finished picture, once.
    pub fn take(&self) -> Option<Vec<u8>> {
        self.shared.0.lock().unwrap().done.take()
    }
}

impl Drop for Tail {
    fn drop(&mut self) {
        let (lock, cv) = &*self.shared;
        lock.lock().unwrap().quit = true;
        cv.notify_one();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
