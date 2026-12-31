//! The map as a GPUI view: the picture of the scene, the words over it (titles, floating texts, stations, tips), the minimap
//! and the camera buttons. It draws only while it is on screen, and only while something moves.
use crate::parts::core::CoreStats;
use crate::parts::theme::{Drawn, MapTheme, read_theme};
use crate::parts::util::{Fonts, Rgb8, hex8};
use crate::power::{Power, Save, THRESHOLD};
use crate::sim::base::{BEHIND, FRONT, LANE_R, SAVER, clip, k, wave};
use crate::sim::cam::{MAX_DIST, MIN_DIST};
use crate::sim::data::{EventIn, RunawayIn, TermIn};
use crate::sim::nodes::{HomeKind, ICE, Mode};
use crate::sim::colors::CATS;
use crate::sim::world::{Hover, Out, World};
use crate::stage::Stage;
use crate::tips::{self, Kind, Tip};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, prefs, themes};
use orbiterm_gpu::camera::{Drag, OrbitControls};
use orbiterm_gpu::clock::FrameClock;
use orbiterm_gpu::glam::{Vec2, Vec3};
use orbiterm_gpu::scene::{Bloom, CellKind, Cells, Composer, Renderer, Settings, ToneMapping};
use orbiterm_gpu::{Gpu, Screen, picture};
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::backdrop::{self, BackdropExt};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::scope::{cpx as pt, zoom};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::{Hand, hand};
use orbiterm_ui::{c, ca, em, hair, line, modes};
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
    /// What the map's characters are written in.
    fonts: Fonts,
}

impl Drawing {
    /// The last step of the picture as the theme wants it: `sharp`, its pixels for one of the page's.
    fn cut(&mut self, sharp: f32) {
        let theme = &self.stage.theme;
        let kind = match theme.drawn {
            Drawn::Light => None,
            Drawn::Letters => Some(CellKind::Letters(self.fonts.bold.clone())),
            Drawn::Dots => Some(CellKind::Dots),
        };
        self.composer.cells = kind.map(|kind| Cells { kind, sharp, back: theme.bg });
        // The cells take the light's shape: more than a little of it would only blur them.
        self.composer.bloom = Some(Bloom { strength: if theme.drawn.in_cells() { 0.2 } else { BLOOM }, ..SHINE });
    }
}

/// The glow round what is bright.
const BLOOM: f32 = 0.62;
const SHINE: Bloom = Bloom { strength: BLOOM, radius: 0.45, threshold: 0.6 };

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
    hub: Entity<Hub>,
    last_frame: f64,
    power: Power,
    save: Save,
    /// The pointer is on power save's switch: what it changes is shown under it.
    save_tip: bool,
    start: Instant,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    size: (f32, f32),
    dpr: f32,
    /// As the app told them last, with their real names.
    terminals: Option<Vec<TermIn>>,
    runaways: Option<Vec<RunawayIn>>,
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
    pub fn new(hub: Entity<Hub>, window: &mut Window, cx: &mut Context<Self>) -> MapView {
        let theme = read_theme(&themes::current());
        let mut world = World::new();
        world.paint(pal_of(&theme), theme.drawn.plan(), 0.0);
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
        let modes_ent = modes::global(cx);
        let mut subs = vec![
            cx.subscribe(&hub, |this, _, e: &HubEvent, cx| match e {
                HubEvent::State => this.push_state(cx),
                HubEvent::Feed(new) => this.push_feed(new, cx),
                _ => {}
            }),
            cx.subscribe(&modes_ent, |this, _, _: &modes::ModesChanged, cx| {
                this.world.relabel();
                this.push_lists();
                this.push_state(cx);
            }),
        ];
        let (terminals, runaways) = cx.try_global::<crate::map::Lists>().map(|l| (l.terminals.clone(), l.runaways.clone())).unwrap_or_default();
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
            last_frame: -1e9,
            power: Power::default(),
            save: Save::default(),
            save_tip: false,
            start: Instant::now(),
            bounds: Rc::new(Cell::new(Bounds::default())),
            size: (0.0, 0.0),
            dpr: 1.0,
            terminals,
            runaways,
            last_text: -1e9,
            soften: None,
            hold: None,
            title: None,
            tip: None,
            menu: None,
            mini: Rc::default(),
            _subs: subs,
        };
        if orbiterm_base::paths::hidden() {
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
                let (renderer, composer, stage, fonts) = orbiterm_gpu::background(move || -> anyhow::Result<_> {
                    let mut renderer = Renderer::new(&g2)?;
                    // No MSAA, as in index.js: its composer's targets have none, and the lines would be twice as thick with it.
                    let settings = Settings { tone_mapping: ToneMapping::Neutral, exposure: 1.05, msaa: 1, ..Default::default() };
                    let composer = Composer::new(&renderer, settings, Some(SHINE));
                    renderer.set_blocking(orbiterm_base::paths::hidden());
                    let fonts = fonts::fonts(system)?;
                    let stage = Stage::new(theme, fonts.clone(), &mut renderer);
                    Ok((renderer, composer, stage, fonts))
                })
                .await?;
                anyhow::Ok((gpu, renderer, composer, stage, fonts))
            }
            .await;
            this.update(cx, |v, cx| {
                v.building = false;
                v.drawing = match made {
                    Ok((gpu, renderer, composer, stage, fonts)) => match Screen::new(&gpu, 16, 16) {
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
                            Ok(Drawing { gpu, screen, renderer, composer, stage, fonts })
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
        self.start.elapsed().as_secs_f64() * 1000.0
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

    /// How wide it was when it was last laid out.
    pub fn width(&self) -> Pixels {
        self.bounds.get().size.width
    }

    // ---------- the app's news ----------
    fn push_state(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let Some(day) = hub.map_state() else { return };
        let now = self.now();
        let first = self.world.state.is_none();
        // A session has one colour everywhere in the app.
        for s in &day.sessions {
            self.world.color_idx.insert(s.id.clone(), hub.number(&s.id));
        }
        self.world.state(&day, now);
        if first {
            // The log the map starts with: the wires of the last ten minutes.
            let log: Vec<EventIn> = hub.log.iter().rev().take(160).map(|e| EventIn::from(&hub.map_event(e))).collect();
            self.world.seed(&log, now, orbiterm_base::now_ms());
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
        let hub = self.hub.read(cx);
        let list: Vec<EventIn> = new.iter().map(|e| EventIn::from(&hub.map_event(e))).collect();
        for ev in &list {
            self.world.event(ev, now, &words);
        }
        self.wake();
    }
    /// The GPU side is made (or failed).
    pub fn ready(&self) -> bool {
        !self.building
    }
    fn push_lists(&mut self) {
        let now = self.now();
        let made = modes::names_on();
        if let Some(l) = &self.terminals {
            let shown: Vec<TermIn> = if made { l.iter().map(TermIn::made_up).collect() } else { l.clone() };
            self.world.terminals(&shown, now);
        }
        if let Some(l) = &self.runaways {
            let shown: Vec<RunawayIn> = if made { l.iter().map(RunawayIn::made_up).collect() } else { l.clone() };
            self.world.runaways(&shown, now);
        }
        self.refresh_tip();
        self.wake();
    }
    pub fn set_terminals(&mut self, list: Vec<TermIn>) {
        self.terminals = Some(list);
        self.push_lists();
    }
    pub fn set_runaways(&mut self, list: Vec<RunawayIn>) {
        self.runaways = Some(list);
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
        // The map lives in the page's pixels: what has a size on the screen (a parked chat) grows with the text size.
        let (w, h) = (f32::from(b.size.width) / zoom(), f32::from(b.size.height) / zoom());
        if w < 8.0 || h < 8.0 {
            return;
        }
        // Sharper at once, less sharp only once it has stayed that way a moment: a click through a chat window doesn't
        // make the pictures anew twice.
        let in_cells = self.drawing.as_ref().is_ok_and(|d| d.stage.theme.drawn.in_cells());
        // Characters are as sharp as the screen has them; what is under them is one pixel for one of the page's (`cut`).
        let mut dpr = if in_cells { window.scale_factor().min(2.0) } else { self.world.want_dpr(window.scale_factor()) } * zoom();
        if dpr >= self.dpr {
            self.soften = None;
        } else if now - *self.soften.get_or_insert(now) < 1500.0 {
            dpr = self.dpr;
        }
        if (w, h) != self.size || dpr != self.dpr {
            self.size = (w, h);
            self.dpr = dpr;
            self.world.resize(w, h, if in_cells { 1.0 } else { dpr }, now);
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
            if let Ok(d) = &mut self.drawing
                && d.stage.theme.key != theme.key
            {
                self.world.paint(pal_of(&theme), theme.drawn.plan(), now);
                if d.stage.theme.drawn.in_cells() != theme.drawn.in_cells() {
                    self.size = (0.0, 0.0);
                }
                d.stage.paint(theme);
                self.refresh_core();
            }
        }
        let Ok(d) = &mut self.drawing else { return };
        d.stage.apply(&self.world, now, dt, words);
        // A picture that is done asks for the panel to be drawn; the words over it then stand where it has the things.
        d.cut(self.dpr);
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
            minutes: st.minutes.clone(),
            calls_today: i18n::tp("orbit.callsToday", &[("n", &st.tools.to_string())]),
            tools_min: i18n::t("orbit.toolsMin"),
            ok_cache: i18n::tp("orbit.okCache", &[("ok", &format!("{:.1}", st.ok_rate * 100.0)), ("cache", &(st.cache_hit * 100.0).round().to_string())]),
        };
        let mut by_cat: Vec<(Rgb8, f32)> = CATS.iter().zip(self.world.pal.colors.tools).map(|(c, hex)| (hex8(hex), st.by_cat.get(*c).copied().unwrap_or(0) as f32)).collect();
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
            .w(pt(22.0))
            .h(pt(22.0))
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
            .when(hand::own(), |d| d.text_color(c("txt2")).as_key().bg(over_map()))
            .hover(|s| if hand::own() { s.as_key_over().bg(over_map()) } else { s.border_color(c("accent")).text_color(c("hi")) })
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
            .text_selectable(false)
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
                    .right(pt(142.0))
                    .bottom(pt(8.0))
                    .flex()
                    .flex_col()
                    .gap(pt(3.0))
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
                    // (It is there at once and goes in 0.8 s.)
                    .child(orbiterm_ui::motion::toward("cine-tag", if touring { 1.0 } else { 0.0 }, std::time::Duration::from_millis(800), move |left| {
                        // (In characters it stands still, as a terminal's line does.)
                        let seen = match (hand::own(), touring) {
                            (true, _) => left,
                            (false, true) => breath,
                            (false, false) => 0.85 * left,
                        };
                        if seen == 0.0 {
                            return div().into_any_element();
                        }
                        let tag = div().px(pt(11.0)).py(pt(3.0)).border_1().border_color(ca("accent", 0.35)).bg(ca("bg", 0.55)).text_color(c("accent-soft")).text_size(pt(10.0)).when(hand::own(), |d| d.text_color(c("amber")).as_key().bg(c("deep")));
                        div().absolute().left_0().right_0().bottom(pt(30.0)).flex().justify_center().opacity(seen).child(tag.child(i18n::t("orbit.cine.tag"))).into_any_element()
                    }))
            }
        }
    }
}

/// The words the simulation shows, by their catalog key.
fn words(key: &str, p: &[(&str, String)]) -> String {
    let p: Vec<(&str, &str)> = p.iter().map(|(k, v)| (*k, v.as_str())).collect();
    i18n::tp(key, &p)
}

/// The cinematic button's camera (16 x 16 drawing in 14 x 14 pixels), crossed out while it is off.
fn camera_icon(on: bool) -> AnyElement {
    if orbiterm_ui::glyphs::named("camera").is_some() {
        return orbiterm_ui::glyphs::sign("camera", "", 14.0).text_color(c(if on { "txt2" } else { "dim2" })).into_any_element();
    }
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let k = 14.0 / 16.0;
            let at = |x: f32, y: f32| point(b.left() + pt(x * k), b.top() + pt(y * k));
            let col = if on { c("accent-soft") } else { c("dim2") };
            // The body: a rounded box, 1.5 px line centred on its edge (rx 1.6).
            let edge = Bounds::from_corners(at(0.75, 3.75), at(11.25, 12.25));
            window.paint_quad(quad(edge, pt(1.6 * k + 0.75), gpui::transparent_black(), pt(1.5), col, BorderStyle::Solid));
            let mut lens = PathBuilder::stroke(pt(1.5));
            for (i, (x, y)) in [(10.5, 7.3), (14.5, 5.2), (14.5, 10.8), (10.5, 8.7)].iter().enumerate() {
                if i == 0 { lens.move_to(at(*x, *y)) } else { lens.line_to(at(*x, *y)) }
            }
            lens.close();
            for p in [lens.build()].into_iter().flatten() {
                window.paint_path(p, col);
            }
            if !on {
                let mut s = PathBuilder::stroke(pt(1.5));
                s.move_to(at(2.5, 13.5));
                s.line_to(at(13.5, 2.5));
                if let Ok(p) = s.build() {
                    window.paint_path(p, col);
                }
            }
        },
    )
    .w(pt(14.0))
    .h(pt(14.0))
    .into_any_element()
}

/// The ground of what stands on a map of cells.
fn over_map() -> Hsla {
    ca("bg", 0.86)
}

fn pal_of(t: &MapTheme) -> crate::sim::world::Pal {
    crate::sim::world::Pal { colors: t.colors.clone(), accent: t.accent, warm_white: t.tint_hex(0xfff0e0), txt2: t.txt2, soft: t.soft }
}
