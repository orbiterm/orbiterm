//! The things that move: sessions with their subagents, terminal cars, runaway boxes. Each updates itself from the frame's
//! facts (`Env`); what it needs of other things is handed in, so nothing here reaches into the world.
use super::base::*;
use super::cam::Cam;
use super::data::{AgentIn, RunawayIn, SessIn, TermIn};
use orbiterm_gpu::glam::{Mat3, Quat, Vec3};
use orbiterm_gpu::scene::Color;

/// What a frame knows.
pub struct Env<'a> {
    pub cam: &'a Cam,
    pub view0: &'a View0,
    pub now: f64,
}

/// The default view's axes: orbit planes are laid out against it.
pub struct View0 {
    pub fwd: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

impl View0 {
    pub fn new() -> View0 {
        let fwd = -spherical(1.0, k::POLAR, 0.0);
        let right = fwd.cross(Vec3::Y).normalize();
        let up = right.cross(fwd).normalize();
        View0 { fwd, right, up }
    }
    /// Plane `phi` turned in the screen plane, leaning `tilt` out of it.
    pub fn atom_quat(&self, phi: f32, tilt: f32) -> Quat {
        let u = self.right * phi.cos() + self.up * phi.sin();
        let w = (-self.right * phi.sin() + self.up * phi.cos()) * tilt.cos() + self.fwd * tilt.sin();
        let w = w.normalize();
        let n = u.cross(w).normalize();
        Quat::from_mat3(&Mat3::from_cols(u, w, n))
    }
}

pub const STATUS_COLORS: [(&str, u32); 4] = [("busy", 0xf88008), ("waiting", 0xff2e63), ("idle", 0x00e5ff), ("ended", 0x5c4d40)];
pub fn status_color(st: &str) -> Color {
    color(STATUS_COLORS.iter().find(|(k, _)| *k == st).map_or(0xf88008, |x| x.1))
}
/// The hues sessions are told apart by.
pub const HUES: [u32; 10] = [0xffb057, 0x00e5ff, 0x9d6bff, 0x3dffa8, 0xff5c8a, 0x5b8cff, 0xffd23f, 0xb8ff3d, 0xe879f9, 0xf5ebe0];

/// Where a parking spot is on the screen, in -1..1.
pub fn slot_ndc(i: usize, w: f32) -> (f32, f32) {
    let mx = clamp(1.0 - 62.0 / (w / 2.0), 0.7, 0.92);
    let rows = [0.58, 0.22, -0.14, -0.48];
    if i < 8 {
        ((if i % 2 == 1 { 1.0 } else { -1.0 }) * mx, rows[i >> 1])
    } else {
        let j = i - 8;
        let xs = [-0.3, 0.3, 0.0, -0.6, 0.6];
        (xs[j % xs.len()], if j < xs.len() { 0.8 } else { -0.62 })
    }
}

/// The point of parking spot `i`, and how many world units a pixel spans there.
pub fn park_point(cam: &Cam, i: usize) -> (Vec3, f32) {
    let (x, y) = slot_ndc(i, cam.w);
    let d = clamp(cam.dist * 0.5, 50.0, 900.0);
    let ray = (cam.unproject(x, y) - cam.pos).normalize();
    (cam.pos + ray * d, d * ray.dot(cam.fwd) / cam.focal)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeKind {
    Orbit,
    Park,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Fly,
    Drag,
    Spring,
    Locked,
}

#[derive(Clone, Debug)]
pub struct Fly {
    pub from: Vec3,
    pub from_scale: f32,
    pub t0: f64,
    pub dur: f64,
}

/// What a frame leaves for drawing a session's planet.
#[derive(Clone, Debug, Default)]
pub struct Look {
    /// The glow sprite's colour (already scaled).
    pub glow: Color,
    pub icon_opacity: f32,
    pub halo_radius: f32,
    pub halo_width: f32,
    pub halo_color: Color,
    pub halo_dashes: f32,
    pub halo_opacity: f32,
    pub orbit_visible: bool,
    pub orbit_radius: f32,
    pub orbit_opacity: f32,
    pub orbit_head: f32,
}

pub fn home_kind_of(status: &str) -> HomeKind {
    if status == "idle" || status == "waiting" { HomeKind::Park } else { HomeKind::Orbit }
}

pub struct Session {
    pub sid: String,
    pub s: SessIn,
    pub ci: usize,
    pub hue: Color,
    pub status: String,
    pub color: Color,
    pub quat: Quat,
    pub orbit_alpha: f32,
    pub pos: Vec3,
    pub prev: Vec3,
    pub vel: Vec3,
    pub home_pos: Vec3,
    pub drag_target: Vec3,
    pub drag_off: Vec3,
    pub drag_normal: Vec3,
    pub drag_point: Vec3,
    pub theta: f32,
    pub r: f32,
    pub r_target: f32,
    pub phi: f32,
    pub phi_target: f32,
    pub fresh: bool,
    pub scale: f32,
    pub home_scale: f32,
    pub home_kind: Option<HomeKind>,
    pub slot: i32,
    pub mode: Mode,
    pub fly: Fly,
    pub warp: bool,
    pub kick: f32,
    pub drones: Vec<Drone>,
    pub dying: f64,
    pub die_scale: f32,
    pub last_usage_fx: f64,
    pub visible: bool,
    pub look_out: Look,
    pub floats: Vec<Float>,
    /// Where its title and its floating texts are this frame (world), and whether they show.
    pub label_vis: bool,
    pub label_pos: Vec3,
    pub ft_pos: Vec3,
}

/// A text floating up from a session.
#[derive(Clone, Debug)]
pub struct Float {
    pub text: String,
    pub color: Color,
    pub bold: bool,
    pub t0: f64,
    pub life: f64,
}

impl Session {
    pub fn new(s: &SessIn, ci: usize, now: f64, delay: f64) -> Session {
        Session {
            sid: s.id.clone(),
            s: s.clone(),
            ci,
            hue: color(HUES[ci % HUES.len()]),
            status: s.status.clone(),
            color: status_color(&s.status),
            quat: Quat::IDENTITY,
            orbit_alpha: 0.0,
            pos: Vec3::ZERO,
            prev: Vec3::ZERO,
            vel: Vec3::ZERO,
            home_pos: Vec3::ZERO,
            drag_target: Vec3::ZERO,
            drag_off: Vec3::ZERO,
            drag_normal: Vec3::Z,
            drag_point: Vec3::ZERO,
            theta: (ci as f32 * 2.39996 + 0.6) % TAU,
            r: k::ATOM_R,
            r_target: k::ATOM_R,
            phi: 0.0,
            phi_target: 0.0,
            fresh: true,
            scale: 0.04,
            home_scale: 1.0,
            home_kind: Some(home_kind_of(&s.status)),
            slot: -1,
            mode: Mode::Fly,
            fly: Fly { from: Vec3::ZERO, from_scale: 0.04, t0: now + delay, dur: 1500.0 },
            warp: true,
            kick: 0.0,
            drones: Vec::new(),
            dying: 0.0,
            die_scale: 1.0,
            last_usage_fx: 0.0,
            visible: false,
            look_out: Look::default(),
            floats: Vec::new(),
            label_vis: false,
            label_pos: Vec3::ZERO,
            ft_pos: Vec3::ZERO,
        }
    }

    pub fn start_fly(&mut self, now: f64) {
        self.mode = Mode::Fly;
        self.fly.from = self.pos;
        self.fly.from_scale = self.scale;
        self.fly.t0 = now;
        self.fly.dur = 1400.0;
        self.warp = false;
    }

    pub fn home(&mut self, env: &Env) -> Vec3 {
        let cam = env.cam;
        if self.home_kind == Some(HomeKind::Park) && self.slot >= 0 {
            let (p, per_px) = park_point(cam, self.slot as usize);
            self.home_scale = k::PARK_HEX_PX / k::HEX * per_px;
            return p + cam.up * (wave(env.now, 760.0, self.ci as f32 * 1.7) * 1.2 * self.home_scale);
        }
        self.home_scale = 1.0;
        self.quat * Vec3::new(self.theta.cos() * self.r, self.theta.sin() * self.r, 0.0)
    }

    pub fn begin_drag(&mut self, ray: Option<super::cam::Ray>, cam: &Cam) {
        self.mode = Mode::Drag;
        self.warp = false;
        self.drag_normal = cam.fwd;
        self.drag_point = self.pos;
        self.drag_off = Vec3::ZERO;
        if let Some(h) = ray.and_then(|r| r.plane(self.pos, self.drag_normal)) {
            self.drag_off = self.pos - h;
        }
        self.drag_target = self.pos;
    }
    pub fn drag_to(&mut self, ray: super::cam::Ray) {
        if let Some(h) = ray.plane(self.drag_point, self.drag_normal) {
            self.drag_target = h + self.drag_off;
        }
    }
    pub fn end_drag(&mut self) {
        self.mode = Mode::Spring;
        self.vel = clamp_len(self.vel, 0.0, 1400.0);
    }

    /// A new state of the session: its colour follows its status and its home follows its colour. True when it must fly.
    pub fn set_session(&mut self, s: &SessIn, now: f64) -> bool {
        self.s = s.clone();
        if s.status != self.status {
            self.status = s.status.clone();
            self.color = status_color(&s.status);
        }
        let kind = home_kind_of(&s.status);
        if Some(kind) != self.home_kind {
            self.home_kind = Some(kind);
            if self.mode != Mode::Drag && self.dying == 0.0 {
                self.start_fly(now);
                return true;
            }
        }
        false
    }

    /// One frame. False when it is gone.
    pub fn update(&mut self, dt: f32, env: &Env, hovered: bool, hovered_drone: Option<&str>) -> bool {
        let now = env.now;
        self.r += (self.r_target - self.r) * damp(1.6, dt);
        self.phi += (self.phi_target - self.phi) * damp(1.4, dt);
        self.quat = env.view0.atom_quat(self.phi, k::TILT);
        self.kick = (self.kick - dt * 1.6).max(0.0);
        let ended = self.status == "ended";
        let omega = 0.42 * (k::ATOM_R / self.r).sqrt() * (if ended { 0.3 } else { 1.0 }) * (1.0 + self.kick * 1.2);
        self.theta = (self.theta + omega * dt) % TAU;
        let h = self.home(env);
        self.home_pos = h;
        self.prev = self.pos;

        if self.dying != 0.0 {
            let u = clamp(((now - self.dying) / 700.0) as f32, 0.0, 1.0);
            self.scale = self.die_scale * (1.0 - ease_out(u));
            if u >= 1.0 {
                return false;
            }
        } else if self.mode == Mode::Drag {
            self.pos = lerp3(self.pos, self.drag_target, damp(18.0, dt));
        } else if self.mode == Mode::Spring {
            let (kk, c) = (34.0f32, 2.0 * 0.68 * 34.0f32.sqrt());
            let acc = (h - self.pos) * kk - self.vel * c;
            self.vel += acc * dt;
            self.pos += self.vel * dt;
            self.scale += (self.home_scale - self.scale) * damp(5.0, dt);
            if self.pos.distance(h) < 0.4 * self.home_scale && self.vel.length() < 4.0 {
                self.mode = Mode::Locked;
            }
        } else if self.mode == Mode::Fly {
            let u = clamp(((now - self.fly.t0) / self.fly.dur) as f32, 0.0, 1.0);
            let e = ease_in_out(u);
            let w = if self.warp { ease_out(u) } else { e };
            self.pos = lerp3(self.fly.from, h, w);
            self.scale = lerp(self.fly.from_scale, self.home_scale, w);
            if u >= 1.0 {
                self.mode = Mode::Locked;
                self.warp = false;
            }
        } else {
            self.pos = h;
            self.scale = self.home_scale;
        }
        if dt > 0.0 && self.mode != Mode::Spring {
            self.vel = lerp3(self.vel, (self.pos - self.prev) / dt, damp(12.0, dt));
        }
        self.visible = !(self.mode == Mode::Fly && now < self.fly.t0);
        self.update_look(now, hovered);
        self.update_orbit_ring(dt);
        let me = (self.pos, self.scale, self.visible);
        self.drones.retain_mut(|d| d.update(now, me, env.cam, hovered_drone == Some(d.ag.id.as_str())));
        true
    }

    fn update_look(&mut self, now: f64, hovered: bool) {
        let st = self.status.as_str();
        let mut g = match st {
            "busy" => 0.6 + 0.2 * wave(now, 280.0, 0.0),
            "waiting" => 0.45 + 0.55 * (0.5 + 0.5 * wave(now, 160.0, 0.0)),
            "idle" => 0.45,
            _ => 0.1,
        };
        g += self.kick * 0.6 + if hovered { 0.4 } else { 0.0 };
        let busy = st == "busy";
        self.look_out = Look {
            glow: self.color.scale(1.7 * g),
            icon_opacity: if st == "ended" { 0.5 } else { 1.0 },
            halo_radius: k::HEX * if busy { 1.62 } else { 1.8 },
            halo_width: if busy { 1.1 } else { 1.3 },
            halo_color: self.color.scale(1.4),
            halo_dashes: if busy { 16.0 } else { 0.0 },
            halo_opacity: if busy {
                0.5
            } else if st == "idle" {
                0.2 + 0.3 * (0.5 + 0.5 * wave(now, 900.0, 0.0))
            } else if st == "waiting" {
                0.65
            } else {
                0.0
            },
            ..std::mem::take(&mut self.look_out)
        };
    }

    fn update_orbit_ring(&mut self, dt: f32) {
        let want = if self.home_kind == Some(HomeKind::Orbit) && self.dying == 0.0 { if self.status == "ended" { 0.18 } else { 0.55 } } else { 0.0 };
        self.orbit_alpha += (want - self.orbit_alpha) * damp(3.0, dt);
        let l = &mut self.look_out;
        l.orbit_visible = self.orbit_alpha > 0.01;
        l.orbit_radius = self.r;
        l.orbit_opacity = self.orbit_alpha;
        l.orbit_head = self.theta;
    }

    pub fn die(&mut self, now: f64) {
        self.dying = now;
        self.die_scale = self.scale;
        for d in &mut self.drones {
            if d.dying == 0.0 {
                d.dying = now;
            }
        }
    }
}

/// A subagent: a small violet hexagon circling its session like a moon.
pub struct Drone {
    pub ag: AgentIn,
    pub born: f64,
    pub dying: f64,
    pub idx: usize,
    pub count: usize,
    pub phase: f64,
    pub last_now: f64,
    pub pos: Vec3,
    pub scale: f32,
    pub opacity: f32,
    pub visible: bool,
    pub label_visible: bool,
    pub label_pos: Vec3,
    pub label_hovered: bool,
    pub state: u8,
}

impl Drone {
    pub fn new(owner_pos: Vec3, a: &AgentIn, now: f64) -> Drone {
        Drone {
            ag: a.clone(),
            born: now,
            dying: 0.0,
            idx: 0,
            count: 1,
            phase: 0.0,
            last_now: 0.0,
            pos: owner_pos,
            scale: 0.001,
            opacity: 1.0,
            visible: false,
            label_visible: false,
            label_pos: Vec3::ZERO,
            label_hovered: false,
            state: 0,
        }
    }
    pub fn parked(&self) -> bool {
        self.ag.parked && !self.ag.running
    }
    pub fn update(&mut self, now: f64, owner: (Vec3, f32, bool), cam: &Cam, hovered: bool) -> bool {
        let (opos, s, ovis) = owner;
        let ring = if self.count > 7 { (self.idx % 2) as f32 * 14.0 } else { 0.0 };
        let parked = self.parked();
        // The orbit angle is accumulated, so a parked drone stands where it was and goes on from there when it wakes.
        if self.last_now == 0.0 {
            self.phase = now;
        } else if !parked {
            self.phase += now - self.last_now;
        }
        self.last_now = now;
        let ang = self.idx as f32 / self.count.max(1) as f32 * TAU + turned(self.phase, 9000.0);
        let rx = (k::HEX + 46.0 + ring) * s;
        let ry = (k::HEX + 24.0 + ring * 0.6) * s;
        self.pos = opos + cam.right * (ang.cos() * rx) + cam.up * (ang.sin() * ry) + cam.fwd * (ang.sin() * 16.0 * s);
        if parked {
            self.pos += cam.up * (wave(now, 760.0, self.idx as f32 * 1.7) * 1.2 * s);
        }
        let mut sc = ease_out(clamp(((now - self.born) / 500.0) as f32, 0.0, 1.0));
        if self.dying != 0.0 {
            let u = clamp(((now - self.dying) / 600.0) as f32, 0.0, 1.0);
            sc *= 1.0 - u;
            if u >= 1.0 {
                return false;
            }
        }
        let running = self.ag.running;
        self.state = if running { 0 } else if parked { 1 } else { 2 };
        self.visible = ovis;
        self.scale = (s * sc).max(0.001);
        self.opacity = if running { 1.0 } else if parked { 0.55 } else { 0.7 };
        self.label_hovered = hovered;
        self.label_visible = ovis && self.dying == 0.0 && (hovered || parked);
        self.label_pos = self.pos - cam.up * (k::DRONE_HEX * 1.2 * s);
        true
    }
}

pub const LEFT_CAR: u32 = 0xffa040;
pub const ICE: u32 = 0x8fd3ff;

#[derive(Clone, Debug)]
pub struct ShipFly {
    pub t0: f64,
    pub from: Vec3,
    pub from_q: Quat,
    pub from_scale: f32,
}

/// A terminal car (the code calls them ships).
pub struct Ship {
    pub id: String,
    pub t: TermIn,
    pub home_kind: Option<&'static str>,
    pub slot: i32,
    pub fly: Option<ShipFly>,
    pub parked_at: f64,
    pub theta: f32,
    pub speed: f32,
    pub lift: f32,
    pub base: f32,
    pub grow: f32,
    pub size: f32,
    pub pos: Vec3,
    pub quat: Quat,
    pub dying: f64,
    pub i: usize,
    pub thrust: f32,
}

impl Ship {
    pub fn new(t: &TermIn, i: usize) -> Ship {
        Ship {
            id: t.id.clone(),
            t: t.clone(),
            home_kind: None,
            slot: -1,
            fly: None,
            parked_at: 0.0,
            theta: 0.0,
            speed: 0.0,
            lift: 0.0,
            base: LANE_SIZE,
            grow: 0.01,
            size: 0.01,
            pos: Vec3::ZERO,
            quat: Quat::IDENTITY,
            dying: 0.0,
            i,
            thrust: 0.0,
        }
    }
    pub fn on_lane(&self) -> bool {
        self.dying == 0.0 && self.home_kind == Some("lane")
    }
    /// Where it belongs now (position, turn) and the size there.
    fn home(&mut self, dt: f32, now: f64, cam: &Cam) -> (Vec3, Quat, f32) {
        let i = self.i as f32;
        if self.home_kind == Some("park") && self.slot >= 0 {
            // Its nose toward the middle of the view, turned to show the front and a little of the roof, hovering a little.
            let (mut p, per_px) = park_point(cam, self.slot as usize);
            p += cam.up * (wave(now, 900.0, i * 1.7) * 2.0 * per_px);
            let side = if slot_ndc(self.slot as usize, cam.w).0 > 0.0 { -1.0 } else { 1.0 };
            let q = cam.quat() * Quat::from_axis_angle(Vec3::X, 0.24) * Quat::from_axis_angle(Vec3::Y, side * (1.05 + 0.08 * wave(now, 2600.0, i)));
            return (p, q, k::PARK_CAR_PX / k::CAR_LENGTH * per_px);
        }
        let run = self.t.running;
        let cruise = if run { 0.09 + (self.t.cpu / 60.0).min(1.0) * 0.16 } else { 0.0 };
        self.speed += (cruise - self.speed) * damp(1.2, dt);
        self.theta = (self.theta + self.speed * dt) % TAU;
        self.lift += ((if run { LANE_LIFT } else { 0.0 }) - self.lift) * damp(1.5, dt);
        let bob = wave(now, 900.0, i * 1.7) * 1.4;
        let p = Vec3::new(self.theta.cos() * LANE_R, LANE_Y + self.lift + bob, self.theta.sin() * LANE_R);
        // looking along the way it goes; banks into the curve
        let z = Vec3::new(self.theta.sin(), 0.0, -self.theta.cos());
        let x = Vec3::Y.cross(z).normalize();
        let y = z.cross(x);
        let q = Quat::from_mat3(&Mat3::from_cols(x, y, z)) * Quat::from_axis_angle(Vec3::Z, -0.35 * (self.speed / 0.12).min(1.0));
        (p, q, LANE_SIZE)
    }
    pub fn update(&mut self, dt: f32, now: f64, cam: &Cam) -> bool {
        let run = self.t.running && self.dying == 0.0;
        if self.dying == 0.0 {
            let (hp, hq, size) = self.home(dt, now, cam);
            if let Some(f) = self.fly.clone() {
                let u = clamp(((now - f.t0) / SHIP_FLY_MS) as f32, 0.0, 1.0);
                let e = ease_in_out(u);
                self.pos = lerp3(f.from, hp, e);
                self.quat = f.from_q.slerp(hq, e);
                self.base = lerp(f.from_scale, size, e);
                if u >= 1.0 {
                    self.fly = None;
                }
            } else {
                self.pos = hp;
                self.quat = hq;
                self.base = size;
            }
        }
        self.grow += ((if self.dying != 0.0 { 0.0 } else { 1.0 }) - self.grow) * damp(if self.dying != 0.0 { 24.0 } else { 3.5 }, dt);
        self.size = (self.base * self.grow).max(0.01);
        let want = if self.fly.is_some() && self.dying == 0.0 {
            0.6
        } else if run {
            0.55 + 0.2 * wave(now, 80.0, self.i as f32) + (self.t.cpu / 200.0).min(0.3)
        } else {
            0.04
        };
        self.thrust += (want - self.thrust) * damp(6.0, dt);
        !(self.dying != 0.0 && self.grow < 0.02)
    }
}

/// A runaway process: a blue box tumbling round a wide orbit of its own, on fire.
pub struct BlueBox {
    pub k: String,
    pub r: RunawayIn,
    pub theta: f32,
    pub tilt: f32,
    pub spin: f32,
    pub pos: Vec3,
    pub grow: f32,
    pub dying: f64,
    pub enter: Option<(f64, Vec3)>,
    pub trail: Vec<Vec3>,
    pub trail_n: usize,
    pub trail_at: f64,
    pub rot: Vec3,
    pub lamp: bool,
    pub blue: [f32; 3],
}

impl BlueBox {
    pub fn new(r: &RunawayIn, now: f64, rng: &mut Rng) -> BlueBox {
        let from = spherical(BOX_R * 3.2, 0.9 + rng.next() * 0.6, rng.next() * TAU);
        BlueBox {
            k: format!("{}:{}", r.pid, r.started),
            r: r.clone(),
            theta: rng.next() * TAU,
            tilt: 0.35 + rng.next() * 0.3,
            spin: rng.next() * TAU,
            pos: from,
            grow: 0.0,
            dying: 0.0,
            enter: Some((now, from)),
            trail: vec![Vec3::ZERO; 24],
            trail_n: 0,
            trail_at: 0.0,
            rot: Vec3::ZERO,
            lamp: true,
            blue: [0.05, 0.14, 0.55],
        }
    }
    pub fn orbit_at(&self, theta: f32) -> Vec3 {
        let s = theta.sin() * BOX_R;
        Vec3::new(theta.cos() * BOX_R, s * self.tilt.sin(), s * self.tilt.cos())
    }
    pub fn update(&mut self, dt: f32, now: f64) -> bool {
        self.grow += ((if self.dying != 0.0 { 0.0 } else { 1.0 }) - self.grow) * damp(if self.dying != 0.0 { 10.0 } else { 2.0 }, dt);
        if self.dying != 0.0 && self.grow < 0.03 {
            return false;
        }
        let heat = (self.r.cpu / 100.0).min(1.0);
        self.theta = (self.theta + (0.05 + heat * 0.07) * dt) % TAU;
        self.pos = self.orbit_at(self.theta);
        if let Some((t0, from)) = self.enter {
            let u = clamp(((now - t0) / BOX_ENTER_MS) as f32, 0.0, 1.0);
            if u >= 1.0 {
                self.enter = None;
            } else {
                self.pos = lerp3(from, self.pos, ease_out(u));
            }
        }
        // Where it has been, for its tail: a point every 90 ms, about two seconds of its way.
        if now - self.trail_at > 90.0 {
            self.trail_at = now;
            self.trail.pop();
            self.trail.insert(0, self.pos);
            self.trail_n = (self.trail_n + 1).min(self.trail.len());
        }
        self.rot = (self.rot + Vec3::new(dt * (0.9 + heat), dt * 0.45, dt * (0.55 + heat * 0.6))) % TAU;
        let flick = 0.75 + 0.25 * wave(now, 55.0, self.spin) * wave(now, 23.0, self.spin * 2.0);
        self.blue = [0.05 + 0.2 * heat * flick, 0.14, 0.55];
        self.lamp = wave(now, 260.0, self.spin) > -0.3;
        true
    }
}
