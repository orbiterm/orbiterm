//! Chats that work together. A helper is joined to its giver as long as both are open, at work or not, and goes where the giver
//! goes: round it like a moon on the giver's orbit, still beside it at its parking spot. The giver stays on its orbit while a
//! helper works, its own turn over or not (it isn't your turn yet). A helper can have helpers of its own, which go round it in
//! the same way.
use super::base::*;
use super::cam::Cam;
use bytemuck::{Pod, Zeroable};
use orbiterm_gpu::glam::Vec3;
use orbiterm_gpu::scene::Color;

/// The shell of particles round a planet of scale 1 that has a bridge, in world units (the icon's outer ring is about 44).
pub const SHELL: f32 = 58.0;

// A helper goes round its giver several times for every turn the giver makes round the core, and passes between the two, never
// round the core as well. How far it is from the giver: towards and away from the core where there is room (left and right of
// the core), the same above and below it, where the map is low, and along the giver's way. What is below is nearer and so
// larger: RISE lifts the giver's orbit to make up for it. DEEP: above and below, the near half of the circle passes in front and
// the far half behind. Several share the circle.
const SIDE: f32 = 128.0;
const TOP: f32 = 90.0;
const LOW: f32 = 70.0;
const WIDE: f32 = 155.0;
const DEEP: f32 = 40.0;
/// Turns of the circle in radians a second, of a giver's and of a helper's own.
const SPEED: f32 = 0.72;
const SPEED2: f32 = 1.1;
/// A helper's size to its giver's, and to a giver's that is a helper itself.
const SCALE: f32 = 0.86;
const SCALE2: f32 = 0.76;
/// A parked giver's helpers stand this far from it.
const BESIDE: f32 = 138.0;
/// How long a giver stays on its orbit once the answer is back: its own next turn takes a few seconds to begin.
pub const STAY_MS: f64 = 5000.0;
/// The orbit those with helpers share, wider and rounder than the others', and slower: what is seen going round is the moon.
pub const GIVER_R: f32 = 222.0;
const GIVER_TILT: f32 = 0.6;
const GIVER_PACE: f32 = 0.4;
const RISE: f32 = 22.0;

/// The short way round from one angle to another.
pub fn turn_to(from: f32, to: f32) -> f32 {
    ((to - from) % TAU + TAU * 1.5) % TAU - PI
}

/// The size of the circle a giver's helpers go on, in units of its own scale: `side`, `top`, `low` and `wide` for a giver on its
/// orbit, `ring` for one that is itself a helper; `kid`: a helper's scale to its giver's. Up to four fit the circle described
/// above. For more it gets longer, and past that they get smaller; where there is less room between the core and the map's edge
/// than they need (`need`, of which `eff` a helper's half), all of them get smaller as they pass (`Circle::fit`). A helper with
/// helpers takes the room of its own circle: the giver then also goes further out left and right of the core (`far`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Plan {
    pub far: f32,
    kid: f32,
    side: f32,
    top: f32,
    low: f32,
    wide: f32,
    ring: f32,
    even: f32,
    nest: f32,
    need: f32,
    eff: f32,
    rise: f32,
}

const PLAN: Plan = Plan { far: 0.0, kid: SCALE, side: SIDE, top: TOP, low: LOW, wide: WIDE, ring: 0.0, even: 0.0, nest: 0.0, need: 0.0, eff: 0.0, rise: 0.0 };

impl Plan {
    /// For helpers that take this much room each (`effs`), and the room the giver then takes with them. `helper`: it is one itself.
    fn of(effs: &[f32], helper: bool, cam: &Cam) -> (Plan, f32) {
        let (mut p, n) = (PLAN, effs.len() as f32);
        let big = effs.iter().copied().fold(0.0, f32::max);
        if helper {
            p.kid = SCALE2 * (5.0 / n).min(1.0);
            let e = big * p.kid;
            p.ring = (k::HEX + e + 5.0).max(if n > 1.0 { (e + 4.0) / (PI / n).sin() } else { 0.0 });
            return (p, p.ring + e);
        }
        if n > 4.0 || big > k::HEX {
            let (e, half) = (big * p.kid, cam.half_view());
            (p.nest, p.eff, p.need) = (1.0, e, k::HEX + 2.0 * e + 4.0);
            if big > k::HEX {
                (p.side, p.top, p.low) = (p.need - e, p.need - e, p.need - e);
                // On a low map: as much room below it as above.
                p.rise = clamp((285.0 - half * 0.85) / 2.0, 0.0, 25.0);
                p.far = clamp(k::CORE_R + 6.0 + p.need - GIVER_R, 0.0, (half * cam.aspect() * 0.9 - p.need - GIVER_R).max(0.0));
            }
            // As long as their shells need side by side.
            let need = effs.iter().map(|eff| 2.0 * (eff * p.kid + 21.0)).sum::<f32>() / TAU;
            p.wide = clamp((2.0 * need * need - p.low * p.low).max(0.0).sqrt(), WIDE.max(p.side), p.side.max(200.0));
            p.kid *= (((p.low * p.low + p.wide * p.wide) / 2.0).sqrt() / need).min(1.0);
            p.even = 1.0;
        }
        (p, k::HEX)
    }
    fn toward(&mut self, to: &Plan, by: f32) {
        for (a, b) in bytemuck::cast_mut::<Plan, [f32; 12]>(self).iter_mut().zip(bytemuck::cast_ref::<Plan, [f32; 12]>(to)) {
            *a += (b - *a) * by;
        }
    }
}

/// The circle round a giver as it is now.
#[derive(Clone, Copy, Debug)]
pub struct Circle {
    /// How many helpers are joined to it, and how far round it they are.
    pub moons: usize,
    pub theta: f32,
    /// Which way it lies from the core (a helper's own: from its giver), on the screen.
    axis: Option<f32>,
    /// It is a helper itself.
    joined: bool,
    now: Plan,
    /// How large the circle may be where it is now.
    deep: f32,
    wide: f32,
    /// 1 while the giver is parked, itself or with its own giver: its helpers stand beside it.
    pub still: f32,
    /// On which side of it they stand, as an angle.
    fan: f32,
}

impl Circle {
    /// The scale of a giver at `p` whose helpers need more room than usual: what fits between the core and the map's edge there.
    /// How deep and how wide the circle may be goes with it.
    fn fit(&mut self, p: Vec3, cam: &Cam) -> f32 {
        let (c, x, y) = (&self.now, p.dot(cam.right), p.dot(cam.up));
        let (d, near) = (x.hypot(y), 1.0 + p.dot(cam.fwd) / cam.fit);
        // A helper below its giver is nearer still (`moon_at`), and has less room there; its title goes under it.
        let edge = cam.half_view() * (near + ((y / d).min(0.0) * DEEP) / cam.fit) - y.abs() - (k::HEX * 1.25 - c.eff).max(0.0);
        let room = (d - k::CORE_R * near).min(edge) - 4.0;
        let s = clamp(room / c.need.max(1.0), 0.5, 1.0);
        self.deep = (room / s - c.eff).max(k::HEX * (1.0 + c.kid) + 2.0);
        let (deep, high) = (c.side.min(self.deep), edge / s - c.eff);
        self.wide = ((high * high - (deep * y / d).powi(2)).max(0.0).sqrt() / (x / d).abs().max(0.2)).max(deep);
        lerp(1.0, s, c.nest)
    }
}

/// A giver as its helpers see it.
#[derive(Clone, Copy, Debug)]
pub struct Giver {
    pub pos: Vec3,
    pub scale: f32,
    pub dying: bool,
    pub circle: Circle,
}

impl Giver {
    /// The point of its helpers' circle at the angle `a`.
    pub fn moon_at(&self, mut a: f32, cam: &Cam) -> Vec3 {
        let (s, g, c) = (self.scale, &self.circle, &self.circle.now);
        let axis = g.axis.unwrap_or(0.0);
        if g.joined {
            // A helper's own helpers: a plain circle round it, a little behind it.
            a += axis;
            return self.pos + cam.right * (a.cos() * c.ring * s) + cam.up * (a.sin() * c.ring * s) + cam.fwd * (14.0 * s);
        }
        let (uy, ux) = axis.sin_cos();
        let full = lerp(c.side, if uy > 0.0 { c.top } else { c.low }, uy * uy);
        let (deep, wide) = (lerp(full, full.min(g.deep), c.nest), lerp(c.wide, c.wide.min(g.wide), c.nest));
        // Evenly spaced along the circle, which is longer than it is deep (`even` 0: evenly in angle, as up to four are).
        a -= (c.even * 0.5 * (wide - deep) / (wide + deep)) * (2.0 * a).sin();
        let (r, w) = (a.cos() * deep * s, a.sin() * wide * s);
        let out = self.pos + cam.right * (ux * r - uy * w) + cam.up * (uy * r + ux * w) + cam.fwd * (uy * a.cos() * DEEP * s);
        // Not past the lower edge of a wide, low map (at its default zoom).
        let low = cam.half_view() * (1.0 + out.dot(cam.fwd) / cam.fit) - (k::HEX * 1.25).max(c.eff * s + 3.0);
        let y = out.dot(cam.up);
        if y < -low { out + cam.up * (-low - y) } else { out }
    }

    /// Where its helper number `nth` stands beside it while it is parked: next to it towards the middle of the map, several of them
    /// in an arc, smaller when they are many. With the helper's scale to its giver's, and the side its own helpers stand on.
    fn beside(&self, nth: usize, cam: &Cam) -> (Vec3, f32, f32) {
        let all = self.circle.moons.max(1) as f32;
        let kid = if all < 3.0 { SCALE } else { clamp((BESIDE * (1.2 / (all - 1.0)).sin() - 3.0) / SHELL, 0.15, SCALE) };
        let fan = self.circle.fan + (nth as f32 - (all - 1.0) / 2.0) * 2.0 * ((SHELL * kid + 3.0) / BESIDE).asin();
        let at = BESIDE * self.scale;
        (self.pos + cam.right * (fan.cos() * at) + cam.up * (fan.sin() * at), kid, fan)
    }
}

/// What a session is to those it works with.
#[derive(Clone, Debug)]
pub struct Family {
    /// The live session that gave it its work.
    pub giver: Option<String>,
    /// How many givers there are above it.
    pub depth: usize,
    /// Its giver is open too: it goes with it.
    pub joined: bool,
    /// It gave work that goes on (or has just come back): it stays on its orbit, whoever's turn it is.
    pub gives: bool,
    pub stay_until: f64,
    /// It is parked, itself or with its giver.
    pub parked: bool,
    /// The room it takes with its own helpers round it.
    pub eff: f32,
    /// Its place among its giver's helpers, as a number and as an angle, and that angle on its way there.
    pub nth: usize,
    pub at: f32,
    off: Option<f32>,
    pub circle: Circle,
    pub plan: Plan,
    /// How much further out it goes left and right of the core.
    pub far: f32,
    pub far_target: f32,
    pub tilt: f32,
    pub rise: f32,
    pub pace: f32,
    /// The first of several givers, and how far behind it this one is: they share one orbit, evenly apart.
    pub lead: Option<(String, f32)>,
    /// The colour of the circle: a helper's.
    pub path: Option<Color>,
}

impl Default for Family {
    fn default() -> Family {
        Family {
            giver: None,
            depth: 0,
            joined: false,
            gives: false,
            stay_until: 0.0,
            parked: false,
            eff: k::HEX,
            nth: 0,
            at: 0.0,
            off: None,
            circle: Circle { moons: 0, theta: 0.0, axis: None, joined: false, now: PLAN, deep: 0.0, wide: 0.0, still: 0.0, fan: 0.0 },
            plan: PLAN,
            far: 0.0,
            far_target: 0.0,
            tilt: k::TILT,
            rise: 0.0,
            pace: 1.0,
            lead: None,
            path: None,
        }
    }
}

impl Family {
    /// It has room for moons round it on its orbit.
    pub fn roomy(&self) -> bool {
        self.gives || self.circle.moons > 0
    }

    /// The helpers joined to it take this much room each.
    pub fn take(&mut self, effs: &[f32], cam: &Cam) {
        let c = &mut self.circle;
        // Its first moon comes out on the side away from the core.
        if c.moons == 0 {
            (c.theta, c.axis) = (0.0, None);
        }
        c.moons = effs.len();
        (self.plan, self.eff) = if effs.is_empty() { (PLAN, k::HEX) } else { Plan::of(effs, self.giver.is_some(), cam) };
    }

    pub fn join(&mut self, joined: bool) {
        (self.joined, self.circle.joined) = (joined, joined);
        if !joined {
            self.off = None;
        }
    }

    /// One frame of all that changes slowly. `pos`: where it is; `side`: the parking spot it is in is on the right (1) or not (0).
    pub fn step(&mut self, dt: f32, pos: Vec3, giver: Option<&Giver>, side: Option<bool>, cam: &Cam) {
        let roomy = self.roomy();
        let by = damp(1.4, dt);
        self.far += (self.far_target - self.far) * by;
        self.tilt += (if roomy { GIVER_TILT } else { k::TILT } - self.tilt) * by;
        self.rise += (if roomy { RISE } else { 0.0 } - self.rise) * by;
        self.pace += (if roomy { GIVER_PACE } else { 1.0 } - self.pace) * by;
        let c = &mut self.circle;
        c.now.toward(&self.plan, damp(1.8, dt));
        let still = if self.parked { 1.0 } else { 0.0 };
        c.still += (still - c.still) * damp(2.6, dt);
        if (still - c.still).abs() < 0.002 {
            c.still = still;
        }
        // Towards the middle of the map.
        if let Some(right) = side {
            c.fan = if right { PI } else { 0.0 };
        }
        if c.moons > 0 {
            c.theta = (c.theta + if self.joined { SPEED2 } else { SPEED } * dt) % TAU;
            // A helper's own circle doesn't turn with where it is; its first moon comes out on the side away from its giver.
            let from = pos - giver.filter(|_| self.joined).map_or(Vec3::ZERO, |g| g.pos);
            let to = from.dot(cam.up).atan2(from.dot(cam.right));
            c.axis = Some(match c.axis {
                None => to,
                Some(a) if self.joined => a,
                Some(a) => a + turn_to(a, to) * damp(3.0, dt),
            });
        }
        if self.joined {
            self.off = Some(self.off.map_or(self.at, |off| off + (self.at - off) * damp(2.0, dt)));
        }
    }

    /// Where it is on its giver's circle, or beside its parked giver, and how large it is there.
    pub fn moon_home(&mut self, g: &Giver, cam: &Cam) -> (Vec3, f32) {
        let u = ease_in_out(g.circle.still);
        let (at, scale) = (g.moon_at(g.circle.theta + self.off.unwrap_or(0.0), cam), g.circle.now.kid * g.scale);
        if u <= 0.0 {
            return (at, scale);
        }
        let (beside, kid, fan) = g.beside(self.nth, cam);
        self.circle.fan = fan;
        (lerp3(at, beside, u), lerp(scale, kid * g.scale, u))
    }

    /// How much higher its orbit lies, and how large it is at `p` on it.
    pub fn lift(&self) -> f32 {
        self.rise + self.circle.now.rise
    }
    pub fn orbit_scale(&mut self, p: Vec3, cam: &Cam) -> f32 {
        if self.circle.now.nest > 0.01 { self.circle.fit(p, cam) } else { 1.0 }
    }
}
