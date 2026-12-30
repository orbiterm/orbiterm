//! The cockpit frame's motion and layout: deploy, retract, the alert light, and the rounded opening it is swept along.

use super::math::*;

pub const START: f64 = -1600.0;
const DEPLOYED: f64 = -900.0;
pub const ALERT_END: f64 = 0.0;
const HIT_ALERT: [f64; 2] = [6320.0, 8320.0];
pub const RETRACT: [f64; 2] = [13600.0, 14500.0];
const HITS: [f64; 3] = [5980.0, 6150.0, 6320.0];
const T_LAND: f64 = -1030.0;

/// Where the frame is on its travel: k 1 = stowed outside the edges .. 0 = seated (negative = past the stops),
/// jy the vertical jolt (world), jp the pitch jolt.
#[derive(Clone, Copy, Debug)]
pub struct Travel {
    pub k: f64,
    pub jy: f64,
    pub jp: f64,
}

pub fn deploy(t: f64) -> Travel {
    if t <= START {
        return Travel { k: 1.0, jy: 0.0, jp: 0.0 };
    }
    if t < T_LAND {
        let u = (t - START) / (T_LAND - START);
        return Travel { k: 1.0 - u * u * (2.2 - 1.2 * u), jy: 0.0, jp: 0.0 };
    }
    let tau = t - T_LAND;
    let over = 0.08 * (std::f64::consts::PI * tau / 75.0).sin() * (-tau / 40.0).exp();
    let jy = 0.0032 * (TAU * tau / 95.0).sin() * (-tau / 60.0).exp();
    let jp = 0.0022 * (TAU * tau / 110.0 + 0.6).sin() * (-tau / 70.0).exp();
    Travel { k: -over * 0.5, jy, jp }
}

pub fn retract(t: f64) -> f64 {
    let (t0, t1) = (RETRACT[0], RETRACT[1]);
    let unlatch = 0.02 * (std::f64::consts::PI * clamp01((t - t0) / 160.0)).sin();
    let u = clamp01((t - t0 - 110.0) / (t1 - t0 - 110.0));
    let e = u * u * u * (2.4 - 1.4 * u);
    -unlatch * (1.0 - u) + 1.15 * e
}

/// The red cabin light, 0..1.
pub fn alert_env(t: f64) -> f64 {
    let pulse = |t0: f64| 0.5 - 0.5 * (TAU * 1.5 * (t - t0) / 1000.0).cos();
    let mut a: f64 = 0.0;
    if t >= DEPLOYED && t < ALERT_END + 150.0 {
        a = (0.04 + 0.96 * pulse(DEPLOYED - 333.0)) * (1.0 - smooth(ALERT_END - 120.0, ALERT_END + 150.0, t)) * smooth(DEPLOYED, DEPLOYED + 120.0, t);
    }
    if t >= HIT_ALERT[0] && t < HIT_ALERT[1] {
        a = a.max(0.85 * (1.0 - smooth(HIT_ALERT[0], HIT_ALERT[1], t)) * (0.06 + 0.94 * pulse(HIT_ALERT[0] - 333.0)));
    }
    for th in HITS {
        if t >= th {
            a = a.max(0.55 * (-(t - th) / 140.0).exp());
        }
    }
    a
}

/// How bright the impact flashes make the window light (0..1.5).
pub fn hit_flash(t: f64) -> f64 {
    let mut f = 0.0;
    for th in HITS {
        if t >= th {
            f += (-(t - th) / 110.0).exp() * if th == 6320.0 { 1.6 } else { 1.0 };
        }
    }
    clamp(f, 0.0, 1.5)
}

/// Opacity of the frame's picture: a safety net at both ends.
pub fn visibility(t: f64) -> f64 {
    smooth(START, START + 120.0, t) * (1.0 - smooth(RETRACT[1] - 120.0, RETRACT[1] - 20.0, t))
}

/// Opening layout, as fractions of the screen.
pub const SIDE: f64 = 0.054;
pub const TOP: f64 = 0.072;
pub const BOTTOM: f64 = 0.088;
pub const RADIUS: f64 = 0.11;
pub const ZG: f64 = 1.0;

/// One point of the rounded opening: position and outward normal.
#[derive(Clone, Copy, Debug)]
pub struct PathPt {
    pub x: f64,
    pub y: f64,
    pub nx: f64,
    pub ny: f64,
}

/// A rounded rectangle, counter-clockwise.
pub fn rounded_path(x: f64, yt: f64, yb: f64, rf: f64) -> Vec<PathPt> {
    let (arc_seg, step) = (32usize, 0.035);
    let v = [[x, -yb], [x, yt], [-x, yt], [-x, -yb]];
    let n = 4;
    struct Arc {
        a: [f64; 2],
        b: [f64; 2],
        cx: f64,
        cy: f64,
        turn: f64,
        d2: [f64; 2],
    }
    let arcs: Vec<Arc> = (0..n)
        .map(|i| {
            let (p, q, c) = (v[(i + n - 1) % n], v[(i + 1) % n], v[i]);
            let (mut d1x, mut d1y) = (c[0] - p[0], c[1] - p[1]);
            let l1 = d1x.hypot(d1y);
            d1x /= l1;
            d1y /= l1;
            let (mut d2x, mut d2y) = (q[0] - c[0], q[1] - c[1]);
            let l2 = d2x.hypot(d2y);
            d2x /= l2;
            d2y /= l2;
            let turn = clamp(d1x * d2x + d1y * d2y, -1.0, 1.0).acos();
            let tl = rf * (turn / 2.0).tan();
            let a = [c[0] - d1x * tl, c[1] - d1y * tl];
            let b = [c[0] + d2x * tl, c[1] + d2y * tl];
            Arc { a, b, cx: a[0] - d1y * rf, cy: a[1] + d1x * rf, turn, d2: [d2x, d2y] }
        })
        .collect();
    let mut pts = Vec::new();
    for i in 0..n {
        let a = &arcs[i];
        let a0 = (a.a[1] - a.cy).atan2(a.a[0] - a.cx);
        for k in 0..=arc_seg {
            let ang = a0 + a.turn * k as f64 / arc_seg as f64;
            pts.push(PathPt { x: a.cx + rf * ang.cos(), y: a.cy + rf * ang.sin(), nx: ang.cos(), ny: ang.sin() });
        }
        let b = &arcs[(i + 1) % n];
        let (sx, sy, ex, ey) = (a.b[0], a.b[1], b.a[0], b.a[1]);
        let m = (((ex - sx).hypot(ey - sy) / step).ceil() as usize).max(1);
        for k in 1..m {
            let u = k as f64 / m as f64;
            pts.push(PathPt { x: sx + (ex - sx) * u, y: sy + (ey - sy) * u, nx: a.d2[1], ny: -a.d2[0] });
        }
    }
    pts
}

/// Per-axis scale at which the whole opening is outside the screen, plus a margin (NDC units).
pub fn stow_scales(ax: f64, ay_t: f64, ay_b: f64, rx: f64, ry: f64, mx: f64, my: f64) -> (f64, f64) {
    let clear = |sx: f64, sy: f64| -> bool {
        for ay in [ay_t, ay_b] {
            let (px, py) = (1.0 + mx, 1.0 + my);
            let (cx, cy, rrx, rry) = (sx * (ax - rx), sy * (ay - ry), sx * rx, sy * ry);
            if sx * ax < px || sy * ay < py {
                return false;
            }
            if px > cx && py > cy && ((px - cx) / rrx).powi(2) + ((py - cy) / rry).powi(2) > 1.0 {
                return false;
            }
        }
        true
    };
    let (bx, by) = (1.0 / ax, 1.0 / ay_t.min(ay_b));
    let (mut lo, mut hi) = (1.0, 3.0);
    for _ in 0..40 {
        let f = (lo + hi) / 2.0;
        if clear(bx * f, by * f) {
            hi = f;
        } else {
            lo = f;
        }
    }
    (bx * hi, by * hi)
}

/// What the frame needs for a window of this size: half extents at the glass lip, the opening's path and its stow scale.
pub struct Layout {
    pub hw: f64,
    pub hh: f64,
    pub path: Vec<PathPt>,
    pub stow: (f64, f64),
}

pub fn layout(fov_deg: f64, w: f64, h: f64) -> Layout {
    let aspect = (w / h.max(1.0)).max(0.5);
    let hh = (fov_deg * std::f64::consts::PI / 360.0).tan();
    let hw = hh * aspect;
    let x = (1.0 - 2.0 * SIDE) * hw * ZG;
    let yt = (1.0 - 2.0 * TOP) * hh * ZG;
    let yb = (1.0 - 2.0 * BOTTOM) * hh * ZG;
    let r = RADIUS * 2.0 * hh * ZG;
    let path = rounded_path(x, yt, yb, r);
    let stow = stow_scales(x / (hw * ZG), yt / (hh * ZG), yb / (hh * ZG), r / (hw * ZG), r / (hh * ZG), 10.0 / (w / 2.0), 10.0 / (h / 2.0));
    Layout { hw, hh, path, stow }
}

// ---- the swept mesh

const TAPER: f64 = 30.0 * std::f64::consts::PI / 180.0;
const LIP_R: f64 = 0.016;

/// A material record of the profile (colour is linear).
#[derive(Clone, Copy, Debug)]
pub struct Mat {
    pub col: [f32; 3],
    pub rough: f32,
    pub metal: f32,
    pub env: f32,
    pub key: f32,
}

/// `new THREE.Color(hex).convertSRGBToLinear()`: three makes the hex linear itself, so the original's frame is made linear twice.
/// Its light levels were chosen for that darker metal.
fn lin(hex: u32) -> [f32; 3] {
    let f = |c: f64| if c < 0.04045 { c * 0.0773993808049536 } else { ((c + 0.055) * 0.9478672985781991).powf(2.4) };
    let f = |v: u32| f(f(v as f64 / 255.0)) as f32;
    [f(hex >> 16 & 255), f(hex >> 8 & 255), f(hex & 255)]
}

/// One row of the cross-section: offset outward `o`, height toward the eye `d`, normal (`no`, `nd`), its material and occlusion.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub o: f64,
    pub d: f64,
    pub no: f64,
    pub nd: f64,
    pub m: Mat,
    pub ao: f64,
}

pub struct Profile {
    pub segs: Vec<Vec<Row>>,
    pub d: f64,
}

pub fn build_profile(d: f64) -> Profile {
    let mat = |hex, rough, metal, env, key| Mat { col: lin(hex), rough, metal, env, key };
    let gasket = (mat(0x0a0b0d, 0.74, 0.0, 0.5, 0.0), 0.5);
    let bead = (mat(0x1c2027, 0.35, 0.9, 0.55, 1.0), 1.0);
    let wall = (mat(0x16191e, 0.4, 0.85, 0.9, 0.0), 1.0);
    let lip = (mat(0x16191e, 0.38, 0.85, 1.0, 0.0), 1.0);
    let face = (mat(0x16191e, 0.35, 0.85, 1.0, 0.0), 1.0);
    let groove = (mat(0x16191e, 0.5, 0.85, 0.6, 0.0), 0.55);
    let inlay = (mat(0x7a3a14, 0.72, 0.1, 0.5, -1.0), 0.6);
    let plate = (mat(0x16191e, 0.4, 0.85, 1.0, 0.0), 1.0);
    let mut segs: Vec<Vec<Row>> = Vec::new();
    let line = |segs: &mut Vec<Vec<Row>>, o0: f64, d0: f64, o1: f64, d1: f64, n: usize, m: (Mat, f64), ao0: Option<f64>, ao1: Option<f64>| {
        let (dx, dy) = (o1 - o0, d1 - d0);
        let l = dx.hypot(dy);
        let (no, nd) = (-dy / l, dx / l);
        let (a0, a1) = (ao0.unwrap_or(m.1), ao1.unwrap_or(m.1));
        segs.push((0..=n).map(|k| {
            let u = k as f64 / n as f64;
            Row { o: o0 + dx * u, d: d0 + dy * u, no, nd, m: m.0, ao: a0 + (a1 - a0) * u }
        }).collect());
    };
    let arc = |segs: &mut Vec<Vec<Row>>, oc: f64, dc: f64, r: f64, a0: f64, a1: f64, n: usize, m: (Mat, f64), ao: &dyn Fn(f64) -> f64| {
        segs.push((0..=n).map(|k| {
            let u = k as f64 / n as f64;
            let a = a0 + (a1 - a0) * u;
            Row { o: oc + r * a.cos(), d: dc + r * a.sin(), no: a.cos(), nd: a.sin(), m: m.0, ao: ao(u) }
        }).collect());
    };
    let deg = std::f64::consts::PI / 180.0;
    let (rb, gw) = (0.0024, 0.0016);
    let (ob, db) = (gw + 0.94 * rb, 0.5 * rb);
    line(&mut segs, 0.0, 0.0, ob + rb * (200.0 * deg).cos(), db + rb * (200.0 * deg).sin(), 1, gasket, None, None);
    arc(&mut segs, ob, db, rb, 200.0 * deg, 60.0 * deg, 14, bead, &|u| 0.75 + 0.25 * (std::f64::consts::PI * (u * 1.4).min(1.0)).sin() - 0.25 * smooth(0.75, 1.0, u));
    let (w0o, w0d) = (ob + 0.5 * rb, db + 0.866 * rb);
    let w1d = d - LIP_R * 0.5;
    let w1o = w0o + (w1d - w0d) * TAPER.tan();
    let oc = w1o + LIP_R * (30.0 * deg).cos();
    line(&mut segs, w0o, w0d, w1o, w1d, 8, wall, Some(0.5), Some(1.0));
    arc(&mut segs, oc, d - LIP_R, LIP_R, 150.0 * deg, 90.0 * deg, 8, lip, &|_| 1.0);
    let bz = oc + 0.0065;
    let (g1, gi, g2) = (0.0011, 0.0012, 0.0008);
    line(&mut segs, oc, d, bz, d, 2, face, None, None);
    line(&mut segs, bz, d, bz + g1, d - g1, 1, groove, Some(0.7), Some(0.35));
    line(&mut segs, bz + g1, d - g1, bz + g1 + gi, d - g1, 1, inlay, None, None);
    line(&mut segs, bz + g1 + gi, d - g1, bz + g1 + gi + g2, d - g1 + g2, 1, groove, Some(0.35), Some(0.7));
    let (op, dp) = (bz + g1 + gi + g2, d - g1 + g2);
    let plate_rows = [0.0, 0.006, 0.014, 0.025, 0.04, 0.06, 0.09, 0.13, 0.19, 0.27, 0.38, 0.5]
        .iter()
        .map(|&k: &f64| {
            let (o, dd, sl) = (op + k, dp + 0.5 * k * k, k);
            let l = sl.hypot(1.0);
            Row { o, d: dd, no: -sl / l, nd: 1.0 / l, m: plate.0, ao: if k < 0.004 { 0.85 } else { 1.0 } }
        })
        .collect();
    segs.push(plate_rows);
    Profile { segs, d }
}

/// The frame's vertices and triangles. Every vertex: position, normal, colour, path normal, (rough, metal, ao, env), (height, key, o + d).
#[derive(Default)]
pub struct Mesh {
    pub position: Vec<f32>,
    pub normal: Vec<f32>,
    pub color: Vec<f32>,
    pub pn: Vec<f32>,
    pub mat: Vec<f32>,
    pub h: Vec<f32>,
    pub index: Vec<u32>,
}

pub fn build_mesh(l: &Layout) -> Mesh {
    let d = 0.10 * l.hh;
    let prof = build_profile(d);
    let path = &l.path;
    let rows: Vec<&Row> = prof.segs.iter().flatten().collect();
    let (p, q) = (path.len(), rows.len());
    let mut m = Mesh::default();
    for pt in path {
        for r in &rows {
            m.position.extend([(pt.x + r.o * pt.nx) as f32, (pt.y + r.o * pt.ny) as f32, r.d as f32]);
            m.normal.extend([(r.no * pt.nx) as f32, (r.no * pt.ny) as f32, r.nd as f32]);
            m.color.extend(r.m.col);
            m.pn.extend([pt.nx as f32, pt.ny as f32]);
            m.mat.extend([r.m.rough, r.m.metal, r.ao as f32, r.m.env]);
            m.h.extend([clamp(r.d / d, 0.0, 1.5) as f32, r.m.key, (r.o + r.d) as f32]);
        }
    }
    let mut j0 = 0;
    for s in &prof.segs {
        for j in j0..j0 + s.len() - 1 {
            for i in 0..p {
                let i1 = (i + 1) % p;
                let (a, b, c, dd) = ((i * q + j) as u32, (i * q + j + 1) as u32, (i1 * q + j) as u32, (i1 * q + j + 1) as u32);
                m.index.extend([a, b, c, b, dd, c]);
            }
        }
        j0 += s.len();
    }
    m
}
