//! Viktoria's window on the Mac (what `Mascot.swift` does): a see-through panel over the visible part of the screen she is on,
//! above the other windows, that lets every click through except where she is. She walks on the other windows' top edges and on
//! the app's own surfaces, steps onto the next screen, and sulks at the cursor. Her web view and the panel exist only while she
//! is switched on and downloaded.

use super::asset;
use super::mac::{self, Panel, Rect};
use crate::boot;
use crate::view::{self, Failure, Options, Web};
use gpui::*;
use orbiterm_base::i18n;
use orbiterm_engine::view::{NativeEvent, SessionBrief};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The texts her page uses.
const TEXTS: [&str; 3] = ["app", "common", "mascot"];
/// She is held at most this long: a drag the app still believes in after it (a release nobody saw) ends and she drops.
const DRAG_MAX: Duration = Duration::from_secs(15);
/// The odds she runs to the cursor for each mischief level, and the least time between two such runs.
const SULK_ODDS: [f64; 4] = [0.0, 0.3, 0.6, 1.0];
const SULK_GAP: Duration = Duration::from_secs(30);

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

/// ⌘R: her page loads again at once.
pub fn reload(cx: &mut App) {
    with(cx, |o, cx| o.reload(cx));
}

/// The main window: the screen she starts on, and the surfaces she walks on are laid out against it.
pub fn set_main(window: &mut Window, cx: &mut App) {
    let handle = Window::window_handle(window);
    let view = native_view(window);
    with(cx, |o, cx| {
        o.main = Some((handle, view));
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

pub fn is_shown(cx: &App) -> bool {
    current(cx).is_some_and(|o| o.read(cx).shown)
}

/// The native view of a GPUI window, as a number.
fn native_view(window: &Window) -> usize {
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::AppKit(h)) => h.ns_view.as_ptr() as usize,
        _ => 0,
    }
}

enum Incoming {
    Msg(Value),
    Link(String),
    Mouse,
    Note(String),
    Tick,
    DragTick,
    Stream,
    Drag(u64, Option<bool>),
}

struct Overlay {
    panel: Option<Panel>,
    web: Option<Web>,
    loaded: bool,
    shown: bool,
    asleep: bool,
    /// Her rectangle in the panel's points (top left), where clicks are taken.
    hit: Option<Rect>,
    dragging: bool,
    crossed: bool,
    drag_since: Instant,
    drag_gen: u64,
    drag_check: u64,
    drag_checking: bool,
    drag_misses: u32,
    screen: Option<u32>,
    windows: Vec<mac::Win>,
    status: HashMap<String, String>,
    last_terminals: String,
    last_platforms: String,
    last_idle: f64,
    appeared: bool,
    raw_terminals: Vec<Value>,
    raw_panels: Vec<Value>,
    raw_nav: Vec<Value>,
    main: Option<(AnyWindowHandle, usize)>,
    /// The main window as of the last look: its frame (AppKit space), its number and whether it is on the screen.
    dash: Option<(Rect, i64, bool)>,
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
    mouse: Option<mac::Mouse>,
    _notes: Vec<crate::native_mac::Names>,
    _subs: Vec<Subscription>,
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
        let (note_tx, note_rx) = async_channel::unbounded::<String>();
        let app = ["NSApplicationDidBecomeActiveNotification", "NSApplicationDidResignActiveNotification", "NSApplicationDidHideNotification", "NSApplicationDidUnhideNotification", "NSApplicationDidChangeScreenParametersNotification", "NSApplicationWillTerminateNotification"];
        let ws = ["NSWorkspaceDidActivateApplicationNotification", "NSWorkspaceScreensDidSleepNotification", "NSWorkspaceScreensDidWakeNotification"];
        let notes = vec![crate::native_mac::Names::new(false, &app, &note_tx), crate::native_mac::Names::new(true, &ws, &note_tx)];
        let forward = inbox.clone();
        cx.background_spawn(async move {
            while let Ok(name) = note_rx.recv().await {
                if forward.send(Incoming::Note(name)).await.is_err() {
                    break;
                }
            }
        })
        .detach();
        Overlay {
            panel: None,
            web: None,
            loaded: false,
            shown: false,
            asleep: false,
            hit: None,
            dragging: false,
            crossed: false,
            drag_since: Instant::now(),
            drag_gen: 0,
            drag_check: 0,
            drag_checking: false,
            drag_misses: 0,
            screen: None,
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
            mouse: None,
            _notes: notes,
            _subs: Vec::new(),
        }
    }

    // ---- switch ----

    fn enabled(cx: &App) -> bool {
        super::is_enabled(cx)
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) {
            self.hide_panel(cx);
            return;
        }
        if self.panel.is_none() {
            self.make_panel(cx);
        }
        if self.panel.is_none() {
            return;
        }
        if !self.shown {
            // The first time, and every time she is switched on again: start on the main window's screen.
            self.screen = self.initial_screen(cx);
        }
        self.apply_frame();
        if !self.shown {
            self.shown = true;
            if let Some(p) = &self.panel {
                p.show();
            }
            self.sync_active();
            self.watch_mouse();
            self.start_polling(cx);
            self.poll_windows(cx);
            self.push_terminals();
            if self.loaded && !self.appeared {
                self.appeared = true;
                self.send(json!({ "type": "appeared" }));
            }
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) {
            return;
        }
        self.loaded = false;
        self.reset_pointer();
        if let Some(web) = &self.web {
            web.reload();
        }
    }

    /// The main window changed: where she can walk changes with it.
    fn moved(&mut self, cx: &mut Context<Self>) {
        self.dash = self.main_frame(cx);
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
            self.sync_active();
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
            self.tear_down();
        }
    }

    /// Switched off: the panel and her web view (three.js, the VRM, WebGL) are freed, not just hidden.
    fn tear_down(&mut self) {
        self.reset_pointer();
        self.web = None;
        self.panel = None;
        self.loaded = false;
        self.status.clear();
        self.last_terminals.clear();
        self.last_platforms.clear();
        self.last_idle = -1.0;
    }

    fn make_panel(&mut self, cx: &mut Context<Self>) {
        let screens = mac::screens();
        let screen = self.initial_screen(cx).and_then(|id| screens.iter().find(|s| s.id == id).copied()).or_else(|| screens.first().copied());
        let frame = screen.map_or(Rect { x: 0.0, y: 0.0, w: 1200.0, h: 800.0 }, |s| s.visible);
        self.screen = screen.map(|s| s.id);
        let Some(panel) = Panel::new(frame) else { return };
        let root = view::resource_dir();
        let (tx, tx_link) = (self.inbox.clone(), self.inbox.clone());
        let pak = view::page_url("__viktoria.pak");
        let script = boot::script(&root, &TEXTS, &["mascot"], &format!("window.__viktoriaPak = {};", json!(pak)));
        let options = Options {
            root,
            entry: "mascot.html",
            script,
            on_message: Box::new(move |v| {
                let _ = tx.try_send(Incoming::Msg(v));
            }),
            on_link: Box::new(move |url| {
                let _ = tx_link.try_send(Incoming::Link(url));
            }),
            // Her downloaded pak is the one thing her page fetches that is not in the folder.
            extra: Some(Arc::new(|path: &str| (path == "/__viktoria.pak").then(|| std::fs::read(asset::pak()).ok()).flatten())),
            bounds: (0.0, 0.0, frame.w, frame.h),
            background: (0, 0, 0, 0),
            transparent: true,
            autoplay: true,
            first_mouse: true,
        };
        match Web::new(&panel.content(), options) {
            Ok(web) => {
                self.web = Some(web);
                self.panel = Some(panel);
            }
            Err(Failure::NoRuntime) => tracing::warn!("{}", i18n::t("system.webview.missing")),
            Err(e) => tracing::error!("Viktoria's web view: {e}"),
        }
    }

    // ---- screens ----

    fn screen_of(&self) -> Option<mac::Screen> {
        let id = self.screen?;
        mac::screens().into_iter().find(|s| s.id == id)
    }

    /// The main window's frame in the AppKit space, if it is on the screen.
    fn main_frame(&self, cx: &mut App) -> Option<(Rect, i64, bool)> {
        let (handle, view) = self.main?;
        let b = handle.update(cx, |_, window, _| window.bounds()).ok()?;
        let (number, visible) = mac::window_state(view)?;
        let (x, y, w, h) = (f64::from(f32::from(b.origin.x)), f64::from(f32::from(b.origin.y)), f64::from(f32::from(b.size.width)), f64::from(f32::from(b.size.height)));
        Some((Rect { x, y: mac::primary_height() - y - h, w, h }, number, visible))
    }

    /// Her first screen: the main window's, if it is on the screen; else the one under the cursor; else the main one.
    fn initial_screen(&self, cx: &mut App) -> Option<u32> {
        let screens = mac::screens();
        if let Some((frame, _, true)) = self.main_frame(cx) {
            let (cx_, cy_) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
            if let Some(s) = screens.iter().find(|s| s.frame.contains(cx_, cy_)) {
                return Some(s.id);
            }
        }
        let (mx, my) = mac::mouse();
        screens.iter().find(|s| s.frame.contains(mx, my)).map(|s| s.id).or_else(mac::main_screen).or(screens.first().map(|s| s.id))
    }

    /// Keeps the panel exactly over the visible part of her screen (no menu bar, no Dock). True if it moved.
    fn apply_frame(&mut self) -> bool {
        let Some(panel) = &self.panel else { return false };
        let screen = self.screen_of().or_else(|| {
            let s = mac::screens().first().copied()?;
            self.screen = Some(s.id);
            Some(s)
        });
        let Some(s) = screen else { return false };
        if !panel.set_frame(s.visible) {
            return false;
        }
        self.send_screen();
        true
    }

    /// Screens that touch `s` on its left (dir -1) or right (dir 1) edge.
    fn neighbours(s: &mac::Screen, dir: i32) -> Vec<mac::Screen> {
        mac::screens()
            .into_iter()
            .filter(|o| o.id != s.id)
            .filter(|o| (if dir < 0 { (o.frame.max_x() - s.frame.x).abs() } else { (o.frame.x - s.frame.max_x()).abs() }) <= 2.0)
            .collect()
    }

    /// Vertical ranges (panel points, from the top) where a neighbour meets this screen's left or right edge.
    fn edge_ranges(s: &mac::Screen, dir: i32) -> Vec<[i64; 2]> {
        let pf = s.visible;
        Self::neighbours(s, dir)
            .iter()
            .filter_map(|o| {
                let (lo, hi) = (pf.y.max(o.frame.y), pf.max_y().min(o.frame.max_y()));
                (hi - lo >= 120.0).then(|| [(pf.max_y() - hi).round() as i64, (pf.max_y() - lo).round() as i64])
            })
            .collect()
    }

    fn send_screen(&mut self) {
        let (Some(s), Some(panel)) = (self.screen_of(), &self.panel) else { return };
        if !self.loaded {
            return;
        }
        let f = panel.frame();
        let msg = json!({
            "type": "screen", "w": f.w.round() as i64, "h": f.h.round() as i64,
            "edges": { "left": Self::edge_ranges(&s, -1), "right": Self::edge_ranges(&s, 1) },
        });
        self.send(msg);
    }

    /// Her page asked to step past a left or right edge: the panel moves to the neighbour and the page is told where she arrives.
    fn cross_screen(&mut self, dir: i32, y: f64, cx: &mut Context<Self>) {
        if !self.shown || !(dir == -1 || dir == 1) || !y.is_finite() {
            return;
        }
        let (Some(panel), Some(cur)) = (&self.panel, self.screen_of()) else { return };
        let ay = panel.frame().max_y() - y;
        let cands = Self::neighbours(&cur, dir);
        let near = |s: &mac::Screen| (ay.clamp(s.visible.y, s.visible.max_y()) - ay).abs();
        let Some(target) = cands.iter().find(|s| ay >= s.visible.y && ay <= s.visible.max_y()).or_else(|| cands.iter().min_by(|a, b| near(a).total_cmp(&near(b)))).copied() else { return };
        let new_y = target.visible.max_y() - ay.clamp(target.visible.y, target.visible.max_y());
        self.screen = Some(target.id);
        self.last_platforms.clear();
        self.last_terminals.clear();
        panel.set_frame(target.visible);
        self.send_screen();
        self.send(json!({ "type": "arrive", "dir": dir, "y": new_y.round() as i64 }));
        self.poll_windows(cx);
        self.push_terminals();
    }

    fn screens_changed(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || self.panel.is_none() {
            return;
        }
        if self.screen_of().is_none() {
            // Her screen is gone: back to the main one.
            self.screen = mac::main_screen().or_else(|| mac::screens().first().map(|s| s.id));
            self.last_platforms.clear();
            self.last_terminals.clear();
        }
        if !self.apply_frame() {
            self.send_screen();
        }
        self.poll_windows(cx);
        self.push_terminals();
    }

    // ---- activity ----

    fn sync_active(&self) {
        if let Some(web) = &self.web {
            web.call("__mascot.setActive", &[json!(self.shown && !self.asleep)]);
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
                if this.update(cx, |t, _| t.inbox.try_send(Incoming::Tick).map(|_| ()).unwrap_or(())).is_err() {
                    break;
                }
            }
        }));
    }

    fn poll_windows(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let skip = self.panel.as_ref().map_or(0, Panel::number);
        self.dash = self.main_frame(cx);
        self.windows = mac::windows(skip);
        self.refresh_platforms();
    }

    // ---- mouse ----

    fn watch_mouse(&mut self) {
        if self.mouse.is_some() {
            return;
        }
        let (tx, rx) = async_channel::unbounded::<()>();
        self.mouse = Some(mac::Mouse::new(tx));
        let forward = self.inbox.clone();
        // The moves of the mouse come as a flood: only that there was one is passed on, once for each burst.
        std::thread::spawn(move || {
            while rx.recv_blocking().is_ok() {
                while rx.try_recv().is_ok() {}
                if forward.send_blocking(Incoming::Mouse).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(16));
            }
        });
    }

    fn mouse_event(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.check_drag_screen(cx);
            if self.crossed && !mac::button_down() {
                self.end_crossed_drag();
            }
        }
        self.update_hit_test();
    }

    /// While she is held, the screen under the cursor decides where the panel is.
    fn check_drag_screen(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let (mx, my) = mac::mouse();
        let Some(s) = mac::screens().into_iter().find(|s| s.frame.contains(mx, my)) else { return };
        if Some(s.id) == self.screen {
            return;
        }
        self.screen = Some(s.id);
        self.crossed = true;
        self.last_platforms.clear();
        self.last_terminals.clear();
        if let Some(panel) = &self.panel {
            panel.set_frame(s.visible);
        }
        self.send_screen();
        if let Some(panel) = &self.panel {
            let f = panel.frame();
            self.send(json!({ "type": "dragArrive", "x": (mx - f.x).round() as i64, "y": (f.max_y() - my).round() as i64 }));
        }
        self.poll_windows(cx);
        self.push_terminals();
    }

    /// The page may not get the button release after the panel moved under it: she is dropped at the cursor.
    fn end_crossed_drag(&mut self) {
        if let Some(panel) = &self.panel {
            let (mx, my) = mac::mouse();
            let f = panel.frame();
            self.send(json!({ "type": "dragEnd", "x": (mx - f.x).round() as i64, "y": (f.max_y() - my).round() as i64 }));
        }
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
                if this.update(cx, |t, _| t.inbox.try_send(Incoming::DragTick).map(|_| ()).unwrap_or(())).is_err() {
                    break;
                }
            }
        }));
    }

    fn stop_drag_watch(&mut self) {
        self.drag_watch = None;
        self.drag_checking = false;
        // An answer still on its way is dropped.
        self.drag_check += 1;
    }

    fn drag_tick(&mut self, cx: &mut Context<Self>) {
        if !self.dragging {
            return self.stop_drag_watch();
        }
        if !self.shown || self.panel.is_none() || self.web.is_none() {
            return self.end_drag_state();
        }
        if self.drag_since.elapsed() > DRAG_MAX {
            return self.end_crossed_drag();
        }
        self.check_page_drag(cx);
    }

    /// Is her page still holding her? Its stage has the `dragging` class from the press to the end of its drag. A page that says no,
    /// or isn't loaded, ends the app's drag at once; one that fails or doesn't answer within a second ends it on the second miss in
    /// a row, so one slow answer doesn't drop a real drag.
    fn check_page_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag_checking {
            return;
        }
        if !self.loaded {
            return self.end_drag_state();
        }
        self.drag_check += 1;
        let (id, generation) = (self.drag_check, self.drag_gen);
        self.drag_checking = true;
        let inbox = self.inbox.clone();
        if let Some(web) = &self.web {
            let answer = inbox.clone();
            web.ask("document.getElementById('stage')?.classList.contains('dragging') === true", move |r| {
                let _ = answer.try_send(Incoming::Drag(id, Some(r.trim() == "true")));
            });
        }
        let _ = generation;
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = inbox.send(Incoming::Drag(id, None)).await;
        })
        .detach();
    }

    fn drag_answer(&mut self, id: u64, still: Option<bool>) {
        if id != self.drag_check || !self.drag_checking {
            return;
        }
        self.drag_checking = false;
        if !self.dragging {
            return;
        }
        match still {
            Some(true) => self.drag_misses = 0,
            Some(false) => self.end_drag_state(),
            None => {
                self.drag_misses += 1;
                if self.drag_misses >= 2 {
                    self.end_drag_state();
                }
            }
        }
    }

    fn update_hit_test(&mut self) {
        let (true, Some(panel)) = (self.shown, &self.panel) else { return };
        if self.dragging {
            panel.set_click_through(false);
            return;
        }
        let Some(rect) = self.hit else {
            panel.set_click_through(true);
            return;
        };
        let (mx, my) = mac::mouse();
        let f = panel.frame();
        let (x, y) = (mx - f.x, f.max_y() - my);
        let inside = x >= rect.x - 8.0 && x < rect.max_x() + 8.0 && y >= rect.y - 8.0 && y < rect.max_y() + 8.0;
        panel.set_click_through(!inside);
    }

    // ---- sulking at the cursor ----

    /// The user opened the theme chooser or Settings' appearance (a real click, not hers): by the mischief level's odds she runs to
    /// the cursor.
    fn sulk(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || !self.loaded || !self.shown || !mac::app_active() || self.asleep || self.held {
            return;
        }
        let odds = SULK_ODDS[super::mischief() as usize];
        if odds <= 0.0 || !chance(odds) {
            return;
        }
        let now = Instant::now();
        if self.last_hold.is_some_and(|t| now - t < SULK_GAP) || self.last_sulk.is_some_and(|t| now - t < SULK_GAP) {
            return;
        }
        let Some(panel) = &self.panel else { return };
        let (mx, my) = mac::mouse();
        let f = panel.frame();
        // Only when the cursor is on her screen.
        if !f.contains(mx, my) {
            return;
        }
        self.last_sulk = Some(now);
        self.start_stream(cx);
        self.send(json!({ "type": "grabCursor", "x": (mx - f.x).round() as i64, "y": (f.max_y() - my).round() as i64 }));
    }

    /// While she sulks, before the hold, the cursor's place goes to her about 30 times a second so her leap can steer.
    fn start_stream(&mut self, cx: &mut Context<Self>) {
        self.stream = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                if this.update(cx, |t, _| t.inbox.try_send(Incoming::Stream).map(|_| ()).unwrap_or(())).is_err() {
                    break;
                }
            }
        }));
    }

    fn stream_tick(&mut self) {
        let Some(panel) = &self.panel else { return self.stream = None };
        if !self.shown || self.held || self.last_sulk.is_none_or(|t| t.elapsed() > Duration::from_secs(6)) {
            self.stream = None;
            return;
        }
        let (mx, my) = mac::mouse();
        let f = panel.frame();
        self.send(json!({ "type": "cursorAt", "x": (mx - f.x).round() as i64, "y": (f.max_y() - my).round() as i64 }));
    }

    /// Panel points to the CoreGraphics space (top left of the primary screen); None outside the panel.
    fn cg_point(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let f = self.panel.as_ref()?.frame();
        let (ax, ay) = (f.x + x, f.max_y() - y);
        f.contains(ax, ay).then(|| (ax, mac::primary_height() - ay))
    }

    /// She reached the cursor: it is kept at her hand for 1 to 3 s by warping it back about 60 times a second. The system cursor is
    /// never frozen, so nothing stays stuck if the app dies. It ends at 3 s, when a mouse button goes down, and when the app goes
    /// to the background, hides her, sleeps or quits.
    fn begin_hold(&mut self, hand: (f64, f64), ms: f64, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || !self.shown || !mac::app_active() || self.asleep || self.held || mac::button_down() {
            return;
        }
        let now = Instant::now();
        // A stale request is dropped.
        if self.last_sulk.is_none_or(|t| now - t > Duration::from_secs(6)) || self.last_hold.is_some_and(|t| now - t < SULK_GAP) {
            return;
        }
        let Some(first) = self.cg_point(hand.0, hand.1) else { return };
        self.last_hold = Some(now);
        self.held = true;
        self.stream = None;
        self.hold_target = hand;
        let duration = Duration::from_secs_f64((ms / 1000.0).clamp(1.0, 3.0));
        mac::warp(first.0, first.1);
        self.hold = Some(cx.spawn(async move |this, cx| {
            let started = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let keep = this.update(cx, |t, _| {
                    if !t.held {
                        return false;
                    }
                    // A second, independent hard limit of 3 s.
                    if started.elapsed() >= duration.min(Duration::from_secs(3)) || mac::button_down() {
                        t.release_cursor();
                        return false;
                    }
                    if let Some((x, y)) = t.cg_point(t.hold_target.0, t.hold_target.1) {
                        mac::warp(x, y);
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
            Incoming::Msg(v) => self.message(&v, cx),
            Incoming::Link(url) => {
                if orbiterm_cloud::safeopen::web(&url) {
                    cx.open_url(&url);
                }
            }
            Incoming::Mouse => self.mouse_event(cx),
            Incoming::Tick => {
                if self.shown && !self.asleep {
                    self.apply_frame();
                    self.poll_windows(cx);
                    self.push_terminals();
                }
            }
            Incoming::DragTick => self.drag_tick(cx),
            Incoming::Stream => self.stream_tick(),
            Incoming::Drag(id, still) => self.drag_answer(id, still),
            Incoming::Note(name) => self.note(&name, cx),
        }
    }

    fn note(&mut self, name: &str, cx: &mut Context<Self>) {
        match name {
            "NSApplicationDidResignActiveNotification" => {
                self.release_cursor();
                self.moved(cx);
            }
            "NSApplicationDidBecomeActiveNotification" => {
                self.moved(cx);
                if Self::enabled(cx) && self.loaded && self.shown {
                    self.send(json!({ "type": "appActive" }));
                }
            }
            "NSApplicationDidHideNotification" | "NSApplicationDidUnhideNotification" => self.moved(cx),
            "NSApplicationDidChangeScreenParametersNotification" => self.screens_changed(cx),
            "NSApplicationWillTerminateNotification" => self.release_cursor(),
            "NSWorkspaceDidActivateApplicationNotification"
                if self.shown => {
                    self.poll_windows(cx);
                }
            "NSWorkspaceScreensDidSleepNotification" => {
                self.release_cursor();
                self.last_sulk = None;
                self.asleep = true;
                self.sync_active();
            }
            "NSWorkspaceScreensDidWakeNotification" => {
                self.asleep = false;
                self.sync_active();
            }
            _ => {}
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
        let host = || cx.try_global::<super::Hosted>().map(|h| h.0.clone());
        match kind {
            "ready" => self.page_ready(cx),
            "loadFailed" => asset::load_failed(cx),
            "hitRect" => {
                self.hit = v.get("rect").filter(|r| r.is_object()).and_then(|r| {
                    let (x, y, w, h) = (num(r, "x")?, num(r, "y")?, num(r, "w")?, num(r, "h")?);
                    let f = self.panel.as_ref()?.frame();
                    // She is drawn about 136 x 256: never accept more than twice that, and keep the origin on the panel.
                    Some(Rect { x: x.clamp(0.0, f.w), y: y.clamp(0.0, f.h), w: w.clamp(0.0, 300.0), h: h.clamp(0.0, 520.0) })
                });
                self.update_hit_test();
            }
            "dragging" => {
                let on = v.get("on").and_then(Value::as_bool) == Some(true);
                self.drag_gen += 1;
                if on && !self.dragging {
                    self.drag_since = Instant::now();
                    self.drag_misses = 0;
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
            "openView" => {
                // Going back to the dashboard undoes her mischief and activates nothing: allowed in the background.
                if let (Some(view), Some(host)) = (text("view"), host())
                    && (mac::app_active() || view == "dash") {
                        host.open_view(&view, cx);
                    }
            }
            "navTap" => {
                if let (Some(id), Some(host)) = (text("id"), host())
                    && (mac::app_active() || id == "settings:close") {
                        host.nav_tap(&id, cx);
                    }
            }
            "closeTerminal" => {
                let (Some(id), Some(host)) = (text("id"), host()) else { return };
                // Not while the user is still typing there: she keeps waiting at the X and asks again.
                if mac::app_active() && self.typed.get(&id).is_some_and(|t| t.elapsed() < Duration::from_millis(1200)) {
                    return;
                }
                if mac::app_active() && !host.press_close(&id, cx) {
                    return;
                }
                self.send(json!({ "type": "closeDone", "id": id }));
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
                if let (Some(id), Some(host)) = (text("id"), host())
                    && mac::app_active() {
                        host.hide_terminal(&id, cx);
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
        self.last_terminals.clear();
        self.last_platforms.clear();
        self.send(json!({ "type": "mischief", "level": super::mischief() }));
        self.send_screen();
        self.sync_active();
        if self.shown {
            self.poll_windows(cx);
            self.push_terminals();
            if !self.appeared {
                self.appeared = true;
                self.send(json!({ "type": "appeared" }));
            }
        }
    }

    // ---- what the app tells her ----

    fn send(&self, event: Value) {
        if !self.loaded {
            return;
        }
        if let Some(web) = &self.web {
            web.call("__mascot.onEvent", &[event]);
        }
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
        if !self.loaded || !self.shown || super::mischief() == 0 {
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

    /// The panel's top left in the CoreGraphics space.
    fn cg_origin(&self) -> Option<(f64, f64)> {
        let f = self.panel.as_ref()?.frame();
        Some((f.x, mac::primary_height() - f.max_y()))
    }

    /// The main window's top left in panel points.
    fn dash_offset(&self) -> Option<(f64, f64)> {
        let f = self.panel.as_ref()?.frame();
        let (df, _, _) = self.dash?;
        Some((df.x - f.x, f.max_y() - df.max_y()))
    }

    /// Other windows in front of window `number`, in panel points; None if it is not on the screen.
    fn occluders(&self, number: Option<i64>, off: (f64, f64)) -> Option<Vec<Rect>> {
        let number = number?;
        let at = self.windows.iter().position(|w| w.number == number)?;
        Some(self.windows[..at].iter().filter(|w| !w.own).map(|w| local(w, off)).collect())
    }

    /// Whether the main window can be seen on her screen.
    fn dash_here(&self) -> bool {
        let (Some(panel), Some((df, _, visible))) = (&self.panel, self.dash) else { return false };
        let f = panel.frame();
        !mac::app_hidden() && visible && df.x < f.max_x() && df.max_x() > f.x && df.y < f.max_y() && df.max_y() > f.y
    }

    /// The terminals she can stand on and press the X of. Their frames are the main window's, as the app tells them; the window
    /// list says whether each is on the screen, and the other windows in front of it hide its title bar.
    fn push_terminals(&mut self) {
        let (true, Some(panel)) = (self.loaded && self.shown, &self.panel) else { return };
        let pw = panel.frame();
        let mut list: Vec<Value> = Vec::new();
        if let (Some(doff), Some(coff), Some((_, dnum, dvisible))) = (self.dash_offset(), self.cg_origin(), self.dash) {
            let dash_occ = self.occluders(Some(dnum), coff);
            // Her X press parks the keyboard on the main window first: not while it is minimised or hidden.
            let can_park = !mac::app_hidden() && dvisible;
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
                let (px, py) = (x + doff.0, y + doff.1);
                let mid = px + w / 2.0;
                if !(0.0..=pw.w).contains(&mid) || !(-40.0..=pw.h).contains(&py) {
                    continue;
                }
                let wn = t.remove("wn").and_then(|v| v.as_i64());
                // A pinned terminal floats over every other app: nothing covers its title bar.
                let floating = t.remove("floating").and_then(|v| v.as_bool()) == Some(true);
                let own = self.occluders(wn, coff);
                let Some(occ) = own.or_else(|| if floating { Some(Vec::new()) } else { dash_occ.clone() }) else { continue };
                let segs = visible_segments(px, px + w, py + 6.0, &occ);
                let Some(best) = segs.into_iter().max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0))).filter(|b| b.1 - b.0 >= 60.0) else { continue };
                t.insert("x".into(), (best.0.round() as i64).into());
                t.insert("y".into(), (py.round() as i64).into());
                t.insert("w".into(), (((best.1 - best.0).round()) as i64).into());
                if let (Some(cx_), Some(cy_), Some(cw), Some(ch)) = (n(&t, "cx"), n(&t, "cy"), n(&t, "cw"), n(&t, "ch")) {
                    t.insert("close".into(), json!({ "x": (cx_ + doff.0).round() as i64, "y": (cy_ + doff.1).round() as i64, "w": cw.round() as i64, "h": ch.round() as i64 }));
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
        let (true, Some(panel), Some(coff)) = (self.loaded && self.shown, &self.panel, self.cg_origin()) else { return };
        let pf = panel.frame();
        let (w_all, h_all) = (pf.w, pf.h);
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
        let screen_cg = Rect { x: coff.0, y: coff.1, w: pf.w, h: pf.h };
        let mut count = 0;
        for (i, win) in self.windows.iter().enumerate().filter(|(_, w)| !w.own) {
            let inside = win.x < screen_cg.max_x() && win.x + win.w > screen_cg.x && win.y < screen_cg.max_y() && win.y + win.h > screen_cg.y;
            if !inside || count >= 24 {
                continue;
            }
            let occ: Vec<Rect> = self.windows[..i].iter().map(|o| local(o, coff)).collect();
            let l = local(win, coff);
            let before = platforms.len();
            emit(&mut platforms, &format!("win:{}", win.number), l.x, l.y, l.w, 0.0, &occ, Some((l.x.round() as i64, l.y.round() as i64)));
            if platforms.len() > before {
                count += 1;
            }
        }
        if self.dash_here()
            && let (Some(doff), Some((_, dnum, _))) = (self.dash_offset(), self.dash)
                && let Some(occ) = self.occluders(Some(dnum), coff) {
                    for p in &self.raw_panels {
                        let n = |k: &str| p.get(k).and_then(Value::as_f64);
                        let (Some(x), Some(y), Some(w), Some(h)) = (n("x"), n("y"), n("w"), n("h")) else { continue };
                        if w > 0.0 && h > 0.0 {
                            emit(&mut platforms, p.get("id").and_then(Value::as_str).unwrap_or(""), x + doff.0, y + doff.1, w, h, &occ, None);
                        }
                    }
                    // Tapping tabs and the like is for the app in front only: she never brings it to the front from behind.
                    if mac::app_active() {
                        for t in &self.raw_nav {
                            let n = |k: &str| t.get(k).and_then(Value::as_f64);
                            let (Some(id), Some(x), Some(y), Some(w), Some(h)) = (t.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()), n("x"), n("y"), n("w"), n("h")) else { continue };
                            if w <= 0.0 || h <= 0.0 {
                                continue;
                            }
                            let (nx, ny) = (x + doff.0, y + doff.1);
                            let (mx, my) = (nx + w / 2.0, ny + h / 2.0);
                            if occ.iter().any(|r| r.contains(mx, my)) {
                                continue;
                            }
                            nav.push(json!({ "id": id, "x": nx.round() as i64, "y": ny.round() as i64, "w": w.round() as i64, "h": h.round() as i64 }));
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

fn local(w: &mac::Win, off: (f64, f64)) -> Rect {
    Rect { x: w.x - off.0, y: w.y - off.1, w: w.w, h: w.h }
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
        let word = &text[start..i];
        if i < b.len() && b[i] == b':' && word.contains('.') && !word.starts_with('.') && !word.ends_with('.') {
            let digits = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                return Some(format!("{word}:{}", &text[i + 1..i + 1 + digits]));
            }
        }
        i = if i == start { i + 1 } else { i };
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
