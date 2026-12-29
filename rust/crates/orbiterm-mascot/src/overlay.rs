//! Viktoria's window (what `Mascot.swift` and Windows' `mascot.js` do): see-through, over the visible part of the screen she is
//! on, above the other windows, letting every click through except where she is. She walks on the other windows' top edges and on
//! the app's own surfaces, steps onto the next screen, and sulks at the cursor. Her figure (`figure`, `draw`, `brain`) and the
//! window exist only while she is switched on and downloaded. What only one system knows is `mac` and `win`, the same functions
//! in both.

mod hands;
mod places;
mod screens;
mod stage;
mod told;

use stage::*;
use crate::asset;
#[cfg(target_os = "macos")]
use crate::mac as sys;
use crate::place::{Main, Note, Rect, Screen, View, Win};
#[cfg(windows)]
use crate::win as sys;
use crate::brain::Brain;
use crate::draw::Draw;
use crate::face::{Calls, Face};
use crate::figure::Figure;
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_engine::view::{NativeEvent, SessionBrief};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sys::{Mouse, Notes, Panel};

/// She is held at most this long: a drag the app still believes in after it (a release nobody saw) ends and she drops.
const DRAG_MAX: Duration = Duration::from_secs(15);
/// The odds she runs to the cursor for each mischief level, and the least time between two such runs.
const SULK_ODDS: [f64; 4] = [0.0, 0.3, 0.6, 1.0];
const SULK_GAP: Duration = Duration::from_secs(30);
/// Which of her first greetings is next.
const GREETING: &str = "mascotGreeting";

struct Current(Entity<Overlay>);
impl Global for Current {}

fn current(cx: &App) -> Option<Entity<Overlay>> {
    Some(cx.try_global::<Current>()?.0.clone())
}

fn with(cx: &mut App, f: impl FnOnce(&mut Overlay, &mut Context<Overlay>)) {
    if let Some(o) = current(cx) {
        o.update(cx, |o, cx| f(o, cx));
    }
}

pub fn init(cx: &mut App) {
    if current(cx).is_some() {
        return;
    }
    let overlay = cx.new(Overlay::new);
    cx.set_global(Current(overlay));
}

/// Shows or removes her to match the switch and the download.
pub fn refresh(cx: &mut App) {
    with(cx, |o, cx| o.refresh(cx));
}

/// ⌘R: her figure is made again at once.
pub fn reload(cx: &mut App) {
    with(cx, |o, cx| o.reload(cx));
}

/// The main window: the screen she starts on, and the surfaces she walks on are laid out against it.
pub fn set_main(window: &mut Window, cx: &mut App) {
    let main = view_number(window).map(|id| (Window::window_handle(window), id));
    with(cx, |o, cx| {
        o.main = main;
        o.moved(cx);
    });
}

/// The terminals the main window shows and the panels and tab targets she can walk on or tap, as `mascotTerminalSnapshots`,
/// `web panels` and `nav targets` told them: JSON objects with `x`, `y`, `w` (`h`) in points from the main window's top left.
pub fn set_surfaces(terminals: Vec<Value>, panels: Vec<Value>, nav: Vec<Value>, cx: &mut App) {
    with(cx, |o, _| {
        o.raw_terminals = terminals;
        o.raw_panels = panels;
        o.raw_nav = nav;
        o.push_terminals();
        o.refresh_platforms();
    });
}

/// The main window moved, was resized, minimised or came back.
pub fn main_moved(cx: &mut App) {
    with(cx, |o, cx| o.moved(cx));
}

pub fn send(event: Value, cx: &mut App) {
    with(cx, |o, _| o.send(event));
}

pub fn sessions(list: &[SessionBrief], cx: &mut App) {
    with(cx, |o, _| o.sessions(list));
}

pub fn native_events(events: &[NativeEvent], cx: &mut App) {
    with(cx, |o, _| o.native_events(events));
}

pub fn social(json: &str, cx: &mut App) {
    with(cx, |o, _| o.social(json));
}

pub fn typing(chat: &str, cx: &mut App) {
    with(cx, |o, _| o.typing(chat));
}

pub fn idle(seconds: f64, cx: &mut App) {
    with(cx, |o, _| o.idle(seconds));
}

pub fn theme_chooser_opened(cx: &mut App) {
    with(cx, |o, cx| o.sulk(cx));
}

/// Gives the real cursor back: always safe.
pub fn release_cursor(cx: &mut App) {
    with(cx, |o, _| o.release_cursor());
}

/// One of the app's other windows, if it is on the screen: its number, its place from the main window's top left in the main
/// window's points, and how large a point of its own is in those.
pub fn beside_main(window: &Window, cx: &App) -> Option<(i64, Rect, f64)> {
    let main = current(cx)?.read(cx).main_now(cx)?;
    let own = sys::main_window(view_number(window)?).filter(|w| w.visible)?;
    let s = main.scale;
    let place = Rect { x: (own.frame.x - main.frame.x) / s, y: (own.frame.y - main.frame.y) / s, w: own.frame.w / s, h: own.frame.h / s };
    Some((own.number, place, own.scale / s))
}

pub fn is_shown(cx: &App) -> bool {
    current(cx).is_some_and(|o| o.read(cx).shown)
}

/// The main window's view (Mac) or window (Windows), as a number.
fn view_number(window: &Window) -> Option<usize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        #[cfg(target_os = "macos")]
        RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr() as usize),
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as usize),
        _ => None,
    }
}

enum Incoming {
    Note(Note),
    /// Events for her are waiting in the outbox.
    Flush,
}

struct Overlay {
    making: Option<Task<()>>,
    stage: Option<Stage>,
    face: Option<Entity<Face>>,
    window: Option<AnyWindowHandle>,
    /// What the window was drawn for (the scale), shared with it.
    ratio: Rc<Cell<f32>>,
    /// Events for her that wait to be given to her behaviour.
    outbox: RefCell<Vec<Value>>,
    frames: Option<Task<()>>,
    framing: bool,
    notes: Option<Notes>,
    mouse: Option<Mouse>,
    /// Goes last: the ones above are in it or listen with it.
    panel: Option<Rc<Panel>>,
    /// Which figure this is, counted up: what is left of one before says nothing any more.
    page: usize,
    /// There is no window to be had here: not tried again until she is switched on anew.
    gave_up: bool,
    loaded: bool,
    shown: bool,
    asleep: bool,
    /// Her rectangle in the page's points, where clicks are taken.
    hit: Option<Rect>,
    dragging: bool,
    crossed: bool,
    drag_since: Instant,
    screen: Option<i64>,
    /// Her screen's (`Screen::scale`).
    scale: f64,
    windows: Vec<Win>,
    status: HashMap<String, String>,
    last_terminals: String,
    last_platforms: String,
    last_idle: f64,
    appeared: bool,
    raw_terminals: Vec<Value>,
    raw_panels: Vec<Value>,
    raw_nav: Vec<Value>,
    main: Option<(AnyWindowHandle, usize)>,
    /// The main window as of the last look.
    dash: Option<Main>,
    typed: HashMap<String, Instant>,
    typing_sent: HashMap<String, Instant>,
    held: bool,
    hold_target: (f64, f64),
    last_hold: Option<Instant>,
    last_sulk: Option<Instant>,
    inbox: async_channel::Sender<Incoming>,
    poll: Option<Task<()>>,
    drag_watch: Option<Task<()>>,
    stream: Option<Task<()>>,
    hold: Option<Task<()>>,
}

impl Overlay {
    fn new(cx: &mut Context<Self>) -> Overlay {
        let (inbox, rx) = async_channel::unbounded::<Incoming>();
        cx.spawn(async move |this, cx| {
            while let Ok(m) = rx.recv().await {
                if this.update(cx, |this, cx| this.take(m, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Overlay {
            making: None,
            stage: None,
            face: None,
            window: None,
            ratio: Rc::new(Cell::new(1.0)),
            outbox: RefCell::new(Vec::new()),
            frames: None,
            framing: false,
            notes: None,
            mouse: None,
            panel: None,
            page: 0,
            gave_up: false,
            loaded: false,
            shown: false,
            asleep: false,
            hit: None,
            dragging: false,
            crossed: false,
            drag_since: Instant::now(),
            screen: None,
            scale: 1.0,
            windows: Vec::new(),
            status: HashMap::new(),
            last_terminals: String::new(),
            last_platforms: String::new(),
            last_idle: -1.0,
            appeared: false,
            raw_terminals: Vec::new(),
            raw_panels: Vec::new(),
            raw_nav: Vec::new(),
            main: None,
            dash: None,
            typed: HashMap::new(),
            typing_sent: HashMap::new(),
            held: false,
            hold_target: (0.0, 0.0),
            last_hold: None,
            last_sulk: None,
            inbox,
            poll: None,
            drag_watch: None,
            stream: None,
            hold: None,
        }
    }

    // ---- switch ----

    fn enabled(cx: &App) -> bool {
        crate::is_enabled(cx)
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) {
            self.gave_up = false;
            self.hide_panel(cx);
            return;
        }
        if self.panel.is_none() && !self.gave_up {
            self.make_panel(cx);
        }
        if self.panel.is_none() {
            return;
        }
        if !self.shown {
            // The first time, and every time she is switched on again: start on the main window's screen.
            self.screen = self.initial_screen(cx);
        }
        self.apply_frame(cx);
        if !self.shown {
            self.shown = true;
            if let Some(p) = &self.panel {
                p.show();
            }
            self.sync_active(cx);
            self.watch_mouse(cx);
            self.start_polling(cx);
            self.poll_windows(cx);
            self.push_terminals();
            self.greet();
        }
    }

    /// She came up: she says so once.
    fn greet(&mut self) {
        if self.loaded && self.shown && !self.appeared {
            self.appeared = true;
            self.send(json!({ "type": "appeared" }));
            prefs::set(GREETING, Self::greeting() + 1);
        }
    }

    fn greeting() -> u64 {
        prefs::number(GREETING).map_or(0, |n| n as u64 % 1000)
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) {
            return;
        }
        self.gave_up = false;
        if self.panel.is_some() {
            self.make_stage(Duration::ZERO, cx);
        } else {
            self.refresh(cx);
        }
    }

    /// The main window changed: where she can walk changes with it.
    fn moved(&mut self, cx: &mut Context<Self>) {
        self.dash = self.main_now(cx);
        self.refresh(cx);
        if self.shown {
            self.poll_windows(cx);
            self.push_terminals();
        }
    }

    // ---- her figure ----

    // ---- screens ----

    fn main_now(&self, cx: &App) -> Option<Main> {
        let (handle, view) = self.main?;
        // Its number is only good while the window is there.
        cx.windows().contains(&handle).then(|| sys::main_window(view)).flatten()
    }

    // ---- activity ----

    /// She is drawn only while she is up and the display is on.
    fn sync_active(&mut self, cx: &mut Context<Self>) {
        let on = self.shown && !self.asleep;
        if let Some(st) = &mut self.stage {
            st.brain.set_active(on, &mut st.fig);
        }
        self.pump(cx);
        if on {
            self.start_frames(cx);
        }
    }

    // ---- mouse ----

    // ---- sulking at the cursor ----

    // ---- what the page tells ----

    // ---- what the app tells her ----

    // ---- where she can stand ----
}

/// A run with no window on the screen (`ORBITERM_HIDDEN`): the real mouse is not what holds her.
fn unseen() -> bool {
    std::env::var_os("ORBITERM_HIDDEN").is_some()
}

/// The primary button is down (always, in a run nobody sees: its presses are made by hand).
fn held_down() -> bool {
    unseen() || sys::button_down()
}

/// A rectangle for the page, in whole points.
fn whole(r: &Rect) -> Value {
    json!({ "x": r.x.round() as i64, "y": r.y.round() as i64, "w": r.w.round() as i64, "h": r.h.round() as i64 })
}

/// A chance, 0 to 1.
fn chance(odds: f64) -> bool {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    f64::from(n % 10_000) / 10_000.0 < odds
}
