//! One frame of the show worked out as plain data: where the camera is, which sprites and streaks are placed where, the lights,
//! the ship's fade. The drawing code only has to put this on the GPU. A pure function of the show's clock.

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
        let th = (FOV * std::f64::consts::PI / 360.0).tan();
        (v.x / -v.z / (th * self.aspect), v.y / -v.z / th)
    }

    /// A point of the glass plane from normalised screen coordinates (top-left origin).
    pub fn glass_point(&self, nx: f64, ny: f64) -> DVec3 {
        let hh = (FOV * std::f64::consts::PI / 360.0).tan() * -GLASS_Z;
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
    let th = (FOV * std::f64::consts::PI / 360.0).tan();
    let l_eff_px = |sa: f64, dist: f64| L_SHIP * sa / (2.0 * th * dist.max(0.1)) * 1080.0;
    if live {
        if t < 8450.0 || (t >= DEP0 && t < 11400.0) {
            let pose = pose_at(t);
            let dist = pose.pos.length();
            let (thr, retro) = (pose.throttle, pose.retro);
            let dep = t >= DEP0;
            let sa = if dep { 1.0 } else { arrival_scale(t) };
            let g_tr = if dep { smooth(DEP0, DEP0 + 300.0, t) * (1.0 - smooth(10930.0, 11330.0, t)) * 0.4 } else { smooth(0.0, 800.0, t) };
            let gone = smooth(6.0, 18.0, dist) * smooth(-0.5, -5.0, pose.pos.z);
            let near_l = smooth(30.0, 8.0, dist) * (1.0 - 0.92 * smooth(14.0, 6.0, dist));
            let px = l_eff_px(sa, dist);
            small_k = if dep { smooth(95.0, 55.0, px) } else { 0.0 };
            let fade_f = if dep { 1.0 - smooth(10930.0, 11330.0, t) } else { 1.0 };
            let no_trail = px < 15.0;
            fr.ship = Some(ShipDraw { pose, scale: sa, visible: pose.pos.z < -0.35, emissive: 1.0 - 0.5 * small_k, fade: fade_f });
            let close = smooth(14.0, 6.0, dist);
            close_k = close;
            fr.key_intensity = 2.4 * (1.0 - 0.55 * close);
            fr.front_intensity = 0.9 * (1.0 - 0.7 * close);
            let n_e = rig.engines.len().min(4);
            let e_k = 2.0 / n_e as f64;
            for i in 0..n_e {
                // in the ship's own space, which the light rides on
                let p = rig.engines[i] + DVec3::new(0.0, 0.0, -0.8);
                fr.engine_lights.push((p, (1.5 + 8.0 * near_l) * thr * e_k));
            }
            let fwd = rotate(pose.quat, DVec3::Z);
            let cos_a = fwd.dot((-pose.pos).normalize());
            let side_w = smooth(0.4, 0.85, (1.0 - cos_a * cos_a).max(0.0).sqrt());
            let back_w = smooth(0.1, -0.55, cos_a);
            let front_w = smooth(-0.1, 0.55, cos_a);
            let ignite = 1.0 + 0.8 * bump_(7120.0, 7140.0, 7200.0, t);
            let mut nz_main = 1.0;
            let age_base = if dep { 8.5 } else { t / 1000.0 };
            for i in 0..n_e {
                let eng_w = rotate(pose.quat, rig.engines[i] * sa) + pose.pos;
                let d = eng_w.length();
                let flare = 1.0 + 0.35 * smooth(6900.0, 7700.0, t);
                let es = e_k.powf(0.5) * sa * if dep { 0.45 } else { 1.0 };
                let fl = (3.0 * es * thr.min(1.6) * flare).max(d * 0.045 * es);
                let nz = (1.5 * es * thr.min(1.4)).max(d * 0.02 * es);
                nz_main = nz;
                let dir = rotate(pose.quat, DVec3::new(0.0, 0.0, -1.0));
                let (a, b) = (cam.project(eng_w), cam.project(eng_w + dir));
                let ang = (b.1 - a.1).atan2((b.0 - a.0) * cam.aspect);
                let mid = eng_w + dir * (fl * 0.425);
                let fi = i as f64;
                let mut pl = Place::new(EXHAUST);
                pl.rot = ang;
                pl.intensity = 1.1 * side_w * gone * g_tr * (0.5 + thr * 0.5).min(1.2);
                pl.age = age_base + fi * 0.21;
                fr.sprites.extend(flip(Pool::ExhaustSide, i, mid, fl, pl));
                let mut pl = Place::new(EXHAUST);
                pl.intensity = 1.6 * back_w * gone * ignite * g_tr;
                pl.age = age_base + fi * 0.13;
                fr.sprites.extend(flip(Pool::ExhaustBack, i, eng_w, nz * 1.5, pl));
                let mut pl = Place::new(PROC_LOOP);
                pl.intensity = 0.35 * gone * g_tr * (0.4 + thr * 0.6).min(1.3);
                pl.tint = ORANGE;
                fr.sprites.extend(flip(Pool::ExhaustHalo, i, eng_w, (1.6 * es * thr.min(1.4)).max(d * 0.03 * es), pl));
                // the engine trail: the baked flight path itself, offset to the nozzle
                let life = 150.0 + 100.0 * smooth(6900.0, 7800.0, t);
                let nn = 22usize;
                let off = eng_w - pose.pos;
                let (mut pts, mut ws) = (Vec::with_capacity(nn), Vec::with_capacity(nn));
                for k in 0..nn {
                    let tt = t - (k as f64 / (nn - 1) as f64) * life;
                    let p = baked_pos(tt) + off;
                    let fk = 1.0 - k as f64 / (nn - 1) as f64;
                    ws.push((0.14 * es * fk).max(p.length() * 0.0016 * fk));
                    pts.push(p);
                }
                if !no_trail {
                    fr.ribbons.push(Ribbon { pts, widths: ws, color: ORANGE, intensity: 0.4 * (0.3 + thr * 0.6).min(1.0) * gone * g_tr, along: 1.6, across: 5.0 });
                }
            }
            // retro jets: two ports at the nose, exhaust forward
            for i in 0..2 {
                if retro < 0.02 || l_eff_px(sa, dist) < 40.0 {
                    break;
                }
                let sx = if i == 1 { -1.0 } else { 1.0 };
                let rp = rotate(pose.quat, DVec3::new(sx * 0.2 * L_SHIP * sa, -0.02 * L_SHIP * sa, 0.28 * L_SHIP * sa)) + pose.pos;
                let rd = rp.length();
                let mut pl = Place::new(PROC_LOOP);
                pl.intensity = (0.35 * retro).min(0.45) * front_w * gone;
                pl.tint = [1.0, 0.8, 0.6];
                fr.sprites.extend(flip(Pool::RetroBack, i, rp, (1.2 * nz_main).max(rd * 0.012), pl));
                let dir = rotate(pose.quat, DVec3::Z);
                let (a, b) = (cam.project(rp), cam.project(rp + dir));
                let ang = (b.1 - a.1).atan2((b.0 - a.0) * cam.aspect);
                let len = 1.35 * retro;
                let mut pl = Place::new(EXHAUST);
                pl.rot = ang;
                pl.intensity = 1.2 * retro * side_w * gone;
                pl.tint = [1.0, 0.85, 0.7];
                pl.age = t / 1000.0 + i as f64 * 0.3;
                fr.sprites.extend(flip(Pool::RetroSide, i, rp + dir * (len * 0.425), len, pl));
            }
            // barrel heat
            for j in 0..2 {
                let mut heat = 0.0;
                for i in 0..3 {
                    if t > SHOTS[i] && (i == 2 || i == j) {
                        heat += 0.8 * (-(t - SHOTS[i]) / 1200.0).exp();
                    }
                }
                let hh = heat.min(1.4).max(0.0);
                if hh < 0.02 {
                    continue;
                }
                let w = rotate(pose.quat, rig.muzzles[j % rig.muzzles.len()]) + pose.pos;
                let mut pl = Place::new(PROC_LOOP);
                pl.intensity = 1.2 * hh * gone;
                pl.tint = heat_tint(hh);
                fr.sprites.extend(flip(Pool::Heat, j, w, L_SHIP * 0.09, pl));
            }
            // RCS puffs, attached to the ship's current pose
            let mut ri = 0;
            let ship_px = l_eff_px(sa, dist);
            for ev in rcs_events() {
                if ship_px < 40.0 || ev.t > t || ri >= 16 {
                    break;
                }
                let age = t - ev.t;
                if age > 90.0 {
                    continue;
                }
                let port = &PORTS[ev.port];
                let wp = rotate(pose.quat, DVec3::from_array(port.p) * (L_SHIP * sa)) + pose.pos;
                let nw = rotate(pose.quat, DVec3::from_array(port.n));
                let tau = age / 1000.0;
                let len = 0.6 * (0.06 * L_SHIP + 30.0 * tau);
                let fade = (1.0 - age / 90.0).powi(2);
                let vw = nw.dot(wp.normalize()).abs();
                let w_view = smooth(0.6, 0.9, vw);
                let (a, b) = (cam.project(wp), cam.project(wp + nw));
                let ang = (b.1 - a.1).atan2((b.0 - a.0) * cam.aspect) - std::f64::consts::FRAC_PI_2;
                let mut pl = Place::new(PROC_ONCE);
                pl.rot = ang;
                pl.intensity = (0.3 * ev.s * fade).min(0.3) * (1.0 - w_view) * gone;
                pl.tint = [0.85, 0.9, 1.0];
                fr.sprites.extend(flip(Pool::RcsJet, ri, wp + nw * (len * 0.5), len, pl));
                let mut pl = Place::new(PROC_LOOP);
                pl.intensity = ((if age < 30.0 { 0.3 * (1.0 - age / 30.0) } else { 0.0 }) * ev.s + 0.3 * ev.s * fade * w_view).min(0.3) * gone;
                pl.tint = [0.85, 0.9, 1.0];
                fr.sprites.extend(flip(Pool::RcsCore, ri, wp, (len * 0.6).max(0.03 * L_SHIP), pl));
                ri += 1;
            }
            let pr = cam.project(pose.pos);
            fr.cockpit_ship = Some((clamp(pr.0, -1.3, 1.3), clamp(pr.1, -1.3, 1.3), (1.0 - smooth(10.0, 140.0, dist)) * if dep { 0.35 } else { 1.0 }));
        }
        // shots: charge glow, a 140 ms discharge, a constant-speed plasma bolt with a near-white core
        const SHOT_ENT: [(usize, usize); 4] = [(0, 0), (1, 1), (2, 0), (2, 1)];
        const CHARGE: [(f64, f64); 3] = [(5640.0, 5920.0), (5980.0, 6090.0), (6120.0, 6260.0)];
        let fz: Vec<(DVec3, DVec3)> = SHOT_ENT
            .iter()
            .map(|&(sh, mz)| {
                let tp = pose_at(SHOTS[sh]);
                let m = rotate(tp.quat, rig.muzzles[mz % rig.muzzles.len()]) + tp.pos;
                (m, cam.glass_point(HIT_DEFS[sh].0, HIT_DEFS[sh].1))
            })
            .collect();
        {
            let (mut li, mut lp) = (0.0, None);
            for (e, &(sh, _)) in SHOT_ENT.iter().enumerate() {
                let a = t - SHOTS[sh];
                if (0.0..400.0).contains(&a) {
                    let v = (if sh == 2 { 1.5 } else { 1.0 }) * 420.0 * (-a / 35.0).exp();
                    if v > li {
                        li = v;
                        lp = Some(fz[e].0);
                    }
                }
            }
            if let Some(p) = lp {
                fr.muzzle_light = Some((p + DVec3::new(0.0, 0.25, 0.35), li));
            }
        }
        for (e, &(sh, mz)) in SHOT_ENT.iter().enumerate() {
            let age = t - SHOTS[sh];
            let (m, tg) = fz[e];
            let (c0, c1) = CHARGE[sh];
            if t >= c0 && t < c1 {
                let q = (t - c0) / (c1 - c0);
                let tp = pose_at(t);
                let w = rotate(tp.quat, rig.muzzles[mz % rig.muzzles.len()]) + tp.pos;
                let mut pl = Place::new(PROC_LOOP);
                pl.intensity = q * q * (if sh == 2 { 1.1 } else { 0.8 }) * (1.0 + 0.1 * (TAU * 30.0 * t / 1000.0).sin());
                pl.tint = [1.0, 0.6, 0.25];
                fr.sprites.extend(flip(Pool::Charge, e, w, L_SHIP * mix(0.02, 0.04, q), pl));
            }
            if (0.0..150.0).contains(&age) {
                let mut pl = Place::new(PROC_LOOP);
                pl.intensity = 1.8 * (-age / 30.0).exp();
                pl.tint = [1.0, 0.8, 0.5];
                fr.sprites.extend(flip(Pool::Flash, e, m, L_SHIP * 0.06, pl));
            }
            let bw = [[5920.0, 5980.0], [6090.0, 6150.0], [6260.0, 6320.0]][sh];
            if t >= bw[0] && t < bw[1] && age > 0.0 && age < BOLT_FLIGHT {
                let dm = (-m.z).max(0.1);
                let dg = (-tg.z).max(0.1);
                let at = |a: f64| {
                    let s = clamp01(a / BOLT_FLIGHT);
                    m.lerp(tg, s * dm / ((1.0 - s) * dg + s * dm))
                };
                let head = at(age);
                let px_w = 2.0 * th * head.length() / 1080.0;
                let fin = smooth(bw[0], bw[0] + 6.0, t) * (1.0 - smooth(bw[1] - 8.0, bw[1], t));
                let (a, b) = (cam.project(tg), cam.project(m));
                let ang = (a.1 - b.1).atan2((a.0 - b.0) * cam.aspect);
                let q = clamp01(age / BOLT_FLIGHT);
                let lpx = 75.0 + 9.0 * q;
                let wpx = lpx / 3.6;
                let mut pl = Place::new(PROC_LOOP);
                pl.rot = ang;
                pl.aspect = 3.6;
                pl.intensity = 1.0 * fin;
                pl.tint = [1.0, 0.5, 0.16];
                fr.sprites.extend(flip(Pool::BoltHalo, e, head, wpx * px_w, pl));
                let mut pl = Place::new(PROC_LOOP);
                pl.rot = ang;
                pl.aspect = 4.2;
                pl.intensity = 2.2 * fin;
                pl.tint = [1.0, 0.94, 0.82];
                fr.sprites.extend(flip(Pool::BoltCore, e, head, wpx * 0.38 * px_w, pl));
            }
        }
    }
    fr.gain = if t >= DEP0 { 1.0 - clamp((t - 10900.0) / 400.0, 0.0, 1.0) } else { 1.0 };
    fr.bloom = 0.9 * (1.0 - 0.7 * close_k) * (1.0 - 0.5 * small_k);
    fr
}

fn bump_(a: f64, b: f64, c: f64, t: f64) -> f64 {
    smooth(a, b, t) * (1.0 - smooth(b, c, t))
}

/// The cockpit frame at t: where it is on its travel, and its opacity. None while it is out of sight.
pub fn cockpit_state(t: f64) -> Option<(cockpit::Travel, f64)> {
    if t < cockpit::START - 1.0 || t >= cockpit::RETRACT[1] - 1.0 {
        return None;
    }
    let travel = if t < cockpit::RETRACT[0] { cockpit::deploy(t) } else { cockpit::Travel { k: cockpit::retract(t), jy: 0.0, jp: 0.0 } };
    Some((travel, cockpit::visibility(t)))
}
