//! The bridge of particles between a chat and the chat it gave work to: when it is born, flows, rests and ends. It is there as
//! long as both chats are, brighter and flowing while the helper works, quiet while it doesn't. How it looks: `parts/bridge.rs`.
use super::base::*;
use super::nodes::Session;
use orbiterm_gpu::glam::Vec3;
use orbiterm_gpu::scene::Color;

const BIRTH_MS: f64 = 3000.0;
const PULSE_MS: f64 = 1300.0;
const LEAVE_MS: f64 = 1800.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Live,
    /// The helper chat closed: it goes back into the giver (the helper's own flight does the moving).
    Close,
    /// The giver went first, or the helper's AI quit: the bridge just loosens.
    Leave,
}

/// What a frame leaves for drawing it. 0..1 where nothing else is said.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flow {
    /// The giver and the helper: where, and their scales.
    pub a: Vec3,
    pub scale_a: f32,
    pub b: Vec3,
    pub scale_b: f32,
    /// A helper going back dims as it shrinks.
    pub dim_b: f32,
    /// Seconds since it was born.
    pub time: f32,
    pub phase: f32,
    pub birth: f32,
    pub wait: f32,
    /// How far the answer is on its way back; below 0: none is.
    pub pulse: f32,
    pub dissolve: f32,
    pub swell: f32,
    pub appear: f32,
    pub gain: f32,
}

pub struct Bridge {
    pub id: u64,
    giver: String,
    helper: String,
    pub hues: [Color; 2],
    stage: Stage,
    stage_at: f64,
    t0: f64,
    last: f64,
    birth_ms: f64,
    speed: f32,
    waiting: bool,
    /// The helper works; `rest` follows: 1 while it doesn't.
    on: bool,
    rest: f32,
    /// Its answer runs back into the giver from then on.
    answer_at: Option<f64>,
    pub flow: Flow,
}

#[derive(Default)]
pub struct Bridges {
    pub list: Vec<Bridge>,
    /// The system asks for less motion.
    pub reduced: bool,
    /// Until when something is on its way that wants every frame.
    pub until: f64,
    seq: u64,
}

impl Bridges {
    /// After every state from the app: which helpers have a bridge, and whether they work. `instant`: the map is just starting, so
    /// what is joined already is shown at once, without its birth.
    pub fn sync(&mut self, sessions: &[Session], now: f64, instant: bool) {
        for n in sessions {
            let giver = n.fam.giver.as_ref().filter(|_| n.fam.joined && n.dying == 0.0).and_then(|g| sessions.iter().find(|s| s.sid == *g && s.dying == 0.0));
            let Some(b) = self.list.iter_mut().find(|b| b.stage == Stage::Live && b.helper == n.sid) else {
                if let Some(g) = giver {
                    self.seq += 1;
                    let b = Bridge::new(self.seq, g, n, now, instant || self.reduced, self.reduced);
                    self.until = self.until.max(now + b.birth_ms + 400.0);
                    self.list.push(b);
                }
                continue;
            };
            b.waiting = n.status == "waiting";
            let more = if n.dying != 0.0 {
                b.end(Stage::Close, now);
                2800.0
            } else if giver.is_none() {
                b.end(Stage::Leave, now);
                LEAVE_MS + 200.0
            } else {
                b.work(n.on_job(), now, self.reduced)
            };
            self.until = self.until.max(now + more);
        }
        for b in self.list.iter_mut().filter(|b| b.stage == Stage::Live && !sessions.iter().any(|n| n.sid == b.helper)) {
            b.end(Stage::Leave, now);
            self.until = self.until.max(now + LEAVE_MS + 200.0);
        }
    }

    pub fn update(&mut self, sessions: &[Session], now: f64) {
        let reduced = self.reduced;
        self.list.retain_mut(|b| b.update(sessions, now, reduced));
    }
}

impl Bridge {
    fn new(id: u64, giver: &Session, helper: &Session, now: f64, instant: bool, reduced: bool) -> Bridge {
        let (on, waiting) = (helper.on_job(), helper.status == "waiting");
        Bridge {
            id,
            giver: giver.sid.clone(),
            helper: helper.sid.clone(),
            hues: [giver.hue, helper.hue],
            stage: Stage::Live,
            stage_at: now,
            t0: now,
            last: now,
            birth_ms: if instant { 0.0 } else { BIRTH_MS },
            speed: if reduced { 0.0 } else { 0.15 },
            waiting,
            on,
            rest: if on { 0.0 } else { 1.0 },
            answer_at: None,
            flow: Flow { a: giver.pos, scale_a: 1.0, b: helper.pos, scale_b: 1.0, dim_b: 1.0, wait: if waiting { 1.0 } else { 0.0 }, pulse: -1.0, ..Flow::default() },
        }
    }

    /// The helper went to work, or finished its turn: then its answer runs back into the giver. How long that takes in ms.
    fn work(&mut self, on: bool, now: f64, reduced: bool) -> f64 {
        let done = std::mem::replace(&mut self.on, on) && !on && !reduced;
        if done {
            self.answer_at = Some(now);
            return PULSE_MS + 1000.0;
        }
        0.0
    }

    fn end(&mut self, how: Stage, now: f64) {
        (self.stage, self.stage_at) = (how, now);
    }

    /// One frame. False when it is gone.
    fn update(&mut self, sessions: &[Session], now: f64, reduced: bool) -> bool {
        let dt = clamp(((now - self.last) / 1000.0) as f32, 0.0, 0.3);
        self.last = now;
        let f = &mut self.flow;
        // The giver's place is kept once it is going; the helper's is followed to its end (it flies into the giver).
        if let Some(g) = sessions.iter().find(|s| s.sid == self.giver && s.dying == 0.0) {
            (f.a, f.scale_a) = (g.pos, g.scale);
        }
        if let Some(h) = sessions.iter().find(|s| s.sid == self.helper) {
            (f.b, f.scale_b) = (h.pos, h.scale);
            f.dim_b = if h.dying != 0.0 { clamp(h.scale / h.die_scale.max(0.001) * 1.6, 0.0, 1.0) } else { 1.0 };
        }
        let (age, st) = (now - self.t0, now - self.stage_at);
        let part = |ms: f64, of: f64| clamp((ms / of) as f32, 0.0, 1.0);
        f.appear = part(age, if reduced { 400.0 } else { 500.0 });
        f.birth = if self.birth_ms > 0.0 { part(age, self.birth_ms) } else { 1.0 };

        // Calm: working flows at a gentle pace; waiting slows and thins it; at rest it barely moves, and is dimmer.
        let waiting = self.waiting && self.stage == Stage::Live;
        f.wait += (if waiting { 1.0 } else { 0.0 } - f.wait) * damp(3.0, dt);
        self.rest += (if self.on { 0.0 } else { 1.0 } - self.rest) * damp(1.6, dt);
        let since = self.answer_at.map_or(f64::INFINITY, |at| now - at);
        let target = if reduced {
            0.0
        } else if since < PULSE_MS {
            0.2
        } else {
            (0.15 - 0.105 * f.wait) * (1.0 - 0.75 * self.rest)
        };
        self.speed += (target - self.speed) * damp(2.2, dt);
        f.phase += self.speed * dt;
        f.time = if reduced { 0.0 } else { (age / 1000.0) as f32 };
        f.pulse = if since < PULSE_MS { ease_in_out(part(since, PULSE_MS)) } else { -1.0 };
        f.swell = if since < PULSE_MS + 1000.0 { (PI * part(since - PULSE_MS * 0.85, 800.0)).sin() } else { 0.0 };
        f.dissolve = match self.stage {
            Stage::Live => 0.0,
            Stage::Close => part(st - 900.0, 1100.0),
            Stage::Leave => part(st, if reduced { 700.0 } else { LEAVE_MS }),
        };
        f.gain = 1.0 - 0.35 * self.rest;
        f.dissolve < 1.0
    }
}
