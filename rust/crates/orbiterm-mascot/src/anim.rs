//! Clips and the mixer: keyframe tracks on nodes (and expression weights), blended by weight the way three's AnimationMixer does.

use orbiterm_gpu::{Quat, Vec3};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Target {
    /// A node's rotation.
    Rotation(usize),
    /// A node's position.
    Position(usize),
    /// An expression's weight (index into the model's expressions).
    Weight(usize),
}

#[derive(Clone)]
pub struct Track {
    pub target: Target,
    pub times: Vec<f32>,
    /// 4 floats per key for rotations, 3 for positions, 1 for weights.
    pub values: Vec<f32>,
}

impl Track {
    fn width(&self) -> usize {
        match self.target {
            Target::Rotation(_) => 4,
            Target::Position(_) => 3,
            Target::Weight(_) => 1,
        }
    }

    /// Linear interpolation of the keys at `t` (spherical for rotations); clamped at both ends.
    pub fn sample(&self, t: f32, out: &mut [f32; 4]) {
        let w = self.width();
        let n = self.times.len();
        if n == 0 {
            return;
        }
        let get = |i: usize| &self.values[i * w..i * w + w];
        if n == 1 || t <= self.times[0] {
            out[..w].copy_from_slice(get(0));
            return;
        }
        if t >= self.times[n - 1] {
            out[..w].copy_from_slice(get(n - 1));
            return;
        }
        let mut i = 1;
        while self.times[i] < t {
            i += 1;
        }
        let (t0, t1) = (self.times[i - 1], self.times[i]);
        let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
        let (a, b) = (get(i - 1), get(i));
        if w == 4 {
            let q = Quat::from_xyzw(a[0], a[1], a[2], a[3]).slerp(Quat::from_xyzw(b[0], b[1], b[2], b[3]), f);
            *out = [q.x, q.y, q.z, q.w];
        } else {
            for k in 0..w {
                out[k] = a[k] + (b[k] - a[k]) * f;
            }
        }
    }
}

pub struct Clip {
    pub duration: f32,
    pub tracks: Vec<Track>,
}

pub struct Action {
    pub clip: usize,
    pub time: f32,
    pub rate: f32,
    pub weight: f32,
    pub looped: bool,
    /// Fading in: (seconds so far, seconds in all).
    fade_in: Option<(f32, f32)>,
    pub running: bool,
}

struct FadeOut {
    action: usize,
    from: f32,
    t: f32,
    d: f32,
}

/// What the mixer drives this step.
#[derive(Default)]
pub struct Pose {
    pub rotations: Vec<(usize, Quat)>,
    pub positions: Vec<(usize, Vec3)>,
    pub weights: Vec<(usize, f32)>,
}

/// Three's AnimationMixer, as the page uses it: one action per clip, fade-ins by the action, fade-outs by hand.
#[derive(Default)]
pub struct Mixer {
    pub clips: Vec<Clip>,
    pub actions: Vec<Action>,
    fading: Vec<FadeOut>,
}

impl Mixer {
    /// One action per clip, in the order of adding; returns its index (also the clip's).
    pub fn add_clip(&mut self, clip: Clip, looped: bool) -> usize {
        self.clips.push(clip);
        self.actions.push(Action { clip: self.clips.len() - 1, time: 0.0, rate: 1.0, weight: 0.0, looped, fade_in: None, running: false });
        self.actions.len() - 1
    }

    /// The old one leaves over `d` seconds from the weight it has now.
    pub fn fade_out(&mut self, a: usize, d: f32) {
        let act = &mut self.actions[a];
        act.fade_in = None;
        self.fading.push(FadeOut { action: a, from: act.weight, t: 0.0, d: if d > 0.0 { d } else { 0.25 } });
    }

    /// `reset()`, full weight, fade in over `fade`, play from `start` at `rate`.
    pub fn play(&mut self, a: usize, fade: f32, start: f32, rate: f32) {
        self.fading.retain(|f| f.action != a);
        let act = &mut self.actions[a];
        act.time = start;
        act.rate = rate;
        act.weight = 1.0;
        act.fade_in = if fade > 0.0 { Some((0.0, fade)) } else { None };
        act.running = true;
    }

    pub fn stop_all(&mut self) {
        self.fading.clear();
        for a in &mut self.actions {
            a.running = false;
            a.fade_in = None;
        }
    }

    /// `updateFadingOut(dt)`, then the mixer's own update.
    pub fn advance(&mut self, dt: f32) {
        let mut done = Vec::new();
        for f in &mut self.fading {
            f.t += dt;
            let k = (f.t / f.d).min(1.0);
            self.actions[f.action].weight = f.from * (1.0 - k);
            if k >= 1.0 {
                done.push(f.action);
            }
        }
        for a in done {
            self.actions[a].running = false;
            self.fading.retain(|f| f.action != a);
        }
        for a in &mut self.actions {
            if !a.running {
                continue;
            }
            if let Some((t, d)) = &mut a.fade_in {
                *t += dt;
                a.weight = (*t / *d).min(1.0);
                if *t >= *d {
                    a.fade_in = None;
                }
            }
            let dur = self.clips[a.clip].duration;
            a.time += dt * a.rate;
            if a.looped {
                if dur > 0.0 {
                    a.time = a.time.rem_euclid(dur);
                }
            } else {
                a.time = a.time.clamp(0.0, dur);
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.actions.iter().any(|a| a.running)
    }

    /// The blended values of every property a running action touches. A property whose total weight is below 1 is
    /// mixed with `orig(target)`, the value it had when it was first driven.
    pub fn pose(&self, orig: &dyn Fn(Target) -> [f32; 4]) -> Pose {
        use std::collections::HashMap;
        let mut acc: HashMap<Target, ([f32; 4], f32)> = HashMap::new();
        for a in self.actions.iter().filter(|a| a.running && a.weight > 0.0) {
            let clip = &self.clips[a.clip];
            for t in &clip.tracks {
                let mut v = [0.0f32; 4];
                t.sample(a.time, &mut v);
                let e = acc.entry(t.target).or_insert(([0.0; 4], 0.0));
                if e.1 == 0.0 {
                    e.0 = v;
                    e.1 = a.weight;
                } else {
                    e.1 += a.weight;
                    let mix = a.weight / e.1;
                    if let Target::Rotation(_) = t.target {
                        let q = Quat::from_xyzw(e.0[0], e.0[1], e.0[2], e.0[3]).slerp(Quat::from_xyzw(v[0], v[1], v[2], v[3]), mix);
                        e.0 = [q.x, q.y, q.z, q.w];
                    } else {
                        for k in 0..4 {
                            e.0[k] += (v[k] - e.0[k]) * mix;
                        }
                    }
                }
            }
        }
        let mut out = Pose::default();
        for (target, (mut v, w)) in acc {
            if w < 1.0 {
                let o = orig(target);
                if let Target::Rotation(_) = target {
                    let q = Quat::from_xyzw(v[0], v[1], v[2], v[3]).slerp(Quat::from_xyzw(o[0], o[1], o[2], o[3]), 1.0 - w);
                    v = [q.x, q.y, q.z, q.w];
                } else {
                    for k in 0..4 {
                        v[k] = v[k] + (o[k] - v[k]) * (1.0 - w);
                    }
                }
            }
            match target {
                Target::Rotation(n) => out.rotations.push((n, Quat::from_xyzw(v[0], v[1], v[2], v[3]))),
                Target::Position(n) => out.positions.push((n, Vec3::new(v[0], v[1], v[2]))),
                Target::Weight(n) => out.weights.push((n, v[0])),
            }
        }
        out
    }
}
