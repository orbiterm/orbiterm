//! Looping motion that main's pages never switch off (marquee, shimmer, beacon, blink): `with_animation` stands still with
//! reduced motion, this does not. It asks for the next frame only while it is built. The Mac stops a window's frames while it is
//! hidden, minimised or covered; on Windows a covered window (or one on another virtual desktop) is asked about once a second
//! instead, and the loop starts again when it shows. `sweep` is moved by the window, without anything drawn again.

use super::{ca, front, shape};
use gpui::prelude::*;
use gpui::*;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The clock of all loops. Started with the app, it goes with the one GPUI moves its sprites by.
pub(super) fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Where a loop of this length stands now, 0 to 1. All loops share one clock, so the same one stays in step across rebuilds.
pub fn phase(period: Duration) -> f32 {
    (start().elapsed().as_secs_f32() / period.as_secs_f32()).fract()
}

/// An element built from the loop's phase, redrawn every frame.
#[derive(IntoElement)]
pub struct Looping<F: FnOnce(f32) -> AnyElement + 'static> {
    period: Duration,
    build: F,
}

pub fn looping<F: FnOnce(f32) -> AnyElement + 'static>(period: Duration, build: F) -> Looping<F> {
    Looping { period, build }
}

impl<F: FnOnce(f32) -> AnyElement + 'static> RenderOnce for Looping<F> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if window.is_covered() {
            look_again(window.current_view(), cx);
        } else {
            window.request_animation_frame();
        }
        (self.build)(phase(self.period))
    }
}

/// An element built with how strong a css `blink <period> steps(2)` shows it now, `from` being its own strength. Drawn anew only when
/// that changes, four times a turn.
#[derive(IntoElement)]
pub struct Blinking<F: FnOnce(f32) -> AnyElement + 'static> {
    period: Duration,
    from: f32,
    build: F,
}

pub fn blinking<F: FnOnce(f32) -> AnyElement + 'static>(period: Duration, from: f32, build: F) -> Blinking<F> {
    Blinking { period, from, build }
}

impl<F: FnOnce(f32) -> AnyElement + 'static> RenderOnce for Blinking<F> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let at = phase(self.period);
        let step = ((at * 4.0) as usize).min(3);
        if window.is_covered() {
            look_again(window.current_view(), cx);
        } else {
            let left = self.period.mul_f32(((step + 1) as f32 / 4.0 - at).max(0.0));
            draw_in(left + Duration::from_millis(1), self.period, window.current_view(), cx);
        }
        (self.build)(blink(step, self.from))
    }
}

/// The strength in quarter `step` of a blink from `from` to 0.25 and back.
pub fn blink(step: usize, from: f32) -> f32 {
    [from, (from + 0.25) / 2.0, 0.25, (from + 0.25) / 2.0][step % 4]
}

/// css's `transition: … <ms>ms` (its curve `ease`) for the colours, strength and shadows an element's states change:
/// `.transition(motion::ms(120))`. Where main's says more: `.only(&[Fading::Border])`, `.calm()` (at once with reduced motion).
pub fn ms(ms: u64) -> StyleTransition {
    StyleTransition::new(Duration::from_millis(ms), super::ease::ease)
}

/// The same with `ease-out`.
pub fn ms_out(ms: u64) -> StyleTransition {
    StyleTransition::new(Duration::from_millis(ms), super::ease::ease_out)
}

/// An element built from a number on its way to `target`, as css `transition: … <period> ease` brings it there. The first time it
/// stands at it.
#[derive(IntoElement)]
pub struct Toward<F: FnOnce(f32) -> AnyElement + 'static> {
    id: ElementId,
    target: f32,
    period: Duration,
    curve: fn(f32) -> f32,
    calm: bool,
    build: F,
}

pub fn toward<F: FnOnce(f32) -> AnyElement + 'static>(id: impl Into<ElementId>, target: f32, period: Duration, build: F) -> Toward<F> {
    Toward { id: id.into(), target, period, curve: super::ease::ease, calm: false, build }
}

impl<F: FnOnce(f32) -> AnyElement + 'static> Toward<F> {
    pub fn curve(mut self, curve: fn(f32) -> f32) -> Self {
        self.curve = curve;
        self
    }

    /// At once with reduced motion.
    pub fn calm(mut self) -> Self {
        self.calm = true;
        self
    }
}

struct Way {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl<F: FnOnce(f32) -> AnyElement + 'static> RenderOnce for Toward<F> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (target, period, curve) = (self.target, self.period.as_secs_f32(), self.curve);
        let at_once = self.calm && cx.reduce_motion();
        let way = window.use_keyed_state(self.id, cx, |_, _| Way { from: target, to: target, since: None });
        let (value, moves) = way.update(cx, |way, _| {
            if at_once {
                *way = Way { from: target, to: target, since: None };
            }
            let done = way.since.map_or(1.0, |at| (at.elapsed().as_secs_f32() / period).min(1.0));
            let now = way.from + (way.to - way.from) * curve(done);
            if way.to != target {
                *way = Way { from: now, to: target, since: Some(Instant::now()) };
                return (now, true);
            }
            (now, done < 1.0)
        });
        if moves {
            window.request_animation_frame();
        }
        (self.build)(value)
    }
}

/// An element built from a number that rolls to its new value in 0.8 s, and from how much of the flash of its change is left (0.6 s
/// from 1 to 0). The first time it stands at its value.
#[derive(IntoElement)]
pub struct Rolling<F: FnOnce(f64, f32) -> AnyElement + 'static> {
    id: ElementId,
    value: f64,
    build: F,
}

pub fn rolling<F: FnOnce(f64, f32) -> AnyElement + 'static>(id: impl Into<ElementId>, value: f64, build: F) -> Rolling<F> {
    Rolling { id: id.into(), value, build }
}

struct Roll {
    from: f64,
    to: f64,
    since: Option<Instant>,
}

impl<F: FnOnce(f64, f32) -> AnyElement + 'static> RenderOnce for Rolling<F> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let value = self.value;
        let roll = window.use_keyed_state(self.id, cx, |_, _| Roll { from: value, to: value, since: None });
        let (shown, flash) = roll.update(cx, |roll, _| {
            let seconds = roll.since.map_or(f32::MAX, |at| at.elapsed().as_secs_f32());
            let shown = if seconds >= 0.8 { roll.to } else { roll.from + (roll.to - roll.from) * f64::from(1.0 - (1.0 - seconds / 0.8).powi(3)) };
            if roll.to != value {
                *roll = Roll { from: shown, to: value, since: Some(Instant::now()) };
                return (shown, 1.0);
            }
            (shown, 1.0 - super::ease::ease_out(seconds / 0.6))
        });
        if flash > 0.0 || shown != value {
            window.request_animation_frame();
        }
        (self.build)(shown, flash)
    }
}

/// Draws the view once more in a second, to see whether its window shows again.
fn look_again(view: EntityId, cx: &mut App) {
    draw_in(Duration::from_secs(1), Duration::ZERO, view, cx);
}

/// Draws the view once more after `wait`. One timer at a time for each view and `loop_`.
fn draw_in(wait: Duration, loop_: Duration, view: EntityId, cx: &mut App) {
    static WAITING: Mutex<Option<HashSet<(EntityId, Duration)>>> = Mutex::new(None);
    if !WAITING.lock().map_or(false, |mut w| w.get_or_insert_with(HashSet::new).insert((view, loop_))) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        if let Ok(mut w) = WAITING.lock() {
            w.get_or_insert_with(HashSet::new).remove(&(view, loop_));
        }
        cx.update(|cx| cx.notify(view));
    })
    .detach();
}

/// The light twice, with as much as the header's width between them: the one goes out at the right as the next comes in.
const LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 40"><defs><linearGradient id="l"><stop offset="0" stop-opacity="0"/><stop offset=".5"/><stop offset="1" stop-opacity="0"/></linearGradient></defs><rect width="100" height="40" fill="url(#l)"/><rect x="200" width="100" height="40" fill="url(#l)"/></svg>"##;

/// The light that crosses a panel's header every 7 s, over all that stands in it (`.panel > header::after`); the header must be
/// `relative`. It stands still while another app is in front or a window lies over it.
pub fn sweep() -> Sweep {
    Sweep
}

#[derive(IntoElement)]
pub struct Sweep;

impl RenderOnce for Sweep {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const PERIOD: Duration = Duration::from_secs(7);
        if !shape::current().sweep {
            return Empty.into_any_element();
        }
        // It is drawn 300 x 40 and stretched to three headers' width and one's height, about its middle.
        let pose = |w: f32, h: f32, at: f32| Transformation::scale(size(w / 100.0, h / 40.0)).with_translation(point(px((2.0 * at - 0.5) * w - 150.0), px(h / 2.0 - 20.0)));
        let rest = front::rest(PERIOD, window, cx);
        light(LIGHT, size(300.0, 40.0), ca("accent-soft", 0.18), move |b, light| {
            let (w, h) = (f32::from(b.width), f32::from(b.height));
            match rest {
                None => light.with_timed_transformation(TimedTransformation::new(PERIOD).from(pose(w, h, 0.0)).to(pose(w, h, 1.0)).with_max_fps(30.0).always()),
                Some(at) => light.with_transformation(pose(w, h, at)),
            }
        })
        .into_any_element()
    }
}

/// A light of `color`, `part` as wide as its box, that crosses it from left to right again and again (`shimmer`).
pub fn crossing(color: Hsla, part: f32, period: Duration) -> impl IntoElement {
    band(color, part, (-part / 2.0, 1.0 + part / 2.0), period, Easing::Linear)
}

/// The light that runs through the grey shape of something on its way: css's gradient, moved. Its sizes are widths of the shape.
#[derive(Clone, Copy)]
pub struct Shine {
    pub color: Hsla,
    /// How wide it is, and how far from the next one.
    pub part: f32,
    pub apart: f32,
    /// Where the middle of one is at the start and at the end of each `period`.
    pub way: (f32, f32),
    pub period: Duration,
    pub easing: Easing,
}

impl Shine {
    /// `shape` with the light in it; it stands still under reduced motion.
    pub fn through(self, shape: Div, cx: &App) -> Div {
        let way = if cx.reduce_motion() { (self.apart / 2.0, self.apart / 2.0) } else { self.way };
        let lights = (-2..=2).map(|n| (way.0 + n as f32 * self.apart, way.1 + n as f32 * self.apart));
        let seen = lights.filter(|(from, to)| *to > -self.part / 2.0 && *from < 1.0 + self.part / 2.0);
        shape.relative().overflow_hidden().children(seen.map(|way| band(self.color, self.part, way, self.period, self.easing)))
    }
}

/// A grey shape of something on its way, as most pages have it (`.bd-skel`).
pub fn bone(cx: &App) -> Div {
    let light = Shine { color: ca("accent", 0.106), part: 1.0, apart: 2.0, way: (-1.0, 3.0), period: Duration::from_millis(1400), easing: Easing::EaseInOut };
    light.through(div().bg(ca("accent", 0.06)), cx)
}

/// One light, its middle going the `way`.
fn band(color: Hsla, part: f32, way: (f32, f32), period: Duration, easing: Easing) -> impl IntoElement {
    const BAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 10"><defs><linearGradient id="l"><stop offset="0" stop-opacity="0"/><stop offset=".5"/><stop offset="1" stop-opacity="0"/></linearGradient></defs><rect width="100" height="10" fill="url(#l)"/></svg>"##;
    light(BAR, size(100.0, 10.0), color, move |b, light| {
        let (w, h) = (f32::from(b.width), f32::from(b.height));
        let pose = |middle: f32| Transformation::scale(size(w * part / 100.0, h / 10.0)).with_translation(point(px(middle * w - 50.0), px(h / 2.0 - 5.0)));
        light.with_timed_transformation(TimedTransformation::new(period).from(pose(way.0)).to(pose(way.1)).with_easing(easing).with_max_fps(60.0).always())
    })
}

/// `picture`, an svg of this size, over the whole box and cut off at its edges; `place` puts it where it belongs in a box so large.
fn light(picture: &'static str, own: Size<f32>, color: Hsla, place: impl Fn(Size<Pixels>, Svg) -> Svg + 'static) -> impl IntoElement {
    canvas(
        move |b, window, cx| {
            let light = svg().data(picture.as_bytes()).absolute().top_0().left_0().w(px(own.width)).h(px(own.height)).text_color(color);
            let mut light = div().relative().size_full().overflow_hidden().child(place(b.size, light)).into_any_element();
            light.prepaint_as_root(b.origin, b.size.map(AvailableSpace::Definite), window, cx);
            light
        },
        |_, mut light, window, cx| light.paint(window, cx),
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// `what`, over the whole box, comes and goes once in each `period`: text with the light round it, shadows.
pub fn breathing(period: Duration, what: impl IntoElement) -> impl IntoElement {
    let mut what = what.into_any_element();
    canvas(
        move |b, window, cx| {
            what.prepaint_as_root(b.origin, b.size.map(AvailableSpace::Definite), window, cx);
            what
        },
        move |b, mut what, window, cx| {
            let breath = TimedTransformation::new(period).from(Transformation::alpha(0.0)).to(Transformation::alpha(1.0)).with_alpha_easing(Easing::EaseInOut).alternate();
            window.with_timed(breath, b.dilate(px(100.0)), |window| what.paint(window, cx));
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
