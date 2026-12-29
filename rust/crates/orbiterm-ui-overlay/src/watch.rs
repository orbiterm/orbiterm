//! The watchers (MemoryWatch.swift) and the danger card (danger.js): every few seconds one process snapshot feeds the runaway
//! finder, the memory reading, Clean Up's list and the memory strip. At rest it is one snapshot per round, nothing else;
//! slower still while the app is in the background, and nothing is drawn until something is found.

use crate::cleanup_page::{fmt, num, tm};
use crate::cleanup_parts::{Words, sans};
use crate::motion::{bezier, mix, out, part, scatter};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, proc, t, tp};
use orbiterm_engine::cleanup::Cleanup;
use orbiterm_engine::memory::{self, MemState, Strip, StripInput};
use orbiterm_engine::runaways::{Item, Left, Runaways};
use orbiterm_ui::{c, ca, em, icon, layer, one_line, sound, tip};
use parking_lot::{Condvar, Mutex};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

const GIB: f64 = 1_073_741_824.0;

/// What the rounds found, for the app's `CleanupHost` (`runaways()`, `leftovers()`, `memory()`).
#[derive(Default)]
pub struct Found {
    pub runaways: Vec<Item>,
    pub left: Vec<Left>,
    pub memory: MemState,
}

/// What the rounds' thread waits on between two rounds.
struct Bell {
    state: Mutex<Asked>,
    ring: Condvar,
}

struct Asked {
    /// The `Watch` the rounds are for: an older one's thread ends when it sees another.
    watch: u64,
    active: bool,
    now: bool,
}

static BELL: Bell = Bell { state: Mutex::new(Asked { watch: 0, active: true, now: false }), ring: Condvar::new() };

/// A round now, from any thread: Clean Up opened or closed or finished, its settings changed, the system says memory is tight.
pub fn look_now() {
    BELL.state.lock().now = true;
    BELL.ring.notify_all();
}

/// The Mac says when its memory pressure changes (Windows doesn't: its rounds find it).
#[cfg(target_os = "macos")]
fn hear_pressure() {
    use std::ffi::c_void;
    #[repr(C)]
    struct Kind {
        _opaque: [u8; 0],
    }
    unsafe extern "C" {
        static _dispatch_source_type_memorypressure: Kind;
        fn dispatch_get_global_queue(class: isize, flags: usize) -> *mut c_void;
        fn dispatch_source_create(kind: *const Kind, handle: usize, mask: usize, queue: *mut c_void) -> *mut c_void;
        fn dispatch_source_set_event_handler_f(source: *mut c_void, handler: extern "C" fn(*mut c_void));
        fn dispatch_resume(source: *mut c_void);
    }
    extern "C" fn changed(_: *mut c_void) {
        look_now();
    }
    const UTILITY: isize = 0x11;
    const NORMAL_WARN_CRITICAL: usize = 1 | 2 | 4;
    // One for the whole run: without a `Watch` its ring wakes nobody.
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let source = dispatch_source_create(&raw const _dispatch_source_type_memorypressure, 0, NORMAL_WARN_CRITICAL, dispatch_get_global_queue(UTILITY, 0));
        if !source.is_null() {
            dispatch_source_set_event_handler_f(source, changed);
            dispatch_resume(source);
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn hear_pressure() {}

enum Note {
    Runaways(Vec<Item>),
    Strip(Option<StripView>),
}

#[derive(Clone, Copy, PartialEq)]
struct StripView {
    out: bool,
    swap: f64,
    reclaim: f64,
}

/// The running watchers. Drop it to stop them.
pub struct Watch {
    alarm: Entity<Alarm>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        BELL.state.lock().watch += 1;
        BELL.ring.notify_all();
    }
}

impl Watch {
    /// Starts the rounds. `found`: what they fill in; the app's `CleanupHost` keeps a clone and answers `runaways()`,
    /// `leftovers()` and `memory()` from it on any thread. `hosted(pid)`: the process is one a session of the app hosts
    /// (never a leftover).
    pub fn start(cleanup: Option<Arc<Cleanup>>, found: Arc<Mutex<Found>>, hosted: impl Fn(i32) -> bool + Send + Sync + 'static, cx: &mut App) -> Watch {
        let strip = Arc::new(Mutex::new(Strip::default()));
        let (tx, rx) = async_channel::unbounded::<Note>();
        let alarm = cx.new(|_| Alarm::default());
        let view = alarm.downgrade();
        let (dm, ds) = (found.clone(), strip.clone());
        // The x on the strip: it is gone now and stays away until it gets worse.
        cx.subscribe(&alarm, move |_, _: &StripDismissed, _| {
            let mem = dm.lock().memory;
            ds.lock().dismiss(&mem);
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Ok(note) = rx.recv().await {
                let told = view.update(cx, |a, cx| match note {
                    Note::Runaways(items) => a.set_runaways(items, cx),
                    Note::Strip(s) => a.strip_is(s, cx),
                });
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
        hear_pressure();
        let mine = {
            let mut s = BELL.state.lock();
            s.watch += 1;
            s.watch
        };
        BELL.ring.notify_all();
        std::thread::Builder::new().name("orbiterm-watch".into()).spawn(move || rounds(mine, cleanup, &found, &strip, &hosted, &tx)).ok();
        Watch { alarm }
    }

    /// The app is in front (rounds every 5 s, the trackpad heard for the Ring) or not (every 30 s, not heard).
    pub fn set_active(&self, on: bool) {
        BELL.state.lock().active = on;
        BELL.ring.notify_all();
        crate::triggers::set_active(on);
    }

    /// The view the app puts over its main window: the memory strip and the danger card.
    pub fn view(&self) -> Entity<Alarm> {
        self.alarm.clone()
    }
}

fn rounds(mine: u64, cleanup: Option<Arc<Cleanup>>, found: &Mutex<Found>, strip: &Mutex<Strip>, hosted: &dyn Fn(i32) -> bool, tx: &async_channel::Sender<Note>) {
    let mut runaways = Runaways::new(orbiterm_model::session::prefix());
    let (born, mut last_others, mut last_strip) = (Instant::now(), None::<Instant>, None);
    loop {
        let began = Instant::now();
        let snap = proc::snapshot();
        if let Some(c) = &cleanup {
            runaways.live_sessions = c.live_sessions();
        }
        let changed = runaways.sample(&snap, hosted).is_some();
        let mem = memory::read();
        {
            let mut f = found.lock();
            f.runaways = runaways.found.clone();
            f.left = runaways.left.clone();
            f.memory = mem;
        }
        if changed {
            let _ = tx.try_send(Note::Runaways(runaways.found.clone()));
        }
        if let Some(c) = &cleanup {
            let open = c.view_open();
            let others = open || last_others.is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
            if others {
                last_others = Some(began);
            }
            c.round(snap, others);
            let input = StripInput { suggest: orbiterm_engine::cleanup::suggest(), swap_gb: orbiterm_engine::cleanup::swap_gb() as u64, reclaimable: c.reclaimable() };
            let shown = {
                let mut strip = strip.lock();
                strip.decide(born.elapsed().as_secs_f64(), &mem, input);
                strip.shown && !open
            };
            // To a tenth of a GB: it is told, and drawn, only when that changes.
            let tenth = |b: u64| (b as f64 / GIB * 10.0).round() / 10.0 * GIB;
            let view = shown.then(|| StripView { out: mem.level >= 4, swap: tenth(mem.swap), reclaim: tenth(input.reclaimable) });
            if view != last_strip {
                last_strip = view;
                let _ = tx.try_send(Note::Strip(view));
            }
            c.push_list(false);
        }
        let mut s = BELL.state.lock();
        loop {
            if s.watch != mine {
                return;
            }
            let next = began + Duration::from_secs(if s.active { 5 } else { 30 });
            if std::mem::take(&mut s.now) || Instant::now() >= next {
                break;
            }
            BELL.ring.wait_until(&mut s, next);
        }
    }
}

#[derive(Clone, PartialEq)]
enum Card {
    Runaways,
    Left(Left),
}

/// The memory strip and the danger card, one transparent layer over the main window: it takes clicks only where it draws, and asks
/// for frames only while something of it moves.
#[derive(Default)]
pub struct Alarm {
    items: Vec<Item>,
    strip: Option<StripView>,
    strip_since: Option<Instant>,
    /// The strip on its way out.
    leaving: Option<(StripView, Instant)>,
    card: Option<Card>,
    card_since: Option<Instant>,
    /// Esc closes the card wherever the keyboard is; nothing else is taken.
    esc: Option<Subscription>,
    sure: Option<String>,
    ending: HashSet<String>,
    timer: Option<Task<()>>,
    /// The window it is drawn in: Esc in another one is not the card's.
    window: Option<WindowId>,
    /// The blow of END IT: where and when.
    hit: Option<(Point<Pixels>, Instant)>,
}

fn key(pid: i32, started: f64) -> String {
    format!("{pid}:{started}")
}

fn dur(ms: f64) -> String {
    let s = (ms / 1000.0).max(0.0).round();
    if s < 60.0 {
        tp("cloud.danger.s", &[("n", &s.to_string())])
    } else if s < 3600.0 {
        tp("cloud.danger.min", &[("n", &(s / 60.0).floor().to_string())])
    } else {
        let h = s / 3600.0;
        tp("cloud.danger.h", &[("n", &if h < 10.0 { num(h).trim_end_matches(".0").trim_end_matches(",0").to_owned() } else { h.round().to_string() })])
    }
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

impl Alarm {
    /// What the runaway finder found now (the card closes by itself when there is none).
    pub fn set_runaways(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        let now: HashSet<String> = items.iter().map(|i| key(i.pid, i.started)).collect();
        self.ending.retain(|k| now.contains(k) || matches!(&self.card, Some(Card::Left(l)) if key(l.pid, l.started) == *k));
        self.items = items;
        if self.items.is_empty() && self.card == Some(Card::Runaways) {
            self.close(cx);
        }
        cx.notify();
    }

    /// The alarm's button or the burning box on the orbit: the card lists the runaways.
    pub fn open_runaways(&mut self, cx: &mut Context<Self>) {
        if !self.items.is_empty() {
            self.open(Card::Runaways, cx);
        }
    }

    /// An amber car on the orbit: the card ends what a closed terminal left running.
    pub fn open_left(&mut self, left: Left, cx: &mut Context<Self>) {
        if !matches!(&self.card, Some(Card::Left(l)) if l.pid == left.pid && l.started == left.started) {
            self.sure = None;
        }
        self.open(Card::Left(left), cx);
    }

    fn open(&mut self, card: Card, cx: &mut Context<Self>) {
        if self.card.is_none() {
            self.card_since = Some(Instant::now());
            let this = cx.weak_entity();
            self.esc = Some(cx.intercept_keystrokes(move |ev, window, cx| {
                let here = Some(window.window_handle().window_id());
                if ev.keystroke.key == "escape" && this.read_with(cx, |a, _| a.window == here).unwrap_or(false) {
                    let _ = this.update(cx, |a, cx| a.close(cx));
                    cx.stop_propagation();
                }
            }));
        }
        self.card = Some(card);
        cx.notify();
    }

    /// The memory strip, as the rounds would show it.
    pub fn set_strip(&mut self, out: bool, swap: f64, reclaim: f64, cx: &mut Context<Self>) {
        self.strip_is(Some(StripView { out, swap, reclaim }), cx);
    }

    fn strip_is(&mut self, next: Option<StripView>, cx: &mut Context<Self>) {
        match (self.strip, next) {
            (None, Some(_)) => (self.strip_since, self.leaving) = (Some(Instant::now()), None),
            (Some(old), None) => self.leaving = Some((old, Instant::now())),
            _ => {}
        }
        self.strip = next;
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        (self.card, self.card_since, self.sure, self.esc) = (None, None, None, None);
        cx.notify();
    }

    /// Two clicks, as anything that can't be undone: SURE? for three seconds, then it goes.
    fn end(&mut self, pid: i32, started: f64, name: String, left: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        let k = key(pid, started);
        if self.ending.contains(&k) {
            return;
        }
        if self.sure.as_deref() != Some(&k) {
            self.sure = Some(k);
            self.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update(cx, |a, cx| {
                    a.sure = None;
                    cx.notify();
                });
            }));
            return cx.notify();
        }
        self.sure = None;
        self.ending.insert(k.clone());
        self.hit = Some((at, Instant::now()));
        sound::play("hit");
        let done = cx.background_spawn(async move { if left { Runaways::end_left(pid, started) } else { Runaways::end(pid, started, Duration::from_secs(2)) } });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            sound::play("boom");
            if left {
                cx.background_executor().timer(Duration::from_millis(780)).await;
                let _ = this.update(cx, |a, cx| {
                    if matches!(&a.card, Some(Card::Left(l)) if key(l.pid, l.started) == k) {
                        a.close(cx);
                    }
                });
            }
            let done = done.await;
            look_now();
            // Refused, or it didn't stop: said, and the row can be tried again. One that went leaves the list with the next round.
            if !matches!(done, Some(proc::Ended::Stopped | proc::Ended::Gone)) {
                let _ = this.update(cx, |a, cx| {
                    a.ending.remove(&k);
                    layer::toast_error(tp("cleanupNative.step.stopFail", &[("name", &name)]), cx);
                    cx.notify();
                });
            } else if left {
                let _ = this.update(cx, |a, _| a.ending.remove(&k));
            }
        })
        .detach();
        // The orbit blows the box up, or drives the car off.
        crate::feed::event(if left { crate::Event::TerminalGone(format!("left:{pid}:{}", started as i64)) } else { crate::Event::BlowUp(pid) }, cx);
        cx.notify();
    }

    /// One process and END IT. The card is the same red (amber for a car) in every theme, as the alarm is.
    fn row(&self, r: Row, k: Hsla, cx: &mut Context<Self>) -> Div {
        let id = key(r.pid, r.started);
        let (ending, sure) = (self.ending.contains(&id), self.sure.as_deref() == Some(&id));
        let label = t(if ending { "cloud.danger.ending" } else if sure { "cloud.danger.sure" } else { "cloud.danger.endIt" });
        let end = div()
            .id(SharedString::from(format!("end-{id}")))
            .flex_none()
            .h(px(26.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .rounded(px(5.0))
            .font_weight(FontWeight::BOLD)
            .aria_label(format!("{label}: {}", r.name))
            .child(label);
        let end = if ending {
            end.bg(k.opacity(0.5)).text_color(hex(0x1a0000))
        } else {
            let (pid, started, name) = (r.pid, r.started, r.name.clone());
            let end = end.tab_index(0).cursor_pointer().on_click(cx.listener(move |a, ev: &ClickEvent, _, cx| a.end(pid, started, name.clone(), r.left, ev.position(), cx)));
            if sure { end.bg(white()).text_color(hex(if r.left { 0xa04800 } else { 0xb00000 })) } else { end.bg(k).text_color(hex(0x1a0000)).hover(|s| s.opacity(0.88)) }
        };
        div()
            .py(px(8.0))
            .border_t_1()
            .border_color(k.opacity(0.25))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(one_line(r.name).flex_1().text_size(px(15.0)).text_color(white()).font_weight(FontWeight::BOLD))
                    .children(r.cpu.map(|v| div().text_size(px(16.0)).text_color(k).font_weight(FontWeight::BOLD).child(format!("{}%", v.round() as i64))))
                    .child(end),
            )
            .child(one_line(r.line).id(SharedString::from(format!("line-{id}"))).mt(px(4.0)).text_size(px(11.0)).text_color(hex(0xc9a5a5)).tooltip(tip(r.full)))
    }

    fn card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = now_ms();
        let line = |pid: i32, since: f64, what: &str| format!("{} · {what}", tp("cloud.danger.line", &[("pid", &pid.to_string()), ("dur", &dur(now - since))]));
        let left = matches!(self.card.as_ref()?, Card::Left(_));
        let k = hex(if left { 0xffa040 } else { 0xff2e2e });
        let (title, sub, rows) = match self.card.as_ref()? {
            Card::Runaways => {
                let rows = self.items.iter().map(|r| self.row(Row { name: r.name.clone(), pid: r.pid, started: r.started, line: line(r.pid, r.since, &r.cmd), full: r.cmd.clone(), cpu: Some(r.cpu), left }, k, cx)).collect::<Vec<_>>();
                (t("cloud.danger.title"), tp("cloud.danger.sub", &[("count", &self.items.len().to_string())]), rows)
            }
            Card::Left(l) => {
                let row = Row { name: l.args.join(" "), pid: l.pid, started: l.started, line: line(l.pid, l.started, &l.cwd), full: l.cwd.clone(), cpu: None, left };
                (t("cloud.danger.leftTitle"), t("cloud.danger.leftSub"), vec![self.row(row, k, cx)])
            }
        };
        let shown = self.card_since.map_or(1.0, |s| part(s, 0.0, 150.0));
        // The blow makes the card jump.
        let (mut dx, mut dy) = (0.0, 0.0);
        if let Some((_, at)) = self.hit.filter(|_| !cx.reduce_motion()) {
            let x = part(at, 0.0, 350.0);
            const JOLT: [(f32, f32, f32); 6] = [(0.0, 0.0, 0.0), (0.2, -7.0, 3.0), (0.4, 6.0, -3.0), (0.6, -4.0, 2.0), (0.8, 2.0, -1.0), (1.0, 0.0, 0.0)];
            for w in JOLT.windows(2).filter(|w| x >= w[0].0 && x <= w[1].0) {
                let f = (x - w[0].0) / 0.2;
                (dx, dy) = (mix(w[0].1, w[1].1, f), mix(w[0].2, w[1].2, f));
            }
        }
        Some(
            div()
                .id("danger")
                .role(Role::Dialog)
                .aria_label(title.clone())
                .occlude()
                .absolute()
                .top(px(84.0 + dy))
                .right(px(24.0 - dx))
                .w(px(420.0))
                .max_w(relative(0.9))
                .px(px(16.0))
                .pt(px(14.0))
                .pb(px(10.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(k)
                .bg(hex(if left { 0x180e04 } else { 0x180606 }).opacity(0.94))
                .shadow(vec![
                    BoxShadow { color: black().opacity(0.6), offset: point(px(0.0), px(16.0)), blur_radius: px(50.0), spread_radius: px(0.0), inset: false },
                    BoxShadow { color: k.opacity(0.3), offset: point(px(0.0), px(0.0)), blur_radius: px(28.0), spread_radius: px(0.0), inset: false },
                ])
                .text_size(px(12.0))
                .text_color(hex(0xf5e0e0))
                .opacity(shown)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(div().flex_1().text_size(px(14.0)).text_color(hex(if left { 0xffa040 } else { 0xff4d4d })).font_weight(FontWeight::BOLD).child(format!("⚠ {title}")))
                        .child(div().id("danger-x").tab_index(0).cursor_pointer().px(px(6.0)).text_color(hex(0xc9a5a5)).hover(|d| d.text_color(white())).aria_label(t("common.close")).tooltip(tip(t("cloud.danger.closeTip"))).on_click(cx.listener(|a, _, _, cx| a.close(cx))).child("✕")),
                )
                .child(div().mt(px(6.0)).mb(px(8.0)).text_size(px(11.0)).text_color(hex(0xc9a5a5)).child(sub))
                .children(rows)
                .child(div().id("danger-more").tab_index(0).mt(px(4.0)).py(px(4.0)).cursor_pointer().text_size(px(11.0)).text_color(hex(0xc9a5a5)).hover(|d| d.text_color(white())).on_click(cx.listener(|a, _, window, cx| {
                    a.close(cx);
                    crate::open_cleanup(window, cx);
                })).child(t("cloud.danger.more")))
                .into_any_element(),
        )
    }

    fn strip(&self, s: StripView, cx: &mut Context<Self>) -> AnyElement {
        let k = if s.out { c("red") } else { c("amber") };
        let title = tm(if s.out { "cleanup.strip.out" } else { "cleanup.strip.low" }, &[]);
        let gone = self.leaving.map_or(0.0, |(_, at)| part(at, 0.0, 160.0));
        let came = self.strip_since.map_or(1.0, |at| part(at, 0.0, 420.0));
        let drop = if cx.reduce_motion() { 0.0 } else { -0.64 * (1.0 - bezier(0.34, 1.4, 0.64, 1.0, came)) };
        let spoken = tm(if s.out { "cleanup.strip.sayOut" } else { "cleanup.strip.sayLow" }, &[("size", &fmt(s.reclaim, false))]);
        let words = if s.swap >= GIB { Words::default().sized("cleanup.strip.swap", &[], &fmt(s.swap, false), k).add(" ") } else { Words::default() };
        div()
            .id("strip")
            .font_family(sans())
            .role(Role::Status)
            .aria_label(spoken)
            .occlude()
            .mt(em(drop))
            .opacity(out(came).min(1.0 - gone))
            .flex()
            .items_center()
            .gap(em(0.8))
            .max_w(relative(0.94))
            .p(em(0.48))
            .rounded(em(1.92))
            .border_1()
            .border_color(k.opacity(0.42))
            .bg(ca("panel", 0.94))
            .shadow(vec![
                BoxShadow { color: black().opacity(0.45), offset: point(px(0.0), px(12.0)), blur_radius: px(32.0), spread_radius: px(0.0), inset: false },
                BoxShadow { color: k.opacity(0.14), offset: point(px(0.0), px(0.0)), blur_radius: px(24.0), spread_radius: px(0.0), inset: false },
            ])
            .child(
                div()
                    .id("strip-x")
                    .tab_index(0)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(em(2.24))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(white().opacity(0.06))
                    .text_size(em(0.9))
                    .text_color(c("txt3"))
                    .hover(|d| d.bg(white().opacity(0.12)).text_color(c("hi")))
                    .tooltip(tip(t("cleanup.strip.hideTip")))
                    .aria_label(t("cleanup.strip.hide"))
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.strip_is(None, cx);
                        cx.emit(StripDismissed);
                    }))
                    .child("✕"),
            )
            .child(div().flex().flex_none().items_center().justify_center().size(em(2.72)).rounded_full().bg(k.opacity(0.18)).border_1().border_color(k.opacity(0.55)).child(icon(crate::icons::CHIP, 1.44, k)))
            .child(
                div()
                    .min_w_0()
                    .pr(em(0.3))
                    .child(div().text_size(em(1.12)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_size(em(1.04)).text_color(c("txt2")).child(words.sized("cleanup.strip.hold", &[], &fmt(s.reclaim, false), k).el_runs(sans(), FontWeight::NORMAL, c("txt2")))),
            )
            .child(
                div()
                    .id("strip-go")
                    .tab_index(0)
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(em(2.88))
                    .px(em(1.44))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(linear_gradient(180.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0)))
                    .hover(|s| s.bg(c("accent-soft")))
                    .text_size(em(1.04))
                    .text_color(c("ink"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .aria_label(t("cleanup.cleanUp"))
                    .on_click(cx.listener(|_, _, window, cx| crate::open_cleanup(window, cx)))
                    .child(t("cleanup.cleanUp")),
            )
            .into_any_element()
    }
}

struct Row {
    name: String,
    pid: i32,
    started: f64,
    line: String,
    full: String,
    cpu: Option<f64>,
    left: bool,
}

/// Sparks flying off the button and a ring opening round it.
fn burst(at: Point<Pixels>, since: Instant) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            for i in 0..28 {
                let x = bezier(0.15, 0.8, 0.3, 1.0, part(since, 0.0, 450.0 + scatter(i, 1.0) * 350.0));
                let (a, d) = (scatter(i, 2.0) * std::f32::consts::TAU, (40.0 + scatter(i, 3.0) * 100.0) * x);
                let half = px((3.0 + scatter(i, 4.0) * 5.0) * mix(1.0, 0.2, x) / 2.0);
                let mid = at + point(px(a.cos() * d), px(a.sin() * d));
                let color = hex([0xff2e2e, 0xffb057, 0xfff3e6][i % 3]).opacity(1.0 - x);
                window.paint_quad(fill(Bounds::from_corners(mid - point(half, half), mid + point(half, half)), color).corner_radii(half));
            }
            let x = out(part(since, 0.0, 420.0));
            let r = px(20.0 * mix(0.2, 3.4, x));
            window.paint_quad(outline(Bounds::from_corners(at - point(r, r), at + point(r, r)), hex(0xffb057).opacity(0.9 * (1.0 - x)), BorderStyle::Solid).corner_radii(r).border_widths(px(2.0)));
        },
    )
    .absolute()
    .size_full()
}

/// The strip's x was pressed (`Watch` has already dismissed it).
pub struct StripDismissed;

impl EventEmitter<StripDismissed> for Alarm {}

impl Render for Alarm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window = Some(window.window_handle().window_id());
        let over = |since: Option<Instant>, ms: u64| since.is_none_or(|s| s.elapsed() > Duration::from_millis(ms));
        if over(self.leaving.map(|l| l.1), 160) {
            self.leaving = None;
        }
        if over(self.hit.map(|h| h.1), 900) {
            self.hit = None;
        }
        if self.leaving.is_some() || self.hit.is_some() || !over(self.strip_since, 420) || !over(self.card_since, 150) {
            window.request_animation_frame();
        }
        let strip = self.strip.or(self.leaving.map(|l| l.0)).map(|s| self.strip(s, cx));
        let sparks = self.hit.filter(|_| !cx.reduce_motion());
        // Nothing but empty space while there is nothing to say: no hit area either.
        div()
            .absolute()
            .inset_0()
            .children(strip.map(|s| div().absolute().top(em(4.1 + 0.64 + 2.75 * 1.28)).left_0().right_0().flex().justify_center().child(s)))
            .children(self.card(cx))
            .children(sparks.map(|(at, since)| deferred(burst(at, since)).with_priority(9)))
    }
}
