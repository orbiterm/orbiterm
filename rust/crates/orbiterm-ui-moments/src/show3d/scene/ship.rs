//! The ship while it is in sight: its engines and their trails, the jets at its nose, the hot barrels, the puffs that turn it.

use super::*;

/// What all that is on the ship is worked out from.
struct Flying<'a> {
    t: f64,
    cam: &'a Cam,
    rig: &'a Rig,
    pose: Pose,
    /// Its length in pixels on a screen 1080 high.
    px: f64,
    /// On its way out, else on its way in.
    dep: bool,
    scale: f64,
    /// What is left of an effect this far away, and at this point of the flight.
    gone: f64,
    trail: f64,
    /// How much of it is seen from the side, from behind and from the front.
    side: f64,
    back: f64,
    front: f64,
}

/// Puts the ship into the frame. How close it is, and how small, for the light and the bloom.
pub(super) fn ship(fr: &mut Frame, t: f64, cam: &Cam, rig: &Rig) -> (f64, f64) {
    let pose = pose_at(t);
    let dist = pose.pos.length();
    let thr = pose.throttle;
    let dep = t >= DEP0;
    let sa = if dep { 1.0 } else { arrival_scale(t) };
    let g_tr = if dep { smooth(DEP0, DEP0 + 300.0, t) * (1.0 - smooth(10930.0, 11330.0, t)) * 0.4 } else { smooth(0.0, 800.0, t) };
    let gone = smooth(6.0, 18.0, dist) * smooth(-0.5, -5.0, pose.pos.z);
    let near_l = smooth(30.0, 8.0, dist) * (1.0 - 0.92 * smooth(14.0, 6.0, dist));
    let px = L_SHIP * sa / (2.0 * th() * dist.max(0.1)) * 1080.0;
    let small = if dep { smooth(95.0, 55.0, px) } else { 0.0 };
    let fade_f = if dep { 1.0 - smooth(10930.0, 11330.0, t) } else { 1.0 };
    fr.ship = Some(ShipDraw { pose, scale: sa, visible: pose.pos.z < -0.35, emissive: 1.0 - 0.5 * small, fade: fade_f });
    let close = smooth(14.0, 6.0, dist);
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
    let flying = Flying { t, cam, rig, pose, px, dep, scale: sa, gone, trail: g_tr, side: side_w, back: back_w, front: front_w };
    let nozzle = flying.engines(fr);
    flying.nose_jets(fr, nozzle);
    flying.barrels(fr);
    flying.puffs(fr);
    let pr = cam.project(pose.pos);
    fr.cockpit_ship = Some((clamp(pr.0, -1.3, 1.3), clamp(pr.1, -1.3, 1.3), (1.0 - smooth(10.0, 140.0, dist)) * if dep { 0.35 } else { 1.0 }));
    (close, small)
}

impl Flying<'_> {
    /// The flames and the trail behind each engine. The size of the last one's nozzle.
    fn engines(&self, fr: &mut Frame) -> f64 {
        let Flying { t, cam, rig, pose, dep, scale: sa, gone, trail: g_tr, side: side_w, back: back_w, .. } = *self;
        let (thr, n_e) = (pose.throttle, rig.engines.len().min(4));
        let e_k = 2.0 / n_e as f64;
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
            if self.px >= 15.0 {
                fr.ribbons.push(Ribbon { pts, widths: ws, color: ORANGE, intensity: 0.4 * (0.3 + thr * 0.6).min(1.0) * gone * g_tr, along: 1.6, across: 5.0 });
            }
        }
        nz_main
    }

    /// Two ports at the nose, exhaust forward.
    fn nose_jets(&self, fr: &mut Frame, nz_main: f64) {
        let Flying { t, cam, pose, scale: sa, gone, side: side_w, front: front_w, .. } = *self;
        let retro = pose.retro;
        if retro < 0.02 || self.px < 40.0 {
            return;
        }
        for i in 0..2 {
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
    }

    /// The barrels stay hot after a shot.
    fn barrels(&self, fr: &mut Frame) {
        let Flying { t, rig, pose, gone, .. } = *self;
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
    }

    /// RCS puffs, attached to the ship's current pose.
    fn puffs(&self, fr: &mut Frame) {
        let Flying { t, cam, pose, scale: sa, gone, .. } = *self;
        let mut ri = 0;
        for ev in rcs_events() {
            if self.px < 40.0 || ev.t > t || ri >= 16 {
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
    }
}
