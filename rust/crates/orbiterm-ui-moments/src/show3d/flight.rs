//! The ship's flight: a baked second-order-dynamics path, its attitude, the closed-form layers on top of it, the
//! departure arc, the camera shake and the RCS puffs. Everything is a pure function of the show's clock.

use super::math::*;
use glam::{DQuat, DVec3};
use std::sync::OnceLock;

pub const L_SHIP: f64 = 6.5;
pub const FOV: f64 = 34.0;
const G_EFF: f64 = 37.0;
const AIM_K: f64 = 14.0 * D2R;
pub const SHOTS: [f64; 3] = [5920.0, 6090.0, 6260.0];
pub const HITS: [f64; 3] = [5980.0, 6150.0, 6320.0];
/// Where each shot lands, normalised screen coordinates (origin top-left), and how hard.
pub const HIT_DEFS: [(f64, f64, f64); 3] = [(0.335, 0.355, 0.55), (0.665, 0.600, 0.6), (0.515, 0.470, 1.0)];
pub const DEP0: f64 = 8500.0;
pub const DEP1: f64 = 11330.0;
const SHOT_DV: [f64; 3] = [18.0, 18.0, 30.0];
const SHOT_OMEGA: [f64; 3] = [2.8, 2.8, 3.3];
const SHOT_ROLL: [f64; 3] = [0.35 * D2R, -0.35 * D2R, 0.0];
const SHOT_BLIP: [f64; 3] = [0.3, 0.3, 0.55];

fn minjerk(x: f64) -> f64 {
    let x = clamp01(x);
    x * x * x * (10.0 - 15.0 * x + 6.0 * x * x)
}

fn bump(a: f64, b: f64, c: f64, t: f64) -> f64 {
    smooth(a, b, t) * (1.0 - smooth(b, c, t))
}

fn spring_h(f: f64, z: f64, tau: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * f;
    let wd = w * (1.0 - z * z).sqrt();
    (-z * w * tau).exp() * (wd * tau).sin() / wd
}

fn noise(t: f64, f1: f64, f2: f64, ph: f64) -> f64 {
    0.6 * (TAU * f1 * t / 1000.0 + ph).sin() + 0.4 * (TAU * f2 * t / 1000.0 + ph * 1.7 + 1.0).sin()
}

/// Vector second-order dynamics, semi-implicit Euler with the stability clamp.
struct Sod<const N: usize> {
    k1: f64,
    k2: f64,
    k3: f64,
    xp: [f64; N],
    y: [f64; N],
    yd: [f64; N],
}

impl<const N: usize> Sod<N> {
    fn new(f: f64, z: f64, r: f64, x0: [f64; N], v0: Option<[f64; N]>) -> Self {
        let pi = std::f64::consts::PI;
        Self { k1: z / (pi * f), k2: 1.0 / ((2.0 * pi * f) * (2.0 * pi * f)), k3: r * z / (2.0 * pi * f), xp: x0, y: x0, yd: v0.unwrap_or([0.0; N]) }
    }

    fn step(&mut self, t: f64, x: [f64; N]) -> [f64; N] {
        let k2s = self.k2.max(t * t / 2.0 + t * self.k1 / 2.0).max(t * self.k1);
        for i in 0..N {
            let xd = (x[i] - self.xp[i]) / t;
            self.y[i] += t * self.yd[i];
            self.yd[i] += t * (x[i] + self.k3 * xd - self.y[i] - self.k1 * self.yd[i]) / k2s;
            self.xp[i] = x[i];
        }
        self.y
    }
}

const LOOP_MS: f64 = 4000.0;
const APP_END: f64 = 5450.0;
const LOOP_R: f64 = 16.52;
const TH0: f64 = -0.6846;
const TH_K: f64 = -6.2778;
const C0: DVec3 = DVec3::new(15.71, 11.69, -75.79);
const C1: DVec3 = DVec3::new(-7.82, 7.86, -54.30);
const HOVER: DVec3 = DVec3::new(0.0, 0.9, -11.5);

fn la() -> DVec3 {
    norm(DVec3::new(1.0, 0.1, 0.0))
}

fn lb() -> DVec3 {
    norm(DVec3::new(0.0, 0.55, -0.83))
}

/// The authored loop: d 0 position, 1 velocity (u/s), 2 acceleration (u/s^2).
fn loop_p(t: f64, d: u8) -> DVec3 {
    let u = t / LOOP_MS;
    let th = TH0 + TH_K * u;
    let (c, s) = (th.cos(), th.sin());
    let dc = C1 - C0;
    let cir = la() * c + lb() * s;
    let dcir = la() * -s + lb() * c;
    match d {
        0 => C0 + dc * u + cir * LOOP_R,
        1 => (dc + dcir * (LOOP_R * TH_K)) * (1000.0 / LOOP_MS),
        _ => cir * (-LOOP_R * TH_K * TH_K * (1000.0 / LOOP_MS) * (1000.0 / LOOP_MS)),
    }
}

fn target_p(t: f64) -> DVec3 {
    if t <= LOOP_MS {
        return loop_p(t.max(0.0), 0);
    }
    if t <= APP_END {
        let tt = (APP_END - LOOP_MS) / 1000.0;
        let s = (t - LOOP_MS) / (APP_END - LOOP_MS);
        let (s2, s3) = (s * s, s * s * s);
        let (s4, s5) = (s3 * s, s3 * s * s);
        let h0 = 1.0 - 10.0 * s3 + 15.0 * s4 - 6.0 * s5;
        let h1 = s - 6.0 * s3 + 8.0 * s4 - 3.0 * s5;
        let h2 = 0.5 * s2 - 1.5 * s3 + 1.5 * s4 - 0.5 * s5;
        let h5 = 10.0 * s3 - 15.0 * s4 + 6.0 * s5;
        let (p, v, a) = (loop_p(LOOP_MS, 0), loop_p(LOOP_MS, 1), loop_p(LOOP_MS, 2));
        return p * h0 + v * (h1 * tt) + a * (h2 * tt * tt) + HOVER * h5;
    }
    DVec3::new(HOVER.x, HOVER.y, HOVER.z + 0.8 * minjerk((t - APP_END) / 1450.0))
}

fn target_dir(t: f64) -> DVec3 {
    norm(target_p(t + 190.0) - target_p(t + 170.0))
}

const BAKE_MS: usize = 9300;
const STEP: usize = 2;

/// What the bake leaves: samples every 2 ms (stored as the original stores them: positions and the like as f32).
pub struct Bake {
    pos: Vec<f32>,
    quat: Vec<f64>,
    thr: Vec<f32>,
    retro: Vec<f32>,
    alpha: Vec<f32>,
    speed: Vec<f32>,
    p0: DVec3,
}

fn exit_fwd(f0: DVec3, pitch: f64, yaw: f64) -> DVec3 {
    let up0 = norm(DVec3::Y - f0 * f0.y);
    let (c, s) = (pitch.cos(), pitch.sin());
    let f = norm(f0 * c + up0 * s);
    let (cy, sy) = (yaw.cos(), yaw.sin());
    let u = DVec3::Y;
    let uxf = u.cross(f);
    let ud = u.dot(f);
    norm(f * cy + uxf * sy + u * (ud * (1.0 - cy)))
}

fn exit_angles(a_s: &mut Sod<2>, i: usize) -> [f64; 2] {
    let i = i as f64;
    a_s.step(0.001, [58.0 * D2R * smooth(7040.0, 7400.0, i), -24.0 * D2R * smooth(7150.0, 7700.0, i)])
}

fn exit_cache(f0: DVec3) -> Vec<DVec3> {
    let mut a_s = Sod::<2>::new(0.8, 0.7, 0.0, [0.0, 0.0], None);
    let mut out = vec![DVec3::ZERO; BAKE_MS + 1];
    for (i, o) in out.iter_mut().enumerate().skip(6900) {
        let a = exit_angles(&mut a_s, i);
        *o = exit_fwd(f0, a[0], a[1]);
    }
    out
}

fn bake() -> &'static Bake {
    static BAKE: OnceLock<Bake> = OnceLock::new();
    BAKE.get_or_init(do_bake)
}

/// Where the ship is in each of the `n` milliseconds, and which way it faces when it turns off (6.9 s).
fn way(n: usize) -> (Vec<f64>, DVec3) {
    let dt = 0.001;
    let mut p_all = vec![0.0f64; n * 3];
    let v0 = loop_p(0.0, 1);
    let mut pos = Sod::<3>::new(1.6, 0.5, 0.5, target_p(0.0).to_array(), Some(v0.to_array()));
    let mut a_s: Option<Sod<2>> = None;
    let mut fwd0 = DVec3::ZERO;
    let mut p = DVec3::ZERO;
    let mut v = DVec3::ZERO;
    for i in 0..n {
        let q;
        if i <= 6900 {
            q = DVec3::from_array(pos.step(dt, target_p(i as f64).to_array()));
            if i == 6900 {
                p = q;
                fwd0 = norm(p * -1.0);
                a_s = Some(Sod::new(0.8, 0.7, 0.0, [0.0, 0.0], None));
            }
        } else {
            let fi = i as f64;
            let tg = [58.0 * D2R * smooth(7040.0, 7400.0, fi), -24.0 * D2R * smooth(7150.0, 7700.0, fi)];
            let a = a_s.as_mut().unwrap().step(dt, tg);
            let f = exit_fwd(fwd0, a[0], a[1]);
            let acc = 40.0 * smooth(7120.0, 7320.0, fi);
            v += (f * acc - v * 0.8) * dt;
            p += v * dt;
            q = p;
        }
        p_all[i * 3..i * 3 + 3].copy_from_slice(&q.to_array());
    }
    (p_all, fwd0)
}

/// How much push the way asks for at `t` ms: `a_f` along it, `a_l` across.
fn push_wanted(t: f64, a_f: f64, a_l: f64) -> f64 {
    let mut cmd = 0.7 + a_f / 40.0 + 0.3 * (a_l.abs() / G_EFF).min(1.0);
    if t > 6900.0 {
        cmd = if t < 7120.0 {
            mix(0.35, 0.7, 1.0 - smooth(6900.0, 7050.0, t))
        } else {
            mix(0.35, 2.0, smooth(7120.0, 7200.0, t)) * (1.0 - 0.55 * smooth(7900.0, 8700.0, t)) + 0.0
        };
    }
    clamp(cmd, 0.2, 2.4)
}

/// How fast its turning changes, in its own axes: what the small engines answer.
fn turning(s: &mut Bake) {
    let ns = s.thr.len();
    let q_of = |k: usize| DQuat::from_xyzw(s.quat[k * 4], s.quat[k * 4 + 1], s.quat[k * 4 + 2], s.quat[k * 4 + 3]);
    let omega = |k: usize| -> DVec3 {
        let (lo, hi) = (k.saturating_sub(3), (k + 3).min(ns - 1));
        let (a, b) = (q_of(lo), q_of(hi));
        let mut d = mul(b, conj(a));
        if d.w < 0.0 {
            d = DQuat::from_xyzw(-d.x, -d.y, -d.z, -d.w);
        }
        let sn = DVec3::new(d.x, d.y, d.z).length();
        let sn = if sn == 0.0 { 1e-12 } else { sn };
        let ang = 2.0 * sn.atan2(d.w);
        let dtq = (hi - lo) as f64 * STEP as f64 / 1000.0;
        DVec3::new(d.x / sn, d.y / sn, d.z / sn) * (ang / dtq)
    };
    let w: Vec<DVec3> = (0..ns).map(omega).collect();
    for k in 0..ns {
        let (lo, hi) = (k.saturating_sub(3), (k + 3).min(ns - 1));
        let a = (w[hi] - w[lo]) / ((hi - lo) as f64 * STEP as f64 / 1000.0);
        let a = rotate(conj(q_of(k)), a);
        for j in 0..3 {
            s.alpha[k * 3 + j] = a[j] as f32;
        }
    }
}

fn do_bake() -> Bake {
    let n = BAKE_MS + 1;
    let dt = 0.001;
    let (p_all, fwd0) = way(n);
    let at = |i: i64| -> DVec3 {
        let k = i.clamp(0, n as i64 - 1) as usize;
        DVec3::new(p_all[k * 3], p_all[k * 3 + 1], p_all[k * 3 + 2])
    };
    let ns = n / STEP + 1;
    let mut s = Bake {
        pos: vec![0.0; ns * 3],
        quat: vec![0.0; ns * 4],
        thr: vec![0.0; ns],
        retro: vec![0.0; ns],
        alpha: vec![0.0; ns * 3],
        speed: vec![0.0; ns],
        p0: at(0),
    };
    let mut head = Sod::<3>::new(1.0, 0.65, 0.0, target_dir(0.0).to_array(), None);
    let mut bank = Sod::<1>::new(0.7, 0.8, 0.0, [0.0], None);
    let mut thr = Sod::<1>::new(3.0, 0.45, 0.0, [0.9], None);
    let (mut thr_lag, mut retro_lag) = (0.9f64, 0.0f64);
    let h = 15i64;
    let exit = exit_cache(fwd0);
    let mut qs: Vec<[f64; 4]> = vec![[0.0; 4]; ns];
    for i in 0..n {
        let ii = i as i64;
        let pp = at(ii);
        let (pa, pb) = (at(ii - h), at(ii + h));
        let v_ = (pb - pa) * (1000.0 / (2 * h) as f64);
        let a_ = (pb - pp * 2.0 + pa) * (1e6 / (h * h) as f64);
        let t = i as f64;
        let f;
        if i <= 6900 {
            let w = smooth(3900.0, 5100.0, t);
            let aim = norm(pp * -1.0);
            let tv = target_dir(t);
            let tg = norm(DVec3::new(tv.x * (1.0 - w) + aim.x * w, tv.y * (1.0 - w) + aim.y * w, tv.z * (1.0 - w) + aim.z * w));
            f = norm(DVec3::from_array(head.step(dt, tg.to_array())));
        } else {
            f = exit[i.min(BAKE_MS).max(6900)];
            head.y = f.to_array();
            head.xp = f.to_array();
            head.yd = [0.0; 3];
        }
        let mut up0 = DVec3::Y - f * f.y;
        if up0.length() < 1e-3 {
            up0 = DVec3::new(0.0, 0.0, -1.0);
        }
        let up0 = norm(up0);
        let right0 = norm(up0.cross(f));
        let a_f = a_.dot(f);
        let a_l = a_.dot(right0);
        let lim = if i > 6900 { 35.0 * D2R } else { 72.0 * D2R };
        let bt = clamp(a_l.atan2(G_EFF), -lim, lim) * if i > 6900 { 1.0 } else { 1.0 - smooth(3700.0, 4500.0, t) };
        let b = bank.step(dt, [bt])[0];
        let cmd = push_wanted(t, a_f, a_l);
        let tau = if cmd > thr_lag { 0.09 } else { 0.22 };
        thr_lag += (cmd - thr_lag) * (1.0 - (-dt / tau).exp());
        let th = clamp(thr.step(dt, [thr_lag])[0], 0.15, 2.6);
        let rc = clamp((-a_f - 15.0) / 50.0, 0.0, 1.3);
        let tr = if rc > retro_lag { 0.06 } else { 0.15 };
        retro_lag += (rc - retro_lag) * (1.0 - (-dt / tr).exp());
        if i % STEP == 0 {
            let k = i / STEP;
            let (cb, sb) = (b.cos(), b.sin());
            let up = norm(up0 * cb + right0 * sb);
            let xx = norm(up.cross(f));
            let yy = f.cross(xx);
            let mut q = quat_from_basis(xx, yy, f);
            if k > 0 {
                let pq = qs[k - 1];
                if pq[0] * q.x + pq[1] * q.y + pq[2] * q.z + pq[3] * q.w < 0.0 {
                    q = DQuat::from_xyzw(-q.x, -q.y, -q.z, -q.w);
                }
            }
            qs[k] = [q.x, q.y, q.z, q.w];
            for j in 0..3 {
                s.pos[k * 3 + j] = pp[j] as f32;
            }
            s.quat[k * 4..k * 4 + 4].copy_from_slice(&qs[k]);
            s.thr[k] = th as f32;
            s.retro[k] = retro_lag as f32;
            s.speed[k] = v_.length() as f32;
        }
    }
    turning(&mut s);
    s
}

/// A baked sample at t (no closed-form layers).
#[derive(Clone, Copy, Debug)]
pub struct Baked {
    pub pos: DVec3,
    pub quat: DQuat,
    pub thr: f64,
    pub retro: f64,
    pub speed: f64,
    pub alpha: DVec3,
}

pub fn baked_at(t: f64) -> Baked {
    let s = bake();
    let t = clamp(t, 0.0, BAKE_MS as f64);
    let f = t / STEP as f64;
    let k = (f.floor() as usize).min(s.thr.len() - 2);
    let a = f - k as f64;
    let g = |v: &[f32], i: usize| v[i] as f64;
    let pos = DVec3::new(
        mix(g(&s.pos, k * 3), g(&s.pos, k * 3 + 3), a),
        mix(g(&s.pos, k * 3 + 1), g(&s.pos, k * 3 + 4), a),
        mix(g(&s.pos, k * 3 + 2), g(&s.pos, k * 3 + 5), a),
    );
    let q1 = DQuat::from_xyzw(s.quat[k * 4], s.quat[k * 4 + 1], s.quat[k * 4 + 2], s.quat[k * 4 + 3]);
    let q2 = DQuat::from_xyzw(s.quat[k * 4 + 4], s.quat[k * 4 + 5], s.quat[k * 4 + 6], s.quat[k * 4 + 7]);
    Baked {
        pos,
        quat: slerp(q1, q2, a),
        thr: mix(g(&s.thr, k), g(&s.thr, k + 1), a),
        retro: mix(g(&s.retro, k), g(&s.retro, k + 1), a),
        speed: mix(g(&s.speed, k), g(&s.speed, k + 1), a),
        alpha: DVec3::new(
            s.alpha[k * 3] as f64,
            s.alpha[k * 3 + 1] as f64,
            s.alpha[k * 3 + 2] as f64,
        ),
    }
}

fn dep_pos(t: f64) -> DVec3 {
    let u = clamp01((t - DEP0) / (DEP1 - DEP0));
    let e = u.powf(1.25);
    let a = 1.0 - e;
    DVec3::new(
        a * a * -71.8 + 2.0 * a * e * -21.8 + e * e * 98.7,
        a * a * 23.5 + 2.0 * a * e * 37.9 + e * e * 66.6,
        a * a * -110.0 + 2.0 * a * e * -200.0 + e * e * -330.0,
    )
}

/// The ship at one moment of the show.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub pos: DVec3,
    pub quat: DQuat,
    pub throttle: f64,
    pub retro: f64,
    pub speed: f64,
}

fn depart_pose(t: f64) -> Pose {
    let pos = dep_pos(t);
    let (d1, d2, d3) = (dep_pos(t - 60.0), dep_pos(t + 60.0), dep_pos(t));
    let f = norm(d2 - d1);
    let acc = d2 + d1 - d3 * 2.0;
    let mut up = norm(DVec3::Y - f * DVec3::Y.dot(f));
    let right = norm(up.cross(f));
    let bank = 0.65 * (acc.dot(right) / 4.0).tanh();
    up = rotate(axis_angle(f, bank), up);
    let x = norm(up.cross(f));
    let y = f.cross(x);
    Pose { pos, quat: quat_from_basis(x, y, f), throttle: 0.95, retro: 0.0, speed: 20.0 }
}

pub fn arrival_offset(t: f64) -> f64 {
    7.5 * (1.0 - smooth(0.0, 1000.0, t))
}

pub fn arrival_scale(t: f64) -> f64 {
    mix(0.05, 1.0, smooth(0.0, 900.0, t))
}

/// Pose of the ship at show time t. Pure function of t.
pub fn pose_at(t: f64) -> Pose {
    if t >= DEP0 {
        return depart_pose(t);
    }
    let b = baked_at(t);
    let mut pos = b.pos;
    let mut quat = b.quat;
    let fwd = rotate(quat, DVec3::Z);
    let (mut back, mut pitch, mut roll, mut blip) = (0.0, 0.0, 0.0, 0.0);
    for i in 0..3 {
        let tau = (t - SHOTS[i]) / 1000.0;
        if tau > 0.0 && tau < 1.5 {
            back += SHOT_DV[i] * spring_h(2.2, 0.45, tau);
            pitch += SHOT_OMEGA[i] * spring_h(4.0, 0.5, tau);
            roll += SHOT_ROLL[i] * spring_h(4.0, 0.5, tau) / 0.0218;
        }
        blip += SHOT_BLIP[i] * bump(SHOTS[i] + 40.0, SHOTS[i] + 110.0, SHOTS[i] + 300.0, t);
    }
    let ant = minjerk((t - 6160.0) / 90.0) * (1.0 - minjerk((t - 6260.0) / 60.0));
    let hov = smooth(5400.0, 5600.0, t) * (1.0 - smooth(6850.0, 6900.0, t));
    let sink = bump(6900.0, 7060.0, 7220.0, t);
    pos += fwd * (-back + 0.12 * ant);
    pos.x += 0.1 * hov * noise(t, 0.7, 1.3, 0.3);
    pos.y += 0.1 * hov * noise(t, 0.9, 1.7, 2.1);
    pos.z += 0.07 * hov * noise(t, 0.6, 1.1, 4.0);
    pos.y -= 0.25 * sink;
    pos.z -= 0.2 * sink;
    let mut nose = pitch + 3.5 * D2R * sink - 1.0 * D2R * ant - 8.0 * D2R * bump(4950.0, 5200.0, 5500.0, t);
    let rum = 0.3 * D2R * clamp01(b.retro + (b.thr - 1.3).max(0.0));
    nose += rum * noise(t, 8.3, 10.7, 0.5);
    let mut yaw_n = rum * noise(t, 9.1, 11.3, 1.9);
    {
        let a0 = minjerk((t - 5480.0) / 380.0) * (1.0 - minjerk((t - 5950.0) / 120.0));
        let a1 = minjerk((t - 5950.0) / 120.0) * (1.0 - minjerk((t - 6120.0) / 120.0));
        nose -= AIM_K * (a0 * (0.5 - HIT_DEFS[0].1) + a1 * (0.5 - HIT_DEFS[1].1));
        yaw_n -= AIM_K * (a0 * (0.5 - HIT_DEFS[0].0) + a1 * (0.5 - HIT_DEFS[1].0));
    }
    quat = mul(quat, axis_angle(DVec3::X, nose));
    if roll != 0.0 {
        quat = mul(quat, axis_angle(DVec3::Z, roll));
    }
    if yaw_n != 0.0 {
        quat = mul(quat, axis_angle(DVec3::Y, yaw_n));
    }
    let fl = 1.0 + 0.04 * (TAU * 12.3 * t / 1000.0 + (t * 0.013).sin() * 3.0).sin();
    pos.x += arrival_offset(t);
    if t > 7000.0 && pos.z > -4.8 {
        pos.z = -4.8;
    }
    Pose { pos, quat, throttle: ((b.thr + blip) * fl).max(0.12), retro: b.retro, speed: b.speed }
}

/// The baked position only (trails follow the pure motion, not the recoil wobble).
pub fn baked_pos(t: f64) -> DVec3 {
    if t >= DEP0 {
        return dep_pos(t);
    }
    if t < 0.0 {
        let v = loop_p(0.0, 1);
        let p0 = bake().p0;
        return DVec3::new(p0.x + v.x * t / 1000.0 + arrival_offset(0.0), p0.y + v.y * t / 1000.0, p0.z + v.z * t / 1000.0);
    }
    let mut p = baked_at(t).pos;
    p.x += arrival_offset(t);
    p
}

/// The camera's shake: rotation x, y, z and position x, y (the trauma model).
pub fn shake_at(t: f64) -> [f64; 5] {
    const HA: [f64; 3] = [0.45, 0.5, 1.0];
    const HD: [f64; 3] = [140.0, 140.0, 230.0];
    let mut tr = 0.0;
    for i in 0..3 {
        if t >= HITS[i] {
            tr += HA[i] * (-(t - HITS[i]) / HD[i]).exp();
        }
    }
    let sh = tr.min(1.0).powi(2);
    let b = baked_at(t);
    let d = b.pos.length();
    let rum = 0.16 * b.retro * smooth(25.0, 12.0, d) + 0.6 * smooth(9.0, 4.5, d) * smooth(6.0, 20.0, b.speed);
    let nx = sh * noise(t, 19.1, 31.7, 0.2) + rum * noise(t, 7.1, 8.7, 0.2);
    let ny = sh * noise(t, 17.3, 27.9, 1.1) + rum * noise(t, 7.7, 9.1, 1.3);
    let nz = sh * noise(t, 23.3, 13.7, 2.3) + rum * noise(t, 8.3, 7.3, 2.1);
    [0.010 * nx, 0.012 * ny, 0.006 * nz, 0.004 * sh * noise(t, 21.3, 29.1, 0.9), 0.004 * sh * noise(t, 18.7, 25.3, 1.7)]
}

/// A reaction-control port: where it sits on the ship (units of its length) and which way it blows.
pub struct Port {
    pub p: [f64; 3],
    pub n: [f64; 3],
}

pub const PORTS: [Port; 10] = [
    Port { p: [0.06, 0.0, 0.40], n: [1.0, 0.0, 0.0] },
    Port { p: [-0.06, 0.0, 0.40], n: [-1.0, 0.0, 0.0] },
    Port { p: [0.0, 0.06, 0.40], n: [0.0, 1.0, 0.0] },
    Port { p: [0.0, -0.07, 0.40], n: [0.0, -1.0, 0.0] },
    Port { p: [0.14, 0.03, -0.42], n: [1.0, 0.0, 0.0] },
    Port { p: [-0.14, 0.03, -0.42], n: [-1.0, 0.0, 0.0] },
    Port { p: [0.0, 0.09, -0.42], n: [0.0, 1.0, 0.0] },
    Port { p: [0.0, -0.05, -0.42], n: [0.0, -1.0, 0.0] },
    Port { p: [0.27, 0.02, -0.15], n: [0.0, 1.0, 0.0] },
    Port { p: [-0.27, 0.02, -0.15], n: [0.0, 1.0, 0.0] },
];

#[derive(Clone, Copy, Debug)]
pub struct RcsEvent {
    pub t: f64,
    pub port: usize,
    pub s: f64,
}

/// Every puff of the show, in time order (fired where a port's torque lines up with the baked angular acceleration).
pub fn rcs_events() -> &'static [RcsEvent] {
    static EV: OnceLock<Vec<RcsEvent>> = OnceLock::new();
    EV.get_or_init(|| {
        let tq: Vec<DVec3> = PORTS
            .iter()
            .map(|o| norm(DVec3::from_array(o.p).cross(DVec3::from_array(o.n) * -1.0)))
            .collect();
        let mut ev = Vec::new();
        let mut t = 160.0;
        while t < 9000.0 {
            let al = baked_at(t).alpha;
            let mag = al.length();
            if mag >= 4.0 {
                let au = al / mag;
                let s = clamp01((mag - 4.0) / 8.0);
                let mut sc: Vec<(f64, usize)> = tq.iter().enumerate().map(|(i, q)| (q.dot(au), i)).filter(|x| x.0 > 0.55).collect();
                sc.sort_by(|a, b| b.0.total_cmp(&a.0));
                for (_, i) in sc.into_iter().take(2) {
                    ev.push(RcsEvent { t, port: i, s });
                }
            }
            t += 80.0;
        }
        let mut pair = |t: f64, s: f64, a: usize, b: usize| {
            ev.push(RcsEvent { t, port: a, s });
            ev.push(RcsEvent { t, port: b, s });
        };
        for (i, s1, s2) in [(0, 0.5, 0.2), (1, 0.5, 0.2), (2, 0.65, 0.3)] {
            pair(SHOTS[i] + 35.0, s1, 3, 6);
            pair(SHOTS[i] + 150.0, s2, 2, 7);
        }
        for (k, t) in [5560.0, 6020.0, 6480.0, 6750.0].into_iter().enumerate() {
            pair(t, 0.3, k % 2, if k % 2 == 1 { 4 } else { 5 });
        }
        ev.sort_by(|a, b| a.t.total_cmp(&b.t));
        ev
    })
}
