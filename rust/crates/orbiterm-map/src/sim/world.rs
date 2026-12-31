//! Everything on the map and what happens to it: sessions, stations, cars, boxes, effects, the camera's shots and the pointer.
mod camera;
mod cine;
mod draw;
mod effects;
mod frame;
mod news;
mod pointer;
mod sessions;

use super::base::*;
use super::cam::*;
use super::colors::{AGENT, CATS, Colors, VIOLET};
use super::data::*;
use super::fx::Fx;
use super::nodes::*;
use super::plan::{Plan, View0};
use orbiterm_gpu::glam::{Vec2, Vec3};
use orbiterm_gpu::scene::Color;
use orbiterm_ui::fmt::{tokens, usd};
use std::collections::{HashMap, HashSet};

pub const HOT: u32 = 0xff3b1f;
pub const EMBER: u32 = 0xffb057;

/// The colours of the theme the effects use.
#[derive(Clone, Debug)]
pub struct Pal {
    pub accent: Color,
    /// The theme's tint of '#fff0e0'.
    pub warm_white: Color,
    pub txt2: Color,
    pub soft: Color,
    pub colors: Colors,
}
impl Default for Pal {
    fn default() -> Self {
        Pal { accent: color(0xff8800), warm_white: color(0xfff0e0), txt2: color(0xb8aa99), soft: color(0xffb057), colors: Colors::default() }
    }
}

pub struct Station {
    pub c: &'static str,
    pub i: usize,
    pub col: Color,
    pub pos: Vec3,
    pub hit_at: f64,
    pub last: String,
    pub live: i64,
    pub count: i64,
    // What the frame leaves for the model.
    pub core_emissive: f32,
    pub core_rot_y: f32,
    pub core_y: f32,
    pub ring_rot_y: f32,
    pub ring_rot_x: f32,
    pub ring2_rot_z: f32,
    pub halo_opacity: f32,
    pub halo_scale: f32,
    pub label_pos: Vec3,
    /// A call is there, or came a moment ago.
    pub lit: bool,
}

/// What an effect points at.
#[derive(Clone, Debug)]
pub enum Ref {
    Sun,
    Session(String),
    Drone(String, String),
    Station(usize),
    Fixed(Vec3, f32),
}

struct Bolt {
    a: Ref,
    b: Ref,
    col: Color,
    t0: f64,
    dur: f64,
    size: f32,
    dir: i32,
    text: String,
    ok: Option<bool>,
    /// A bolt with a label: its text, colour, and where and how strong it is drawn this frame.
    label: Option<(String, Color)>,
}

pub struct BoltLabel {
    pub text: String,
    pub color: Color,
    pub pos: Vec3,
    pub opacity: f32,
}

struct Spark {
    p: Vec3,
    v: Vec3,
    t0: f64,
    life: f64,
    col: Color,
}

struct Ripple {
    node: Ref,
    col: Color,
    max_r: f32,
    life: f64,
    t0: f64,
    face: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hover {
    Session(String),
    Drone(String, String),
    Station(usize),
    Ship(String),
    Box(String),
}

pub struct Press {
    pub h: Hover,
    pub x: f32,
    pub y: f32,
    pub moved: bool,
}

/// What the map asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Open(String),
    OpenTerminal(String),
    OpenDanger { pid: Option<i64>, left: bool },
}

#[derive(Clone, Debug)]
pub struct Cine {
    pub kind: &'static str,
    pub key: String,
    pub style: &'static str,
    pub t0: f64,
    pub until: f64,
    pub ang: f32,
    pub prev: Option<Vec3>,
    pub alarm: bool,
}

/// What the app says of where the map is.
#[derive(Clone, Debug)]
pub struct Act {
    pub visible: bool,
    pub focused: bool,
    pub saver: bool,
    /// There is no graphics card: the processor draws, at the power saver's rate and sharpness.
    pub slow: bool,
    pub covered: bool,
    pub until: f64,
}

pub struct World {
    pub cam: Cam,
    pub view0: View0,
    pub pal: Pal,
    pub fx: Fx,
    pub act: Act,
    pub sessions: Vec<Session>,
    pub ships: Vec<Ship>,
    pub boxes: Vec<BlueBox>,
    pub stations: Vec<Station>,
    pub hover: Option<Hover>,
    pub press: Option<Press>,
    pub mouse: Option<Vec2>,
    pub cine: Option<Cine>,
    pub cine_on: bool,
    pub flight: Option<Flight>,
    pub shake: Shake,
    pub out: Vec<Out>,
    pub state: Option<StateIn>,
    pub core_num: f32,
    pub heat: f32,
    pub view_ready: bool,
    pub booted: bool,
    pub last_input: f64,
    pub pending_follow: Option<String>,
    pub bolt_labels: Vec<BoltLabel>,
    rng: Rng,
    /// Each session's number, which gives it its colour; the app says them first (`Hub::number`).
    pub color_idx: HashMap<String, usize>,
    dismissed: HashMap<String, f64>,
    gone: HashMap<String, f64>,
    killed: HashMap<String, f64>,
    slot_owner: Vec<Option<String>>,
    home_slot: HashMap<String, usize>,
    wires: HashMap<String, (f64, u32)>,
    bolts: Vec<Bolt>,
    sparks: Vec<Spark>,
    ripples: Vec<Ripple>,
    ship_seq: usize,
}

impl World {
    pub fn new() -> World {
        let stations = CATS
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let a = -PI / 2.0 + i as f32 / CATS.len() as f32 * TAU;
                let pos = Vec3::new(a.cos() * k::STATION_R, 11.0, a.sin() * k::STATION_R);
                Station {
                    c,
                    i,
                    col: color(Colors::default().tools[i]),
                    pos,
                    hit_at: 0.0,
                    last: String::new(),
                    live: 0,
                    count: 0,
                    core_emissive: 0.75,
                    core_rot_y: 0.0,
                    core_y: 11.0,
                    ring_rot_y: 0.0,
                    ring_rot_x: 1.15,
                    ring2_rot_z: 0.0,
                    halo_opacity: 0.2,
                    halo_scale: 50.0,
                    label_pos: pos,
                    lit: false,
                }
            })
            .collect();
        World {
            cam: Cam::default(),
            view0: View0::new(Plan::Atom),
            pal: Pal::default(),
            fx: Fx::default(),
            act: Act { visible: true, focused: true, saver: false, slow: false, covered: false, until: 0.0 },
            sessions: Vec::new(),
            ships: Vec::new(),
            boxes: Vec::new(),
            stations,
            hover: None,
            press: None,
            mouse: None,
            cine: None,
            cine_on: true,
            flight: None,
            shake: Shake::default(),
            out: Vec::new(),
            state: None,
            core_num: 0.0,
            heat: 0.2,
            view_ready: false,
            booted: false,
            last_input: 0.0,
            pending_follow: None,
            bolt_labels: Vec::new(),
            rng: Rng::new(0x9e3779b97f4a7c15),
            color_idx: HashMap::new(),
            dismissed: HashMap::new(),
            gone: HashMap::new(),
            killed: HashMap::new(),
            slot_owner: Vec::new(),
            home_slot: HashMap::new(),
            wires: HashMap::new(),
            bolts: Vec::new(),
            sparks: Vec::new(),
            ripples: Vec::new(),
            ship_seq: 0,
        }
    }

    /// The theme's colours, and how it lays the sessions out: another way takes the camera home.
    pub fn paint(&mut self, pal: Pal, plan: Plan, now: f64) {
        for (s, hex) in self.stations.iter_mut().zip(pal.colors.tools) {
            s.col = color(hex);
        }
        for s in &mut self.sessions {
            s.hue = pal.colors.session(s.ci);
            s.color = pal.colors.state_color(&s.status);
        }
        self.pal = pal;
        if plan != self.cam.plan {
            self.cam.plan = plan;
            self.view0 = View0::new(plan);
            self.assign_orbits(now);
            if self.view_ready {
                self.cam.fit = self.cam.fit_distance();
                self.reset_view(now);
            }
        }
    }

    // ---------- look-ups ----------
    pub fn si(&self, id: &str) -> Option<usize> {
        self.sessions.iter().position(|s| s.sid == id)
    }
    fn color_index(&mut self, sid: &str) -> usize {
        let n = self.color_idx.len();
        *self.color_idx.entry(sid.to_string()).or_insert(n)
    }
    /// Where an effect's end is, how big its owner is, and whether it is gone.
    fn ref_at(&self, r: &Ref) -> (Vec3, f32, bool) {
        match r {
            Ref::Sun => (Vec3::ZERO, 1.0, false),
            Ref::Fixed(p, s) => (*p, *s, false),
            Ref::Station(i) => (self.stations[*i].pos, 1.0, false),
            Ref::Session(id) => match self.si(id) {
                Some(i) if self.sessions[i].dying == 0.0 => (self.sessions[i].pos, self.sessions[i].scale, false),
                _ => (Vec3::ZERO, 1.0, true),
            },
            Ref::Drone(sid, aid) => match self.si(sid).and_then(|i| self.sessions[i].drones.iter().find(|d| d.ag.id == *aid).map(|d| (i, d))) {
                Some((i, d)) if d.dying == 0.0 && self.sessions[i].dying == 0.0 => (d.pos, self.sessions[i].scale, false),
                _ => (Vec3::ZERO, 1.0, true),
            },
        }
    }

    // ---------- time and power ----------
    pub fn poke(&mut self, now: f64, ms: f64) {
        self.act.until = now + ms;
    }
    pub fn target_fps(&self, now: f64) -> f32 {
        let moving = self.press.is_some() || self.flight.is_some();
        let fps = if moving || (self.act.focused && !self.act.covered) || now < self.act.until { FRONT.fps } else { BEHIND.fps };
        if self.act.slow || (self.act.saver && !moving) { fps.min(SAVER.fps) } else { fps }
    }
    pub fn want_dpr(&self, device: f32) -> f32 {
        let d = if (!self.act.saver || self.act.focused) && !self.act.covered { FRONT.dpr } else { BEHIND.dpr };
        d.min(if self.act.saver || self.act.slow { SAVER.dpr } else { d }).min(device)
    }

    pub fn resize(&mut self, w: f32, h: f32, dpr: f32, now: f64) {
        self.cam.w = w.max(200.0);
        self.cam.h = h.max(160.0);
        self.cam.dpr = dpr;
        self.cam.update();
        self.cam.fit = self.cam.fit_distance();
        if !self.view_ready {
            self.view_ready = true;
            self.intro(now);
        }
        self.cam.update();
    }
}
