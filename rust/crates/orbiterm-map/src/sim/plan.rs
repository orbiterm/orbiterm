//! How the sessions lie round the middle: on crossing orbits like an atom's, or as badges on one flat disc.
use super::base::*;
use orbiterm_gpu::glam::{Mat3, Quat, Vec3};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Plan {
    #[default]
    Atom,
    /// One flat disc seen from higher up: the ring in the middle, the sessions on one circle round it, evenly apart, the
    /// tools as badges on another.
    Disc,
}

/// The disc's circle, how far the second one is when one doesn't hold them, and its turn in radians a second.
const DISC_R: f32 = 232.0;
const DISC_STEP: f32 = 42.0;
const DISC_SPIN: f64 = 0.1;

impl Plan {
    /// The default camera's angle from straight above.
    pub fn polar(self) -> f32 {
        match self {
            Plan::Atom => k::POLAR,
            Plan::Disc => 0.8,
        }
    }
    /// How far out the `i`th of `n` goes.
    pub fn radius(self, i: usize, n: usize) -> f32 {
        match self {
            Plan::Atom => k::ATOM_R + i as f32 * k::ATOM_STEP,
            Plan::Disc => DISC_R + if n > 7 { (i % 2) as f32 * DISC_STEP } else { 0.0 },
        }
    }
    /// The nearest distance that holds it in view, by the tangent of half the view's height.
    pub fn fit(self, half: f32) -> f32 {
        match self {
            Plan::Atom => (k::ATOM_R + 3.0 * k::ATOM_STEP + k::HEX + 30.0) / (half * 0.86),
            Plan::Disc => (k::STATION_R * self.polar().cos() + 62.0) / (half * 0.9),
        }
    }
    /// The place on the disc's turning circle of who stands at `share` of it; the atom has none.
    pub fn place(self, now: f64, share: f32) -> Option<f32> {
        (self == Plan::Disc).then(|| (turned(now, 1000.0 / DISC_SPIN) + share * TAU) % TAU)
    }
}

/// The default view's axes: orbit planes are laid out against it.
pub struct View0 {
    pub plan: Plan,
    fwd: Vec3,
    right: Vec3,
    up: Vec3,
}

impl View0 {
    pub fn new(plan: Plan) -> View0 {
        let fwd = -spherical(1.0, plan.polar(), 0.0);
        let right = fwd.cross(Vec3::Y).normalize();
        let up = right.cross(fwd).normalize();
        View0 { plan, fwd, right, up }
    }
    /// The atom's plane `phi`, turned in the screen plane and leaning out of it; the disc's own, counterclockwise from above.
    pub fn quat(&self, phi: f32) -> Quat {
        if self.plan == Plan::Disc {
            return Quat::from_rotation_x(-PI / 2.0);
        }
        let u = self.right * phi.cos() + self.up * phi.sin();
        let w = (-self.right * phi.sin() + self.up * phi.cos()) * k::TILT.cos() + self.fwd * k::TILT.sin();
        let w = w.normalize();
        let n = u.cross(w).normalize();
        Quat::from_mat3(&Mat3::from_cols(u, w, n))
    }
}
