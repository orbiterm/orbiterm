//! The glass layer's data: each hit's crack distance field (exact nearest-crack distances instead of a jump flood), and the
//! vapour wisps' paths, advected through a converging curl-noise flow, as glass.js works them out.

use super::cracks::{Geometry, Line};
use super::math::*;

/// What the glass needs to know of one hit.
#[derive(Clone, Debug)]
pub struct HitInfo {
    pub at: f64,
    pub prop: f64,
    pub strength: f64,
    /// Reach, in screen heights.
    pub max_r: f64,
    /// The core, in screen heights (x = pixels / height).
    pub core: [f64; 2],
}

pub fn hit_info(at: f64, strength: f64, geo: &Geometry, height: f64) -> HitInfo {
    HitInfo { at, prop: 36.0 + 14.0 * strength, strength, max_r: geo.max_r / height, core: [geo.cx / height, geo.cy / height] }
}

/// One hit's field, FW x FH texels of (distance in screen heights, layer + 1, radius 0..1, weight); 9.0 where no crack is.
pub struct Field {
    pub w: usize,
    pub h: usize,
    pub data: Vec<f32>,
}

pub fn field_size(wc: f64, hc: f64) -> (usize, usize) {
    let fw = wc.max(256.0).min(2048.0);
    (fw as usize, (fw * hc / wc).round() as usize)
}

/// Nearest seed of every pixel: for each pixel, the index of the seed pixel (or u32::MAX when there is none).
fn nearest(w: usize, h: usize, seed: &[bool]) -> Vec<u32> {
    const INF: f64 = 1e30;
    // along each column: the nearest seed of the column
    let mut col_near = vec![u32::MAX; w * h];
    let mut col_d = vec![INF; w * h];
    for x in 0..w {
        let mut last: Option<usize> = None;
        let mut best = vec![(INF, u32::MAX); h];
        for y in 0..h {
            if seed[y * w + x] {
                last = Some(y);
            }
            if let Some(l) = last {
                best[y] = (((y - l) * (y - l)) as f64, l as u32);
            }
        }
        last = None;
        for y in (0..h).rev() {
            if seed[y * w + x] {
                last = Some(y);
            }
            if let Some(l) = last {
                let d = ((l - y) * (l - y)) as f64;
                if d < best[y].0 {
                    best[y] = (d, l as u32);
                }
            }
        }
        for y in 0..h {
            col_d[y * w + x] = best[y].0;
            col_near[y * w + x] = best[y].1;
        }
    }
    // along each row: the lower envelope of the parabolas of the columns' distances
    let mut out = vec![u32::MAX; w * h];
    let mut v = vec![0usize; w];
    let mut z = vec![0f64; w + 1];
    for y in 0..h {
        let f = |q: usize| col_d[y * w + q];
        let mut k = 0usize;
        let mut have = false;
        for q in 0..w {
            if f(q) >= INF {
                continue;
            }
            if !have {
                v[0] = q;
                z[0] = -INF;
                z[1] = INF;
                k = 0;
                have = true;
                continue;
            }
            loop {
                let p = v[k];
                let s = ((f(q) + (q * q) as f64) - (f(p) + (p * p) as f64)) / (2.0 * q as f64 - 2.0 * p as f64);
                if s <= z[k] {
                    if k == 0 {
                        v[0] = q;
                        z[0] = -INF;
                        z[1] = INF;
                        break;
                    }
                    k -= 1;
                } else {
                    k += 1;
                    v[k] = q;
                    z[k] = s;
                    z[k + 1] = INF;
                    break;
                }
            }
        }
        if !have {
            continue;
        }
        let mut k = 0usize;
        for x in 0..w {
            while z[k + 1] < x as f64 {
                k += 1;
            }
            let q = v[k];
            out[y * w + x] = (col_near[y * w + q] as usize * w + q) as u32;
        }
    }
    out
}

/// The field of one hit (`layer` is its index among the hits, `u` the crack scale).
pub fn build_field(geo: &Geometry, layer: usize, wc: f64, hc: f64, u: f64) -> Field {
    let (fw, fh) = field_size(wc, hc);
    let (sx, sy) = (fw as f64 / wc, fh as f64 / hc);
    let mut seed = vec![false; fw * fh];
    let mut attr = vec![[0f32; 2]; fw * fh]; // radius, weight
    let lines: Vec<&Line> = geo.rays.iter().filter(|r| r.depth <= 2).chain(geo.bridges.iter()).collect();
    for r in lines {
        for k in 1..r.pts.len() {
            let (a, b) = (r.pts[k - 1], r.pts[k]);
            let len = (b.x - a.x).hypot(b.y - a.y) * sx;
            let n = (len * 2.0).ceil().max(1.0) as usize;
            for s in 0..=n {
                let f = s as f64 / n as f64;
                let (x, y) = (a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f);
                let (ix, iy) = ((x * sx).floor() as i64, (y * sy).floor() as i64);
                if ix < 0 || iy < 0 || ix >= fw as i64 || iy >= fh as i64 {
                    continue;
                }
                let o = iy as usize * fw + ix as usize;
                let r_n = ((x - geo.cx).hypot(y - geo.cy) / geo.max_r).min(1.0);
                let wn = clamp((a.w + (b.w - a.w) * f) / (7.0 * u), 0.0, 1.0);
                seed[o] = true;
                // the original stores these in 8 bit channels (radius in 16 bits, weight in 8)
                attr[o] = [((r_n * 65535.0).round() / 65535.0) as f32, ((wn * 255.0).round() / 255.0) as f32];
            }
        }
    }
    let near = nearest(fw, fh, &seed);
    let mut data = vec![0f32; fw * fh * 4];
    for y in 0..fh {
        for x in 0..fw {
            let o = y * fw + x;
            let s = near[o];
            let d = &mut data[o * 4..o * 4 + 4];
            if s == u32::MAX {
                d[0] = 9.0;
                continue;
            }
            let (sxp, syp) = ((s as usize % fw) as f64 + 0.5, (s as usize / fw) as f64 + 0.5);
            d[0] = ((sxp - (x as f64 + 0.5)).hypot(syp - (y as f64 + 0.5)) / fh as f64) as f32;
            d[1] = (layer + 1) as f32;
            d[2] = attr[s as usize][0];
            d[3] = attr[s as usize][1];
        }
    }
    Field { w: fw, h: fh, data }
}

fn hf(a: f64, b: f64) -> f64 {
    let s = (a * 127.1 + b * 311.7).sin() * 43758.5453;
    s - s.floor()
}

struct Wave {
    kx: f64,
    ky: f64,
    w: f64,
    ph: f64,
    a: f64,
}

fn waves(hi: f64) -> Vec<Wave> {
    (0..4)
        .map(|m| {
            let m = m as f64;
            let th = hf(hi * 11.0 + m, 1.0) * 6.2832;
            let k = 16.0 + 10.0 * hf(hi * 11.0 + m, 2.0);
            Wave { kx: th.cos() * k, ky: th.sin() * k, w: 3.0 + 4.0 * hf(hi * 11.0 + m, 3.0), ph: hf(hi * 11.0 + m, 4.0) * 6.2832, a: 0.13 / k }
        })
        .collect()
}

fn flow(px: f64, py: f64, ta: f64, ws: &[Wave], cx: f64, cy: f64) -> (f64, f64) {
    let (dx, dy) = (cx - px, cy - py);
    let r = dx.hypot(dy);
    let r = if r == 0.0 { 1e-4 } else { r };
    let (ux, uy) = (dx / r, dy / r);
    let q = 1.0 - (r / 0.23).min(1.0);
    let (s_in, s_t) = (0.30 + 0.5 * q, 0.10 + 0.22 * q);
    let (mut vx, mut vy) = (ux * s_in - uy * s_t, uy * s_in + ux * s_t);
    for m in ws {
        let c = (m.kx * px + m.ky * py + m.w * ta + m.ph).cos() * m.a;
        vx += c * m.ky;
        vy -= c * m.kx;
    }
    (vx, vy)
}

/// The wisps' paths at time t: 9 x 40 texels of (x, y, alpha, width), 10 rows per hit.
pub fn wisps(t: f64, hits: &[HitInfo]) -> Vec<f32> {
    let mut wbuf = vec![0f32; 9 * 40 * 4];
    let dt = 0.02;
    for (hi, h) in hits.iter().enumerate().take(4) {
        let ws = waves(hi as f64);
        let (cx, cy) = (h.core[0], h.core[1]);
        let tn = (t - h.at) / 1000.0;
        let dens = (1.0 - 0.65 * smooth(0.6, 1.5, tn)) * (1.0 - smooth(5.5, 8.5, tn + h.at / 1000.0));
        for k in 0..10 {
            let base = hi as f64 * 100.0 + k as f64 * 7.0;
            let p = 0.45 + 0.35 * hf(base, 1.0);
            let off = -0.30 * hf(base, 2.0);
            let tt = tn - off;
            if tn < 0.03 {
                continue;
            }
            let n = (tt / p).floor();
            let age = tt - n * p;
            let life = 0.55 + 0.4 * hf(base, 4.0);
            if age > life || hf(base + n * 13.7, 3.0) > dens {
                continue;
            }
            let lobe = (hf(base + n, 5.0).powf(1.7) * 3.0).floor();
            let la = hf(hi as f64 * 31.0 + lobe, 6.0) * 6.2832;
            let spread = 0.25 + 0.3 * hf(hi as f64 * 7.0 + lobe, 7.0);
            let th = la + (hf(base + n * 1.7, 8.0) - 0.5) * 2.0 * spread;
            let r0 = 0.07 + 0.10 * hf(base + n, 9.0);
            let (mut px, mut py) = (cx + th.cos() * r0, cy + th.sin() * r0);
            let tb = t / 1000.0 - age;
            let mut hist = vec![px, py];
            let steps = (age / dt).floor() as usize;
            for s in 0..steps {
                let (vx, vy) = flow(px, py, tb + s as f64 * dt, &ws, cx, cy);
                px += vx * dt;
                py += vy * dt;
                hist.push(px);
                hist.push(py);
            }
            let len = hist.len() / 2;
            let rh = (hist[hist.len() - 2] - cx).hypot(hist[hist.len() - 1] - cy);
            let a = (0.17 + 0.05 * hf(base, 5.0)) * smooth(0.03, 0.12, tn) * smooth(0.0, 0.08, age) * smooth(0.0, 0.15, life - age) * smooth(0.018, 0.05, rh);
            if a <= 0.002 {
                continue;
            }
            let row = hi * 10 + k;
            if len < 3 {
                continue;
            }
            let span = ((len - 1) as f64).min(10.0);
            for j in 0..9 {
                let f = (len - 1) as f64 - span * j as f64 / 8.0;
                let i0 = f.floor() as usize;
                let i1 = (len - 1).min(i0 + 1);
                let u = f - i0 as f64;
                let o = (row * 9 + j) * 4;
                wbuf[o] = (hist[i0 * 2] * (1.0 - u) + hist[i1 * 2] * u) as f32;
                wbuf[o + 1] = (hist[i0 * 2 + 1] * (1.0 - u) + hist[i1 * 2 + 1] * u) as f32;
                wbuf[o + 2] = a as f32;
                wbuf[o + 3] = (0.75 + 0.5 * hf(base, 6.0)) as f32;
            }
        }
    }
    wbuf
}
