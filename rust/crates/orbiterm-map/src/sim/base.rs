//! Numbers and small helpers every part of the simulation shares.
use orbiterm_gpu::glam::Vec3;
use orbiterm_gpu::scene::Color;

pub const TAU: f32 = std::f32::consts::TAU;
pub const PI: f32 = std::f32::consts::PI;

pub fn clamp(v: f32, a: f32, b: f32) -> f32 {
    v.max(a).min(b)
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}
/// Frame-rate independent smoothing factor for `x += (target - x) * damp(rate, dt)`.
pub fn damp(rate: f32, dt: f32) -> f32 {
    1.0 - (-rate * dt).exp()
}
/// `sin(now / period + phase)` for a time in ms. Worked out in f64: after a day an f32's milliseconds go in steps of 8.
pub fn wave(now: f64, period: f64, phase: f32) -> f32 {
    (now / period + phase as f64).sin() as f32
}
/// The angle `now / period`, within one turn.
pub fn turned(now: f64, period: f64) -> f32 {
    (now / period % std::f64::consts::TAU) as f32
}
pub fn lerp3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}
/// Clamp a vector's length into `lo..=hi`.
pub fn clamp_len(v: Vec3, lo: f32, hi: f32) -> Vec3 {
    let l = v.length();
    if l == 0.0 { v } else { v * (clamp(l, lo, hi) / l) }
}
/// three's `setFromSphericalCoords`.
pub fn spherical(radius: f32, phi: f32, theta: f32) -> Vec3 {
    let s = phi.sin() * radius;
    Vec3::new(s * theta.sin(), radius * phi.cos(), s * theta.cos())
}
/// three's `Spherical.setFromVector3`: (radius, phi, theta).
pub fn to_spherical(v: Vec3) -> (f32, f32, f32) {
    let r = v.length();
    if r == 0.0 { (0.0, 0.0, 0.0) } else { (r, clamp(v.y / r, -1.0, 1.0).acos(), v.x.atan2(v.z)) }
}

/// Small deterministic-enough random numbers (xorshift), enough for sparks and shot choice.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }
}

pub fn color(hex: u32) -> Color {
    Color::hex(hex)
}

/// The shortest form of a text for a label: at most `n` characters, `…` at the cut.
pub fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n { s.chars().take(n.saturating_sub(1).max(1)).chain(['…']).collect() } else { s.to_string() }
}

pub mod k {
    //! The map's measures, in world units unless it says pixels.
    pub const CORE_R: f32 = 60.0;
    pub const HEX: f32 = 34.0;
    pub const ATOM_R: f32 = 150.0;
    pub const ATOM_STEP: f32 = 15.0;
    pub const TILT: f32 = 1.2;
    pub const STATION_R: f32 = 390.0;
    pub const PARK_HEX_PX: f32 = 27.0;
    pub const PARK_CAR_PX: f32 = 86.0;
    pub const POLAR: f32 = 1.08;
    pub const DRONE_HEX: f32 = 13.0;
    /// The session icon's texture is 256 px with a hexagon of radius 82 px.
    pub const ICON_W: f32 = 256.0 / 82.0 * HEX;
    pub const CAR_LENGTH: f32 = 29.5;
}

/// Frame rate and resolution by where the map is.
pub struct Quality {
    pub fps: f32,
    pub dpr: f32,
}
pub const FRONT: Quality = Quality { fps: 60.0, dpr: 1.5 };
pub const BEHIND: Quality = Quality { fps: 20.0, dpr: 1.25 };
pub const SAVER: Quality = Quality { fps: 30.0, dpr: 1.25 };

pub const LANE_R: f32 = 305.0;
pub const LANE_Y: f32 = 18.0;
pub const LANE_LIFT: f32 = 12.0;
pub const LANE_SIZE: f32 = 1.7;
pub const SHIP_FLY_MS: f64 = 1400.0;
pub const BOX_R: f32 = k::STATION_R * 1.12;
pub const BOX_ENTER_MS: f64 = 2600.0;
pub const BOX_FOLLOW_MS: f64 = 8000.0;
pub const CINE_IDLE_MS: f64 = 300_000.0;
pub const CINE_SHOT_MS: f64 = 9000.0;
pub const CINE_SHOT_JITTER: f64 = 4000.0;
