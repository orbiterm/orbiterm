//! The shots: a glow that charges, a 140 ms discharge, a plasma bolt at a constant speed with a near-white core.

use super::*;

/// Which shot, and from which muzzle: the third is fired from both.
const SHOT_ENT: [(usize, usize); 4] = [(0, 0), (1, 1), (2, 0), (2, 1)];
const CHARGE: [(f64, f64); 3] = [(5640.0, 5920.0), (5980.0, 6090.0), (6120.0, 6260.0)];

pub(super) fn shots(fr: &mut Frame, t: f64, cam: &Cam, rig: &Rig) {
    // Where each begins and where it hits the glass.
    let fz: Vec<(DVec3, DVec3)> = SHOT_ENT
        .iter()
        .map(|&(sh, mz)| {
            let tp = pose_at(SHOTS[sh]);
            let m = rotate(tp.quat, rig.muzzles[mz % rig.muzzles.len()]) + tp.pos;
            (m, cam.glass_point(HIT_DEFS[sh].0, HIT_DEFS[sh].1))
        })
        .collect();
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
    for (e, &(sh, mz)) in SHOT_ENT.iter().enumerate() {
        shot(fr, t, cam, rig, (e, sh, mz), fz[e]);
    }
}

fn shot(fr: &mut Frame, t: f64, cam: &Cam, rig: &Rig, (e, sh, mz): (usize, usize, usize), (m, tg): (DVec3, DVec3)) {
    let age = t - SHOTS[sh];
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
        let px_w = 2.0 * th() * head.length() / 1080.0;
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
