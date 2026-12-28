//! The orbit map: a window of its own with the page `map.html` in a web view. The web view exists only while the window does.
//! The page draws what the engine says (state and events, the same as the old dashboard fed it) and tells the app what the user
//! did on it: a click on a planet, on a terminal, on a runaway, the switches.

use crate::boot;
use crate::power::Power;
use crate::view::{self, Failure, Options, Web};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, prefs, themes};
use orbiterm_engine::view::Event;
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::{c, modes, party};
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[cfg(target_os = "macos")]
use crate::native_mac as native;
#[cfg(windows)]
use crate::native_win as native;

/// The namespaces of texts the page uses.
const TEXTS: [&str; 5] = ["app", "orbit", "common", "notify", "chats"];
/// Messages the page may send to the app.
const BRIDGE: [&str; 1] = ["radar"];
/// The log lines the page starts with.
const LOG_START: usize = 160;
/// The window's smallest size.
const MIN: (f32, f32) = (480.0, 320.0);

/// What the app does on a click the map can't do itself.
pub trait Host {
    /// A terminal car was clicked: show that terminal.
    fn open_terminal(&self, id: &str, window: &mut Window, cx: &mut App);
    /// A runaway box (`pid`) or a left-running terminal car (`left`) was clicked: show what it is and offer to end it.
    fn open_danger(&self, pid: Option<i64>, left: bool, cx: &mut App);
}

struct Hosted(Rc<dyn Host>);
impl Global for Hosted {}

/// The app says what the clicks do. Once, at the start.
pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    cx.set_global(Hosted(host));
}

struct Current(WeakEntity<MapView>, AnyWindowHandle);
impl Global for Current {}

fn current(cx: &App) -> Option<(Entity<MapView>, AnyWindowHandle)> {
    let c = cx.try_global::<Current>()?;
    Some((c.0.upgrade()?, c.1))
}

pub fn is_open(cx: &App) -> bool {
    current(cx).is_some()
}

/// Opens the map's window, or brings it to the front when it is open. `window` is the one asking: clicks on a planet show the
/// chat in it.
pub fn open(window: &mut Window, cx: &mut App) {
    if let Some((_, handle)) = current(cx) {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let main = Window::window_handle(window);
    let shown = std::env::var_os("ORBITERM_HIDDEN").is_none();
    let options = WindowOptions {
        show: shown,
        focus: shown,
        window_bounds: Some(WindowBounds::Windowed(placed(cx))),
        titlebar: Some(TitlebarOptions { title: Some(i18n::t("app.panel.map").into()), ..Default::default() }),
        window_min_size: Some(size(px(MIN.0), px(MIN.1))),
        app_id: Some("com.atalay.orbiterm-rust".into()),
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| cx.new(|cx| MapView::new(main, window, cx))) {
        Ok(handle) => {
            if let Ok(view) = handle.entity(cx) {
                cx.set_global(Current(view.downgrade(), handle.into()));
            }
        }
        Err(e) => tracing::error!("cannot open the map: {e:#}"),
    }
}

/// Closes the window; its web view goes with it.
pub fn close(cx: &mut App) {
    if let Some((_, handle)) = current(cx) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

fn with_view(cx: &mut App, f: impl FnOnce(&mut MapView, &mut Context<MapView>)) {
    if let Some((view, _)) = current(cx) {
        view.update(cx, |v, cx| f(v, cx));
    }
}

/// The terminals the app has open, for the map's cars: a JSON list of `{id, cwd, dir, cmd, running, cpu, left?, pid?, started?}`.
pub fn set_terminals(json: &str, cx: &mut App) {
    with_view(cx, |v, _| v.keep_list("__radar.terminals", json, |v| &mut v.terminals));
}

/// A terminal was closed.
pub fn terminal_gone(id: &str, cx: &mut App) {
    with_view(cx, |v, _| v.call("__radar.terminalGone", &[json!(id)]));
}

/// The processes that burn a core with nobody to see it: the JSON list the engine's sampler made.
pub fn set_runaways(json: &str, cx: &mut App) {
    with_view(cx, |v, _| v.keep_list("__radar.runaways", json, |v| &mut v.runaways));
}

/// Seconds since the user last touched anything (the cinematic camera starts when it is long).
pub fn set_idle(seconds: f64, cx: &mut App) {
    with_view(cx, |v, _| v.call("__radar.idle", &[json!(seconds)]));
}

/// The core pulses once (a notice, a new chat).
pub fn nudge_core(cx: &mut App) {
    with_view(cx, |v, _| v.call("__radar.nudgeCore", &[]));
}

/// The ship's raid on a session; `args` as `Orbit.attack` takes them.
pub fn attack(args: Vec<Value>, cx: &mut App) {
    with_view(cx, |v, _| v.call("__radar.attack", &args));
}

/// The runaway of this pid was ended: its box blows up.
pub fn blow_up(pid: i32, cx: &mut App) {
    with_view(cx, |v, _| v.call("__radar.blowUp", &[json!(pid)]));
}

/// Runs a script in the map's page and gives back what it returned, as JSON text. For trying the page without looking at it.
pub fn evaluate(script: &str, done: impl Fn(String) + Send + 'static, cx: &mut App) {
    with_view(cx, |v, _| {
        if let Some(web) = &v.web {
            web.ask(script, done);
        }
    });
}

/// Where the window was last, if that place is still on a screen; else in the middle.
fn placed(cx: &App) -> Bounds<Pixels> {
    let saved = prefs::get("mapWindow").unwrap_or_default();
    let n = |k: &str| saved[k].as_f64().map(|v| v as f32);
    if let (Some(x), Some(y), Some(w), Some(h)) = (n("x"), n("y"), n("w"), n("h")) {
        let b = Bounds::new(point(px(x), px(y)), size(px(w.max(MIN.0)), px(h.max(MIN.1))));
        if cx.displays().iter().any(|d| d.bounds().intersects(&b)) {
            return b;
        }
    }
    Bounds::centered(None, size(px(1100.0), px(720.0)), cx)
}

fn keep_place(b: Bounds<Pixels>) {
    let f = |p: Pixels| f64::from(f32::from(p));
    prefs::set("mapWindow", json!({ "x": f(b.origin.x), "y": f(b.origin.y), "w": f(b.size.width), "h": f(b.size.height) }));
}

/// What the page told.
enum Msg {
    Ready,
    Open(String),
    OpenTerminal(String),
    OpenDanger { pid: Option<i64>, left: bool },
    PowerSave(bool),
    Streamer(bool),
    Party(bool),
    Log(String),
}

enum Incoming {
    Msg(Value),
    Link(String),
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().filter(|s| !s.is_empty() && s.len() <= 512).map(str::to_owned)
}

/// A message of the page, each kind by name; anything else is dropped.
fn parse(v: &Value) -> Option<Msg> {
    let flag = |k: &str| v.get(k)?.as_bool();
    Some(match v.get("type")?.as_str()? {
        "ready" => Msg::Ready,
        "open" => Msg::Open(text(v, "sid")?),
        "openTerminal" => Msg::OpenTerminal(text(v, "id")?),
        "openDanger" => Msg::OpenDanger { pid: v.get("pid").and_then(Value::as_i64), left: flag("left").unwrap_or(false) },
        "powerSave" => Msg::PowerSave(flag("on")?),
        "streamer" => Msg::Streamer(flag("on")?),
        "party" => Msg::Party(flag("on")?),
        "log" => Msg::Log(text(v, "msg").unwrap_or_default()),
        _ => return None,
    })
}

struct MapView {
    web: Option<Web>,
    problem: Option<SharedString>,
    ready: bool,
    inited: bool,
    main: AnyWindowHandle,
    hub: Entity<Hub>,
    power: Power,
    incoming: async_channel::Sender<Incoming>,
    /// What the page was last told, so a change is the only thing that is sent again.
    told: Told,
    terminals: Option<String>,
    runaways: Option<String>,
    size: (f32, f32),
    moved: Option<Task<()>>,
    native_id: usize,
    _subs: Vec<Subscription>,
    _watch: Vec<Box<dyn std::any::Any>>,
}

#[derive(Default, PartialEq)]
struct Told {
    theme: String,
    lang: String,
    scale: u32,
    seen: Option<(bool, bool)>,
}

impl MapView {
    fn new(main: AnyWindowHandle, window: &mut Window, cx: &mut Context<Self>) -> MapView {
        let hub = Hub::global(cx);
        hub.read(cx).engine.set_page_open(true);
        let (incoming, rx) = async_channel::unbounded();
        let native_id = match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
            #[cfg(target_os = "macos")]
            Ok(RawWindowHandle::AppKit(h)) => h.ns_view.as_ptr() as usize,
            #[cfg(windows)]
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as usize,
            _ => 0,
        };
        let modes_entity = modes::global(cx);
        let mut subs = vec![
            cx.subscribe(&hub, |this, _, e: &HubEvent, cx| match e {
                HubEvent::State => this.push_state(cx),
                HubEvent::Feed(new) => this.push_feed(new, cx),
                _ => {}
            }),
            cx.subscribe(&modes_entity, |this, _, _: &modes::ModesChanged, cx| {
                this.push_modes();
                this.push_state(cx);
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                let place = window.bounds();
                this.moved = Some(cx.background_spawn({
                    let rest = cx.background_executor().timer(Duration::from_secs(1));
                    async move {
                        rest.await;
                        keep_place(place);
                    }
                }));
            }),
            // The engine stops sending the map's JSON the moment the window goes.
            cx.on_release(|this, cx| {
                this.hub.read(cx).engine.set_page_open(false);
            }),
        ];
        cx.spawn(async move |this, cx| {
            while let Ok(m) = rx.recv().await {
                if this.update(cx, |this, cx| this.take(m, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut view = MapView {
            web: None,
            problem: None,
            ready: false,
            inited: false,
            main,
            hub,
            power: Power::default(),
            incoming,
            told: Told::default(),
            terminals: None,
            runaways: None,
            size: (0.0, 0.0),
            moved: None,
            native_id,
            _subs: Vec::new(),
            _watch: Vec::new(),
        };
        view.make_web(window);
        view.watch(cx);
        view._subs.append(&mut subs);
        view
    }

    /// Makes the web view for the language and theme now. A language change makes a new one: the page's texts are read once.
    fn make_web(&mut self, window: &Window) {
        self.web = None;
        self.ready = false;
        self.inited = false;
        self.problem = None;
        let root = view::resource_dir();
        let (tx, tx_link) = (self.incoming.clone(), self.incoming.clone());
        let b = window.viewport_size();
        let (w, h) = (f32::from(b.width) as f64, f32::from(b.height) as f64);
        let bg = themes::current().rgb("bg");
        let options = Options {
            script: boot::script(&root, &TEXTS, &BRIDGE, ""),
            root,
            entry: "map.html",
            on_message: Box::new(move |v| {
                let _ = tx.try_send(Incoming::Msg(v));
            }),
            on_link: Box::new(move |url| {
                let _ = tx_link.try_send(Incoming::Link(url));
            }),
            extra: None,
            bounds: (0.0, 0.0, w, h),
            background: ((bg.r * 255.0) as u8, (bg.g * 255.0) as u8, (bg.b * 255.0) as u8, 255),
            transparent: false,
            autoplay: false,
            first_mouse: true,
        };
        match Web::new(window, options) {
            Ok(web) => self.web = Some(web),
            Err(e) => {
                tracing::error!("the map's web view: {e}");
                self.problem = Some(match e {
                    Failure::NoRuntime => i18n::t("system.webview.missing").into(),
                    Failure::Other(e) => e.into(),
                });
            }
        }
        self.told = Told { theme: boot::theme_id(), lang: i18n::lang().into(), ..Default::default() };
        self.size = (w as f32, h as f32);
    }

    /// The system's news of what can be seen of the window and of the power, to the page.
    fn watch(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        {
            let (tx, rx) = async_channel::unbounded::<()>();
            self._watch.push(Box::new(native::Watch::new(self.native_id as *mut _, tx.clone())));
            self._watch.push(Box::new(native::PowerWatch::new(tx)));
            cx.spawn(async move |this, cx| {
                while rx.recv().await.is_ok() {
                    // A burst of news is one look.
                    while rx.try_recv().is_ok() {}
                    if this.update(cx, |this, cx| this.refresh_seen(cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        #[cfg(windows)]
        cx.spawn(async move |this, cx| {
            // Windows tells nothing without a window of ours to listen with: a look every second, only while the map is open.
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |this, cx| this.refresh_seen(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn refresh_seen(&mut self, _: &mut Context<Self>) {
        if !self.ready {
            return;
        }
        let seen = native::seen(self.native_id as *mut _);
        if self.told.seen != Some((seen.visible, seen.focused)) {
            self.told.seen = Some((seen.visible, seen.focused));
            self.call("__radar.visibility", &[json!(seen.visible), json!(seen.focused), json!(false)]);
        }
        if let Some(p) = self.power.json(false) {
            self.push_power(p);
        }
    }

    fn call(&self, name: &str, args: &[Value]) {
        if let Some(web) = &self.web {
            web.call(name, args);
        }
    }

    fn call_raw(&self, name: &str, json_args: &str) {
        if let Some(web) = &self.web {
            web.call_json(name, json_args);
        }
    }

    /// A list the app pushes: kept, so the page has it again when it loads again.
    fn keep_list(&mut self, name: &str, json: &str, slot: fn(&mut MapView) -> &mut Option<String>) {
        *slot(self) = Some(json.to_owned());
        if self.ready {
            self.call_raw(name, json);
        }
    }

    fn push_power(&self, p: Value) {
        self.call("__radar.power", &[p["on"].clone()]);
        self.call("__radar.powerSave", &[p]);
    }

    fn push_modes(&self) {
        self.call("__radar.modes", &[json!({ "streamer": modes::names_on(), "wanted": modes::streamer_wanted(), "party": party::on() })]);
    }

    /// The engine's day as the page takes it: the made-up one while a mode is on.
    fn state_json(&self, cx: &App) -> Option<Value> {
        let hub = self.hub.read(cx);
        hub.page_state().or_else(|| serde_json::to_value(hub.state.as_ref()?.as_ref()).ok())
    }

    fn log_json(&self, cx: &App) -> Vec<Value> {
        let hub = self.hub.read(cx);
        hub.log.iter().map(|e| hub.page_event(e)).filter_map(|e| serde_json::to_value(e).ok()).collect()
    }

    fn push_state(&mut self, cx: &mut Context<Self>) {
        if !self.ready {
            return;
        }
        let Some(state) = self.state_json(cx) else { return };
        if self.inited {
            self.call("__radar.state", &[state]);
        } else {
            self.inited = true;
            let log = self.log_json(cx);
            let skip = log.len().saturating_sub(LOG_START);
            self.call("__radar.init", &[json!({ "state": state, "log": &log[skip..] })]);
        }
    }

    /// What happened, as the page takes it: every record of the engine's, made up while a mode is on.
    fn push_feed(&mut self, new: &[Event], cx: &mut Context<Self>) {
        if self.ready && self.inited {
            let hub = self.hub.read(cx);
            let list: Vec<Value> = new.iter().filter_map(|e| serde_json::to_value(hub.page_event(e)).ok()).collect();
            self.call("__radar.events", &[Value::Array(list)]);
        }
    }

    fn take(&mut self, m: Incoming, cx: &mut Context<Self>) {
        match m {
            Incoming::Link(url) => {
                // Only web addresses, and only out to the browser.
                if orbiterm_cloud::safeopen::web(&url) {
                    cx.open_url(&url);
                }
            }
            Incoming::Msg(v) => {
                let Some(msg) = parse(&v) else {
                    tracing::warn!("the map sent a message that is none of ours");
                    return;
                };
                self.handle(msg, cx);
            }
        }
    }

    fn handle(&mut self, msg: Msg, cx: &mut Context<Self>) {
        match msg {
            Msg::Ready => {
                self.ready = true;
                self.inited = false;
                self.told.seen = None;
                self.push_modes();
                let power = self.power.json(true);
                if let Some(p) = power {
                    self.push_power(p);
                }
                if let Some(t) = self.terminals.clone() {
                    self.call_raw("__radar.terminals", &t);
                }
                if let Some(r) = self.runaways.clone() {
                    self.call_raw("__radar.runaways", &r);
                }
                self.push_state(cx);
                self.refresh_seen(cx);
                // The engine sends its whole picture again to a page that has just opened.
                self.hub.read(cx).engine.set_page_open(true);
            }
            Msg::Open(sid) => {
                let _ = self.main.update(cx, |_, window, cx| orbiterm_ui::pages::open_chat(&sid, window, cx));
            }
            Msg::OpenTerminal(id) => {
                if let Some(host) = cx.try_global::<Hosted>().map(|h| h.0.clone()) {
                    let _ = self.main.update(cx, |_, window, cx| host.open_terminal(&id, window, cx));
                }
            }
            Msg::OpenDanger { pid, left } => {
                if let Some(host) = cx.try_global::<Hosted>().map(|h| h.0.clone()) {
                    host.open_danger(pid, left, cx);
                }
            }
            Msg::PowerSave(on) => {
                self.power.set(on);
                if let Some(p) = self.power.json(true) {
                    self.push_power(p);
                }
            }
            Msg::Streamer(on) => modes::set_streamer(on, cx),
            Msg::Party(on) => party::set(on, cx),
            Msg::Log(m) => tracing::warn!("map page: {m}"),
        }
    }

    /// What can change without the page being told: the app's theme, language and text size, and the window's size.
    fn sync(&mut self, window: &Window) {
        let lang = i18n::lang();
        if self.told.lang != lang {
            self.make_web(window);
            return;
        }
        let Some(web) = &self.web else { return };
        let id = boot::theme_id();
        if self.told.theme != id {
            self.told.theme = id.clone();
            web.call("__theme", &[json!(boot::theme_css()), json!(id)]);
        }
        let scale = prefs::number("uiScale").unwrap_or(1.0).clamp(1.0, 1.4);
        let key = (scale * 100.0) as u32;
        if self.told.scale != key {
            self.told.scale = key;
            web.zoom(scale);
        }
        let b = window.viewport_size();
        let now = (f32::from(b.width), f32::from(b.height));
        if now != self.size {
            self.size = now;
            web.set_bounds(0.0, 0.0, now.0 as f64, now.1 as f64);
        }
    }
}

impl Render for MapView {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.sync(window);
        let page = div().size_full().bg(c("bg"));
        match &self.problem {
            Some(text) => page.flex().items_center().justify_center().p_8().text_color(c("txt")).child(text.clone()),
            None => page,
        }
    }
}
