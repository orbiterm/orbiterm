//! Viktoria's behaviour: where she walks, what she says, when she jumps, falls, sleeps or sulks. Pure state in page pixels
//! (y down, feet at `pos`); the figure itself is behind `Rig`.

mod acts;
mod body;
mod frame;
mod ground;
mod news;
mod talk;
mod values;
mod ways;

use acts::*;
use ground::*;
use talk::*;
use values::*;
use crate::rig::{HeadPts, MotionDef, Rig};
use chrono::Timelike;
use orbiterm_base::i18n;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const TARGET_HEIGHT: f64 = 240.0;
const MIN_STAND_Y: f64 = 175.0;
const EDGE_MARGIN: f64 = 76.0;
const GRAVITY: f64 = 1450.0;
const CROSSFADE_SEC: f64 = 0.25;
const MOTION_FADE_OUT: f64 = 0.4;

const FIRST_GREETINGS: [&str; 3] = ["mascot.l.lonely", "mascot.l.missed", "mascot.l.here"];
const GREETINGS: [&str; 5] = ["mascot.l.hear", "mascot.l.special", "mascot.l.happy", "mascot.l.real", "mascot.l.yare"];
// Only from 23:00 to 04:59 local time; half of the random greetings then come from here.
const LATE_NIGHT: [&str; 2] = ["mascot.l.up", "mascot.l.late"];
const CHEEKY_BUBBLES: [&str; 5] = ["mascot.l.oops", "mascot.l.what", "mascot.l.mind", "mascot.l.looking", "mascot.l.shiny"];
const OUCH: [&str; 3] = ["mascot.l.ouch1", "mascot.l.ouch2", "mascot.l.ouch3"];
const GRAB_LINES: [&str; 3] = ["mascot.l.grab1", "mascot.l.grab2", "mascot.l.grab3"];
const LINE_BACK: &str = "mascot.l.back";
const LINE_WAITING: &str = "mascot.l.waiting";
const LINE_SUCCESS: &str = "mascot.l.success";
const LINE_BUG: &str = "mascot.l.bug";
const LINE_SLEEP: &str = "mascot.l.sleep";
const LINE_TYPING: &str = "mascot.l.typing";

/// Names of the clips the page asks for; probed once when the figure is loaded.
const ANIM_NAMES: [&str; 12] = ["idle", "walk", "jump", "fall", "land", "sit", "wave", "point", "surprised", "cheer", "sleep", "press"];
const MOTION_KEYS: [&str; 12] = ["greet", "hello", "idle2", "spin", "fidget1", "fidget2", "wave2", "pose", "wink", "kiss", "walk2", "heart"];
const FIDGETS: [&str; 2] = ["fidget1", "fidget2"];
const FIDGET_EVERY: [f64; 2] = [20.0, 45.0];
const IDLE_SWITCH_EVERY: [f64; 2] = [15.0, 30.0];
const SUCCESS_THEN_HEART: f64 = 0.4;
const SETTINGS_PANES: [&str; 4] = ["appearance", "chats", "shortcuts", "general"];
const STREAK_MARKS: [i64; 8] = [3, 5, 7, 10, 15, 25, 50, 100];

const CLIMB_STEP: f64 = 12.0;
const ARC_REACH: f64 = 220.0;
const ARC_APEX: f64 = 28.0;
const ARC_VX: f64 = 600.0;
const THROW_MIN: f64 = 150.0;
const THROW_MAX: f64 = 3500.0;

// Crazy's round-robin order: nav, term, jump, window, screen, typing, bubble.
const RR_COUNT: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Idle,
    Point,
    Sit,
    Alert,
    Cheer,
    Sleep,
    Tap,
}

struct Pos {
    x: f64,
    y: f64,
    tx: f64,
    ty: f64,
    facing_left: bool,
}

#[derive(Clone, Copy)]
struct Arc {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    vy0: f64,
    big_t: f64,
    t: f64,
}

struct Phys {
    active: bool,
    vx: f64,
    vy: f64,
    is_drop: bool,
    thrown: bool,
    arc: Option<Arc>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GrabState {
    React,
    Leap,
    Hold,
}

#[derive(Clone)]
struct Grab {
    state: GrabState,
    cx: f64,
    cy: f64,
    t0: f64,
    until: f64,
    off: (f64, f64),
    big_t: f64,
    t: f64,
    t0h: f64,
    dur: f64,
    ax: f64,
    ay: f64,
}

#[derive(Clone)]
struct Hide {
    id: String,
    line: String,
    until: f64,
    at: f64,
    stage: i32,
    last_post: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JumpKind {
    Down,
    Up,
}

#[derive(Clone)]
struct PendingJump {
    kind: JumpKind,
    dir: f64,
    edge_x: f64,
    surf: Option<Surface>,
    target_x: f64,
    until: Option<f64>,
}

struct PendingCross {
    dir: i32,
    x: f64,
    y: f64,
    until: f64,
}

/// The VRMA one-shot that plays now.
#[derive(Clone)]
struct Motion {
    key: String,
    name: String,
    def: MotionDef,
    until: f64,
    then: Option<String>,
    then_p: f64,
}

struct SettingsTimer {
    at: f64,
    pane: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Placement {
    Above,
    SideRight,
    SideLeft,
}

#[derive(Clone, Debug)]
pub struct BubbleView {
    pub text: String,
    pub alert: bool,
    /// Pixel position of the bubble's anchor (see the css transforms of `placement`).
    pub left: f32,
    pub top: f32,
    pub placement: Placement,
    /// False while the css `.hidden` class would be on (faded out).
    pub shown: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FxKind {
    Spark(char),
    Zzz,
}

#[derive(Clone, Debug)]
pub struct Fx {
    pub kind: FxKind,
    pub x: f32,
    pub y: f32,
    /// Brain time when it was made, seconds.
    pub born: f64,
    pub delay: f32,
    /// How long it lives from `born`, seconds (1.4 for a spark, 2.5 for a z).
    pub life: f32,
}

#[derive(Clone, Debug)]
pub struct View {
    pub bubble: Option<BubbleView>,
    pub fx: Vec<Fx>,
    pub now: f64,
}

struct Bubble {
    text: String,
    alert: bool,
    hidden: bool,
    until: f64,
    left: f64,
    top: f64,
    placement: Placement,
    above: bool,
    right: bool,
    ever: bool,
}

struct Screen {
    w: f64,
    h: f64,
    left: Vec<(f64, f64)>,
    right: Vec<(f64, f64)>,
}

pub struct Brain {
    rng: Rng,
    page_w: f64,
    page_h: f64,
    screen: Screen,
    active: bool,
    vrm: bool,
    actions: HashSet<String>,
    motion_defs: HashMap<String, MotionDef>,
    active_anim: Option<String>,
    cheer_clip: String,
    pos: Pos,
    mode: Mode,
    mode_until: f64,
    mischief: usize,
    rr_index: usize,
    next_act_at: f64,
    pending_hide: Option<Hide>,
    grab: Option<Grab>,
    typing_pending: Option<(String, f64)>,
    next_typing_at: f64,
    next_wander_at: f64,
    next_jump_at: f64,
    next_idle_greet_at: f64,
    next_nav_at: f64,
    next_joke_at: f64,
    roam_view: Option<String>,
    settings_opened: bool,
    roam_return_at: f64,
    idle_seconds: f64,
    terminals: Vec<Terminal>,
    platforms: Vec<Platform>,
    nav_targets: Vec<NavTarget>,
    current_plat_id: Option<String>,
    waiting_term_id: Option<String>,
    focus_point: Option<(f64, f64)>,
    streak: i64,
    bubble: Bubble,
    last_said: [Option<usize>; 3],
    last_hit_key: String,
    zzz_at: f64,
    elapsed: f64,
    appeared_at: f64,
    pending_first_greeting: bool,
    first_idx: u64,
    last_greet_at: f64,
    motion: Option<Motion>,
    rewinds: Vec<(String, f32, f32)>,
    idle_alt: bool,
    next_idle_switch_at: f64,
    next_fidget_at: f64,
    phys: Phys,
    drag_samples: Vec<(f64, f64, f64)>,
    cross_flight: Option<(f64, f64, f64)>,
    slide: Option<f64>,
    flight_roll: f64,
    hit_squash: f64,
    land_squash: f64,
    pending_jump: Option<PendingJump>,
    pending_nav: Option<NavTarget>,
    pending_cross: Option<PendingCross>,
    cross_lock: f64,
    arrive_walk: f64,
    next_screen_at: f64,
    settings_timers: Vec<SettingsTimer>,
    dragging: bool,
    drag_start: Option<(f64, f64, f64, f64)>,
    drag_moved: bool,
    last_ptr_t: f64,
    last_ptr_elapsed: f64,
    need_spring_reset: bool,
    model_yaw: f64,
    rendered_pos: (f64, f64),
    fx: Vec<Fx>,
    posts: Vec<Value>,
}

impl Brain {
    /// `first_greeting` is the index of the first-appearance line to say next (the caller keeps it between runs; see
    /// `first_greeting`).
    pub fn new(first_greeting: u64, page_w: f32, page_h: f32) -> Brain {
        let mut rng = Rng::new();
        let next_idle_greet_at = 60.0 + rng.next() * 30.0;
        Brain {
            rng,
            page_w: f64::from(page_w),
            page_h: f64::from(page_h),
            screen: Screen { w: 0.0, h: 0.0, left: Vec::new(), right: Vec::new() },
            active: true,
            vrm: false,
            actions: HashSet::new(),
            motion_defs: HashMap::new(),
            active_anim: None,
            cheer_clip: "cheer".into(),
            pos: Pos { x: 240.0, y: 400.0, tx: 240.0, ty: 400.0, facing_left: false },
            mode: Mode::Idle,
            mode_until: 0.0,
            mischief: 3,
            rr_index: 0,
            next_act_at: 6.0,
            pending_hide: None,
            grab: None,
            typing_pending: None,
            next_typing_at: 0.0,
            next_wander_at: 7.0,
            next_jump_at: f64::INFINITY,
            next_idle_greet_at,
            next_nav_at: f64::INFINITY,
            next_joke_at: f64::INFINITY,
            roam_view: None,
            settings_opened: false,
            roam_return_at: 0.0,
            idle_seconds: 0.0,
            terminals: Vec::new(),
            platforms: Vec::new(),
            nav_targets: Vec::new(),
            current_plat_id: None,
            waiting_term_id: None,
            focus_point: None,
            streak: 0,
            bubble: Bubble { text: String::new(), alert: false, hidden: true, until: 0.0, left: 0.0, top: 0.0, placement: Placement::Above, above: true, right: true, ever: false },
            last_said: [None; 3],
            last_hit_key: String::new(),
            zzz_at: 0.0,
            elapsed: 0.0,
            appeared_at: -999.0,
            pending_first_greeting: false,
            first_idx: first_greeting,
            last_greet_at: -999.0,
            motion: None,
            rewinds: Vec::new(),
            idle_alt: false,
            next_idle_switch_at: 18.0,
            next_fidget_at: 30.0,
            phys: Phys { active: false, vx: 0.0, vy: 0.0, is_drop: false, thrown: false, arc: None },
            drag_samples: Vec::new(),
            cross_flight: None,
            slide: None,
            flight_roll: 0.0,
            hit_squash: 0.0,
            land_squash: 0.0,
            pending_jump: None,
            pending_nav: None,
            pending_cross: None,
            cross_lock: 0.0,
            arrive_walk: 0.0,
            next_screen_at: f64::INFINITY,
            settings_timers: Vec::new(),
            dragging: false,
            drag_start: None,
            drag_moved: false,
            last_ptr_t: 0.0,
            last_ptr_elapsed: 0.0,
            need_spring_reset: false,
            model_yaw: 0.0,
            rendered_pos: (0.0, 0.0),
            fx: Vec::new(),
            posts: vec![json!({ "type": "ready" })],
        }
    }

    /// The window of the page changed size (used while no `screen` event has told a size).
    pub fn set_page_size(&mut self, w: f32, h: f32) {
        self.page_w = f64::from(w);
        self.page_h = f64::from(h);
    }

    /// The size she lives in, in page px (what the camera must cover).
    pub fn size(&self) -> (f32, f32) {
        (self.vw() as f32, self.vh() as f32)
    }

    /// The model failed to load: no hit rectangle. `from_download`: the downloaded pack was the source.
    pub fn load_failed(&mut self, from_download: bool) {
        self.vrm = false;
        self.posts.push(json!({ "type": "hitRect", "rect": null }));
        if from_download {
            self.posts.push(json!({ "type": "loadFailed" }));
        }
    }

    pub fn frame_interval(&self) -> f32 {
        if self.mode == Mode::Sleep {
            0.1
        } else {
            1.0 / 30.0
        }
    }

    pub fn take_posts(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.posts)
    }

    pub fn view(&self) -> View {
        let b = &self.bubble;
        let fx = self.fx.iter().filter(|f| self.elapsed < f.born + f64::from(f.life)).cloned().collect();
        View {
            bubble: b.ever.then(|| BubbleView {
                text: b.text.clone(),
                alert: b.alert,
                left: b.left as f32,
                top: b.top as f32,
                placement: b.placement,
                shown: !b.hidden,
            }),
            fx,
            now: self.elapsed,
        }
    }

    // ---- small helpers ----

    fn post(&mut self, msg: Value) {
        self.posts.push(msg);
    }

    fn vw(&self) -> f64 {
        if self.screen.w != 0.0 {
            self.screen.w
        } else if self.page_w != 0.0 {
            self.page_w
        } else {
            800.0
        }
    }

    fn vh(&self) -> f64 {
        if self.screen.h != 0.0 {
            self.screen.h
        } else if self.page_h != 0.0 {
            self.page_h
        } else {
            600.0
        }
    }

    fn m(&self) -> &'static Mischief {
        &MISCHIEF[self.mischief]
    }

    fn random(&mut self) -> f64 {
        self.rng.next()
    }

    fn pick_index(&mut self, len: usize) -> usize {
        ((self.random() * len as f64).floor() as usize).min(len.saturating_sub(1))
    }

    fn rnd(&mut self, r: Option<[f64; 2]>) -> f64 {
        match r {
            Some(r) => r[0] + self.random() * (r[1] - r[0]),
            None => f64::INFINITY,
        }
    }

    /// A random line from group `group` (0 greetings, 1 late night, 2 grab), never the one last said from it.
    fn pick_new(&mut self, group: usize, lines: &[&'static str]) -> &'static str {
        if lines.len() < 2 {
            return lines[0];
        }
        let last = self.last_said[group];
        let mut i = self.pick_index(lines.len());
        while Some(i) == last {
            i = self.pick_index(lines.len());
        }
        self.last_said[group] = Some(i);
        lines[i]
    }

    fn bottom_y(&self) -> f64 {
        (TARGET_HEIGHT + 20.0).max(self.vh() - 14.0)
    }

    fn clamp_pos(&self, x: f64, y: f64) -> (f64, f64) {
        let w = self.vw();
        (clamp(x, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN)), clamp(y, MIN_STAND_Y, self.bottom_y()))
    }

    fn clamp_x(&self, x: f64) -> f64 {
        clamp(x, EDGE_MARGIN, EDGE_MARGIN.max(self.vw() - EDGE_MARGIN))
    }

    // ---- the bubble ----

    // ---- effects ----

    fn report_hit_rect(&mut self, rig: &mut dyn Rig) {
        if !self.active || !self.vrm {
            if self.last_hit_key != "null" {
                self.last_hit_key = "null".into();
                self.post(json!({ "type": "hitRect", "rect": null }));
            }
            return;
        }
        let (x, y, w, h) = match rig.hit_rect() {
            Some(r) => (js_round(f64::from(r.x)), js_round(f64::from(r.y)), js_round(f64::from(r.w)), js_round(f64::from(r.h))),
            None => (js_round(self.pos.x - 68.0), js_round(self.pos.y - TARGET_HEIGHT - 16.0), 136.0, TARGET_HEIGHT + 16.0),
        };
        let key = format!("{x},{y},{w},{h}");
        if key != self.last_hit_key {
            self.last_hit_key = key;
            self.post(json!({ "type": "hitRect", "rect": { "x": x as i64, "y": y as i64, "w": w as i64, "h": h as i64 } }));
        }
    }

    // ---- surfaces ----

    // ---- the mischief behaviours (each returns false when it is impossible right now) ----

    // ---- hand and cursor grab ----

    // ---- throwing ----

    /// keep_air: the caller moves her itself afterwards; otherwise a cancel in mid-air makes her fall (never float).
    fn cancel_motion_tasks(&mut self, keep_air: bool) {
        let was_air = self.phys.active && !keep_air;
        self.pending_jump = None;
        self.pending_nav = None;
        self.pending_cross = None;
        self.grab = None;
        self.cross_flight = None;
        self.slide = None;
        self.phys.arc = None;
        self.phys.thrown = false;
        self.phys.active = false;
        self.phys.vx = 0.0;
        self.phys.vy = 0.0;
        if was_air {
            self.start_fall(false);
        }
    }

    fn set_mode(&mut self, next: Mode, duration_sec: f64) {
        self.mode = next;
        self.mode_until = if duration_sec > 0.0 { self.elapsed + duration_sec } else { 0.0 };
        if next == Mode::Idle || next == Mode::Sleep {
            self.focus_point = None;
        }
    }

    fn enter_waiting(&mut self, term: Option<Terminal>) {
        self.waiting_term_id = term.as_ref().map(|t| t.id.clone());
        if let Some(t) = &term {
            self.go_to_terminal_title_bar(t);
        }
        self.set_mode(Mode::Point, 2.4);
        self.say(LINE_WAITING, 3600.0, false);
    }

    fn wake_up(&mut self) {
        self.settings_timers.clear();
        self.pending_nav = None;
        if self.mode == Mode::Sleep {
            self.set_mode(Mode::Idle, 0.0);
            self.say(LINE_BACK, 2200.0, false);
            self.start_motion(line_motion(LINE_BACK), false, None, 0.0);
        }
        if self.settings_opened {
            self.settings_opened = false;
            self.post(json!({ "type": "navTap", "id": "settings:close" }));
        }
        if self.roam_view.take().is_some() {
            self.post(json!({ "type": "openView", "view": "dash" }));
        }
    }

    // ---- VRMA one-shots ----

    // ---- the jump scheduler ----

    // ---- events ----

    // ---- switching the whole thing on and off ----

    // ---- pointer ----

    // ---- animation ----

    // ---- the step ----
}
