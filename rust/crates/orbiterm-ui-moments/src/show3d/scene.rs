//! One frame of the show worked out as plain data: where the camera is, which sprites and streaks are placed where, the lights,
//! the ship's fade. The drawing code only has to put this on the GPU. A pure function of the show's clock.

mod ship;
mod shots;

use super::cockpit;
use super::flight::*;
use super::math::*;
use super::rig::Rig;
use glam::{DMat4, DQuat, DVec3};

pub const END: f64 = 14500.0;
const BOLT_FLIGHT: f64 = 60.0;
const GLASS_Z: f64 = -0.6;
const ORANGE: [f64; 3] = [1.0, 0.42, 0.1];

/// The camera is the screen's glass: at the origin looking down -z, shaken by the hits.
#[derive(Clone, Copy, Debug)]
pub struct Cam {
    pub pos: DVec3,
    pub rot: DQuat,
    pub aspect: f64,
}

impl Cam {
    pub fn new(aspect: f64, s: [f64; 5]) -> Cam {
        Cam {
            pos: DVec3::new(s[3], s[4], 0.0),
            rot: mul(mul(axis_angle(DVec3::X, s[0]), axis_angle(DVec3::Y, s[1])), axis_angle(DVec3::Z, s[2])),
            aspect,
        }
    }

    pub fn view(&self) -> DMat4 {
        DMat4::from_rotation_translation(self.rot, self.pos).inverse()
    }

    /// three's Vector3.project: x and y in -1..1 (y up).
    pub fn project(&self, p: DVec3) -> (f64, f64) {
        let v = self.view().transform_point3(p);
        let th = th();
        (v.x / -v.z / (th * self.aspect), v.y / -v.z / th)
    }

    /// A point of the glass plane from normalised screen coordinates (top-left origin).
    pub fn glass_point(&self, nx: f64, ny: f64) -> DVec3 {
        let hh = th() * -GLASS_Z;
        let ww = hh * self.aspect;
        DVec3::new((nx * 2.0 - 1.0) * ww, (1.0 - ny * 2.0) * hh, GLASS_Z)
    }
}

/// Which flipbook a sprite draws and where it sits in its pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    ExhaustSide,
    ExhaustBack,
    ExhaustHalo,
    BoltHalo,
    BoltCore,
    Charge,
    Flash,
    RcsJet,
    RcsCore,
    Heat,
    RetroBack,
    RetroSide,
}

/// One flipbook billboard to draw.
#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    pub pool: Pool,
    pub index: usize,
    pub pos: DVec3,
    /// World size (width, height) before the camera distance (the quad is 1 x 1).
    pub scale: [f64; 2],
    pub rot: f64,
    pub tint: [f64; 3],
    pub intensity: f64,
    /// Which cell of the atlas; fractional, the shader floors it.
    pub frame: f64,
}

/// One camera-facing additive streak.
#[derive(Clone, Debug)]
pub struct Ribbon {
    pub pts: Vec<DVec3>,
    pub widths: Vec<f64>,
    pub color: [f64; 3],
    pub intensity: f64,
    pub along: f64,
    pub across: f64,
}

/// What the ship looks like this frame.
#[derive(Clone, Copy, Debug)]
pub struct ShipDraw {
    pub pose: Pose,
    pub scale: f64,
    pub visible: bool,
    /// Multiplies every emissive of the model.
    pub emissive: f64,
    /// Multiplies every opacity (the departure fade); under 0.999 the materials turn transparent.
    pub fade: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub t: f64,
    pub cam_shake: [f64; 5],
    pub sprites: Vec<Sprite>,
    pub ribbons: Vec<Ribbon>,
    pub ship: Option<ShipDraw>,
    /// Point lights riding on the ship's engines: position (world), intensity.
    pub engine_lights: Vec<(DVec3, f64)>,
    pub key_intensity: f64,
    pub front_intensity: f64,
    /// The one light flash on the hull per shot: position, intensity.
    pub muzzle_light: Option<(DVec3, f64)>,
    pub gain: f64,
    pub bloom: f64,
    /// For the cockpit frame: the ship's NDC position and glow.
    pub cockpit_ship: Option<(f64, f64, f64)>,
}

fn flip(pool: Pool, index: usize, pos: DVec3, size: f64, o: Place) -> Option<Sprite> {
    let (frames, fps, looped) = o.atlas;
    let mut f = o.age * fps;
    f = if looped { f % frames } else { f.min(frames - 1.0) };
    if o.intensity > 0.002 && size > 0.0 {
        Some(Sprite { pool, index, pos, scale: [size * o.aspect, size], rot: o.rot, tint: o.tint, intensity: o.intensity, frame: f })
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct Place {
    rot: f64,
    tint: [f64; 3],
    intensity: f64,
    age: f64,
    aspect: f64,
    atlas: (f64, f64, bool),
}

const EXHAUST: (f64, f64, bool) = (16.0, 24.0, true);
const PROC_LOOP: (f64, f64, bool) = (1.0, 24.0, true);
const PROC_ONCE: (f64, f64, bool) = (1.0, 24.0, false);
const WHITE: [f64; 3] = [1.0, 1.0, 1.0];

impl Place {
    fn new(atlas: (f64, f64, bool)) -> Self {
        Place { rot: 0.0, tint: WHITE, intensity: 1.0, age: 0.0, aspect: 1.0, atlas }
    }
}

fn heat_tint(h: f64) -> [f64; 3] {
    let m = |c1: [f64; 3], c2: [f64; 3], k: f64| [mix(c1[0], c2[0], k), mix(c1[1], c2[1], k), mix(c1[2], c2[2], k)];
    if h > 0.6 { m([1.0, 0.4, 0.1], [1.0, 0.75, 0.45], clamp01((h - 0.6) / 0.6)) } else { m([0.7, 0.15, 0.03], [1.0, 0.4, 0.1], clamp01(h / 0.6)) }
}

/// The show at time t. `aspect`: window width over height.
pub fn frame(t: f64, aspect: f64, rig: &Rig) -> Frame {
    let mut fr = Frame { t, gain: 1.0, bloom: 0.9, key_intensity: 2.4, front_intensity: 0.9, ..Default::default() };
    let live = t >= 0.0 && t < END;
    let sk = if live { shake_at(t) } else { [0.0; 5] };
    fr.cam_shake = sk;
    let cam = Cam::new(aspect, sk);
    let (mut close_k, mut small_k) = (0.0, 0.0);
    if live {
        if t < 8450.0 || (t >= DEP0 && t < 11400.0) {
            (close_k, small_k) = ship::ship(&mut fr, t, &cam, rig);
        }
        shots::shots(&mut fr, t, &cam, rig);
    }
    fr.gain = if t >= DEP0 { 1.0 - clamp((t - 10900.0) / 400.0, 0.0, 1.0) } else { 1.0 };
    fr.bloom = 0.9 * (1.0 - 0.7 * close_k) * (1.0 - 0.5 * small_k);
    fr
}

fn bump_(a: f64, b: f64, c: f64, t: f64) -> f64 {
    smooth(a, b, t) * (1.0 - smooth(b, c, t))
}

/// The tangent of half the camera's height.
fn th() -> f64 {
    (FOV * std::f64::consts::PI / 360.0).tan()
}

/// The cockpit frame at t: where it is on its travel, and its opacity. None while it is out of sight.
pub fn cockpit_state(t: f64) -> Option<(cockpit::Travel, f64)> {
    if t < cockpit::START - 1.0 || t >= cockpit::RETRACT[1] - 1.0 {
        return None;
    }
    let travel = if t < cockpit::RETRACT[0] { cockpit::deploy(t) } else { cockpit::Travel { k: cockpit::retract(t), jy: 0.0, jp: 0.0 } };
    Some((travel, cockpit::visibility(t)))
}
