//! The small numeric helpers of the scene (three.js semantics), in f64 like the original.

use glam::{DQuat, DVec3};

pub const D2R: f64 = std::f64::consts::PI / 180.0;
pub const TAU: f64 = std::f64::consts::PI * 2.0;

pub fn clamp(x: f64, a: f64, b: f64) -> f64 {
    x.max(a).min(b)
}

pub fn clamp01(x: f64) -> f64 {
    clamp(x, 0.0, 1.0)
}

/// GLSL smoothstep; edges may run backwards (a > b), as the original uses it.
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let x = clamp01((x - a) / (b - a));
    x * x * (3.0 - 2.0 * x)
}

pub fn mix(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}

/// mulberry32, the generator every random thing of the show uses.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(seed)
    }

    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

/// three's Quaternion.slerp (shortest way).
pub fn slerp(a: DQuat, b: DQuat, t: f64) -> DQuat {
    let (x0, y0, z0, w0) = (a.x, a.y, a.z, a.w);
    let (mut x1, mut y1, mut z1, mut w1) = (b.x, b.y, b.z, b.w);
    let mut cos = w0 * w1 + x0 * x1 + y0 * y1 + z0 * z1;
    if cos < 0.0 {
        x1 = -x1;
        y1 = -y1;
        z1 = -z1;
        w1 = -w1;
        cos = -cos;
    }
    if cos >= 1.0 {
        return a;
    }
    let sqr = 1.0 - cos * cos;
    if sqr <= f64::EPSILON {
        let s = 1.0 - t;
        return DQuat::from_xyzw(s * x0 + t * x1, s * y0 + t * y1, s * z0 + t * z1, s * w0 + t * w1).normalize();
    }
    let sin = sqr.sqrt();
    let half = sin.atan2(cos);
    let ra = ((1.0 - t) * half).sin() / sin;
    let rb = (t * half).sin() / sin;
    DQuat::from_xyzw(x0 * ra + x1 * rb, y0 * ra + y1 * rb, z0 * ra + z1 * rb, w0 * ra + w1 * rb)
}

/// three's Quaternion.setFromRotationMatrix for the basis (x, y, z) as columns.
pub fn quat_from_basis(x: DVec3, y: DVec3, z: DVec3) -> DQuat {
    let (m11, m12, m13) = (x.x, y.x, z.x);
    let (m21, m22, m23) = (x.y, y.y, z.y);
    let (m31, m32, m33) = (x.z, y.z, z.z);
    let trace = m11 + m22 + m33;
    if trace > 0.0 {
        let s = 0.5 / (trace + 1.0).sqrt();
        DQuat::from_xyzw((m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s)
    } else if m11 > m22 && m11 > m33 {
        let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
        DQuat::from_xyzw(0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s)
    } else if m22 > m33 {
        let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
        DQuat::from_xyzw((m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s)
    } else {
        let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
        DQuat::from_xyzw((m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s)
    }
}

/// three's Quaternion.setFromAxisAngle.
pub fn axis_angle(axis: DVec3, angle: f64) -> DQuat {
    let h = angle / 2.0;
    let s = h.sin();
    DQuat::from_xyzw(axis.x * s, axis.y * s, axis.z * s, h.cos())
}

/// three's Vector3.applyQuaternion (does not assume a unit quaternion).
pub fn rotate(q: DQuat, v: DVec3) -> DVec3 {
    let u = DVec3::new(q.x, q.y, q.z);
    let t = u.cross(v) * 2.0;
    v + t * q.w + u.cross(t)
}

pub fn conj(q: DQuat) -> DQuat {
    DQuat::from_xyzw(-q.x, -q.y, -q.z, q.w)
}

/// Hamilton product a*b computed without normalising (glam's `*` is the same, written out to keep it exact).
pub fn mul(a: DQuat, b: DQuat) -> DQuat {
    DQuat::from_xyzw(
        a.x * b.w + a.w * b.x + a.y * b.z - a.z * b.y,
        a.y * b.w + a.w * b.y + a.z * b.x - a.x * b.z,
        a.z * b.w + a.w * b.z + a.x * b.y - a.y * b.x,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    )
}

pub fn norm(v: DVec3) -> DVec3 {
    let l = v.length();
    v / if l == 0.0 { 1.0 } else { l }
}
