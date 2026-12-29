//! The map as a GPUI view: the picture of the scene, the words over it (titles, floating texts, stations, tips), the minimap
//! and the camera buttons. It draws only while it is on screen, and only while something moves.
use crate::parts::core::CoreStats;
use crate::parts::theme::{MapTheme, read_theme};
use crate::parts::util::hex8;
use crate::power::{Power, Save, THRESHOLD};
use crate::sim::base::{BEHIND, FRONT, LANE_R, SAVER, clip, k, wave};
use crate::sim::cam::{MAX_DIST, MIN_DIST};
use crate::sim::data::{EventIn, RunawayIn, TermIn};
use crate::sim::nodes::{HomeKind, ICE, Mode};
use crate::sim::world::{CATS, Hover, Out, World};
use crate::stage::Stage;
use crate::tips::{self, Kind, Tip};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, prefs, themes};
use orbiterm_gpu::camera::{Drag, OrbitControls};
use orbiterm_gpu::clock::FrameClock;
use orbiterm_gpu::glam::{Vec2, Vec3};
use orbiterm_gpu::scene::{Bloom, Composer, Renderer, Settings, ToneMapping};
use orbiterm_gpu::{Gpu, Screen, picture};
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::backdrop::{self, BackdropExt};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::{c, ca, em, modes};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

mod fonts;
mod labels;
mod minimap;
mod pointer;

use minimap::Prim;
use pointer::follow_pointer;

/// What the app does on a click the map can't do itself.
pub trait Host {
    /// A terminal car was clicked: show that terminal.
    fn open_terminal(&self, id: &str, window: &mut Window, cx: &mut App);
    /// A runaway box (`pid`) or a left-running terminal car (`left`) was clicked: show what it is and offer to end it.
    fn open_danger(&self, pid: Option<i64>, left: bool, cx: &mut App);
    /// Another window of the app lies over the dashboard's (`window`): the map then draws fewer and smaller frames.
    fn covered(&self, window: &Window, cx: &mut App) -> bool;
}

pub(crate) struct Hosted(pub Rc<dyn Host>);
impl Global for Hosted {}

/// What drawing needs, only while there is a GPU to draw with.
struct Drawing {
    gpu: Arc<Gpu>,
    screen: Screen,
    renderer: Renderer,
    composer: Composer,
    stage: Stage,
}

/// What the pressed button moves, also while the pointer is outside the panel.
enum Hold {
    /// A thing or the camera. Where it was pressed, and the session whose title that was.
    Map(Vec2, Option<String>),
    /// The view, by the minimap.
    Mini,
}

pub struct MapView {
    /// When it was last drawn.
    seen: Instant,
    drawing: Result<Drawing, SharedString>,
    /// The GPU, the renderer and the first scene are still being made on other threads.
    building: bool,
    world: World,
    controls: OrbitControls,
    clock: Option<FrameClock>,
    /// None: the news comes by `inject_*` (pictures, no app).
    hub: Option<Entity<Hub>>,
    /// A fixed clock (ms) for pictures: the frames then always happen at the same moments.
    fixed: Option<f64>,
    /// The wall-clock time (ms) the fixed clock's 0 stands for.
    pub wall_base: f64,
    last_frame: f64,
    power: Power,
    save: Save,
    /// The pointer is on power save's switch: what it changes is shown under it.
    save_tip: bool,
    start: Instant,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    size: (f32, f32),
    dpr: f32,
    terminals: Option<Value>,
    runaways: Option<Value>,
    last_text: f64,
    /// Since when the picture could be less sharp than it is.
    soften: Option<f64>,
    hold: Option<Hold>,
    /// The session whose title the pointer's event was on: the title hears it before the panel does.
    title: Option<String>,
    tip: Option<(Tip, Vec2)>,
    menu: Option<(Entity<Menu>, Subscription)>,
    /// The minimap's drawing.
    mini: Rc<Vec<Prim>>,
    _subs: Vec<Subscription>,
}

impl MapView {
    pub fn new(hub: Option<Entity<Hub>>, window: &mut Window, cx: &mut Context<Self>) -> MapView {
        let theme = read_theme(&themes::current());
        let mut world = World::new();
        world.pal = pal_of(&theme);
        Self::build(theme, false, cx);
        world.cine_on = prefs::get("mapCinematic").and_then(|v| v.as_bool()).unwrap_or(true);
        let mut controls = OrbitControls::new();
        controls.damping_factor = 0.08;
        controls.rotate_speed = 0.55;
        controls.zoom_speed = 1.1;
        controls.pan_speed = 0.9;
        controls.zoom_to_cursor = true;
        controls.min_distance = MIN_DIST;
        controls.max_distance = MAX_DIST;
        controls.min_polar = 0.06;
        controls.max_polar = std::f32::consts::PI - 0.06;
        let mut subs = Vec::new();
        if let Some(hub) = &hub {
            let modes_ent = modes::global(cx);
            subs.push(cx.subscribe(hub, |this, _, e: &HubEvent, cx| match e {
                HubEvent::State => this.push_state(cx),
                HubEvent::Feed(new) => this.push_feed(new, cx),
                _ => {}
            }));
            subs.push(cx.subscribe(&modes_ent, |this, _, _: &modes::ModesChanged, cx| {
                this.world.relabel();
                this.push_lists();
                this.push_state(cx);
            }));
        }
        let lists = cx.try_global::<crate::map::Lists>().map(|l| (l.terminals.clone(), l.runaways.clone()));
        subs.push(cx.observe_window_activation(window, |this, window, cx| this.look(window, cx)));
        // Nothing was drawn while it was hidden or covered: a first picture starts the frames again.
        subs.push(cx.observe_window_visibility(window, |this, _, window, cx| this.look(window, cx)));
        let mut me = MapView {
            seen: Instant::now(),
            drawing: Err(SharedString::default()),
            building: true,
            world,
            controls,
            clock: None,
            hub,
            fixed: None,
            wall_base: 1.7e12,
            last_frame: -1e9,
            power: Power::default(),
            save: Save::default(),
            save_tip: false,
            start: Instant::now(),
            bounds: Rc::new(Cell::new(Bounds::default())),
            size: (0.0, 0.0),
            dpr: 1.0,
            terminals: lists.as_ref().and_then(|l| l.0.as_deref().and_then(|j| serde_json::from_str(j).ok())),
            runaways: lists.as_ref().and_then(|l| l.1.as_deref().and_then(|j| serde_json::from_str(j).ok())),
            last_text: -1e9,
            soften: None,
            hold: None,
            title: None,
            tip: None,
            menu: None,
            mini: Rc::default(),
            _subs: subs,
        };
        if std::env::var_os("ORBITERM_HIDDEN").is_some() {
            // A window nobody sees (the app run for pictures) is never "visible" to the clock: frames come from a plain timer.
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(33)).await;
                    if this.update_in(cx, |v, w, cx| if v.wants_frames() { v.tick(w, 0.033, cx) }).is_err() {
                        break;
                    }
                }
            })
            .detach();
        } else {
            me.clock = Some(FrameClock::start(window, cx, FRONT.fps, |v: &MapView| v.wants_frames(), |v, window, dt, cx| v.tick(window, dt, cx)));
        }
        me.poke();
        me.push_state(cx);
        me.push_lists();
        me.refresh_power(cx);
        // Looked at now and then (a still or hidden map has no frames to do it in): the battery and the system's saver, and
        // whether anybody still sees the map.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(15)).await;
                let there = this.update(cx, |v, cx| {
                    v.refresh_power(cx);
                    v.rest();
                });
                if there.is_err() {
                    break;
                }
            }
        })
        .detach();
        me
    }

    /// Makes the device, the renderer and the first scene on other threads; the panel shows its background until then.
    /// `again`: there was a device and it was lost (a driver update); it may take a moment until there is one again.
    fn build(theme: MapTheme, again: bool, cx: &mut Context<Self>) {
        let system = cx.text_system().clone();
        let fail = |e: anyhow::Error| SharedString::from(format!("{e:#}"));
        cx.spawn(async move |this, cx| {
            if again {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
            }
            let made = async {
                let gpu = Gpu::get_async().await?;
                let g2 = gpu.clone();
                let (renderer, composer, stage) = orbiterm_gpu::background(move || -> anyhow::Result<_> {
                    let mut renderer = Renderer::new(&g2)?;
                    let settings = Settings { tone_mapping: ToneMapping::Neutral, exposure: 1.05, ..Default::default() };
                    let composer = Composer::new(&renderer, settings, Some(Bloom { strength: 0.62, radius: 0.45, threshold: 0.6 }));
                    renderer.set_blocking(std::env::var_os("ORBITERM_HIDDEN").is_some());
                    let stage = Stage::new(theme, fonts::fonts(system)?, &mut renderer);
                    Ok((renderer, composer, stage))
                })
                .await?;
                anyhow::Ok((gpu, renderer, composer, stage))
            }
            .await;
            this.update(cx, |v, cx| {
                v.building = false;
                v.drawing = match made {
                    Ok((gpu, renderer, composer, stage)) => match Screen::new(&gpu, 16, 16) {
                        Ok(screen) => {
                            screen.notify_view(cx);
                            // A pipeline that finished on another thread asks for a new picture.
                            let (tx, rx) = async_channel::bounded::<()>(1);
                            gpu.on_compiled(move || {
                                let _ = tx.try_send(());
                            });
                            cx.spawn(async move |this, cx| {
                                while rx.recv().await.is_ok() {
                                    if this.update(cx, |v, cx| {
                                        v.wake();
                                        cx.notify();
                                    }).is_err() {
                                        break;
                                    }
                                }
                            })
                            .detach();
                            v.world.act.slow = gpu.software;
                            Ok(Drawing { gpu, screen, renderer, composer, stage })
                        }
                        Err(e) => Err(fail(e)),
                    },
                    Err(e) => Err(fail(e)),
                };
                v.wake();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The device, the renderer and the scene are made again.
    fn remake(&mut self, cx: &mut Context<Self>) {
        if !self.building {
            self.building = true;
            self.drawing = Err(SharedString::default());
            Self::build(read_theme(&themes::current()), true, cx);
            cx.notify();
        }
    }

    fn now(&self) -> f64 {
        self.fixed.unwrap_or_else(|| self.start.elapsed().as_secs_f64() * 1000.0)
    }
    /// On the screen, or it was a few seconds ago.
    pub(crate) fn shown(&self) -> bool {
        self.seen.elapsed().as_millis() < 5000
    }
    /// A panel that is hidden is not asked to draw, so it stops moving.
    fn drawn(&self) -> bool {
        self.seen.elapsed().as_millis() < 1500
    }
    /// Hidden for a while: gives its pictures' memory back (tens of megabytes). The last one stays, to be shown first when
    /// the panel is there again.
    fn rest(&mut self) {
        if self.seen.elapsed().as_secs() >= 15
            && let Ok(d) = &mut self.drawing
        {
            d.screen.release();
            d.composer.release();
        }
    }
    fn wants_frames(&self) -> bool {
        self.drawing.is_ok() && self.drawn()
    }
    fn wake(&self) {
        if let Some(c) = &self.clock {
            c.wake();
        }
    }
    fn poke(&mut self) {
        let now = self.now();
        self.world.poke(now, 1500.0);
        self.wake();
    }
    /// How the map is seen: in front, behind another app, under a chat window. Its rate and sharpness follow.
    fn seen_how(&mut self, window: &Window, cx: &mut Context<Self>) {
        let host = cx.try_global::<Hosted>().map(|h| h.0.clone());
        let how = (self.clock.is_none() || window.is_visible(), cx.active_window().is_some(), host.is_some_and(|h| h.covered(window, cx)));
        let act = &self.world.act;
        if how != (act.visible, act.focused, act.covered) {
            let now = self.now();
            self.world.activity(how.0, how.1, how.2, now);
        }
    }
    fn look(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.seen_how(window, cx);
        self.poke();
        cx.notify();
    }

    // ---------- the app's news ----------
    fn state_json(&self, cx: &App) -> Option<Value> {
        let hub = self.hub.as_ref()?.read(cx);
        hub.page_state().or_else(|| serde_json::to_value(hub.state.as_ref()?.as_ref()).ok())
    }
    fn push_state(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.state_json(cx) else { return };
        let now = self.now();
        let first = self.world.state.is_none();
        if let Some(hub) = self.hub.as_ref().map(|h| h.read(cx)) {
            // A session has one colour everywhere in the app.
            for id in v["sessions"].as_array().into_iter().flatten().filter_map(|s| s["id"].as_str()) {
                self.world.color_idx.insert(id.to_owned(), hub.number(id));
            }
        }
        self.world.state(&v, now);
        if first && let Some(hub) = self.hub.as_ref().map(|h| h.read(cx)) {
            // The log the map starts with: the wires of the last ten minutes.
            let log: Vec<EventIn> = hub.log.iter().rev().take(160).map(|e| hub.page_event(e)).filter_map(|e| serde_json::to_value(e).ok()).map(|v| EventIn::from_json(&v)).collect();
            self.world.seed(&log, now, self.wall());
        }
        self.refresh_tip();
        self.wake();
        cx.notify();
    }
    fn push_feed(&mut self, new: &[orbiterm_engine::view::Event], cx: &mut Context<Self>) {
        if self.world.state.is_none() {
            return;
        }
        let now = self.now();
        let list: Vec<EventIn> = {
            let Some(hub) = self.hub.as_ref().map(|h| h.read(cx)) else { return };
            new.iter().filter_map(|e| serde_json::to_value(hub.page_event(e)).ok()).map(|v| EventIn::from_json(&v)).collect()
        };
        for ev in &list {
            self.world.event(ev, now, &words);
        }
        self.wake();
    }
    /// For pictures: a state as the page took it (`StateView` as JSON), and the log's lines to start with.
    pub fn inject_state(&mut self, state: &Value, log: &[Value], cx: &mut Context<Self>) {
        let now = self.now();
        self.world.state(state, now);
        let list: Vec<EventIn> = log.iter().map(EventIn::from_json).collect();
        self.world.seed(&list, now, self.wall());
        self.poke();
        cx.notify();
    }
    /// For pictures: events as the page took them.
    pub fn inject_events(&mut self, events: &[Value], cx: &mut Context<Self>) {
        let now = self.now();
        for e in events {
            self.world.event(&EventIn::from_json(e), now, &words);
        }
        self.poke();
        cx.notify();
    }
    /// For pictures: the clock stands at `ms` and `frames` frames of `step` ms are drawn, one after the other.
    pub fn run_frames(&mut self, from: f64, frames: usize, step: f64, window: &mut Window, cx: &mut Context<Self>) {
        for n in 0..frames {
            self.fixed = Some(from + step * n as f64);
            self.seen = Instant::now();
            // What ran before the clock stood still counts.
            if self.now() > self.last_frame {
                self.tick(window, (step / 1000.0) as f32, cx);
            }
        }
    }
    /// The GPU side is made (or failed).
    pub fn ready(&self) -> bool {
        !self.building
    }
    /// Wall-clock time the news is measured against (ms); fixed with the clock for pictures.
    fn wall(&self) -> f64 {
        self.fixed.map_or_else(orbiterm_base::now_ms, |f| self.wall_base + f)
    }

    fn push_lists(&mut self) {
        let now = self.now();
        let made = modes::names_on();
        if let Some(v) = &self.terminals {
            let v = if made { modes::made_up_terminals(v) } else { v.clone() };
            self.world.terminals(&TermIn::list(&v), now);
        }
        if let Some(v) = &self.runaways {
            let v = if made { modes::made_up_runaways(v) } else { v.clone() };
            self.world.runaways(&RunawayIn::list(&v), now);
        }
        self.refresh_tip();
        self.wake();
    }
    pub fn set_terminals(&mut self, json: &str) {
        self.terminals = serde_json::from_str(json).ok();
        self.push_lists();
    }
    pub fn set_runaways(&mut self, json: &str) {
        self.runaways = serde_json::from_str(json).ok();
        self.push_lists();
    }
    pub fn terminal_gone(&mut self, id: &str) {
        let now = self.now();
        self.world.terminal_gone(id, now);
        self.wake();
    }
    pub fn set_idle(&mut self, seconds: f64) {
        let now = self.now();
        self.world.system_idle(seconds, now);
        if self.world.cine.is_some() {
            self.wake();
        }
    }
    pub fn nudge_core(&mut self, cx: &App) {
        let now = self.now();
        if !cx.reduce_motion() && self.world.nudge_core(now) {
            self.wake();
        }
    }
    pub fn blow_up(&mut self, pid: i64) {
        let now = self.now();
        self.world.blow_up(pid, now);
        self.wake();
    }
    pub fn focus_runaway(&mut self, pid: i64) {
        let now = self.now();
        // Not on the screen now: the camera goes there once it is.
        self.world.act.visible &= self.drawn();
        self.world.focus_runaway(pid, now);
        self.wake();
    }
    pub fn refresh_power(&mut self, cx: &mut Context<Self>) {
        let save = self.power.read();
        if save != self.save {
            self.save = save;
            let now = self.now();
            self.world.power(save.on, now);
            self.wake();
            cx.notify();
        }
    }
    pub fn power_save(&self) -> Save {
        self.save
    }
    /// The panel's switch for power save.
    pub fn set_power_save(&mut self, on: bool, cx: &mut Context<Self>) {
        self.power.set(on);
        self.refresh_power(cx);
    }
    /// The pointer is on that switch.
    pub fn show_power_save(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_tip = on;
        cx.notify();
    }
    /// The scene is made again (the program was told to reload).
    pub fn rebuild(&mut self, cx: &mut Context<Self>) {
        self.world.relabel();
        self.push_state(cx);
        self.remake(cx);
    }
    pub fn set_cinematic(&mut self, on: bool, cx: &mut Context<Self>) {
        let now = self.now();
        self.world.set_cinematic(on, now);
        prefs::set("mapCinematic", on);
        self.wake();
        cx.notify();
    }

    // ---------- the frame ----------
    fn tick(&mut self, window: &mut Window, dt: f32, cx: &mut Context<Self>) {
        let now = self.now();
        let b = self.bounds.get();
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        if w < 8.0 || h < 8.0 {
            return;
        }
        // Sharper at once, less sharp only once it has stayed that way a moment: a click through a chat window doesn't
        // make the pictures anew twice.
        let mut dpr = self.world.want_dpr(window.scale_factor());
        if dpr >= self.dpr {
            self.soften = None;
        } else if now - *self.soften.get_or_insert(now) < 1500.0 {
            dpr = self.dpr;
        }
        if (w, h) != self.size || dpr != self.dpr {
            self.size = (w, h);
            self.dpr = dpr;
            self.world.resize(w, h, dpr, now);
        }
        let Ok(d) = &mut self.drawing else { return };
        if d.gpu.is_lost() {
            return self.remake(cx);
        }
        let (pw, ph) = ((w * dpr).round().max(1.0) as u32, (h * dpr).round().max(1.0) as u32);
        if let Err(e) = d.screen.resize(pw, ph) {
            tracing::warn!("map picture: {e:#}");
        }
        if let Some(clock) = &self.clock {
            clock.set_fps(self.world.target_fps(now));
        }
        let dt = if self.last_frame < 0.0 { dt } else { ((now - self.last_frame) / 1000.0) as f32 }.clamp(0.0, 0.05);
        self.last_frame = now;
        let controls = &mut self.controls;
        let kit = &mut d.stage.camera;
        self.world.frame(dt, now, &mut |cam| {
            kit.position = cam.pos;
            controls.target = cam.target;
            controls.update(kit, dt);
            cam.pos = kit.position;
            cam.target = controls.target;
        });
        // Labels, the gauge's figures and the minimap are slower than the frames.
        let words = now - self.last_text > 250.0;
        if words {
            self.last_text = now;
            self.seen_how(window, cx);
            self.refresh_core();
            self.mini = Rc::new(self.mini_prims());
            // A theme chosen in Settings paints the map again.
            let theme = read_theme(&themes::current());
            self.world.pal = pal_of(&theme);
            if let Ok(d) = &mut self.drawing {
                if d.stage.theme.key != theme.key {
                    d.stage.paint(theme);
                }
            }
        }
        let Ok(d) = &mut self.drawing else { return };
        d.stage.apply(&self.world, now, dt, words);
        // A picture that is done asks for the panel to be drawn; the words over it then stand where it has the things.
        let mut coming = false;
        if let Some(frame) = d.screen.begin() {
            let mut enc = d.gpu.device.create_command_encoder(&Default::default());
            coming = d.composer.render(&mut d.renderer, &mut enc, &mut d.stage.scene, &d.stage.camera, &frame.view, (frame.width, frame.height));
            if coming {
                d.screen.finish(frame, enc);
            } else {
                // A pipeline is still being made on another thread.
                d.screen.cancel(frame);
            }
        }
        if self.world.hover.is_none() {
            self.tip = None;
        }
        self.drain(window, cx);
        if !coming {
            cx.notify();
        }
    }

    fn refresh_core(&mut self) {
        let Some(st) = &self.world.state else { return };
        let stats = CoreStats {
            tools: st.tools as u32,
            ok_rate: st.ok_rate,
            cache_hit: st.cache_hit,
            calls_today: i18n::tp("orbit.callsToday", &[("n", &st.tools.to_string())]),
            tools_min: i18n::t("orbit.toolsMin"),
            ok_cache: i18n::tp("orbit.okCache", &[("ok", &format!("{:.1}", st.ok_rate * 100.0)), ("cache", &(st.cache_hit * 100.0).round().to_string())]),
        };
        let mut by_cat: Vec<(crate::parts::util::Rgb8, f32)> = CATS.iter().map(|(c, hex)| (hex8(*hex), st.by_cat.get(*c).copied().unwrap_or(0) as f32)).collect();
        let sum: f32 = by_cat.iter().map(|x| x.1).sum();
        if sum > 0.0 {
            for x in &mut by_cat {
                x.1 /= sum;
            }
        }
        if let Ok(d) = &mut self.drawing {
            d.stage.core_stats(&stats, &by_cat, self.world.core_num);
        }
    }

    /// What the map asks of the app, in the order it happened.
    fn drain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let outs = std::mem::take(&mut self.world.out);
        for o in outs {
            match o {
                Out::Open(sid) => orbiterm_ui::pages::open_chat(&sid, window, cx),
                Out::OpenTerminal(id) => {
                    if let Some(h) = cx.try_global::<Hosted>().map(|h| h.0.clone()) {
                        h.open_terminal(&id, window, cx);
                    }
                }
                Out::OpenDanger { pid, left } => {
                    if let Some(h) = cx.try_global::<Hosted>().map(|h| h.0.clone()) {
                        h.open_danger(pid, left, cx);
                    }
                }
            }
        }
    }

    fn button(&self, id: &'static str, label: impl IntoElement + 'static, tip: String, f: impl Fn(&mut MapView, &mut Context<MapView>) + 'static, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(id)
            .w(px(22.0))
            .h(px(22.0))
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(ca("accent", 0.32))
            .bg(ca("bg", 0.82))
            .text_color(c("accent-soft"))
            .text_size(pt(12.0))
            .font_weight(FontWeight::BOLD)
            .cursor_pointer()
            .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
            .tooltip(orbiterm_ui::tip(tip))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                let now = this.now();
                this.world.note_input(now, false);
                f(this, cx);
                this.wake();
            }))
    }
}

impl Render for MapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let back = !self.drawn();
        self.seen = Instant::now();
        if back {
            self.wake();
        }
        let bounds = self.bounds.clone();
        let w = &self.world;
        let cursor = match (&self.hold, &w.hover) {
            _ if w.sessions.iter().any(|s| s.mode == Mode::Drag) => CursorStyle::ClosedHand,
            (None, Some(Hover::Session(_))) => CursorStyle::OpenHand,
            (None, Some(_)) => CursorStyle::PointingHand,
            _ => CursorStyle::Arrow,
        };
        let root = div()
            .id("orbit-map")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(c("bg"))
            .cursor(cursor)
            .on_hover(cx.listener(|this, over: &bool, _, cx| if !over { this.on_leave(cx) }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e, w, cx| this.on_down(e, w, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e, w, cx| this.on_down(e, w, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(|this, e, w, cx| this.on_down(e, w, cx)))
            .on_mouse_move(cx.listener(|this, e, w, cx| this.on_move(e, w, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, e, w, cx| this.on_up(e, w, cx)))
            .on_mouse_up(MouseButton::Right, cx.listener(|this, e, w, cx| this.on_up(e, w, cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|this, e, w, cx| this.on_up(e, w, cx)))
            .on_scroll(cx.listener(|this, e, _, cx| this.on_wheel(e, cx)))
            .on_pinch(cx.listener(|this, e, _, cx| this.on_pinch(e, cx)))
            .children(self.hold.is_some().then(|| follow_pointer(cx.entity())))
            .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().size_full());
        match &self.drawing {
            Err(e) => root.flex().items_center().justify_center().p_8().text_color(c("txt")).child(e.clone()),
            Ok(d) => {
                let cine = if self.world.cine_on { i18n::t("orbit.cine.on") } else { i18n::t("orbit.cine.off") };
                let ctl = div()
                    .occlude()
                    .absolute()
                    .right(px(142.0))
                    .bottom(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(self.button("zin", "+", i18n::t("app.view.in"), |v, _| { let n = v.now(); v.world.zoom_by(0.7, n) }, cx))
                    .child(self.button("zout", "−", i18n::t("app.view.out"), |v, _| { let n = v.now(); v.world.zoom_by(1.4, n) }, cx))
                    .child(self.button("zreset", "⟲", i18n::t("app.view.reset"), |v, _| { let n = v.now(); v.world.reset_view(n) }, cx))
                    .child(self.button("zcine", camera_icon(self.world.cine_on), cine, |v, cx| { let on = !v.world.cine_on; v.set_cinematic(on, cx) }, cx));
                // `.cine-tag`: breathes between .85 and .45 while the tour goes on.
                let touring = self.world.cine.as_ref().is_some_and(|c| !c.alarm);
                let breath = 0.65 + 0.2 * wave(self.now(), 2600.0 / std::f64::consts::TAU, 0.0);
                root.child(picture(&d.screen).size_full())
                    .children(self.labels(cx))
                    .child(self.minimap(cx))
                    .child(ctl)
                    .children(self.tip_view())
                    .children(self.save_view(window))
                    .children(self.menu.as_ref().map(|m| m.0.clone()))
                    .children(touring.then(|| {
                        let tag = div().px(px(11.0)).py(px(3.0)).border_1().border_color(ca("accent", 0.35)).bg(ca("bg", 0.55)).text_color(c("accent-soft")).text_size(pt(10.0));
                        div().absolute().left_0().right_0().bottom(px(30.0)).flex().justify_center().opacity(breath).child(tag.child(i18n::t("orbit.cine.tag")))
                    }))
            }
        }
    }
}

/// A size of the web page's (px) that goes with the interface's size.
fn pt(size: f32) -> Pixels {
    orbiterm_ui::scope::cpx(size)
}

/// The words the simulation shows, by their catalog key.
fn words(key: &str, p: &[(&str, String)]) -> String {
    let p: Vec<(&str, &str)> = p.iter().map(|(k, v)| (*k, v.as_str())).collect();
    i18n::tp(key, &p)
}

/// The cinematic button's camera (16 x 16 drawing in 14 x 14 pixels), crossed out while it is off.
fn camera_icon(on: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let k = 14.0 / 16.0;
            let at = |x: f32, y: f32| point(b.left() + px(x * k), b.top() + px(y * k));
            let col = if on { c("accent-soft") } else { c("dim2") };
            // The body: a rounded box, 1.5 px line centred on its edge (rx 1.6).
            let edge = Bounds::from_corners(at(0.75, 3.75), at(11.25, 12.25));
            window.paint_quad(quad(edge, px(1.6 * k + 0.75), gpui::transparent_black(), px(1.5), col, BorderStyle::Solid));
            let mut lens = PathBuilder::stroke(px(1.5));
            for (i, (x, y)) in [(10.5, 7.3), (14.5, 5.2), (14.5, 10.8), (10.5, 8.7)].iter().enumerate() {
                if i == 0 { lens.move_to(at(*x, *y)) } else { lens.line_to(at(*x, *y)) }
            }
            lens.close();
            for p in [lens.build()].into_iter().flatten() {
                window.paint_path(p, col);
            }
            if !on {
                let mut s = PathBuilder::stroke(px(1.5));
                s.move_to(at(2.5, 13.5));
                s.line_to(at(13.5, 2.5));
                if let Ok(p) = s.build() {
                    window.paint_path(p, col);
                }
            }
        },
    )
    .w(px(14.0))
    .h(px(14.0))
}

fn pal_of(t: &MapTheme) -> crate::sim::world::Pal {
    crate::sim::world::Pal { accent: t.accent, warm_white: t.tint_hex(0xfff0e0), txt2: t.txt2, soft: t.soft }
}
