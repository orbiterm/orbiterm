//! Viktoria's window (what `Mascot.swift` and Windows' `mascot.js` do): see-through, over the visible part of the screen she is
//! on, above the other windows, letting every click through except where she is. She walks on the other windows' top edges and on
//! the app's own surfaces, steps onto the next screen, and sulks at the cursor. Her figure (`figure`, `draw`, `brain`) and the
//! window exist only while she is switched on and downloaded. What only one system knows is `mac` and `win`, the same functions
//! in both.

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

/// What an offscreen run looks at: not something the app uses.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub struct Probe {
    pub hit: Option<(f64, f64, f64, f64)>,
    pub mode: &'static str,
    pub anim: Option<String>,
    pub at: (f32, f32),
    pub bubble: Option<String>,
    pub frames: u64,
    pub through: Option<bool>,
    pub frame: Option<(f64, f64, f64, f64)>,
    pub ratio: f32,
    pub made: bool,
}

#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn probe(cx: &App) -> Option<Probe> {
    let o = current(cx)?.read(cx);
    let v = o.last_view.as_ref();
    Some(Probe {
        hit: o.hit.map(|r| (r.x, r.y, r.w, r.h)),
        mode: v.map_or("", |v| v.mode),
        anim: v.and_then(|v| v.anim.clone()),
        at: v.map_or((0.0, 0.0), |v| (v.x, v.y)),
        bubble: v.and_then(|v| v.bubble.as_ref()).filter(|b| b.shown).map(|b| b.text.clone()),
        frames: o.drawn,
        through: o.panel.as_ref().map(|p| p.through()),
        frame: o.panel.as_ref().map(|p| p.frame()).map(|f| (f.x, f.y, f.w, f.h)),
        ratio: o.ratio.get(),
        made: o.stage.is_some(),
    })
}

/// The vertical ranges where other screens meet one made-up screen's left and right edges: `(id, frame, visible, scale)`, each
/// rectangle `[x, y, w, h]`; `own` is the index of the screen she is on.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn edges_of(screens: &[(i64, [f64; 4], [f64; 4], f64)], own: usize) -> (Vec<[i64; 2]>, Vec<[i64; 2]>) {
    let rect = |r: [f64; 4]| Rect { x: r[0], y: r[1], w: r[2], h: r[3] };
    let all: Vec<Screen> = screens.iter().map(|s| Screen { id: s.0, frame: rect(s.1), visible: rect(s.2), scale: s.3 }).collect();
    (Overlay::edge_ranges(&all, &all[own], -1), Overlay::edge_ranges(&all, &all[own], 1))
}

/// Whether a click at this point of her window would be hers.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn takes_click_at(x: f64, y: f64, cx: &App) -> bool {
    current(cx).is_some_and(|o| o.read(cx).takes_click(x, y))
}

enum Incoming {
    Note(Note),
    /// Events for her are waiting in the outbox.
    Flush,
}

/// What lives while she is up: the figure, what draws it and the behaviour that steers it.
struct Stage {
    brain: Brain,
    fig: Figure,
    draw: Draw,
    started: Instant,
    last: Instant,
    fresh: bool,
    /// The page size and scale the picture was made for.
    applied: (f32, f32, f32),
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
    /// Frames drawn since she came up, and what the last one showed (for runs that look at her).
    #[cfg(debug_assertions)]
    drawn: u64,
    #[cfg(debug_assertions)]
    last_view: Option<crate::brain::View>,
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
            #[cfg(debug_assertions)]
            drawn: 0,
            #[cfg(debug_assertions)]
            last_view: None,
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

    fn hide_panel(&mut self, cx: &mut Context<Self>) {
        self.release_cursor();
        let on = Self::enabled(cx);
        if !on {
            self.appeared = false;
        }
        if self.shown {
            self.shown = false;
            if let Some(p) = &self.panel {
                p.hide();
            }
            self.sync_active(cx);
        }
        self.dragging = false;
        self.crossed = false;
        self.drag_watch = None;
        if let Some(p) = &self.panel {
            p.set_click_through(true);
        }
        self.mouse = None;
        self.poll = None;
        if !on {
            self.tear_down(cx);
        }
    }

    /// Switched off: the window, the figure and the GPU's pictures are freed, not just hidden.
    fn tear_down(&mut self, cx: &mut Context<Self>) {
        self.reset_pointer();
        self.page += 1;
        self.making = None;
        self.frames = None;
        self.framing = false;
        self.stage = None;
        self.face = None;
        #[cfg(debug_assertions)]
        {
            self.last_view = None;
            self.drawn = 0;
        }
        self.outbox.borrow_mut().clear();
        self.notes = None;
        self.mouse = None;
        self.panel = None;
        if let Some(handle) = self.window.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        self.loaded = false;
        self.asleep = false;
        self.status.clear();
        self.last_terminals.clear();
        self.last_platforms.clear();
        self.last_idle = -1.0;
    }

    fn make_panel(&mut self, cx: &mut Context<Self>) {
        let screens = sys::screens();
        let screen = self.initial_screen(cx).and_then(|id| screens.iter().find(|s| s.id == id).copied()).or_else(|| screens.first().copied());
        let Some(s) = screen else { return };
        self.screen = Some(s.id);
        self.scale = s.scale;
        let size = size(px((s.visible.w / s.scale) as f32), px((s.visible.h / s.scale) as f32));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.0), px(0.0)), size))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let this = cx.weak_entity();
        let calls = Calls {
            down: {
                let this = this.clone();
                Rc::new(move |x, y, cx| {
                    let _ = this.update(cx, |o, cx| o.press(x, y, cx));
                })
            },
            up: {
                let this = this.clone();
                Rc::new(move |cx| {
                    let _ = this.update(cx, |o, cx| o.release(cx));
                })
            },
            moved: {
                let this = this.clone();
                Rc::new(move |x, y, cx| {
                    let _ = this.update(cx, |o, _| o.pointer_at(x, y));
                })
            },
            refit: Rc::new(move |cx| {
                let _ = this.update(cx, |o, _| o.fit_page());
            }),
        };
        let ratio = self.ratio.clone();
        let made: Rc<RefCell<Option<Panel>>> = Rc::new(RefCell::new(None));
        let hold = made.clone();
        let opened = cx.open_window(options, move |window, cx| {
            *hold.borrow_mut() = Panel::of(window);
            cx.new(|_| Face::new(ratio, calls))
        });
        let (Ok(handle), Some(panel)) = (opened, made.borrow_mut().take()) else {
            tracing::error!("Viktoria's window could not be opened");
            self.gave_up = true;
            return;
        };
        self.window = Some(handle.into());
        self.face = handle.entity(cx).ok();
        panel.set_frame(s.visible);
        self.resized(cx);
        let inbox = self.inbox.clone();
        self.notes = Some(Notes::new(
            &panel,
            Arc::new(move |note| {
                let _ = inbox.try_send(Incoming::Note(note));
            }),
        ));
        self.panel = Some(Rc::new(panel));
        self.make_stage(Duration::ZERO, cx);
    }

    /// Her figure, a new one if there was one, after `wait`. It is read and built off the main thread.
    fn make_stage(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.clone() else { return };
        self.loaded = false;
        self.reset_pointer();
        self.stage = None;
        self.frames = None;
        self.framing = false;
        self.page += 1;
        let page = self.page;
        let Some(view) = self.view() else { return };
        let (w, h) = view.size();
        let (w, h) = (w as f32, h as f32);
        let ratio = (panel.backing() as f32).min(2.0);
        self.ratio.set(ratio);
        self.making = Some(cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            let path = asset::pak();
            let made = cx
                .background_executor()
                .spawn(async move {
                    let make = || {
                        let bytes = std::fs::read(path)?;
                        let pak = crate::pak::read(&bytes)?;
                        let mut fig = Figure::new(&pak)?;
                        fig.set_page(w, h);
                        let draw = Draw::new(&mut fig, ratio)?;
                        anyhow::Ok((fig, draw))
                    };
                    // A model with something missing in it must not take the app down at every start.
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(make)).unwrap_or_else(|_| Err(anyhow::anyhow!("her model made no sense")))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.page == page {
                    this.take_stage(made, (w, h, ratio), cx);
                }
            });
        }));
    }

    fn take_stage(&mut self, made: anyhow::Result<(Figure, Draw)>, applied: (f32, f32, f32), cx: &mut Context<Self>) {
        match made {
            Ok((fig, draw)) => {
                let mut fig = fig;
                fig.set_measure(crate::face::measurer(cx.text_system().clone()));
                let brain = Brain::new(Self::greeting(), applied.0, applied.1);
                let screen = draw.screen.clone();
                let now = Instant::now();
                self.stage = Some(Stage { brain, fig, draw, started: now, last: now, fresh: true, applied });
                if let Some(face) = &self.face {
                    face.update(cx, |f, cx| f.set_screen(screen, cx));
                }
                // Her first words to the app ("ready") come out now; her model is up once they are answered.
                self.pump(cx);
                if let Some(st) = &mut self.stage {
                    st.brain.loaded(&mut st.fig);
                }
                self.pump(cx);
                self.fit_page();
                self.start_frames(cx);
            }
            Err(e) => {
                tracing::error!("Viktoria could not be made: {e:#}");
                asset::load_failed(cx);
                self.gave_up = true;
                self.hide_panel(cx);
                self.tear_down(cx);
            }
        }
    }

    // ---- her figure ----

    /// Gives what waits in the outbox to her behaviour, and takes what it tells in turn.
    fn pump(&mut self, cx: &mut Context<Self>) {
        for _ in 0..8 {
            let events: Vec<Value> = std::mem::take(&mut *self.outbox.borrow_mut());
            let Some(st) = &mut self.stage else {
                return;
            };
            for e in &events {
                st.brain.on_event(e, &mut st.fig);
            }
            let posts = st.brain.take_posts();
            if posts.is_empty() && events.is_empty() {
                return;
            }
            for p in &posts {
                self.message(p, cx);
            }
        }
    }

    /// Frames come while she is up and the display is on, 30 a second (10 asleep); not a tick otherwise.
    fn start_frames(&mut self, cx: &mut Context<Self>) {
        if self.framing || !self.shown || self.asleep || self.stage.is_none() {
            return;
        }
        if let Some(st) = &mut self.stage {
            st.last = Instant::now();
            st.fresh = true;
        }
        self.framing = true;
        self.frames = Some(cx.spawn(async move |this, cx| {
            loop {
                let wait = this.update(cx, |this, cx| this.frame(cx));
                match wait {
                    Ok(Some(d)) => cx.background_executor().timer(d).await,
                    Ok(None) => {
                        let _ = this.update(cx, |this, _| this.framing = false);
                        break;
                    }
                    Err(_) => break,
                }
            }
        }));
    }

    /// One frame; how long to the next, or None to stop.
    fn frame(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        if !self.shown || self.asleep {
            return None;
        }
        self.pump(cx);
        // The graphics driver went away under her (an update, a card taken out): made again on the new one.
        if self.stage.as_ref()?.draw.gpu.is_lost() {
            self.make_stage(Duration::from_secs(2), cx);
            return None;
        }
        let st = self.stage.as_mut()?;
        let now = Instant::now();
        let dt = if st.fresh { 0.0 } else { (now - st.last).as_secs_f32().min(0.1) };
        st.fresh = false;
        st.last = now;
        st.brain.step(dt, &mut st.fig);
        st.draw.render(&st.fig, st.started.elapsed().as_secs_f32());
        let view = st.brain.view();
        let rect = st.draw.rect();
        let interval = st.brain.frame_interval();
        #[cfg(debug_assertions)]
        {
            self.drawn += 1;
            self.last_view = Some(view.clone());
        }
        if let Some(face) = &self.face {
            face.update(cx, |f, cx| f.show(view, rect, dt, cx));
        }
        self.pump(cx);
        Some(Duration::from_secs_f32(interval))
    }

    /// Her time on the page's clock, in seconds.
    fn clock(&self) -> f64 {
        self.stage.as_ref().map_or(0.0, |s| s.started.elapsed().as_secs_f64())
    }

    /// The primary button went down in her window.
    fn press(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let t = self.clock();
        if let Some(st) = &mut self.stage {
            st.brain.pointer_down(x, y, t, &mut st.fig);
        }
        self.pump(cx);
    }

    /// The pointer is over her window while she is held: she follows it.
    fn pointer_at(&mut self, x: f32, y: f32) {
        let t = self.clock();
        if let Some(st) = &mut self.stage {
            st.brain.pointer_move(x, y, t);
        }
    }

    /// The button is up (or was seen up): she is let go.
    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(st) = &mut self.stage {
            st.brain.pointer_up(&mut st.fig);
        }
        self.pump(cx);
    }

    // ---- screens ----

    /// Where her page is now.
    fn view(&self) -> Option<View> {
        Some(View { frame: self.panel.as_ref()?.frame(), scale: self.scale })
    }

    /// The cursor in the page's points.
    fn cursor(&self) -> Option<(f64, f64)> {
        Some(self.view()?.point(sys::mouse()))
    }

    fn screen_of(&self) -> Option<Screen> {
        let id = self.screen?;
        sys::screens().into_iter().find(|s| s.id == id)
    }

    fn main_now(&self, cx: &App) -> Option<Main> {
        let (handle, view) = self.main?;
        // Its number is only good while the window is there.
        cx.windows().contains(&handle).then(|| sys::main_window(view)).flatten()
    }

    /// Her first screen: the main window's, if it is on the screen; else the one under the cursor; else the main one.
    fn initial_screen(&self, cx: &App) -> Option<i64> {
        let screens = sys::screens();
        let at = |x: f64, y: f64| screens.iter().find(|s| s.frame.contains(x, y)).map(|s| s.id);
        if let Some(Main { frame, visible: true, .. }) = self.main_now(cx)
            && let Some(id) = at(frame.x + frame.w / 2.0, frame.y + frame.h / 2.0)
        {
            return Some(id);
        }
        let (mx, my) = sys::mouse();
        at(mx, my).or_else(sys::main_screen).or(screens.first().map(|s| s.id))
    }

    /// The panel over the visible part of a screen (no menu bar, no Dock, no taskbar), her page with it. True if anything changed.
    fn stand_on(&mut self, s: &Screen, cx: &mut Context<Self>) -> bool {
        let Some(panel) = self.panel.clone() else { return false };
        self.screen = Some(s.id);
        let rescaled = std::mem::replace(&mut self.scale, s.scale) != s.scale;
        if !panel.set_frame(s.visible) && !rescaled {
            return false;
        }
        self.resized(cx);
        self.fit_page();
        true
    }

    /// GPUI can't hear of the new size while the app is busy with this: it looks again after it.
    fn resized(&self, cx: &mut Context<Self>) {
        let Some(handle) = self.window else { return };
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| window.bounds_changed(cx));
        });
    }

    /// Her picture is as large as the panel, and as sharp as the screen it is on.
    fn fit_page(&mut self) {
        let (Some(view), Some(panel)) = (self.view(), self.panel.clone()) else { return };
        let (w, h) = view.size();
        let (w, h, ratio) = (w as f32, h as f32, (panel.backing() as f32).min(2.0));
        self.ratio.set(ratio);
        let Some(st) = &mut self.stage else { return };
        if st.applied == (w, h, ratio) {
            return;
        }
        st.applied = (w, h, ratio);
        if let Err(e) = st.draw.resize(w, h, ratio) {
            tracing::warn!("Viktoria's picture could not change size: {e:#}");
        }
        st.fig.set_page(w, h);
        st.brain.set_page_size(w, h);
    }

    /// Keeps the panel over her screen. True if it moved.
    fn apply_frame(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.screen_of().or_else(|| sys::screens().first().copied()) else { return false };
        let moved = self.stand_on(&s, cx);
        if moved {
            self.send_screen();
        }
        moved
    }

    /// Screens that touch `s` on its left (dir -1) or right (dir 1) edge.
    fn neighbours(all: &[Screen], s: &Screen, dir: i32) -> Vec<Screen> {
        all.iter()
            .copied()
            .filter(|o| o.id != s.id)
            .filter(|o| (if dir < 0 { (o.frame.max_x() - s.frame.x).abs() } else { (o.frame.x - s.frame.max_x()).abs() }) <= 2.0)
            .collect()
    }

    /// Vertical ranges (the page's points) where a neighbour meets this screen's left or right edge.
    fn edge_ranges(all: &[Screen], s: &Screen, dir: i32) -> Vec<[i64; 2]> {
        let own = s.visible;
        let page = |y: f64| ((y - own.y) / s.scale).round() as i64;
        Self::neighbours(all, s, dir)
            .iter()
            .filter_map(|o| {
                let (top, bottom) = (own.y.max(o.frame.y), own.max_y().min(o.frame.max_y()));
                (bottom - top >= 120.0 * s.scale).then(|| [page(top), page(bottom)])
            })
            .collect()
    }

    fn send_screen(&mut self) {
        let (Some(s), Some(view)) = (self.screen_of(), self.view()) else { return };
        if !self.loaded {
            return;
        }
        let (w, h) = view.size();
        let all = sys::screens();
        let msg = json!({
            "type": "screen", "w": w.round() as i64, "h": h.round() as i64,
            "edges": { "left": Self::edge_ranges(&all, &s, -1), "right": Self::edge_ranges(&all, &s, 1) },
        });
        self.send(msg);
    }

    /// The lists are of the panel's place: with another one they are sent again.
    fn forget_lists(&mut self) {
        self.last_platforms.clear();
        self.last_terminals.clear();
    }

    /// Her page asked to step past a left or right edge: the panel moves to the neighbour and the page is told where she arrives.
    fn cross_screen(&mut self, dir: i32, y: f64, cx: &mut Context<Self>) {
        if !self.shown || !(dir == -1 || dir == 1) || !y.is_finite() {
            return;
        }
        let (Some(view), Some(cur)) = (self.view(), self.screen_of()) else { return };
        let at = view.frame.y + y * view.scale;
        let cands = Self::neighbours(&sys::screens(), &cur, dir);
        let near = |s: &Screen| (at.clamp(s.visible.y, s.visible.max_y()) - at).abs();
        let Some(target) = cands.into_iter().min_by(|a, b| near(a).total_cmp(&near(b))) else { return };
        let arrive = (at.clamp(target.visible.y, target.visible.max_y()) - target.visible.y) / target.scale;
        self.forget_lists();
        self.stand_on(&target, cx);
        self.send_screen();
        self.send(json!({ "type": "arrive", "dir": dir, "y": arrive.round() as i64 }));
        self.poll_windows(cx);
        self.push_terminals();
    }

    fn screens_changed(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || self.panel.is_none() {
            return;
        }
        if self.screen_of().is_none() {
            // Her screen is gone: back to the main one.
            self.screen = sys::main_screen().or_else(|| sys::screens().first().map(|s| s.id));
            self.forget_lists();
        }
        if !self.apply_frame(cx) {
            self.send_screen();
        }
        self.poll_windows(cx);
        self.push_terminals();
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

    fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.poll.is_some() {
            return;
        }
        // The window list has no news to listen to: a look every second, only while she is up.
        self.poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        if !self.shown || self.asleep {
            return;
        }
        self.apply_frame(cx);
        self.poll_windows(cx);
        self.push_terminals();
    }

    fn poll_windows(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let skip = self.panel.as_ref().map_or(0, |p| p.number());
        self.dash = self.main_now(cx);
        self.windows = sys::windows(skip, self.scale);
        self.refresh_platforms();
    }

    // ---- mouse ----

    fn watch_mouse(&mut self, cx: &mut Context<Self>) {
        if self.mouse.is_some() {
            return;
        }
        // The moves come as a flood: room for one only, so a burst is one look, at most 60 a second.
        let (tx, rx) = async_channel::bounded::<()>(1);
        self.mouse = Some(Mouse::new(Arc::new(move || {
            let _ = tx.try_send(());
        })));
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.mouse_event(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(16)).await;
            }
        })
        .detach();
    }

    fn mouse_event(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.check_drag_screen(cx);
            if let (false, Some((x, y)), t) = (unseen(), self.cursor(), self.clock()) {
                if let Some(st) = &mut self.stage {
                    st.brain.pointer_move(x as f32, y as f32, t);
                }
            }
            if !held_down() {
                if self.crossed {
                    self.end_crossed_drag(cx);
                } else {
                    self.release(cx);
                }
            }
        }
        self.update_hit_test();
    }

    /// While she is held, the screen under the cursor decides where the panel is.
    fn check_drag_screen(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let (mx, my) = sys::mouse();
        let Some(s) = sys::screens().into_iter().find(|s| s.frame.contains(mx, my)) else { return };
        if Some(s.id) == self.screen {
            return;
        }
        self.crossed = true;
        self.forget_lists();
        self.stand_on(&s, cx);
        self.send_screen();
        self.send_cursor("dragArrive");
        self.poll_windows(cx);
        self.push_terminals();
    }

    fn send_cursor(&self, kind: &str) {
        if let Some((x, y)) = self.cursor() {
            self.send(json!({ "type": kind, "x": x.round() as i64, "y": y.round() as i64 }));
        }
    }

    /// The window may not get the button release after it moved under the cursor: she is dropped at the cursor.
    fn end_crossed_drag(&mut self, cx: &mut Context<Self>) {
        self.send_cursor("dragEnd");
        self.pump(cx);
        self.end_drag_state();
    }

    /// The app's own drag ends, whatever the page says: while it believes in one the panel takes every click on its screen.
    fn end_drag_state(&mut self) {
        self.dragging = false;
        self.crossed = false;
        self.stop_drag_watch();
        if self.shown {
            self.update_hit_test();
        } else if let Some(p) = &self.panel {
            p.set_click_through(true);
        }
    }

    /// Her page is gone or new: nothing it held is held any more.
    fn reset_pointer(&mut self) {
        self.dragging = false;
        self.crossed = false;
        self.hit = None;
        self.stop_drag_watch();
        self.release_cursor();
        if let Some(p) = &self.panel {
            p.set_click_through(true);
        }
    }

    fn start_drag_watch(&mut self, cx: &mut Context<Self>) {
        self.drag_watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                if this.update(cx, |this, cx| this.drag_tick(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    fn stop_drag_watch(&mut self) {
        self.drag_watch = None;
    }

    /// While the app believes she is held: a held one that is gone, or too long, or whose button is up, is let go.
    fn drag_tick(&mut self, cx: &mut Context<Self>) {
        if !self.dragging {
            return self.stop_drag_watch();
        }
        if !self.shown || self.panel.is_none() || self.stage.is_none() {
            return self.end_drag_state();
        }
        if self.drag_since.elapsed() > DRAG_MAX {
            return self.end_crossed_drag(cx);
        }
        if !held_down() {
            self.release(cx);
        }
    }

    fn update_hit_test(&mut self) {
        let (true, Some(panel)) = (self.shown, &self.panel) else { return };
        if self.dragging {
            panel.set_click_through(false);
            return;
        }
        let inside = self.cursor().is_some_and(|(x, y)| self.takes_click(x, y));
        panel.set_click_through(!inside);
    }

    /// Whether a click at this point of the page is hers: on her, within 8 points around her, or anywhere while she is held.
    fn takes_click(&self, x: f64, y: f64) -> bool {
        if self.dragging {
            return true;
        }
        self.hit.is_some_and(|r| x >= r.x - 8.0 && x < r.max_x() + 8.0 && y >= r.y - 8.0 && y < r.max_y() + 8.0)
    }

    // ---- sulking at the cursor ----

    /// The user opened the theme chooser or Settings' appearance (a real click, not hers): by the mischief level's odds she runs to
    /// the cursor.
    fn sulk(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || !self.loaded || !self.shown || !sys::app_active() || self.asleep || self.held {
            return;
        }
        let odds = SULK_ODDS[crate::mischief() as usize];
        if odds <= 0.0 || !chance(odds) {
            return;
        }
        let now = Instant::now();
        if self.last_hold.is_some_and(|t| now - t < SULK_GAP) || self.last_sulk.is_some_and(|t| now - t < SULK_GAP) {
            return;
        }
        // Only when the cursor is on her screen.
        let (mx, my) = sys::mouse();
        if !self.view().is_some_and(|v| v.frame.contains(mx, my)) {
            return;
        }
        self.last_sulk = Some(now);
        self.start_stream(cx);
        self.send_cursor("grabCursor");
    }

    /// While she sulks, before the hold, the cursor's place goes to her about 30 times a second so her leap can steer.
    fn start_stream(&mut self, cx: &mut Context<Self>) {
        self.stream = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                if !this.update(cx, |this, _| this.stream_tick()).unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn stream_tick(&self) -> bool {
        let on = self.shown && !self.held && self.last_sulk.is_some_and(|t| t.elapsed() <= Duration::from_secs(6));
        if on {
            self.send_cursor("cursorAt");
        }
        on
    }

    /// The desktop's place of a point of the page; None outside of it.
    fn on_desktop(&self, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        self.view()?.desktop(x, y)
    }

    /// She reached the cursor: it is kept at her hand for 1 to 3 s by warping it back about 60 times a second. The system cursor is
    /// never frozen, so nothing stays stuck if the app dies. It ends at 3 s, when a mouse button goes down, and when the app goes
    /// to the background, hides her, sleeps or quits.
    fn begin_hold(&mut self, hand: (f64, f64), ms: f64, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || !self.shown || !sys::app_active() || self.asleep || self.held || sys::button_down() {
            return;
        }
        let now = Instant::now();
        // A stale request is dropped.
        if self.last_sulk.is_none_or(|t| now - t > Duration::from_secs(6)) || self.last_hold.is_some_and(|t| now - t < SULK_GAP) {
            return;
        }
        let Some(first) = self.on_desktop(hand) else { return };
        self.last_hold = Some(now);
        self.held = true;
        self.stream = None;
        self.hold_target = hand;
        let duration = Duration::from_secs_f64((ms / 1000.0).clamp(1.0, 3.0));
        sys::warp(first.0, first.1);
        self.hold = Some(cx.spawn(async move |this, cx| {
            let started = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let keep = this.update(cx, |t, _| {
                    if !t.held {
                        return false;
                    }
                    // A second, independent hard limit of 3 s. The app going behind is told as news too, this doesn't wait for it.
                    if started.elapsed() >= duration.min(Duration::from_secs(3)) || sys::button_down() || !sys::app_active() {
                        t.release_cursor();
                        return false;
                    }
                    if let Some((x, y)) = t.on_desktop(t.hold_target) {
                        sys::warp(x, y);
                    }
                    true
                });
                if !keep.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// Gives the real cursor back. Safe to call any time, any number of times.
    fn release_cursor(&mut self) {
        self.hold = None;
        self.stream = None;
        self.held = false;
    }

    // ---- what the page tells ----

    fn take(&mut self, m: Incoming, cx: &mut Context<Self>) {
        match m {
            Incoming::Flush => self.pump(cx),
            Incoming::Note(note) => self.note(note, cx),
        }
    }

    fn note(&mut self, note: Note, cx: &mut Context<Self>) {
        match note {
            Note::Active(on) => {
                if !on {
                    self.release_cursor();
                }
                self.moved(cx);
                if on && self.shown {
                    self.send(json!({ "type": "appActive" }));
                }
            }
            #[cfg(target_os = "macos")]
            Note::Hidden => self.moved(cx),
            Note::Front => self.poll_windows(cx),
            Note::Screens => self.screens_changed(cx),
            Note::Awake(awake) => {
                if !awake {
                    self.release_cursor();
                    self.last_sulk = None;
                }
                self.asleep = !awake;
                self.sync_active(cx);
            }
        }
    }

    /// Her actions on the app (views, taps, closing terminals) stop the moment she is switched off or hidden.
    fn message(&mut self, v: &Value, cx: &mut Context<Self>) {
        let Some(kind) = v.get("type").and_then(Value::as_str) else { return };
        let acts = matches!(kind, "openView" | "navTap" | "closeTerminal" | "hideTerminal");
        if acts && (!Self::enabled(cx) || !self.shown) {
            return;
        }
        let num = |o: &Value, k: &str| o.get(k).and_then(Value::as_f64).filter(|n| n.is_finite());
        let text = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 512).map(str::to_owned);
        let host = || cx.try_global::<crate::Hosted>().map(|h| h.0.clone());
        match kind {
            "ready" => self.page_ready(cx),
            "loadFailed" => asset::load_failed(cx),
            "hitRect" => {
                self.hit = v.get("rect").filter(|r| r.is_object()).and_then(|r| {
                    let (x, y, w, h) = (num(r, "x")?, num(r, "y")?, num(r, "w")?, num(r, "h")?);
                    let (pw, ph) = self.view()?.size();
                    // She is drawn about 136 x 256: never accept more than twice that, and keep the origin on the panel.
                    Some(Rect { x: x.clamp(0.0, pw), y: y.clamp(0.0, ph), w: w.clamp(0.0, 300.0), h: h.clamp(0.0, 520.0) })
                });
                self.update_hit_test();
            }
            "dragging" => {
                let on = v.get("on").and_then(Value::as_bool) == Some(true);
                if on && !self.dragging {
                    self.drag_since = Instant::now();
                    self.start_drag_watch(cx);
                }
                self.dragging = on;
                self.crossed = false;
                if !on {
                    self.stop_drag_watch();
                }
                self.update_hit_test();
            }
            "crossScreen" => {
                if let (Some(dir), Some(y)) = (num(v, "dir"), num(v, "y")) {
                    self.cross_screen(dir as i32, y, cx);
                }
            }
            // What her hands do in the app runs after this: it draws windows and tells her things in turn.
            "openView" => {
                // Going back to the dashboard undoes her mischief and activates nothing: allowed in the background.
                if let (Some(view), Some(host)) = (text("view"), host())
                    && (sys::app_active() || view == "dash")
                {
                    cx.defer(move |cx| host.open_view(&view, cx));
                }
            }
            "navTap" => {
                if let (Some(id), Some(host)) = (text("id"), host())
                    && (sys::app_active() || id == "settings:close")
                {
                    cx.defer(move |cx| host.nav_tap(&id, cx));
                }
            }
            "closeTerminal" => {
                let (Some(id), Some(host)) = (text("id"), host()) else { return };
                let active = sys::app_active();
                // Not while the user is still typing there: she keeps waiting at the X and asks again.
                if active && self.typed.get(&id).is_some_and(|t| t.elapsed() < Duration::from_millis(1200)) {
                    return;
                }
                cx.defer(move |cx| {
                    if !active || host.press_close(&id, cx) {
                        send(json!({ "type": "closeDone", "id": id }), cx);
                    }
                });
            }
            "grabReady" => {
                if let (Some(x), Some(y)) = (num(v, "x"), num(v, "y")) {
                    self.begin_hold((x, y), num(v, "ms").unwrap_or(2500.0).clamp(0.0, 10_000.0), cx);
                }
            }
            "grabHand" => {
                if let (true, Some(x), Some(y)) = (self.held, num(v, "x"), num(v, "y")) {
                    self.hold_target = (x, y);
                }
            }
            "hideTerminal" => {
                if let (true, Some(id), Some(host)) = (sys::app_active(), text("id"), host()) {
                    cx.defer(move |cx| host.hide_terminal(&id, cx));
                }
            }
            _ => {}
        }
    }

    /// Her page says `ready` once `window.__mascot` exists. Not when the document is done: it finishes before its module script
    /// has run, so everything sent then went nowhere.
    fn page_ready(&mut self, cx: &mut Context<Self>) {
        self.loaded = true;
        // A new page has none of the lists yet.
        self.forget_lists();
        self.last_idle = -1.0;
        self.send(json!({ "type": "mischief", "level": crate::mischief() }));
        self.send_screen();
        self.sync_active(cx);
        if self.shown {
            self.poll_windows(cx);
            self.push_terminals();
            self.greet();
        }
    }

    // ---- what the app tells her ----

    fn send(&self, event: Value) {
        if !self.loaded {
            return;
        }
        self.outbox.borrow_mut().push(event);
        let _ = self.inbox.try_send(Incoming::Flush);
    }

    fn sessions(&mut self, list: &[SessionBrief]) {
        for b in list.iter().filter(|b| b.live) {
            if let Some(prev) = self.status.get(&b.id).filter(|p| **p != b.status).cloned()
                && (b.status == "waiting" || (b.status == "idle" && (prev == "busy" || prev == "waiting")) || b.status == "failed") {
                    self.send(json!({ "type": "sessionStatus", "sid": b.id, "status": b.status, "prev": prev }));
                }
            self.status.insert(b.id.clone(), b.status.clone());
        }
        self.push_terminals();
    }

    fn native_events(&mut self, events: &[NativeEvent]) {
        if !self.loaded {
            return;
        }
        for e in events {
            if e.kind == "result" {
                if let Some(ok) = e.ok {
                    let mut p = json!({ "type": "toolResult", "sid": e.sid, "ok": ok });
                    if let Some(loc) = (!ok).then(|| file_line(&e.label).or_else(|| file_line(&e.meta))).flatten() {
                        p["loc"] = loc.into();
                    }
                    self.send(p);
                }
            } else if e.kind == "sys" && (e.meta.to_lowercase().contains("err") || e.label.to_lowercase().contains("err")) {
                let mut p = json!({ "type": "sysErr", "sid": e.sid });
                if let Some(loc) = file_line(&e.label).or_else(|| file_line(&e.meta)) {
                    p["loc"] = loc.into();
                }
                self.send(p);
            }
        }
    }

    fn social(&mut self, text: &str) {
        let Ok(o) = serde_json::from_str::<Value>(text) else { return };
        match o.get("type").and_then(Value::as_str) {
            Some("xp") if o["levelUp"] == true || o["rankUp"] == true => self.send(json!({ "type": "levelup", "level": o.get("level").cloned().unwrap_or(json!(0)) })),
            Some("badge" | "badge_unlock") => self.send(json!({ "type": "badge" })),
            _ => {}
        }
    }

    /// The user typed into a chat terminal: she hears of it at most once in about 2 s for each chat.
    fn typing(&mut self, chat: &str) {
        if chat.is_empty() {
            return;
        }
        self.typed.insert(chat.to_owned(), Instant::now());
        if !self.loaded || !self.shown || crate::mischief() == 0 {
            return;
        }
        if self.typing_sent.get(chat).is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.typing_sent.insert(chat.to_owned(), Instant::now());
        self.send(json!({ "type": "typing", "id": chat }));
    }

    fn idle(&mut self, seconds: f64) {
        if !self.loaded {
            return;
        }
        if (seconds - self.last_idle).abs() < 1.5 && !(self.last_idle >= 2.0 && seconds < 2.0) {
            return;
        }
        self.last_idle = seconds;
        self.send(json!({ "type": "idle", "seconds": seconds }));
    }

    // ---- where she can stand ----

    /// Something of the main window's (points from its top left) in the page's points.
    fn in_page(&self, r: Rect) -> Option<Rect> {
        let (d, view) = (self.dash?, self.view()?);
        Some(view.rect(&Rect { x: d.frame.x + r.x * d.scale, y: d.frame.y + r.y * d.scale, w: r.w * d.scale, h: r.h * d.scale }))
    }

    /// Other apps' windows in front of window `number`, in the page's points; None if it is not on the screen.
    fn occluders(&self, number: Option<i64>, view: &View) -> Option<Vec<Rect>> {
        let number = number?;
        let at = self.windows.iter().position(|w| w.number == number)?;
        Some(self.windows[..at].iter().filter(|w| !w.own).map(|w| view.rect(&w.rect)).collect())
    }

    /// Whether the main window can be seen on her screen.
    fn dash_here(&self, view: &View) -> bool {
        !sys::app_hidden() && self.dash.is_some_and(|d| d.visible && d.frame.shared(&view.frame) > 0.0)
    }

    /// The terminals she can stand on and press the X of. Their frames are the main window's, as the app tells them; the window
    /// list says whether each is on the screen, and the other windows in front of it hide its title bar.
    fn push_terminals(&mut self) {
        let (true, Some(view)) = (self.loaded && self.shown, self.view()) else { return };
        let (page_w, page_h) = view.size();
        let mut list: Vec<Value> = Vec::new();
        if let Some(dash) = self.dash {
            let dash_occ = self.occluders(Some(dash.number), &view);
            // Her X press parks the keyboard on the main window first: not while it is minimised or hidden.
            let can_park = !sys::app_hidden() && dash.visible;
            for t in &self.raw_terminals {
                let Some(mut t) = t.as_object().cloned() else { continue };
                if !can_park {
                    t.insert("canClose".into(), false.into());
                    for k in ["cx", "cy", "cw", "ch"] {
                        t.remove(k);
                    }
                }
                let n = |t: &serde_json::Map<String, Value>, k: &str| t.get(k).and_then(Value::as_f64);
                let (Some(x), Some(y), Some(w)) = (n(&t, "x"), n(&t, "y"), n(&t, "w")) else { continue };
                let Some(Rect { x: px, y: py, w, .. }) = self.in_page(Rect { x, y, w, h: 0.0 }) else { continue };
                let mid = px + w / 2.0;
                if !(0.0..=page_w).contains(&mid) || !(-40.0..=page_h).contains(&py) {
                    continue;
                }
                let wn = t.remove("wn").and_then(|v| v.as_i64());
                // A pinned terminal floats over every other app: nothing covers its title bar.
                let floating = t.remove("floating").and_then(|v| v.as_bool()) == Some(true);
                let own = self.occluders(wn, &view);
                let Some(occ) = own.or_else(|| if floating { Some(Vec::new()) } else { dash_occ.clone() }) else { continue };
                let segs = visible_segments(px, px + w, py + 6.0, &occ);
                let Some(best) = segs.into_iter().max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0))).filter(|b| b.1 - b.0 >= 60.0) else { continue };
                t.insert("x".into(), (best.0.round() as i64).into());
                t.insert("y".into(), (py.round() as i64).into());
                t.insert("w".into(), (((best.1 - best.0).round()) as i64).into());
                if let (Some(x), Some(y), Some(w), Some(h)) = (n(&t, "cx"), n(&t, "cy"), n(&t, "cw"), n(&t, "ch"))
                    && let Some(r) = self.in_page(Rect { x, y, w, h })
                {
                    t.insert("close".into(), whole(&r));
                }
                for k in ["cx", "cy", "cw", "ch"] {
                    t.remove(k);
                }
                list.push(Value::Object(t));
            }
        }
        let msg = json!({ "type": "terminals", "list": list });
        let text = msg.to_string();
        if text == self.last_terminals {
            return;
        }
        self.last_terminals = text;
        self.send(msg);
    }

    /// The places she can stand: the top edge of each window of the other apps, minus what the windows in front of it cover, and
    /// the app's own surfaces where the user can see them. Each piece at least 48 points wide.
    fn refresh_platforms(&mut self) {
        let (true, Some(view)) = (self.loaded && self.shown, self.view()) else { return };
        let (w_all, h_all) = view.size();
        let mut platforms: Vec<Value> = Vec::new();
        let mut nav: Vec<Value> = Vec::new();
        let emit = |out: &mut Vec<Value>, id: &str, x: f64, y: f64, w: f64, h: f64, occ: &[Rect], extra: Option<(i64, i64)>| {
            if !(0.0..=h_all).contains(&y) {
                return;
            }
            let pieces = visible_segments(x.max(0.0), w_all.min(x + w), y, occ).into_iter().filter(|s| s.1 - s.0 >= 48.0);
            for (k, s) in pieces.enumerate() {
                let mut piece = json!({ "id": if k == 0 { id.to_owned() } else { format!("{id}#{k}") }, "x": s.0.round() as i64, "y": y.round() as i64, "w": (s.1 - s.0).round() as i64, "h": h.round() as i64 });
                if let Some((wx, wy)) = extra {
                    piece["wid"] = id.into();
                    piece["wx"] = wx.into();
                    piece["wy"] = wy.into();
                }
                out.push(piece);
            }
        };
        let mut count = 0;
        for (i, win) in self.windows.iter().enumerate().filter(|(_, w)| !w.own) {
            if win.rect.shared(&view.frame) <= 0.0 || count >= 24 {
                continue;
            }
            let occ: Vec<Rect> = self.windows[..i].iter().map(|o| view.rect(&o.rect)).collect();
            let l = view.rect(&win.rect);
            let before = platforms.len();
            emit(&mut platforms, &format!("win:{}", win.number), l.x, l.y, l.w, 0.0, &occ, Some((l.x.round() as i64, l.y.round() as i64)));
            if platforms.len() > before {
                count += 1;
            }
        }
        if self.dash_here(&view)
            && let Some(occ) = self.occluders(self.dash.map(|d| d.number), &view)
        {
            let place = |p: &Value| {
                let n = |k: &str| p.get(k).and_then(Value::as_f64);
                let r = Rect { x: n("x")?, y: n("y")?, w: n("w")?, h: n("h")? };
                (r.w > 0.0 && r.h > 0.0).then(|| self.in_page(r)).flatten()
            };
            for p in &self.raw_panels {
                if let Some(r) = place(p) {
                    emit(&mut platforms, p.get("id").and_then(Value::as_str).unwrap_or(""), r.x, r.y, r.w, r.h, &occ, None);
                }
            }
            // Tapping tabs and the like is for the app in front only: she never brings it to the front from behind.
            if sys::app_active() {
                for t in &self.raw_nav {
                    let (Some(id), Some(r)) = (t.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()), place(t)) else { continue };
                    if occ.iter().any(|o| o.contains(r.x + r.w / 2.0, r.y + r.h / 2.0)) {
                        continue;
                    }
                    let mut target = whole(&r);
                    target["id"] = id.into();
                    nav.push(target);
                }
            }
        }
        let msg = json!({ "type": "platforms", "list": platforms, "nav": nav });
        let text = msg.to_string();
        if text == self.last_platforms {
            return;
        }
        self.last_platforms = text;
        self.send(msg);
    }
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

/// `file.rs:42` out of a line of text.
fn file_line(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'.' | b'-')) {
            i += 1;
        }
        if i == start {
            // Maybe inside a letter of several bytes: nothing is cut out of the text here.
            i += 1;
            continue;
        }
        let word = &text[start..i];
        let named = word.rsplit_once('.').is_some_and(|(name, kind)| !name.is_empty() && !kind.is_empty() && kind.bytes().all(|c| c.is_ascii_alphanumeric()));
        if i < b.len() && b[i] == b':' && named {
            let digits = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                return Some(format!("{word}:{}", &text[i + 1..i + 1 + digits]));
            }
        }
    }
    None
}

/// The x-ranges of `[x0, x1]` that the rectangles covering height `y` leave uncovered.
fn visible_segments(x0: f64, x1: f64, y: f64, occ: &[Rect]) -> Vec<(f64, f64)> {
    let mut segs = vec![(x0, x1)];
    for r in occ.iter().filter(|r| r.y <= y && y < r.max_y()) {
        let (a, b) = (r.x, r.max_x());
        let mut next = Vec::new();
        for s in segs {
            if b <= s.0 || a >= s.1 {
                next.push(s);
                continue;
            }
            if a > s.0 {
                next.push((s.0, a));
            }
            if b < s.1 {
                next.push((b, s.1));
            }
        }
        segs = next;
    }
    segs
}
