//! Viktoria's behaviour: where she walks, what she says, when she jumps, falls, sleeps or sulks. Pure state in page pixels
//! (y down, feet at `pos`); the figure itself is behind `Rig`.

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

// Which motion a line plays.
fn line_motion(line: &str) -> Option<&'static str> {
    Some(match line {
        "mascot.l.lonely" => "wink",
        "mascot.l.missed" => "kiss",
        "mascot.l.here" => "greet",
        "mascot.l.hear" => "hello",
        "mascot.l.special" => "pose",
        "mascot.l.happy" => "kiss",
        "mascot.l.real" => "pose",
        "mascot.l.yare" => "hello",
        "mascot.l.up" => "wink",
        "mascot.l.late" => "wink",
        "mascot.l.back" => "hello",
        "mascot.l.success" => "spin",
        "mascot.l.badge" => "heart",
        _ => return None,
    })
}

const CLIMB_STEP: f64 = 12.0;
const ARC_REACH: f64 = 220.0;
const ARC_APEX: f64 = 28.0;
const ARC_VX: f64 = 600.0;
const THROW_MIN: f64 = 150.0;
const THROW_MAX: f64 = 3500.0;

/// Every timer and probability of her naughtiness, by level. Ranges are [min, max] seconds, None = never.
struct Mischief {
    wander: Option<[f64; 2]>,
    jump: Option<[f64; 2]>,
    nav: Option<[f64; 2]>,
    term: Option<[f64; 2]>,
    screen: Option<[f64; 2]>,
    greet: Option<[f64; 2]>,
    cheeky: f64,
    nav_idle: f64,
    typing: f64,
    typing_cool: f64,
    rr: Option<[f64; 2]>,
    ignore_busy: bool,
}

const MISCHIEF: [Mischief; 4] = [
    Mischief { wander: Some([10.0, 20.0]), jump: None, nav: None, term: None, screen: None, greet: Some([300.0, 420.0]), cheeky: 0.0, nav_idle: f64::INFINITY, typing: 0.0, typing_cool: 0.0, rr: None, ignore_busy: false },
    Mischief { wander: Some([8.0, 17.0]), jump: Some([20.0, 60.0]), nav: Some([180.0, 300.0]), term: Some([150.0, 270.0]), screen: Some([180.0, 420.0]), greet: Some([135.0, 180.0]), cheeky: 0.65, nav_idle: 120.0, typing: 0.12, typing_cool: 240.0, rr: None, ignore_busy: false },
    Mischief { wander: Some([6.0, 12.0]), jump: Some([10.0, 25.0]), nav: Some([60.0, 110.0]), term: Some([60.0, 110.0]), screen: Some([90.0, 180.0]), greet: Some([70.0, 100.0]), cheeky: 0.85, nav_idle: 30.0, typing: 0.35, typing_cool: 90.0, rr: None, ignore_busy: false },
    Mischief { wander: Some([6.0, 10.0]), jump: None, nav: None, term: None, screen: None, greet: Some([60.0, 90.0]), cheeky: 1.0, nav_idle: 0.0, typing: 0.85, typing_cool: 25.0, rr: Some([8.0, 15.0]), ignore_busy: true },
];
// Crazy's round-robin order: nav, term, jump, window, screen, typing, bubble.
const RR_COUNT: usize = 7;

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    lo.max(hi.min(v))
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// `Math.round`: halves go up.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `Math.sign`: 0 stays 0.
fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `Number(v)` of a JSON value.
fn number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                0.0
            } else {
                s.parse().unwrap_or(f64::NAN)
            }
        }
        Some(_) => f64::NAN,
    }
}

/// `Number(v) || 0`.
fn number_or_zero(v: Option<&Value>) -> f64 {
    let n = number(v);
    if n.is_nan() {
        0.0
    } else {
        n
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A number the way JS prints it in a template string.
fn fmt_num(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), fmt_num),
        other => other.to_string(),
    }
}

/// A non-empty id or sid of an event.
fn id_of(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) if n.as_f64().is_some_and(|x| x != 0.0) => Some(value_text(v.unwrap())),
        _ => None,
    }
}

fn field(o: &Value, k: &str) -> f64 {
    o.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

struct Rng(u64);

impl Rng {
    fn new() -> Rng {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9E37_79B9, |d| d.as_nanos() as u64);
        Rng(nanos ^ 0x2545_F491_4F6C_DD1D | 1)
    }

    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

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

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Idle => "idle",
            Mode::Point => "point",
            Mode::Sit => "sit",
            Mode::Alert => "alert",
            Mode::Cheer => "cheer",
            Mode::Sleep => "sleep",
            Mode::Tap => "tap",
        }
    }
}

#[derive(Clone, Debug)]
struct Terminal {
    id: String,
    sid: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    status: String,
    can_close: bool,
    close: Option<(f64, f64, f64, f64)>,
}

fn parse_terminals(list: Option<&Value>) -> Vec<Terminal> {
    let Some(Value::Array(a)) = list else { return Vec::new() };
    a.iter()
        .filter(|t| t.is_object())
        .map(|t| Terminal {
            id: t.get("id").map(value_text).unwrap_or_default(),
            sid: t.get("sid").map(value_text).unwrap_or_default(),
            x: field(t, "x"),
            y: field(t, "y"),
            w: field(t, "w"),
            h: field(t, "h"),
            status: t.get("status").and_then(Value::as_str).unwrap_or_default().to_owned(),
            can_close: t.get("canClose") != Some(&Value::Bool(false)),
            close: t.get("close").filter(|c| c.is_object()).map(|c| (field(c, "x"), field(c, "y"), field(c, "w"), field(c, "h"))),
        })
        .collect()
}

#[derive(Clone, Debug)]
struct Platform {
    id: String,
    x: f64,
    y: f64,
    w: f64,
    wid: Option<Value>,
    wx: f64,
    wy: f64,
}

fn parse_platforms(list: Option<&Value>) -> Vec<Platform> {
    let Some(Value::Array(a)) = list else { return Vec::new() };
    a.iter()
        .filter(|p| p.is_object())
        .map(|p| Platform {
            id: p.get("id").map(value_text).unwrap_or_default(),
            x: field(p, "x"),
            y: field(p, "y"),
            w: field(p, "w"),
            wid: p.get("wid").filter(|v| truthy(Some(v))).cloned(),
            wx: field(p, "wx"),
            wy: field(p, "wy"),
        })
        .collect()
}

#[derive(Clone, Debug)]
struct NavTarget {
    id: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn parse_nav(list: Option<&Value>) -> Vec<NavTarget> {
    let Some(Value::Array(a)) = list else { return Vec::new() };
    a.iter()
        .filter(|p| p.is_object())
        .map(|p| NavTarget { id: p.get("id").map(value_text).unwrap_or_default(), x: field(p, "x"), y: field(p, "y"), w: field(p, "w"), h: field(p, "h") })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SurfKind {
    Panel,
    Term,
    Floor,
}

/// Somewhere she can stand: the top edge of a window piece or a terminal, or the floor.
#[derive(Clone, Debug)]
struct Surface {
    id: String,
    x: f64,
    y: f64,
    w: f64,
    kind: SurfKind,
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
    pub x: f32,
    /// Feet.
    pub y: f32,
    pub stage_dragging: bool,
    pub facing_left: bool,
    pub mode: &'static str,
    /// The clip that plays now.
    pub anim: Option<String>,
    pub falling: bool,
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

    /// The index of the first-appearance line she says next; the caller keeps it (the page kept it in localStorage).
    pub fn first_greeting(&self) -> u64 {
        self.first_idx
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

    pub fn is_dragging(&self) -> bool {
        self.dragging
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
            x: self.pos.x as f32,
            y: self.pos.y as f32,
            stage_dragging: self.dragging,
            facing_left: self.pos.facing_left,
            mode: self.mode.name(),
            anim: self.active_anim.clone(),
            falling: self.phys.active,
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

    fn bug_line(&mut self, loc: &str) -> String {
        if loc.is_empty() {
            LINE_BUG.to_owned()
        } else {
            i18n::tp("mascot.bug.at", &[("loc", loc.trim())])
        }
    }

    // ---- the bubble ----

    fn say(&mut self, text: &str, ms: f64, alert: bool) {
        let resolved = if text.starts_with("mascot.l.") { i18n::t(text) } else { text.to_owned() };
        let b = &mut self.bubble;
        b.text = resolved;
        b.alert = alert;
        b.hidden = false;
        b.placement = Placement::Above;
        b.ever = true;
        b.until = self.elapsed + ms / 1000.0;
    }

    fn place_bubble(&mut self, rig: &mut dyn Rig) {
        if self.bubble.hidden {
            return;
        }
        let w = self.vw();
        let h = self.vh();
        let (bw, bh) = rig.bubble_size(&self.bubble.text);
        let bw = if bw == 0.0 { 160.0 } else { f64::from(bw) };
        let bh = if bh == 0.0 { 34.0 } else { f64::from(bh) };
        let head: Option<HeadPts> = rig.head_points();
        let head_top_y = head.map_or(self.pos.y - TARGET_HEIGHT, |p| f64::from(p.top_y));
        let head_center_y = head.map_or(self.pos.y - TARGET_HEIGHT * 0.82, |p| f64::from(p.center_y));
        let head_x = head.map_or(self.pos.x, |p| f64::from(p.x));
        // The tail tip hangs about 6 px below the bubble box: box bottom = hair crown - 6 (gap) - 6 (tail).
        let anchor_y = head_top_y - 6.0 - 6.0;

        // Hysteresis: only switch above/side when the margin passes the threshold by more than 12 px.
        let margin = anchor_y - bh - 10.0;
        if self.bubble.above && margin < -12.0 {
            self.bubble.above = false;
        } else if !self.bubble.above && margin > 12.0 {
            self.bubble.above = true;
        }

        if self.bubble.above {
            let bx = clamp(head_x, bw / 2.0 + 10.0, (bw / 2.0 + 10.0).max(w - bw / 2.0 - 10.0));
            let by = clamp(anchor_y, bh + 10.0, (bh + 10.0).max(h - 12.0));
            self.bubble.placement = Placement::Above;
            self.bubble.left = js_round(bx);
            self.bubble.top = js_round(by);
        } else {
            // Sticky left/right too: flip only when the other side is clearly better (12 px).
            let right_room = w - head_x - (bw + 72.0);
            if self.bubble.right && head_x >= w * 0.5 + 12.0 && right_room < -12.0 {
                self.bubble.right = false;
            } else if !self.bubble.right && (head_x < w * 0.5 - 12.0 || right_room > 12.0) {
                self.bubble.right = true;
            }
            let use_right = self.bubble.right;
            self.bubble.placement = if use_right { Placement::SideRight } else { Placement::SideLeft };
            let bx = if use_right {
                clamp(head_x + 56.0, 10.0, 10.0_f64.max(w - bw - 10.0))
            } else {
                clamp(head_x - 56.0, bw + 10.0, (bw + 10.0).max(w - 10.0))
            };
            let by = clamp(head_center_y, bh / 2.0 + 10.0, (bh / 2.0 + 10.0).max(h - bh / 2.0 - 10.0));
            self.bubble.left = js_round(bx);
            self.bubble.top = js_round(by);
        }
    }

    // ---- effects ----

    fn spawn_sparkles(&mut self, count: usize) {
        const GLYPHS: [char; 3] = ['✦', '✧', '★'];
        for i in 0..count {
            let ox = (self.random() - 0.5) * 140.0;
            let oy = -TARGET_HEIGHT * (0.35 + self.random() * 0.55);
            self.fx.push(Fx {
                kind: FxKind::Spark(GLYPHS[i % 3]),
                x: js_round(self.pos.x + ox) as f32,
                y: js_round(self.pos.y + oy) as f32,
                born: self.elapsed,
                delay: (i as f64 * 0.08) as f32,
                life: 1.4,
            });
        }
    }

    fn spawn_zzz(&mut self) {
        let dx = if self.pos.facing_left { -28.0 } else { 28.0 };
        self.fx.push(Fx {
            kind: FxKind::Zzz,
            x: js_round(self.pos.x + dx) as f32,
            y: js_round(self.pos.y - TARGET_HEIGHT * 0.85) as f32,
            born: self.elapsed,
            delay: 0.0,
            life: 2.5,
        });
    }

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

    fn all_surfaces(&self) -> Vec<Surface> {
        let floor = self.bottom_y();
        let mut out = Vec::new();
        for p in &self.platforms {
            if p.w < 48.0 {
                continue;
            }
            if p.y < MIN_STAND_Y || p.y > floor - 8.0 {
                continue;
            }
            let id = if p.id.is_empty() { format!("p:{},{}", fmt_num(p.x), fmt_num(p.y)) } else { p.id.clone() };
            out.push(Surface { id, x: p.x, y: p.y, w: p.w, kind: SurfKind::Panel });
        }
        for t in &self.terminals {
            if t.w < 60.0 {
                continue;
            }
            let ty = t.y + 6.0;
            if ty < MIN_STAND_Y || ty > floor - 8.0 {
                continue;
            }
            out.push(Surface { id: format!("term:{}", t.id), x: t.x, y: ty, w: t.w, kind: SurfKind::Term });
        }
        out
    }

    fn surface_by_id(&self, id: &str) -> Option<Surface> {
        self.all_surfaces().into_iter().find(|s| s.id == id)
    }

    fn cur_surface(&self) -> Option<Surface> {
        self.current_plat_id.as_deref().and_then(|id| self.surface_by_id(id))
    }

    fn find_surface_below(&self, x: f64, from_y: f64) -> Surface {
        let mut best: Option<Surface> = None;
        for s in self.all_surfaces() {
            if s.y < from_y - 6.0 {
                continue;
            }
            if x < s.x + 12.0 || x > s.x + s.w - 12.0 {
                continue;
            }
            if best.as_ref().is_none_or(|b| s.y < b.y) {
                best = Some(s);
            }
        }
        best.unwrap_or(Surface { id: "__floor__".into(), x: 0.0, y: self.bottom_y(), w: self.vw(), kind: SurfKind::Floor })
    }

    /// Does the screen edge (dir -1 left, +1 right) have a neighbour that meets it at height y? loose: any neighbour is enough.
    fn edge_open(&self, dir: i32, y: f64, loose: bool) -> bool {
        let list = if dir < 0 { &self.screen.left } else { &self.screen.right };
        if loose {
            return !list.is_empty();
        }
        list.iter().any(|r| y >= r.0 + 20.0 && y <= r.1 + 2.0)
    }

    fn request_cross(&mut self, dir: i32) {
        if self.elapsed < self.cross_lock {
            return;
        }
        self.cross_lock = self.elapsed + 1.5;
        self.pending_cross = None;
        self.post(json!({ "type": "crossScreen", "dir": dir, "y": js_round(self.pos.y) as i64 }));
    }

    fn try_visit_screen(&mut self) -> bool {
        let floor = self.bottom_y();
        let dirs: Vec<i32> = [-1, 1].into_iter().filter(|d| self.edge_open(*d, floor, true)).collect();
        if dirs.is_empty() {
            return false;
        }
        let dir = dirs[self.pick_index(dirs.len())];
        let w = self.vw();
        let x = if dir < 0 { EDGE_MARGIN } else { EDGE_MARGIN.max(w - EDGE_MARGIN) };
        self.current_plat_id = None;
        self.pending_cross = Some(PendingCross { dir, x, y: floor, until: self.elapsed + 45.0 });
        self.move_to(x, floor);
        true
    }

    // ---- the mischief behaviours (each returns false when it is impossible right now) ----

    fn any_busy(&self) -> bool {
        self.terminals.iter().any(|t| t.status == "waiting" || t.status == "busy")
    }

    fn act_nav(&mut self, m: &Mischief) -> bool {
        if self.nav_targets.is_empty() || self.idle_seconds < m.nav_idle || (!m.ignore_busy && self.any_busy()) {
            return false;
        }
        let choices: Vec<usize> = (0..self.nav_targets.len()).filter(|i| self.nav_targets[*i].id != "view:dash").collect();
        let i = if choices.is_empty() { self.pick_index(self.nav_targets.len()) } else { choices[self.pick_index(choices.len())] };
        let target = self.nav_targets[i].clone();
        self.current_plat_id = None;
        let (tx, ty) = (target.x + target.w * 0.5, clamp(target.y + target.h, MIN_STAND_Y, self.bottom_y()));
        self.pending_nav = Some(target);
        self.move_to(tx, ty);
        true
    }

    /// She goes to the terminal's title bar, walks to its close button, presses it, and only then does the terminal close.
    fn start_hide(&mut self, term: &Terminal, line: &str) {
        self.go_to_terminal_title_bar(term);
        self.pending_hide = Some(Hide { id: term.id.clone(), line: line.to_owned(), until: self.elapsed + 30.0, at: 0.0, stage: 0, last_post: -1.0 });
    }

    fn act_term(&mut self, m: &Mischief) -> bool {
        if !m.ignore_busy && self.any_busy() {
            return false;
        }
        let Some(t) = self.terminals.iter().find(|x| x.status == "idle" && x.can_close).cloned() else { return false };
        self.start_hide(&t, "mascot.l.peekaboo");
        true
    }

    fn act_typing(&mut self) -> bool {
        let tp = self.typing_pending.take();
        let Some((id, at)) = tp else { return false };
        if self.elapsed - at > 30.0 {
            return false;
        }
        let Some(t) = self.find_terminal(Some(&id)) else { return false };
        if t.status != "idle" || !t.can_close {
            return false;
        }
        self.start_hide(&t, LINE_TYPING);
        true
    }

    fn act_bubble(&mut self) -> bool {
        let line = CHEEKY_BUBBLES[self.pick_index(CHEEKY_BUBBLES.len())];
        self.say(line, 2600.0, false);
        true
    }

    fn find_terminal(&self, sid_or_id: Option<&str>) -> Option<Terminal> {
        let k = sid_or_id.filter(|s| !s.is_empty())?;
        self.terminals.iter().find(|t| t.id == k || t.sid == k).cloned()
    }

    // ---- hand and cursor grab ----

    /// The right hand's page point, corrected by how far she moved since the last render.
    fn hand_point(&self, rig: &mut dyn Rig) -> Option<(f64, f64)> {
        let (hx, hy) = rig.hand_point()?;
        let x = f64::from(hx) + (self.pos.x - self.rendered_pos.0);
        let y = f64::from(hy) + (self.pos.y - self.rendered_pos.1);
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }

    /// Ballistic leap: solves her velocity so the hand reaches the cursor in T seconds.
    fn begin_leap(&mut self, rig: &mut dyn Rig) {
        let Some(g) = self.grab.as_ref() else { return };
        let (cx, cy) = (g.cx, g.cy);
        let hp = self.hand_point(rig).unwrap_or((self.pos.x + if cx < self.pos.x { -55.0 } else { 55.0 }, self.pos.y - TARGET_HEIGHT * 0.5));
        let off = (hp.0 - self.pos.x, hp.1 - self.pos.y);
        let dist = (cx - off.0 - self.pos.x).hypot(cy - off.1 - self.pos.y);
        if let Some(g) = self.grab.as_mut() {
            g.off = off;
            g.big_t = clamp(dist / 1700.0 + 0.25, 0.35, 0.6);
            g.t = 0.0;
            g.state = GrabState::Leap;
        }
        self.pos.facing_left = cx < self.pos.x;
        self.current_plat_id = None;
        self.slide = None;
        self.need_spring_reset = true;
    }

    fn step_leap(&mut self, dt: f64, rig: &mut dyn Rig) {
        let Some(g) = self.grab.as_mut() else { return };
        g.t += dt;
        let (cx, cy, t, big_t, goff) = (g.cx, g.cy, g.t, g.big_t, g.off);
        let hp = self.hand_point(rig);
        if let Some(hp) = hp {
            if (hp.0 - cx).hypot(hp.1 - cy) <= 12.0 {
                self.start_hold(hp);
                return;
            }
        }
        if t > big_t + 1.2 {
            self.end_grab(false); // missed it for good
            return;
        }
        let off = hp.map_or(goff, |h| (h.0 - self.pos.x, h.1 - self.pos.y));
        let r = 0.06_f64.max(big_t - t);
        let mut vx = (cx - off.0 - self.pos.x) / r;
        let mut vy = (cy - off.1 - self.pos.y - 0.5 * GRAVITY * r * r) / r;
        let sp = vx.hypot(vy);
        if sp > 3200.0 {
            vx *= 3200.0 / sp;
            vy *= 3200.0 / sp;
        }
        self.pos.x += vx * dt;
        self.pos.y += vy * dt + 0.5 * GRAVITY * dt * dt;
        self.pos.tx = self.pos.x;
        self.pos.ty = self.pos.y;
        self.phys.vx = vx;
        self.phys.vy = vy + GRAVITY * dt;
        if vx.abs() > 40.0 {
            self.pos.facing_left = vx < 0.0;
        }
    }

    fn start_hold(&mut self, hp: (f64, f64)) {
        let dur = 2.0 + self.random() * 0.9;
        let elapsed = self.elapsed;
        if let Some(g) = self.grab.as_mut() {
            g.state = GrabState::Hold;
            g.t0h = elapsed;
            g.dur = dur;
            g.ax = g.cx;
            g.ay = g.cy;
        }
        self.phys.vx = 0.0;
        self.phys.vy = 0.0;
        self.set_mode(Mode::Point, 0.0);
        self.post(json!({ "type": "grabReady", "x": js_round(hp.0) as i64, "y": js_round(hp.1) as i64, "ms": js_round(dur * 1000.0) as i64 }));
    }

    /// Hanging from the cursor: her hand stays on the point (with a little dangling sway) and that point is streamed to native.
    fn step_hold(&mut self, rig: &mut dyn Rig) {
        let Some(g) = self.grab.clone() else { return };
        if self.elapsed - g.t0h >= g.dur {
            self.end_grab(true);
            return;
        }
        let tx = g.ax + (self.elapsed * 2.6).sin() * 7.0;
        let ty = g.ay + (self.elapsed * 3.1).sin() * 3.0;
        if let Some(hp) = self.hand_point(rig) {
            self.pos.x += (tx - hp.0) * 0.7;
            self.pos.y += (ty - hp.1) * 0.7;
        }
        self.pos.tx = self.pos.x;
        self.pos.ty = self.pos.y;
        self.post(json!({ "type": "grabHand", "x": js_round(tx) as i64, "y": js_round(ty) as i64 }));
    }

    /// She lets go (or gives up) and falls with the normal fall and land physics.
    fn end_grab(&mut self, held: bool) {
        self.grab = None;
        if held {
            self.set_mode(Mode::Idle, 0.0);
        }
        self.start_fall(false);
    }

    // ---- throwing ----

    /// Velocity of the drag in px/s from the last ~100 ms of pointer samples, or None when it is not a throw.
    fn drag_velocity(&self) -> Option<(f64, f64)> {
        let now = self.last_ptr_t + (self.elapsed - self.last_ptr_elapsed);
        let s: Vec<&(f64, f64, f64)> = self.drag_samples.iter().filter(|q| now - q.0 <= 0.1).collect();
        if s.len() < 2 || now - s[s.len() - 1].0 > 0.07 {
            return None; // she was held still before the release
        }
        let a = s[0];
        let b = s[s.len() - 1];
        let dt_s = 0.016_f64.max(b.0 - a.0);
        let mut vx = (b.1 - a.1) / dt_s;
        let mut vy = (b.2 - a.2) / dt_s;
        let sp = vx.hypot(vy);
        if sp < THROW_MIN {
            return None;
        }
        if sp > THROW_MAX {
            vx *= THROW_MAX / sp;
            vy *= THROW_MAX / sp;
        }
        Some((vx, vy))
    }

    fn start_throw(&mut self, vx: f64, vy: f64) {
        self.start_fall(false);
        // Released near a side edge: start inside the walls, so the first step is not already a "hit".
        self.pos.x = self.clamp_x(self.pos.x);
        self.pos.tx = self.pos.x;
        self.pos.ty = self.pos.y;
        self.phys.thrown = true;
        self.phys.vx = vx;
        self.phys.vy = vy;
        self.pos.facing_left = vx < 0.0;
    }

    /// One step of a thrown flight: gravity, light air drag, walls (bounce, or fly on into a neighbouring screen), the
    /// ceiling, and landing on a platform top only when falling through it from above. The step is sub-divided so a slow
    /// frame can neither tunnel her through a platform nor past a wall.
    fn step_throw(&mut self, dt: f64) {
        if let Some((t0, vx, _)) = self.cross_flight {
            if self.elapsed - t0 < 1.5 {
                return; // waiting for native to move the panel and send arrive
            }
            self.phys.vx = -vx * 0.45; // it never answered: bounce off the wall instead
            self.cross_flight = None;
        }
        let w = self.vw();
        let floor = self.bottom_y();
        let left = EDGE_MARGIN;
        let right = EDGE_MARGIN.max(w - EDGE_MARGIN);
        let ceil = TARGET_HEIGHT * 0.85;
        let n = clamp(((self.phys.vx.abs().max(self.phys.vy.abs()) * dt) / 10.0).ceil(), 1.0, 12.0) as usize;
        let h = dt / n as f64;
        for _ in 0..n {
            if !self.phys.active {
                break;
            }
            self.phys.vy += GRAVITY * h;
            self.phys.vx *= 0.0_f64.max(1.0 - 0.35 * h);
            self.phys.vy *= 0.0_f64.max(1.0 - 0.12 * h);
            if self.phys.vx.abs() > 40.0 {
                self.pos.facing_left = self.phys.vx < 0.0;
            }
            let px = self.pos.x;
            let py = self.pos.y;
            let mut nx = px + self.phys.vx * h;
            let mut ny = py + self.phys.vy * h;

            if (nx < left && self.phys.vx < 0.0) || (nx > right && self.phys.vx > 0.0) {
                // Only moving toward that wall counts: a bounce or a crossing.
                let dir = if nx < left { -1 } else { 1 };
                if self.elapsed >= self.cross_lock && self.edge_open(dir, ny, false) {
                    self.cross_flight = Some((self.elapsed, self.phys.vx, self.phys.vy));
                    self.cross_lock = self.elapsed + 1.5;
                    self.pos.x = if dir < 0 { left } else { right };
                    self.pos.y = ny;
                    self.post(json!({ "type": "crossScreen", "dir": dir, "y": js_round(ny) as i64 }));
                    return;
                }
                nx = if dir < 0 { left } else { right };
                let hit = self.phys.vx.abs();
                self.phys.vx = -self.phys.vx * 0.45;
                self.hit_squash = 1.0;
                if hit > 300.0 {
                    self.set_mode(Mode::Alert, 0.7);
                    if self.random() < 0.5 {
                        let line = OUCH[self.pick_index(OUCH.len())];
                        self.say(line, 1800.0, false);
                    }
                }
            } else {
                nx = clamp(nx, left, right);
            }
            if ny < ceil {
                ny = ceil;
                if self.phys.vy < 0.0 {
                    self.phys.vy = -self.phys.vy * 0.3;
                }
            }

            if self.phys.vy > 0.0 && ny > py {
                // (id, y, x, floor)
                let mut best: Option<(Option<String>, f64, f64, bool)> = None;
                for surf in self.all_surfaces() {
                    if py > surf.y + 6.0 || ny < surf.y {
                        continue; // the same 6 px as find_surface_below
                    }
                    let t = clamp((surf.y - py) / 1e-6_f64.max(ny - py), 0.0, 1.0);
                    let xa = px + (nx - px) * t;
                    if xa < surf.x + 8.0 || xa > surf.x + surf.w - 8.0 {
                        continue;
                    }
                    if best.as_ref().is_none_or(|b| surf.y < b.1) {
                        best = Some((Some(surf.id.clone()), surf.y, xa, false));
                    }
                }
                if best.is_none() && ny >= floor {
                    best = Some((None, floor, nx, true));
                }
                if let Some((id, by, bx, on_floor)) = best {
                    let hard = self.phys.vy;
                    let lvx = self.phys.vx;
                    self.pos.x = bx;
                    self.pos.y = by;
                    self.pos.tx = self.pos.x;
                    self.pos.ty = self.pos.y;
                    self.phys.active = false;
                    self.phys.thrown = false;
                    self.phys.vx = 0.0;
                    self.phys.vy = 0.0;
                    self.current_plat_id = if on_floor { None } else { id };
                    self.land_squash = 1.0;
                    self.need_spring_reset = true;
                    if lvx.abs() > 120.0 {
                        self.slide = Some(lvx * 0.7);
                    }
                    if self.arrive_walk != 0.0 {
                        // the normal landing's pending actions, so none of them fires later
                        if self.slide.is_none() {
                            let x = self.clamp_x(self.pos.x + self.arrive_walk * 190.0);
                            self.move_to(x, self.pos.y);
                        }
                        self.arrive_walk = 0.0;
                    }
                    if self.pending_first_greeting {
                        self.pending_first_greeting = false;
                        self.show_first_greeting();
                    } else if hard > 900.0 && self.random() < 0.7 {
                        self.say("mascot.l.oof", 1600.0, false);
                    }
                    return;
                }
            }
            self.pos.x = nx;
            self.pos.y = ny;
        }
        // In the air she goes nowhere on her own: no stale walking target while she flies.
        self.pos.tx = self.pos.x;
        self.pos.ty = self.pos.y;
    }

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

    fn start_fall(&mut self, is_drop: bool) {
        self.pending_jump = None;
        self.pending_nav = None;
        self.current_plat_id = None;
        self.phys.active = true;
        self.phys.arc = None;
        self.phys.vx = 0.0;
        self.phys.vy = 0.0;
        self.phys.thrown = false;
        self.phys.is_drop = is_drop;
    }

    fn start_jump_off(&mut self, dir: f64) {
        self.pending_jump = None;
        self.current_plat_id = None;
        self.phys.active = true;
        self.phys.arc = None;
        self.phys.thrown = false;
        self.phys.vx = dir * 135.0;
        self.phys.vy = -255.0;
        self.phys.is_drop = false;
        self.pos.facing_left = dir < 0.0;
    }

    fn start_hop_up(&mut self, surf: &Surface, target_x: f64) {
        self.pending_jump = None;
        self.current_plat_id = None;
        let dy = 10.0_f64.max(self.pos.y - surf.y);
        let apex_extra = 28.0;
        let vy0 = -(2.0 * GRAVITY * (dy + apex_extra)).sqrt();
        let flight_time = (-vy0 + (2.0 * GRAVITY * apex_extra).sqrt()) / GRAVITY;
        self.phys.active = true;
        self.phys.arc = None;
        self.phys.thrown = false;
        self.phys.vx = (target_x - self.pos.x) / 0.25_f64.max(flight_time);
        self.phys.vy = vy0;
        self.phys.is_drop = false;
        self.pos.facing_left = target_x < self.pos.x;
    }

    /// The x range she can walk on where she stands (the floor or a surface top at her height), or None in the air.
    fn support_under(&self) -> Option<(f64, f64)> {
        let lo = EDGE_MARGIN;
        let hi = EDGE_MARGIN.max(self.vw() - EDGE_MARGIN);
        if (self.pos.y - self.bottom_y()).abs() <= 2.0 {
            return Some((lo, hi));
        }
        for s in self.all_surfaces() {
            if (s.y - self.pos.y).abs() <= 2.0 && self.pos.x >= s.x + 10.0 && self.pos.x <= s.x + s.w - 10.0 {
                return Some((lo.max(s.x + 10.0), hi.min(s.x + s.w - 10.0)));
            }
        }
        None
    }

    /// A jump that lands exactly on (x1, y1): up to ARC_APEX over the higher end, higher when the spot is far to the side.
    fn start_arc(&mut self, x1: f64, y1: f64) {
        let x0 = self.pos.x;
        let y0 = self.pos.y;
        let dur = |top: f64| (2.0 * (y0 - top) / GRAVITY).sqrt() + (2.0 * (y1 - top) / GRAVITY).sqrt();
        let mut top = y0.min(y1) - ARC_APEX;
        // Never so high that her head leaves the screen (the throw's ceiling): a far spot near the top is a faster jump.
        let highest = top.min((TARGET_HEIGHT * 0.85).max(y0.min(y1) - 400.0));
        while (x1 - x0).abs() / dur(top) > ARC_VX && top - 20.0 >= highest {
            top -= 20.0;
        }
        let big_t = dur(top);
        let arc = Arc { x0, y0, x1, y1, vy0: -(2.0 * GRAVITY * (y0 - top)).sqrt(), big_t, t: 0.0 };
        self.phys.arc = Some(arc);
        self.phys.active = true;
        self.phys.thrown = false;
        self.phys.is_drop = false;
        self.phys.vx = (x1 - x0) / big_t;
        self.phys.vy = arc.vy0;
        if (x1 - x0).abs() > 8.0 {
            self.pos.facing_left = x1 < x0;
        }
    }

    /// The arc by time, so she lands on the spot exactly (no snap); what she stood on is whatever is there on landing.
    fn step_arc(&mut self, dt: f64) {
        let Some(mut a) = self.phys.arc else { return };
        a.t = a.big_t.min(a.t + dt);
        self.pos.x = a.x0 + (a.x1 - a.x0) * (a.t / a.big_t);
        self.pos.y = a.y0 + a.vy0 * a.t + 0.5 * GRAVITY * a.t * a.t;
        self.phys.vy = a.vy0 + GRAVITY * a.t;
        if a.t < a.big_t {
            self.phys.arc = Some(a);
            return;
        }
        self.pos.x = a.x1;
        self.pos.tx = a.x1;
        self.pos.y = a.y1;
        self.pos.ty = a.y1;
        self.phys.arc = None;
        self.phys.active = false;
        self.phys.vx = 0.0;
        self.phys.vy = 0.0;
        self.land_squash = 1.0;
        self.need_spring_reset = true;
        let (px, py) = (self.pos.x, self.pos.y);
        if let Some(s) = self.all_surfaces().into_iter().find(|q| (q.y - py).abs() <= 2.0 && px >= q.x + 10.0 && px <= q.x + q.w - 10.0) {
            self.current_plat_id = Some(s.id);
        }
    }

    fn move_to(&mut self, x: f64, y: f64) {
        let (px, py) = self.clamp_pos(x, y);
        if (px - self.pos.x).abs() > 8.0 {
            self.pos.facing_left = px < self.pos.x;
        }
        self.pos.tx = px;
        self.pos.ty = py;
    }

    fn go_to_terminal_title_bar(&mut self, term: &Terminal) {
        self.cancel_motion_tasks(true);
        let w = self.vw();
        let stand_y = if term.y >= MIN_STAND_Y { term.y + 6.0 } else { clamp(term.y + 36.0, MIN_STAND_Y, self.bottom_y()) };
        let stand_x = clamp(term.x + term.w * 0.78, 84.0, 84.0_f64.max(w - 84.0));
        self.current_plat_id = Some(format!("term:{}", term.id));
        self.move_to(stand_x, stand_y);
        self.pos.facing_left = stand_x > term.x + term.w * 0.5;
        self.focus_point = Some((term.x + term.w * 0.5, term.y + (term.h * 0.35).min(120.0)));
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

    fn validate_current_platform(&mut self) {
        if self.dragging || self.phys.active || self.waiting_term_id.is_some() || self.mode != Mode::Idle || self.current_plat_id.is_none() || self.pending_hide.is_some() || self.grab.is_some() {
            return;
        }
        match self.cur_surface() {
            Some(s) if !(self.pos.x < s.x + 10.0 || self.pos.x > s.x + s.w - 10.0 || s.y > self.pos.y + 12.0) => {
                if (s.y - self.pos.y).abs() <= 12.0 {
                    if (s.y - self.pos.y).abs() > 0.5 {
                        self.need_spring_reset = true;
                    }
                    self.pos.y = s.y;
                    self.pos.ty = s.y;
                }
            }
            _ => self.start_fall(false),
        }
    }

    fn trigger_settings_flip(&mut self) {
        self.settings_timers.clear();
        let count = 2 + (self.random() * 2.0).floor() as usize;
        let mut panes = SETTINGS_PANES;
        for i in (1..panes.len()).rev() {
            let j = self.pick_index(i + 1);
            panes.swap(i, j);
        }
        for (idx, pane) in panes.iter().take(count).enumerate() {
            self.settings_timers.push(SettingsTimer { at: self.elapsed + 1.1 * (idx + 1) as f64, pane: Some(pane) });
        }
        self.settings_timers.push(SettingsTimer { at: self.elapsed + 1.1 * (count + 1) as f64 + 0.4, pane: None });
    }

    fn run_settings_timers(&mut self) {
        if self.settings_timers.is_empty() {
            return;
        }
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.settings_timers).into_iter().partition(|t| self.elapsed >= t.at);
        self.settings_timers = rest;
        for t in due {
            match t.pane {
                Some(pane) => {
                    if !self.active || self.waiting_term_id.is_some() || self.idle_seconds < 120.0_f64.min(self.m().nav_idle) {
                        continue;
                    }
                    self.post(json!({ "type": "navTap", "id": format!("settings:pane:{pane}") }));
                }
                None => {
                    self.settings_opened = false;
                    self.post(json!({ "type": "navTap", "id": "settings:close" }));
                }
            }
        }
    }

    fn execute_nav_target(&mut self, target: &NavTarget) {
        self.set_mode(Mode::Tap, 0.55);
        if self.random() < self.m().cheeky {
            let line = CHEEKY_BUBBLES[self.pick_index(CHEEKY_BUBBLES.len())];
            self.say(line, 2600.0, false);
        }
        if let Some(v) = target.id.strip_prefix("view:") {
            self.post(json!({ "type": "openView", "view": v }));
            if v != "dash" {
                self.roam_view = Some(v.to_owned());
                self.roam_return_at = self.elapsed + 6.5;
            }
        } else if target.id == "settings:open" {
            self.post(json!({ "type": "navTap", "id": "settings:open" }));
            self.settings_opened = true;
            self.trigger_settings_flip();
        } else {
            self.post(json!({ "type": "navTap", "id": target.id }));
        }
    }

    // ---- VRMA one-shots ----

    fn walking_now(&self) -> bool {
        !self.dragging && !self.phys.active && self.mode != Mode::Sleep && (self.pos.tx - self.pos.x).hypot(self.pos.ty - self.pos.y) > 6.0
    }

    /// Never while walking, falling, dragged, thrown, sliding or holding the cursor; and only in her plain idle (or the
    /// cheer an event just started), not in a pose of her own.
    fn can_motion(&self) -> bool {
        !self.dragging && !self.phys.active && self.grab.is_none() && self.slide.is_none() && !self.walking_now() && (self.mode == Mode::Idle || self.mode == Mode::Cheer)
    }

    /// Starts the motion `key` if she can play one now; false when not. force: replaces a motion that is already playing.
    /// then / then_p: the chance of a second motion after this one ends by itself.
    fn start_motion(&mut self, key: Option<&str>, force: bool, then: Option<&str>, then_p: f64) -> bool {
        let Some(key) = key else { return false };
        let name = format!("m:{key}");
        let Some(def) = self.motion_defs.get(key).copied() else { return false };
        if def.looped || def.idle || !self.actions.contains(&name) || !self.can_motion() || (self.motion.is_some() && !force) {
            return false;
        }
        if self.motion.as_ref().is_some_and(|m| m.key == key) {
            // Already playing: rewind it, or it would run past its window.
            self.rewinds.push((name.clone(), def.start, def.rate.unwrap_or(1.0)));
        }
        let until = self.elapsed + f64::from(def.end - def.start) + f64::from(def.hold);
        self.motion = Some(Motion { key: key.to_owned(), name, def, until, then: then.map(str::to_owned), then_p });
        true
    }

    /// A motion ends when its window is over, or at once when she has to move.
    fn update_motion(&mut self) {
        let Some(m) = self.motion.as_ref() else { return };
        if !self.can_motion() {
            self.motion = None;
            return;
        }
        if self.elapsed < m.until {
            return;
        }
        let m = self.motion.take().unwrap();
        if self.mode == Mode::Cheer {
            self.set_mode(if self.waiting_term_id.is_some() { Mode::Sit } else { Mode::Idle }, 0.0);
        }
        if let Some(then) = &m.then {
            if self.random() < m.then_p {
                self.start_motion(Some(then), false, None, 0.0);
            }
        }
    }

    fn greet(&mut self, force: bool) {
        if !force && self.elapsed - self.last_greet_at < 8.0 {
            return;
        }
        self.last_greet_at = self.elapsed;
        let h = chrono::Local::now().hour();
        let night = h >= 23 || h < 5;
        let line = if night && self.random() < 0.5 { self.pick_new(1, &LATE_NIGHT) } else { self.pick_new(0, &GREETINGS) };
        self.say(line, 3000.0, false);
        self.start_motion(line_motion(line), false, None, 0.0);
    }

    fn show_first_greeting(&mut self) {
        let idx = self.first_idx;
        self.first_idx = (idx + 1) % FIRST_GREETINGS.len() as u64;
        self.last_greet_at = self.elapsed;
        let line = FIRST_GREETINGS[(idx % FIRST_GREETINGS.len() as u64) as usize];
        self.say(line, 4200.0, false);
        self.start_motion(line_motion(line), false, None, 0.0);
    }

    // ---- the jump scheduler ----

    fn schedule_idle_jump(&mut self, win_only: bool) -> bool {
        let w = self.vw();
        let cur = self.cur_surface();
        let surfs = self.all_surfaces();
        let hop: Vec<Surface> = surfs
            .into_iter()
            .filter(|s| {
                if cur.as_ref().is_some_and(|c| c.id == s.id) {
                    return false;
                }
                if win_only && !s.id.starts_with("win:") {
                    return false;
                }
                let dy = self.pos.y - s.y;
                if dy < 24.0 || dy > TARGET_HEIGHT * 1.5 {
                    return false;
                }
                let cx = clamp(self.pos.x, s.x + 28.0, s.x + s.w - 28.0);
                (cx - self.pos.x).abs() <= if win_only && cur.is_none() { 700.0 } else { 260.0 }
            })
            .collect();

        if !hop.is_empty() && (cur.is_none() || self.random() < 0.35) {
            let target = hop[self.pick_index(hop.len())].clone();
            let target_x = clamp(clamp(self.pos.x, target.x + 28.0, target.x + target.w - 28.0), EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
            if let Some(c) = &cur {
                let take_off_x = clamp(target_x, c.x + 24.0, c.x + c.w - 24.0);
                self.pending_jump = Some(PendingJump { kind: JumpKind::Up, dir: 0.0, edge_x: take_off_x, surf: Some(target), target_x, until: None });
                self.move_to(take_off_x, self.pos.y);
            } else if (target_x - self.pos.x).abs() > 260.0 {
                // too far to jump from here: walk under it first, then hop (the pending jump expires if she never gets there)
                self.pending_jump = Some(PendingJump { kind: JumpKind::Up, dir: 0.0, edge_x: target_x, surf: Some(target), target_x, until: Some(self.elapsed + 20.0) });
                self.move_to(target_x, self.pos.y);
            } else {
                self.start_hop_up(&target, target_x);
            }
            return true;
        }

        if win_only {
            return false;
        }
        if let Some(c) = cur {
            let can_left = c.x - 24.0 >= EDGE_MARGIN;
            let can_right = c.x + c.w + 24.0 <= w - EDGE_MARGIN;
            if !can_left && !can_right {
                return false;
            }
            let dir = if can_left && can_right {
                if self.random() < 0.5 {
                    -1.0
                } else {
                    1.0
                }
            } else if can_right {
                1.0
            } else {
                -1.0
            };
            let edge_x = clamp(if dir < 0.0 { c.x + 16.0 } else { c.x + c.w - 16.0 }, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
            self.pending_jump = Some(PendingJump { kind: JumpKind::Down, dir, edge_x, surf: None, target_x: 0.0, until: None });
            self.move_to(edge_x, self.pos.y);
            return true;
        }
        false
    }

    fn reset_mischief_timers(&mut self) {
        let m = self.m();
        let wander = self.rnd(m.wander);
        self.next_wander_at = self.elapsed + 7.0_f64.min(wander);
        self.next_jump_at = self.elapsed + self.rnd(m.jump);
        self.next_nav_at = self.elapsed + self.rnd(m.nav);
        self.next_joke_at = self.elapsed + self.rnd(m.term);
        self.next_screen_at = self.elapsed + self.rnd(m.screen);
        self.next_idle_greet_at = self.elapsed + self.rnd(m.greet);
        self.next_act_at = if m.rr.is_some() { self.elapsed + 6.0 } else { f64::INFINITY };
        self.rr_index = 0;
        if m.typing == 0.0 {
            self.typing_pending = None;
        }
        if m.nav.is_none() && m.rr.is_none() {
            self.pending_nav = None;
        }
        if m.screen.is_none() && m.rr.is_none() {
            self.pending_cross = None;
        }
        if m.term.is_none() && m.rr.is_none() && m.typing == 0.0 {
            self.pending_hide = None;
        }
    }

    fn run_act(&mut self, kind: usize, m: &Mischief) -> bool {
        match kind {
            0 => self.act_nav(m),
            1 => self.act_term(m),
            2 => self.schedule_idle_jump(false),
            3 => self.schedule_idle_jump(true),
            4 => self.try_visit_screen(),
            5 => self.act_typing(),
            _ => self.act_bubble(),
        }
    }

    // ---- events ----

    fn handle_resize(&mut self) {
        let (px, py) = self.clamp_pos(self.pos.x, self.pos.y);
        if px != self.pos.x || py != self.pos.y {
            self.need_spring_reset = true;
        }
        self.pos.x = px;
        self.pos.y = py;
        let (tx, ty) = self.clamp_pos(self.pos.tx, self.pos.ty);
        self.pos.tx = tx;
        self.pos.ty = ty;
        self.validate_current_platform();
    }

    pub fn on_event(&mut self, ev: &Value, _rig: &mut dyn Rig) {
        let Some(kind) = ev.get("type").and_then(Value::as_str).filter(|t| !t.is_empty()) else { return };
        match kind {
            "appeared" => {
                self.appeared_at = self.elapsed;
                let w = self.vw();
                let drop_x = clamp(w * 0.68, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
                self.pos.x = drop_x;
                self.pos.tx = drop_x;
                self.pos.y = 90.0;
                self.pos.ty = 90.0;
                self.pending_first_greeting = true;
                self.need_spring_reset = true;
                self.start_fall(false);
            }
            "appActive" => {
                if self.elapsed - self.appeared_at > 6.0 && self.mode == Mode::Idle && !self.phys.active && !self.dragging {
                    self.greet(false);
                }
            }
            "platforms" => self.on_platforms(ev),
            "mischief" => {
                let n = js_round(number(ev.get("level")));
                self.mischief = if n.is_finite() { clamp(n, 0.0, 3.0) as usize } else { 3 };
                self.reset_mischief_timers();
            }
            "typing" => {
                // The user is typing into a terminal; with some luck she goes and closes (hides) it.
                let m = self.m();
                let id = id_of(ev.get("id"));
                if m.typing != 0.0 && self.typing_pending.is_some() {
                    // still typing: keep the pending close fresh
                    if let Some(pt) = self.find_terminal(id.as_deref()) {
                        let elapsed = self.elapsed;
                        if let Some(p) = self.typing_pending.as_mut() {
                            if pt.id == p.0 {
                                p.1 = elapsed;
                            }
                        }
                    }
                    return;
                }
                if m.typing == 0.0 || self.elapsed < self.next_typing_at {
                    return;
                }
                let Some(t) = self.find_terminal(id.as_deref()) else { return };
                if t.status != "idle" {
                    return;
                }
                if self.random() < m.typing {
                    self.typing_pending = Some((t.id, self.elapsed));
                    self.next_typing_at = self.elapsed + m.typing_cool;
                } else {
                    self.next_typing_at = self.elapsed + 10.0;
                }
            }
            "screen" => {
                let edges = |k: &str| -> Vec<(f64, f64)> {
                    ev.get("edges")
                        .and_then(|e| e.get(k))
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|r| Some((r.get(0)?.as_f64()?, r.get(1)?.as_f64()?))).collect())
                        .unwrap_or_default()
                };
                self.screen = Screen { w: number_or_zero(ev.get("w")), h: number_or_zero(ev.get("h")), left: edges("left"), right: edges("right") };
                self.pending_cross = None;
                self.handle_resize();
            }
            "closeDone" => {
                let id = id_of(ev.get("id"));
                if self.pending_hide.as_ref().is_some_and(|p| Some(&p.id) == id.as_ref()) {
                    self.pending_hide = None;
                }
            }
            "grabCursor" => {
                // The user opened the theme chooser: she panics at once (surprised face, a bubble), then leaps at the cursor.
                if self.dragging || self.grab.is_some() {
                    return;
                }
                self.cancel_motion_tasks(true);
                self.pending_hide = None;
                self.typing_pending = None;
                self.current_plat_id = None;
                let (cx, cy) = (number(ev.get("x")), number(ev.get("y")));
                self.grab = Some(Grab { state: GrabState::React, cx, cy, t0: self.elapsed, until: self.elapsed + 8.0, off: (0.0, 0.0), big_t: 0.0, t: 0.0, t0h: 0.0, dur: 0.0, ax: 0.0, ay: 0.0 });
                self.pos.facing_left = cx < self.pos.x;
                self.set_mode(Mode::Alert, 0.5);
                let line = self.pick_new(2, &GRAB_LINES);
                self.say(line, 2800.0, false);
            }
            "cursorAt" => {
                // The cursor's position now (native streams it while she sulks), so she can steer toward it.
                if let Some(g) = self.grab.as_mut() {
                    g.cx = number(ev.get("x"));
                    g.cy = number(ev.get("y"));
                }
            }
            "dragArrive" => {
                // The panel moved to the screen under her held button: she snaps to the cursor and the drag goes on.
                let Some(ds) = self.drag_start.filter(|_| self.dragging) else { return };
                let gx = ds.0 - ds.2;
                let gy = ds.1 - ds.3;
                let (ex, ey) = (number(ev.get("x")), number(ev.get("y")));
                self.pos.x = clamp(ex - gx, 0.0, self.vw());
                self.pos.tx = self.pos.x;
                self.pos.y = clamp(ey - gy, MIN_STAND_Y, self.bottom_y());
                self.pos.ty = self.pos.y;
                self.drag_start = Some((ex, ey, self.pos.x, self.pos.y));
                self.drag_samples.clear();
                self.drag_moved = true;
                self.current_plat_id = None;
                self.need_spring_reset = true;
            }
            "dragEnd" => {
                // Fallback: native saw the button release (the page may not have got it): drop her where the cursor is.
                let Some(ds) = self.drag_start.filter(|_| self.dragging) else { return };
                let gx = ds.0 - ds.2;
                let gy = ds.1 - ds.3;
                let (px, py) = self.clamp_pos(number(ev.get("x")) - gx, number(ev.get("y")) - gy);
                self.pos.x = px;
                self.pos.tx = px;
                self.pos.y = py;
                self.pos.ty = py;
                self.dragging = false;
                self.post(json!({ "type": "dragging", "on": false }));
                self.drag_start = None;
                self.need_spring_reset = true;
                match self.drag_velocity() {
                    Some((vx, vy)) => self.start_throw(vx, vy),
                    None => self.start_fall(true),
                }
            }
            "arrive" => {
                // Native moved the panel to the neighbouring screen: she comes in at the opposite edge and keeps walking.
                let dir = if number(ev.get("dir")) < 0.0 { -1.0 } else { 1.0 };
                let w = self.vw();
                let cf = self.cross_flight;
                self.cancel_motion_tasks(true);
                let x = if dir > 0.0 { EDGE_MARGIN } else { EDGE_MARGIN.max(w - EDGE_MARGIN) };
                self.pos.x = x;
                self.pos.tx = x;
                let ey = number_or_zero(ev.get("y"));
                let y = clamp(if ey == 0.0 { self.bottom_y() } else { ey }, MIN_STAND_Y, self.bottom_y());
                self.pos.y = y;
                self.pos.ty = y;
                self.pos.facing_left = dir < 0.0;
                self.cross_lock = 0.0;
                self.arrive_walk = dir;
                self.need_spring_reset = true;
                self.start_fall(false);
                if let Some((_, cvx, cvy)) = cf {
                    // A throw that flew on into this screen keeps its speed and direction.
                    self.phys.thrown = true;
                    self.phys.vx = cvx;
                    self.phys.vy = cvy;
                    self.arrive_walk = 0.0;
                    let x = if dir > 0.0 { EDGE_MARGIN + 2.0 } else { EDGE_MARGIN.max(w - EDGE_MARGIN - 2.0) };
                    self.pos.x = x;
                    self.pos.tx = x;
                }
            }
            "terminals" => {
                self.terminals = parse_terminals(ev.get("list"));
                let waiting = self.terminals.iter().find(|t| t.status == "waiting").cloned();
                if let Some(w) = waiting {
                    if self.waiting_term_id.as_deref() != Some(w.id.as_str()) && self.mode != Mode::Alert {
                        self.enter_waiting(Some(w));
                    } else if (self.mode == Mode::Point || self.mode == Mode::Sit) && !self.dragging {
                        self.go_to_terminal_title_bar(&w);
                    }
                } else if self.waiting_term_id.is_some() {
                    self.waiting_term_id = None;
                    if self.mode == Mode::Point || self.mode == Mode::Sit {
                        self.set_mode(Mode::Idle, 0.0);
                        self.start_fall(false);
                    }
                } else {
                    self.validate_current_platform();
                }
            }
            "sessionStatus" => {
                let status = ev.get("status").and_then(Value::as_str).unwrap_or_default();
                let sid = id_of(ev.get("sid"));
                if status == "waiting" {
                    let term = self.find_terminal(sid.as_deref()).or_else(|| self.terminals.iter().find(|t| t.status == "waiting").cloned());
                    self.enter_waiting(term);
                } else if status == "idle" && matches!(ev.get("prev").and_then(Value::as_str), Some("busy" | "waiting")) {
                    if self.waiting_term_id.is_some() && (sid.is_none() || self.find_terminal(sid.as_deref()).map(|t| t.id) == self.waiting_term_id) {
                        self.waiting_term_id = None;
                    }
                    self.cancel_motion_tasks(false);
                    self.cheer_clip = "cheer".into();
                    self.set_mode(Mode::Cheer, 2.8);
                    self.spawn_sparkles(7);
                    self.say(LINE_SUCCESS, 2400.0, false);
                    self.start_motion(line_motion(LINE_SUCCESS), true, Some("heart"), SUCCESS_THEN_HEART);
                } else if status == "failed" || status == "error" {
                    if let Some(t) = self.find_terminal(sid.as_deref()) {
                        self.go_to_terminal_title_bar(&t);
                    }
                    self.set_mode(Mode::Alert, 4.5);
                    let line = self.bug_line("");
                    self.say(&line, 4500.0, true);
                }
            }
            "toolResult" => {
                let ok = truthy(ev.get("ok"));
                let (n, mark) = if ok {
                    let n = self.streak + 1;
                    (n, if STREAK_MARKS.contains(&n) { n } else { 0 })
                } else {
                    (0, 0)
                };
                self.streak = n;
                if mark > 0 {
                    self.cheer_clip = "cheer".into();
                    self.set_mode(Mode::Cheer, 3.0);
                    self.spawn_sparkles(9);
                    let text = i18n::tp("mascot.streak", &[("n", &mark.to_string())]);
                    self.say(&text, 2800.0, false);
                    self.start_motion(Some("heart"), true, None, 0.0);
                }
                if !ok {
                    self.on_bug(ev);
                }
            }
            "sysErr" => self.on_bug(ev),
            "levelup" => {
                self.cheer_clip = "cheer".into();
                self.set_mode(Mode::Cheer, 3.5);
                self.spawn_sparkles(12);
                let text = match ev.get("level").filter(|l| truthy(Some(l))) {
                    Some(l) => i18n::tp("mascot.levelup.n", &[("n", &value_text(l))]),
                    None => i18n::t("mascot.levelup"),
                };
                self.say(&text, 3200.0, false);
                self.start_motion(Some("spin"), true, None, 0.0);
            }
            "badge" => {
                self.cheer_clip = "cheer".into();
                self.set_mode(Mode::Cheer, 3.2);
                self.spawn_sparkles(10);
                self.say("mascot.l.badge", 3000.0, false);
                self.start_motion(line_motion("mascot.l.badge"), true, None, 0.0);
            }
            "idle" => {
                let prev = self.idle_seconds;
                self.idle_seconds = number_or_zero(ev.get("seconds"));
                if prev >= 2.0 && self.idle_seconds < 2.0 {
                    self.wake_up();
                } else if self.idle_seconds >= 600.0 && self.mode != Mode::Sleep && self.waiting_term_id.is_none() {
                    self.cancel_motion_tasks(false);
                    self.set_mode(Mode::Sleep, 0.0);
                    self.start_fall(false);
                    self.say(LINE_SLEEP, 4000.0, false);
                }
            }
            "activity" => {
                self.idle_seconds = 0.0;
                self.wake_up();
            }
            "resize" => self.handle_resize(),
            _ => {}
        }
    }

    /// A failed tool or a system error: she goes to its terminal and winces.
    fn on_bug(&mut self, ev: &Value) {
        if let Some(t) = self.find_terminal(id_of(ev.get("sid")).as_deref()) {
            self.go_to_terminal_title_bar(&t);
        }
        self.set_mode(Mode::Alert, 4.5);
        let loc = match ev.get("loc").filter(|l| truthy(Some(l))) {
            Some(l) => format!(" {}", value_text(l)),
            None => String::new(),
        };
        let line = self.bug_line(&loc);
        self.say(&line, 4500.0, true);
    }

    fn on_platforms(&mut self, ev: &Value) {
        // If she stands on another app's window and that window moved, she moves with it. The visible pieces' ids shift when
        // a window in front moves, so the piece she stands on is picked again by overlap with her x.
        let win_top = |list: &[Platform], wid: &Value| list.iter().find(|q| q.wid.as_ref() == Some(wid)).map(|p| (p.wx, p.wy));
        let prev_wid: Option<Value> = match &self.current_plat_id {
            Some(id) if id.starts_with("win:") => self.platforms.iter().find(|q| &q.id == id).and_then(|q| q.wid.clone()),
            _ => None,
        };
        let prev_top = prev_wid.as_ref().and_then(|w| win_top(&self.platforms, w));
        self.platforms = parse_platforms(ev.get("list"));
        self.nav_targets = parse_nav(ev.get("nav"));
        let now_top = prev_wid.as_ref().and_then(|w| win_top(&self.platforms, w));
        if let (Some(wid), Some(now_top)) = (&prev_wid, now_top) {
            if !self.dragging && !self.phys.active {
                if let Some(prev_top) = prev_top {
                    if now_top.0 != prev_top.0 || now_top.1 != prev_top.1 {
                        let ddx = now_top.0 - prev_top.0;
                        if ddx.abs() + (now_top.1 - prev_top.1).abs() > 120.0 {
                            self.need_spring_reset = true;
                        }
                        self.pos.x += ddx;
                        self.pos.tx += ddx;
                        self.pos.y = now_top.1;
                        self.pos.ty = now_top.1;
                        if let Some(pj) = self.pending_jump.as_mut() {
                            pj.edge_x += ddx;
                        }
                    }
                }
                let px = self.pos.x;
                if let Some(piece) = self.platforms.iter().find(|q| q.wid.as_ref() == Some(wid) && px >= q.x + 10.0 && px <= q.x + q.w - 10.0) {
                    self.current_plat_id = Some(piece.id.clone());
                }
            }
        }
        self.validate_current_platform();
    }

    // ---- switching the whole thing on and off ----

    pub fn set_active(&mut self, on: bool, rig: &mut dyn Rig) {
        let resumed = on && !self.active;
        self.active = on;
        if !self.active {
            // Switched off: nothing she started may fire later (Settings closing by itself, a stale return to the dashboard).
            self.settings_timers.clear();
            self.settings_opened = false;
            self.roam_view = None;
        } else if resumed {
            self.need_spring_reset = true;
        }
        self.report_hit_rect(rig);
    }

    /// What the page does once the model and the clips are ready.
    pub fn loaded(&mut self, rig: &mut dyn Rig) {
        self.vrm = true;
        self.actions.clear();
        self.motion_defs.clear();
        for n in ANIM_NAMES {
            if rig.has_action(n) {
                self.actions.insert(n.to_owned());
            }
        }
        for k in MOTION_KEYS {
            let name = format!("m:{k}");
            if rig.has_action(&name) {
                self.actions.insert(name);
            }
            if let Some(d) = rig.motion_def(k) {
                self.motion_defs.insert(k.to_owned(), d);
            }
        }
        let (px, py) = self.clamp_pos(self.vw() * 0.72, self.bottom_y());
        self.pos.x = px;
        self.pos.tx = px;
        self.pos.y = py;
        self.pos.ty = py;
        rig.set_root(px as f32, py as f32, 0.0, 0.0, 1.0, 1.0);
        let mpp = f64::from(rig.metres_per_px());
        rig.set_look_target((px * mpp) as f32, (-(py - TARGET_HEIGHT * 0.82) * mpp) as f32, 2.0);
        self.need_spring_reset = true;
        self.step(1.0 / 30.0, rig);
        self.report_hit_rect(rig);
    }

    // ---- pointer ----

    pub fn pointer_down(&mut self, x: f32, y: f32, t: f64, _rig: &mut dyn Rig) {
        if !self.vrm {
            return;
        }
        let (x, y) = (f64::from(x), f64::from(y));
        self.dragging = true;
        self.drag_moved = false;
        self.motion = None;
        self.cancel_motion_tasks(true);
        self.current_plat_id = None;
        self.drag_start = Some((x, y, self.pos.x, self.pos.y));
        self.drag_samples = vec![(t, x, y)];
        self.last_ptr_t = t;
        self.last_ptr_elapsed = self.elapsed;
        self.post(json!({ "type": "dragging", "on": true }));
        self.wake_up();
    }

    pub fn pointer_move(&mut self, x: f32, y: f32, t: f64) {
        let Some(ds) = self.drag_start.filter(|_| self.dragging) else { return };
        let (x, y) = (f64::from(x), f64::from(y));
        let dx = x - ds.0;
        let dy = y - ds.1;
        if dx.hypot(dy) > 5.0 {
            self.drag_moved = true;
        }
        self.drag_samples.push((t, x, y));
        if self.drag_samples.len() > 24 {
            let extra = self.drag_samples.len() - 24;
            self.drag_samples.drain(..extra);
        }
        self.last_ptr_t = t;
        self.last_ptr_elapsed = self.elapsed;
        // While held she just follows the cursor (native moves the panel to the screen under it): no edge wall here.
        let px = clamp(ds.2 + dx, 0.0, self.vw());
        let py = clamp(ds.3 + dy, MIN_STAND_Y, self.bottom_y());
        if (px - self.pos.x).abs() > 2.0 {
            self.pos.facing_left = px < self.pos.x;
        }
        self.pos.x = px;
        self.pos.y = py;
        self.pos.tx = px;
        self.pos.ty = py;
    }

    pub fn pointer_up(&mut self, _rig: &mut dyn Rig) {
        if !self.dragging {
            return;
        }
        self.dragging = false;
        self.post(json!({ "type": "dragging", "on": false }));
        if !self.drag_moved {
            self.cheer_clip = if self.actions.contains("wave") { "wave".into() } else { "cheer".into() };
            self.set_mode(Mode::Cheer, 2.0);
            self.start_motion(Some("wave2"), true, None, 0.0);
            self.spawn_sparkles(6);
            self.greet(true);
        } else {
            self.need_spring_reset = true;
            match self.drag_velocity() {
                Some((vx, vy)) => self.start_throw(vx, vy),
                None => self.start_fall(true),
            }
        }
        self.drag_start = None;
    }

    // ---- animation ----

    fn desired_anim_name(&self, walking: bool) -> String {
        if self.grab.as_ref().is_some_and(|g| g.state == GrabState::Leap) {
            return "fall".into();
        }
        if self.phys.active && self.phys.thrown {
            return "fall".into();
        }
        if self.phys.active {
            return if self.phys.vy < -20.0 { "jump" } else { "fall" }.into();
        }
        if self.land_squash > 0.35 && !self.phys.active && self.actions.contains("land") {
            return "land".into();
        }
        if let Some(m) = &self.motion {
            if !walking {
                return m.name.clone();
            }
        }
        if walking {
            return if self.actions.contains("m:walk2") { "m:walk2" } else { "walk" }.into();
        }
        match self.mode {
            Mode::Sit => "sit".into(),
            Mode::Point => "point".into(),
            Mode::Tap => "press".into(),
            Mode::Alert => "surprised".into(),
            Mode::Cheer => if self.actions.contains(&self.cheer_clip) { self.cheer_clip.clone() } else { "cheer".into() },
            Mode::Sleep => "sleep".into(),
            Mode::Idle => if self.idle_alt && self.actions.contains("m:idle2") { "m:idle2" } else { "idle" }.into(),
        }
    }

    fn sync_animation_action(&mut self, name: &str, rig: &mut dyn Rig) {
        if self.active_anim.as_deref() == Some(name) {
            return;
        }
        let was_motion = self.active_anim.as_deref().is_some_and(|a| a.starts_with("m:"));
        self.active_anim = Some(name.to_owned());
        if self.actions.contains(name) {
            let md = name.strip_prefix("m:").and_then(|k| self.motion_defs.get(k));
            let start = md.map_or(0.0, |d| d.start);
            let rate = md.and_then(|d| d.rate).filter(|r| *r != 0.0).unwrap_or(1.0);
            let fade_out = if was_motion { MOTION_FADE_OUT } else { CROSSFADE_SEC };
            rig.switch_action(Some(name), CROSSFADE_SEC as f32, fade_out as f32, start, rate);
        } else {
            // No clip for this state: the figure drops the mixer pose so the procedural fallback starts from the rest pose.
            rig.switch_action(None, CROSSFADE_SEC as f32, CROSSFADE_SEC as f32, 0.0, 1.0);
        }
    }

    fn apply_procedural_pose(&self, state: &str, rig: &mut dyn Rig) {
        fn rot(rig: &mut dyn Rig, name: &str, x: f64, y: f64, z: f64) {
            rig.set_bone_euler(name, x as f32, y as f32, z as f32);
        }
        let s = if rig.is_vrm0() { 1.0 } else { -1.0 };
        let t = self.elapsed;
        let breath = (t * 1.8).sin();
        let rest = f64::from(rig.hips_rest_y());

        // Reset base humanoid pose (arms down from T-pose)
        rot(rig, "hips", 0.0, 0.0, 0.0);
        rot(rig, "spine", breath * 0.015, 0.0, 0.0);
        rot(rig, "chest", 0.0, 0.0, 0.0);
        rot(rig, "head", 0.0, 0.0, 0.0);
        rot(rig, "leftUpperArm", 0.0, 0.0, s * (1.22 - breath * 0.02));
        rot(rig, "rightUpperArm", 0.0, 0.0, s * (-1.22 + breath * 0.02));
        rot(rig, "leftLowerArm", 0.0, 0.0, s * 0.14);
        rot(rig, "rightLowerArm", 0.0, 0.0, s * -0.14);
        for b in ["leftUpperLeg", "rightUpperLeg", "leftLowerLeg", "rightLowerLeg", "leftFoot", "rightFoot"] {
            rot(rig, b, 0.0, 0.0, 0.0);
        }
        rig.set_hips_y(rest as f32);
        let hips = |rig: &mut dyn Rig, y: f64| rig.set_hips_y(y as f32);

        match state {
            "idle" => {
                rot(rig, "head", (t * 0.6).sin() * 0.04, (t * 0.45).sin() * 0.12, 0.0);
                rot(rig, "spine", breath * 0.02, 0.0, (t * 0.7).sin() * 0.025);
            }
            "walk" => {
                let w = t * 9.5;
                let step = w.sin();
                rot(rig, "leftUpperLeg", step * 0.55, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -step * 0.55, 0.0, 0.0);
                rot(rig, "leftLowerLeg", (-step).max(0.0) * 0.65, 0.0, 0.0);
                rot(rig, "rightLowerLeg", step.max(0.0) * 0.65, 0.0, 0.0);
                rot(rig, "leftUpperArm", -step * 0.4, 0.0, s * 1.15);
                rot(rig, "rightUpperArm", step * 0.4, 0.0, s * -1.15);
                rot(rig, "spine", 0.06, 0.0, step * 0.04);
                hips(rig, rest + w.sin().abs() * 0.03);
            }
            "jump" => {
                rot(rig, "leftUpperLeg", -0.65, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -0.45, 0.0, 0.0);
                rot(rig, "leftLowerLeg", 1.1, 0.0, 0.0);
                rot(rig, "rightLowerLeg", 0.85, 0.0, 0.0);
                rot(rig, "leftUpperArm", -0.5, 0.0, s * 0.45);
                rot(rig, "rightUpperArm", -0.5, 0.0, s * -0.45);
                rot(rig, "spine", 0.12, 0.0, 0.0);
            }
            "fall" => {
                rot(rig, "leftUpperArm", -0.2, 0.0, s * 0.35);
                rot(rig, "rightUpperArm", -0.2, 0.0, s * -0.35);
                rot(rig, "leftUpperLeg", -0.25, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -0.15, 0.0, 0.0);
                rot(rig, "leftLowerLeg", 0.45, 0.0, 0.0);
                rot(rig, "rightLowerLeg", 0.3, 0.0, 0.0);
            }
            "land" => {
                rot(rig, "leftUpperLeg", -0.45, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -0.45, 0.0, 0.0);
                rot(rig, "leftLowerLeg", 0.85, 0.0, 0.0);
                rot(rig, "rightLowerLeg", 0.85, 0.0, 0.0);
                rot(rig, "spine", 0.18, 0.0, 0.0);
                hips(rig, rest - 0.1);
            }
            "sit" => {
                rot(rig, "leftUpperLeg", -1.45, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -1.45, 0.0, 0.0);
                rot(rig, "leftLowerLeg", 1.45, 0.0, 0.0);
                rot(rig, "rightLowerLeg", 1.45, 0.0, 0.0);
                rot(rig, "spine", (t * 1.4).sin() * 0.03, 0.0, 0.0);
                hips(rig, rest - 0.36);
            }
            "point" => {
                rot(rig, "rightUpperArm", -1.35, 0.0, s * -0.15);
                rot(rig, "rightLowerArm", 0.0, 0.0, s * -0.05);
                rot(rig, "head", 0.0, if self.pos.facing_left { -0.28 } else { 0.28 }, 0.0);
            }
            "press" => {
                let jab = (t * 14.0).sin() * 0.25;
                rot(rig, "rightUpperArm", -1.25 - jab, 0.0, s * -0.2);
                rot(rig, "rightLowerArm", -0.3 + jab, 0.0, s * -0.1);
            }
            "wave" => {
                rot(rig, "rightUpperArm", 0.0, 0.0, s * 1.15);
                rot(rig, "rightLowerArm", 0.0, 0.0, s * (0.45 + (t * 12.0).sin() * 0.4));
            }
            "cheer" => {
                rot(rig, "leftUpperArm", 0.0, 0.0, s * -1.1);
                rot(rig, "rightUpperArm", 0.0, 0.0, s * 1.1);
                rot(rig, "leftLowerArm", 0.0, 0.0, s * 0.25);
                rot(rig, "rightLowerArm", 0.0, 0.0, s * -0.25);
                hips(rig, rest + (t * 8.0).sin().abs() * 0.08);
            }
            "surprised" => {
                rot(rig, "spine", -0.12, 0.0, 0.0);
                rot(rig, "leftUpperArm", -0.4, 0.0, s * 0.55);
                rot(rig, "rightUpperArm", -0.4, 0.0, s * -0.55);
            }
            "sleep" => {
                rot(rig, "hips", -std::f64::consts::PI * 0.46, 0.0, 0.0);
                rot(rig, "head", 0.15, 0.2, 0.12);
                rot(rig, "leftUpperArm", 0.2, 0.0, s * 1.3);
                rot(rig, "rightUpperArm", 0.2, 0.0, s * -1.3);
                hips(rig, rest - 0.62);
            }
            _ => {}
        }
    }

    fn apply_expressions(&self, rig: &mut dyn Rig) {
        for n in ["happy", "surprised", "relaxed", "blink", "aa"] {
            rig.set_expression(n, 0.0);
        }
        let is_talking = !self.bubble.hidden;
        if is_talking && self.mode != Mode::Sleep {
            let mouth = ((self.elapsed * 16.0).sin() * 0.5 + 0.35).max(0.0) * 0.65;
            rig.set_expression("aa", mouth as f32);
        }
        if self.mode == Mode::Sleep {
            rig.set_expression("relaxed", 0.85);
            rig.set_expression("blink", 1.0);
            return;
        }
        if self.mode == Mode::Alert {
            rig.set_expression("surprised", 1.0);
            return;
        }
        if self.mode == Mode::Cheer || (is_talking && self.mode == Mode::Idle) {
            rig.set_expression("happy", if self.mode == Mode::Cheer { 0.95 } else { 0.45 });
        }
        let bp = self.elapsed % 4.0;
        if bp > 3.85 && self.mode != Mode::Cheer {
            let blink = (((bp - 3.85) / 0.15) * std::f64::consts::PI).sin();
            rig.set_expression("blink", blink as f32);
        }
    }

    fn update_look_at(&self, rig: &mut dyn Rig) {
        let mpp = f64::from(rig.metres_per_px());
        match self.focus_point {
            Some((fx, fy)) if matches!(self.mode, Mode::Point | Mode::Alert | Mode::Sit) => {
                rig.set_look_target((fx * mpp) as f32, (-fy * mpp) as f32, 1.2);
            }
            _ => {
                rig.set_look_target((self.pos.x * mpp) as f32, (-(self.pos.y - TARGET_HEIGHT * 0.82) * mpp) as f32, 2.0);
            }
        }
    }

    // ---- the step ----

    /// One frame of the simulation, and the rig calls that follow from it (the caller renders after).
    pub fn step(&mut self, dt: f32, rig: &mut dyn Rig) {
        self.step_sim(f64::from(dt), rig);
    }

    fn step_sim(&mut self, dt: f64, rig: &mut dyn Rig) {
        self.elapsed += dt;
        let now = self.elapsed;
        self.fx.retain(|f| now < f.born + f64::from(f.life));
        self.run_settings_timers();
        if self.land_squash > 0.0 {
            self.land_squash = 0.0_f64.max(self.land_squash - dt * 4.5);
        }

        if self.bubble.until > 0.0 && self.elapsed >= self.bubble.until {
            self.bubble.hidden = true;
            self.bubble.until = 0.0;
        }

        if self.mode_until > 0.0 && self.elapsed >= self.mode_until {
            if self.mode == Mode::Point {
                self.set_mode(Mode::Sit, 0.0);
            } else {
                self.set_mode(if self.waiting_term_id.is_some() { Mode::Sit } else { Mode::Idle }, 0.0);
            }
        }

        if self.mode == Mode::Sleep && self.elapsed >= self.zzz_at {
            self.zzz_at = self.elapsed + 1.6;
            self.spawn_zzz();
        }

        // Physics: drop / jump-down / hop-up
        if self.phys.active && self.phys.thrown && !self.dragging {
            self.step_throw(dt);
        } else if self.phys.active && self.phys.arc.is_some() && !self.dragging {
            self.step_arc(dt);
        } else if self.phys.active && !self.dragging {
            let w = self.vw();
            let prev_y = self.pos.y;
            self.phys.vy += GRAVITY * dt;
            self.pos.x = clamp(self.pos.x + self.phys.vx * dt, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
            self.pos.y += self.phys.vy * dt;

            if self.phys.vy >= 0.0 {
                let surf = self.find_surface_below(self.pos.x, prev_y);
                if self.pos.y >= surf.y {
                    self.pos.y = surf.y;
                    self.pos.tx = self.pos.x;
                    self.pos.ty = self.pos.y;
                    self.phys.active = false;
                    self.phys.vx = 0.0;
                    self.phys.vy = 0.0;
                    self.current_plat_id = if surf.kind == SurfKind::Floor { None } else { Some(surf.id) };
                    self.land_squash = 1.0;
                    self.need_spring_reset = true;
                    if self.arrive_walk != 0.0 {
                        let x = self.clamp_x(self.pos.x + self.arrive_walk * 190.0);
                        self.move_to(x, self.pos.y);
                        self.arrive_walk = 0.0;
                    }
                    if self.pending_first_greeting {
                        self.pending_first_greeting = false;
                        self.show_first_greeting();
                    } else if self.phys.is_drop {
                        self.greet(true);
                    }
                }
            }
        }

        // Pending jump trigger when reaching edge
        if self.pending_jump.is_some() && !self.dragging && !self.phys.active && self.mode == Mode::Idle {
            let pj = self.pending_jump.clone().unwrap();
            if (self.pos.x - pj.edge_x).abs() <= 8.0 {
                self.pending_jump = None;
                match (pj.kind, &pj.surf) {
                    (JumpKind::Down, _) => self.start_jump_off(pj.dir),
                    (JumpKind::Up, Some(s)) => self.start_hop_up(s, pj.target_x),
                    _ => {}
                }
            }
        }

        // Walking to a screen edge to step onto the neighbouring monitor
        if let Some(pc) = self.pending_cross.as_ref() {
            let (dir, px, py, until) = (pc.dir, pc.x, pc.y, pc.until);
            if self.dragging || self.elapsed > until {
                self.pending_cross = None;
            } else if !self.phys.active && (self.pos.x - px).abs() <= 4.0 && (self.pos.y - py).abs() <= 8.0 {
                if self.edge_open(dir, self.pos.y, true) {
                    self.request_cross(dir);
                } else {
                    self.pending_cross = None;
                }
            }
        }

        // Pending navigation tap when reaching target
        if self.pending_nav.is_some() && !self.dragging && !self.phys.active && self.mode == Mode::Idle && (self.pos.tx - self.pos.x).hypot(self.pos.ty - self.pos.y) <= 10.0 {
            let target = self.pending_nav.take().unwrap();
            self.execute_nav_target(&target);
        }

        // She reaches the terminal's title bar, says her line, and only then hides it.
        if let Some(mut ph) = self.pending_hide.clone() {
            let t = self.find_terminal(Some(&ph.id));
            // can_close false: native can't close it now (the dashboard minimized or hidden), so she gives up, not later.
            let gone = t.as_ref().is_none_or(|t| t.status != "idle" || !t.can_close);
            if gone || self.waiting_term_id.is_some() || self.dragging || self.elapsed > ph.until {
                self.pending_hide = None;
            } else if !self.phys.active && (self.pos.tx - self.pos.x).hypot(self.pos.ty - self.pos.y) <= 10.0 {
                let t = t.unwrap();
                // The X button is only used when she can stand on it: it must lie on the visible part of the title bar.
                let w = self.vw();
                let c = t.close.filter(|c| c.0 >= t.x && c.0 + c.2 <= t.x + t.w && c.0 + c.2 / 2.0 >= EDGE_MARGIN && c.0 + c.2 / 2.0 <= w - EDGE_MARGIN);
                if ph.stage == 0 {
                    ph.stage = 1;
                    ph.at = self.elapsed;
                    self.say(&ph.line, 2200.0, false);
                } else if ph.stage == 1 && self.elapsed - ph.at >= 0.9 {
                    if let Some(c) = c {
                        let stand_y = if t.y >= MIN_STAND_Y { t.y + 6.0 } else { clamp(t.y + 36.0, MIN_STAND_Y, self.bottom_y()) };
                        ph.stage = 2;
                        self.move_to(c.0 + c.2 / 2.0, stand_y);
                        self.pos.facing_left = c.0 + c.2 / 2.0 < self.pos.x;
                    } else {
                        // No X she can stand on: native still closes it the same way, after the user stopped typing.
                        ph.stage = 4;
                        ph.until = self.elapsed + 20.0;
                        ph.last_post = -1.0;
                    }
                } else if ph.stage == 2 {
                    ph.stage = 3;
                    ph.at = self.elapsed;
                    self.set_mode(Mode::Tap, 1.0);
                } else if ph.stage == 3 && self.elapsed - ph.at >= 0.95 {
                    // Native closes it once the user has not typed there for 1.2 s and answers closeDone; she waits at the X.
                    ph.stage = 4;
                    ph.until = self.elapsed + 20.0;
                    ph.last_post = -1.0;
                }
                if ph.stage == 4 && self.elapsed - ph.last_post >= 0.4 {
                    ph.last_post = self.elapsed;
                    if self.active {
                        self.post(json!({ "type": "closeTerminal", "id": ph.id }));
                    }
                }
                self.pending_hide = Some(ph);
            }
        }

        // Sulking at the theme chooser: she panics, leaps at the cursor, hangs from it by her hand while native keeps the
        // real cursor at her hand for 2-3 s, then lets go and falls.
        if let Some(g) = self.grab.as_ref() {
            let (state, until, t0) = (g.state, g.until, g.t0);
            if self.elapsed > until || self.dragging {
                self.end_grab(false);
            } else if state == GrabState::React {
                if self.elapsed - t0 >= 0.12 {
                    self.begin_leap(rig);
                }
            } else if state == GrabState::Leap {
                self.step_leap(dt, rig);
            } else {
                self.step_hold(rig);
            }
        }
        if self.pending_jump.as_ref().and_then(|p| p.until).is_some_and(|u| self.elapsed > u) {
            self.pending_jump = None;
        }

        // Idle behaviors on platforms / floor, scaled by the mischief level
        if self.elapsed >= self.next_idle_switch_at {
            self.next_idle_switch_at = self.elapsed + self.rnd(Some(IDLE_SWITCH_EVERY));
            let was = self.idle_alt;
            self.idle_alt = self.random() < 0.5;
            let d2 = self.motion_defs.get("idle2").copied();
            // The variant plays once: a fresh start gets the next flip no later than its end, a running one keeps its time left.
            if let (true, Some(d2), false) = (self.idle_alt, d2, was) {
                self.next_idle_switch_at = self.next_idle_switch_at.min(self.elapsed + f64::from(d2.end - d2.start) - 0.5);
            }
        }
        if self.mode == Mode::Idle
            && !self.dragging
            && !self.phys.active
            && self.slide.is_none()
            && self.waiting_term_id.is_none()
            && self.roam_view.is_none()
            && self.pending_jump.is_none()
            && self.pending_nav.is_none()
            && self.pending_cross.is_none()
            && self.pending_hide.is_none()
            && self.grab.is_none()
            && self.motion.is_none()
        {
            let w = self.vw();
            let m = self.m();
            if self.elapsed >= self.next_fidget_at {
                self.next_fidget_at = self.elapsed + self.rnd(Some(FIDGET_EVERY));
                let f = FIDGETS[self.pick_index(FIDGETS.len())];
                self.start_motion(Some(f), false, None, 0.0);
            }
            if self.elapsed >= self.next_wander_at {
                self.next_wander_at = self.elapsed + self.rnd(m.wander);
                let cur = self.cur_surface();
                if let Some(c) = cur.as_ref().filter(|c| c.w >= 72.0) {
                    let lo = clamp(c.x + 28.0, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
                    let hi = clamp(c.x + c.w - 28.0, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
                    if hi > lo + 8.0 {
                        let x = lo + self.random() * (hi - lo);
                        self.move_to(x, c.y);
                    }
                } else if cur.is_none() {
                    let x = 90.0 + self.random() * 40.0_f64.max(w - 180.0);
                    self.move_to(x, self.bottom_y());
                }
            }

            if self.elapsed >= self.next_idle_greet_at && self.idle_seconds < 600.0 {
                self.next_idle_greet_at = self.elapsed + self.rnd(m.greet);
                self.greet(false);
            }

            if m.rr.is_some() {
                // Crazy: a round-robin, one behaviour every rr seconds; impossible ones are skipped until the next round.
                // A pending typing-close does not wait for its turn: she goes right away.
                if self.typing_pending.is_some() {
                    self.act_typing();
                }
                if self.elapsed >= self.next_act_at {
                    for k in 0..RR_COUNT {
                        let i = (self.rr_index + k) % RR_COUNT;
                        if self.run_act(i, m) {
                            self.rr_index = (i + 1) % RR_COUNT;
                            break;
                        }
                    }
                    self.next_act_at = self.elapsed + self.rnd(m.rr);
                }
            } else {
                if self.elapsed >= self.next_jump_at {
                    self.next_jump_at = self.elapsed + self.rnd(m.jump);
                    self.schedule_idle_jump(false);
                }
                if self.elapsed >= self.next_screen_at {
                    self.next_screen_at = self.elapsed + self.rnd(m.screen);
                    self.try_visit_screen();
                }
                if self.elapsed >= self.next_nav_at {
                    self.next_nav_at = self.elapsed + self.rnd(m.nav);
                    self.act_nav(m);
                }
                if self.elapsed >= self.next_joke_at {
                    self.next_joke_at = self.elapsed + self.rnd(m.term);
                    self.act_term(m);
                }
                if self.typing_pending.is_some() {
                    self.act_typing();
                }
            }
        }

        if self.roam_view.is_some() && self.elapsed >= self.roam_return_at {
            self.roam_view = None;
            self.post(json!({ "type": "openView", "view": "dash" }));
        }

        // Sliding on friction after a hard landing, then standing still
        if let Some(vx) = self.slide {
            if self.phys.active || self.dragging {
                self.slide = None;
            } else {
                let lo = EDGE_MARGIN;
                let hi = EDGE_MARGIN.max(self.vw() - EDGE_MARGIN);
                self.pos.x = clamp(self.pos.x + vx * dt, lo, hi);
                let vx = vx * (-5.0 * dt).exp();
                self.slide = Some(vx);
                self.pos.tx = self.pos.x;
                let sf = self.cur_surface();
                if self.current_plat_id.is_some() && sf.as_ref().is_none_or(|s| self.pos.x < s.x + 10.0 || self.pos.x > s.x + s.w - 10.0) {
                    self.slide = None;
                    self.start_fall(false);
                } else if vx.abs() < 12.0 || self.pos.x == lo || self.pos.x == hi {
                    self.slide = None;
                }
            }
        }

        // Smooth slide toward target when grounded
        let mut walking = false;
        if !self.dragging && !self.phys.active {
            let dx = self.pos.tx - self.pos.x;
            let dy = self.pos.ty - self.pos.y;
            let dist = dx.hypot(dy);
            // Another height: walk along what she stands on to the take-off point, then jump (never a walk through the air).
            let climb = dy.abs() > CLIMB_STEP && self.mode != Mode::Sleep;
            let sup = if climb { self.support_under() } else { None };
            let take_off = sup.map_or(0.0, |(lo, hi)| clamp(self.pos.tx - sign(dx) * dx.abs().min(ARC_REACH), lo, hi));
            if climb && (sup.is_none() || (take_off - self.pos.x).abs() <= 3.0) {
                self.start_arc(self.pos.tx, self.pos.ty);
            } else if sup.is_some() {
                walking = true;
                self.pos.x += sign(take_off - self.pos.x) * (take_off - self.pos.x).abs().min(210.0 * dt);
            } else if dist > 1.0 {
                if dist > 6.0 && self.mode != Mode::Sleep {
                    walking = true;
                }
                let step = dist.min(210.0 * dt);
                self.pos.x += (dx / dist) * step;
                self.pos.y += (dy / dist) * step;
            } else {
                self.pos.x = self.pos.tx;
                self.pos.y = self.pos.ty;
            }
        }

        if self.vrm {
            self.update_motion();
            let anim = self.desired_anim_name(walking);
            self.sync_animation_action(&anim, rig);
            for (name, time, scale) in std::mem::take(&mut self.rewinds) {
                if name == anim {
                    rig.set_action_time(&name, time);
                    rig.set_action_scale(&name, scale);
                }
            }

            if self.actions.contains(&anim) {
                rig.advance(dt as f32);
                // The idle variant never wraps: when its window is over, back to the normal idle.
                if self.idle_alt && anim == "m:idle2" {
                    if let Some(d) = self.motion_defs.get("idle2") {
                        if rig.action_time(&anim) >= d.end {
                            self.idle_alt = false;
                        }
                    }
                }
                // A held pose (finger heart): freeze on the last frame of its window until the hold is over.
                if let Some(m) = &self.motion {
                    if m.name == anim && m.def.hold != 0.0 && rig.action_time(&anim) >= m.def.end {
                        rig.set_action_scale(&anim, 0.0);
                    }
                }
            } else {
                self.apply_procedural_pose(&anim, rig);
            }

            // Facing: turn body toward walk/jump direction (~80 deg), face camera otherwise
            let target_yaw = if walking || self.phys.active {
                if self.pos.facing_left {
                    -std::f64::consts::PI * 0.44
                } else {
                    std::f64::consts::PI * 0.44
                }
            } else if self.mode == Mode::Sit {
                if self.pos.facing_left {
                    -0.55
                } else {
                    0.55
                }
            } else if self.mode == Mode::Point {
                if self.pos.facing_left {
                    -0.42
                } else {
                    0.42
                }
            } else {
                0.0
            };
            self.model_yaw = lerp(self.model_yaw, target_yaw, 1.0_f64.min(dt * 12.0));

            if self.hit_squash > 0.0 {
                self.hit_squash = 0.0_f64.max(self.hit_squash - dt * 4.0);
            }
            let landing = self.land_squash > 0.01 && !self.phys.active;
            let squash_y = (if landing { 1.0 - self.land_squash * 0.08 } else { 1.0 }) * (1.0 - self.hit_squash * 0.1);
            let squash_xz = (if landing { 1.0 + self.land_squash * 0.05 } else { 1.0 }) * (1.0 + self.hit_squash * 0.06);
            // Leans with the throw: a slight roll in proportion to the horizontal speed while she flies.
            let holding = self.grab.as_ref().is_some_and(|g| g.state == GrabState::Hold);
            let leaping = self.grab.as_ref().is_some_and(|g| g.state == GrabState::Leap);
            let roll_target = if holding {
                (self.elapsed * 2.6).sin() * 0.14
            } else if (self.phys.active && self.phys.thrown) || leaping {
                -clamp(self.phys.vx / THROW_MAX, -1.0, 1.0) * 0.5
            } else {
                0.0
            };
            self.flight_roll = lerp(self.flight_roll, roll_target, 1.0_f64.min(dt * 10.0));
            rig.set_root(self.pos.x as f32, self.pos.y as f32, self.model_yaw as f32, self.flight_roll as f32, squash_xz as f32, squash_y as f32);
            self.rendered_pos = (self.pos.x, self.pos.y);

            self.apply_expressions(rig);
            self.update_look_at(rig);
            rig.set_skirt_falling(self.phys.active);
            if self.need_spring_reset {
                rig.reset_springs();
                self.need_spring_reset = false;
            }
            rig.update_vrm(dt.min(1.0 / 30.0) as f32);
        }

        self.place_bubble(rig);
        self.report_hit_rect(rig);
    }
}
