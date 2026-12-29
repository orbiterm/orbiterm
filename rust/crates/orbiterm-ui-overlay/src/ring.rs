//! The Ring (shortcuts.js, shortcuts.css): five slices round the pointer, each a folder; picking one starts a terminal there,
//! right-click changes or removes it, an empty slice lets you pick a folder. It lies over the app's window as a layer.

use crate::host::host;
use crate::motion::{bezier, into, mix, out, part, slowly};
use crate::picker;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_model::slots::{self, Set, Shown, Slot};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::{c, ca, icon, layer};
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

const C: f32 = 150.0;
const R0: f32 = 46.0;
const R1: f32 = 132.0;
const GAP: f32 = 2.2;
const POP: f32 = 8.0;
const SLICES: usize = 5;
/// How long its movements take, in ms.
const OPENING: f32 = 420.0;
const SLICE: f32 = 380.0;
const CLOSING: f32 = 210.0;
const FLASH: f32 = 1300.0;
const HOT: f32 = 180.0;
/// The dots turn and the hub beats this long after the last move of the pointer; a Ring left open rests.
const LIVELY: Duration = Duration::from_secs(20);

fn mid(i: usize) -> f32 {
    -90.0 + i as f32 * 360.0 / SLICES as f32
}

pub struct Ring {
    focus: FocusHandle,
    /// Where it was asked to open, kept for the reopen after a picker.
    at: Point<Pixels>,
    /// The middle of the wheel: `at`, kept inside the window.
    center: Point<Pixels>,
    slots: Vec<Option<Shown>>,
    how: SharedString,
    hot: Option<usize>,
    picked: Option<usize>,
    flash: Option<usize>,
    opened: Instant,
    closing: Option<Instant>,
    moved: Instant,
    /// How far out each slice was when the pointer last came or went, and when.
    pops: [(f32, Instant); SLICES],
    menu: Option<(Entity<Menu>, Subscription)>,
    tick: Option<Task<()>>,
}

/// The one Ring there is.
struct Current(AnyWindowHandle, WeakEntity<Ring>);
impl Global for Current {}

/// Takes the open Ring away at once, wherever it is.
pub(crate) fn clear(window: &mut Window, cx: &mut App) {
    let Some(Current(at, ring)) = cx.try_global::<Current>() else { return };
    let (at, ring) = (*at, ring.clone());
    if ring.upgrade().is_none() {
        return;
    }
    cx.remove_global::<Current>();
    if at == window.window_handle() {
        layer::close_sheet(window, cx);
    } else {
        let _ = at.update(cx, |_, window, cx| layer::close_sheet(window, cx));
    }
}

/// Opens the Ring centred on `at` (window coordinates). The saved folders are read first, off the main thread.
pub fn open_ring(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    open_flash(at, None, window, cx);
}

pub(crate) fn open_flash(at: Point<Pixels>, flash: Option<usize>, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let slots = cx.background_spawn(async { slots::load(Set::Ring) }).await;
            let _ = cx.update(|window, cx| {
                clear(window, cx);
                // Over a sheet (the picker, a question) it would be a second one to answer.
                if layer::has_sheet(window, cx) {
                    return;
                }
                // Found it: the tip about it is only for someone who never did.
                if !prefs::bool("tipUsedWheel", false) {
                    prefs::set("tipUsedWheel", true);
                }
                let how = host(cx).ring_hint();
                let size = window.viewport_size();
                let center = point(at.x.clamp(px(160.0), (size.width - px(160.0)).max(px(160.0))), at.y.clamp(px(160.0), (size.height - px(190.0)).max(px(160.0))));
                let now = Instant::now();
                let ring = cx.new(|cx| Ring {
                    focus: cx.focus_handle(),
                    at,
                    center,
                    slots,
                    how: how.into(),
                    hot: None,
                    picked: None,
                    flash,
                    opened: now,
                    closing: None,
                    moved: now,
                    pops: [(0.0, now); SLICES],
                    menu: None,
                    tick: None,
                });
                cx.set_global(Current(window.window_handle(), ring.downgrade()));
                layer::sheet_bare(ring, window, cx);
            });
        })
        .detach();
}

impl Focusable for Ring {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The slice under a point, and whether it is the hub or outside the wheel.
enum Hit {
    Slice(usize),
    Hub,
    Gap,
    Outside,
}

impl Ring {
    fn hit(&self, p: Point<Pixels>) -> Hit {
        let (dx, dy) = (f32::from(p.x - self.center.x), f32::from(p.y - self.center.y));
        let r = dx.hypot(dy);
        if r < R0 {
            return Hit::Hub;
        }
        if r > R1 + 12.0 {
            return Hit::Outside;
        }
        if r > R1 {
            return Hit::Gap;
        }
        let rel = (dy.atan2(dx).to_degrees() + 90.0 + 36.0).rem_euclid(360.0);
        Hit::Slice(((rel / 72.0) as usize).min(SLICES - 1))
    }

    /// It turns away, then the sheet goes and `then` runs (a terminal or the picker takes the keyboard after it).
    fn leave(&mut self, ms: f32, then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing.is_some() {
            return;
        }
        self.closing = Some(Instant::now());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms as u64)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                layer::close_sheet(window, cx);
                then(this, window, cx);
            });
        })
        .detach();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(CLOSING, |_, _, _| {}, window, cx);
    }

    fn pick(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.picked.is_some() || self.closing.is_some() {
            return;
        }
        self.picked = Some(i);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(140)).await;
            let _ = this.update_in(cx, |this, window, cx| this.leave(CLOSING / 2.0, move |this, window, cx| this.act(i, window, cx), window, cx));
        })
        .detach();
    }

    fn act(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.slots.get(i).cloned().flatten() {
            Some(s) if !s.missing => host(cx).new_terminal(&s.dir, None, false, window, cx),
            s => self.choose(i, s.map(|s| s.dir), window, cx),
        }
    }

    fn set_hot(&mut self, hot: Option<usize>, cx: &mut Context<Self>) {
        self.moved = Instant::now();
        if hot != self.hot {
            for i in [self.hot, hot].into_iter().flatten() {
                self.pops[i] = (self.pop(i), Instant::now());
            }
            self.hot = hot;
        }
        cx.notify();
    }

    /// How far slice `i` is out of the wheel now.
    fn pop(&self, i: usize) -> f32 {
        let (from, since) = self.pops[i];
        mix(from, if self.hot == Some(i) { POP } else { 0.0 }, bezier(0.2, 0.9, 0.3, 1.3, part(since, 0.0, HOT)))
    }

    /// The picker takes the Ring's place to fill slice `i`; the Ring comes back after it.
    fn choose(&self, i: usize, start: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.at;
        picker::open_choose(
            tp("shortcutsUi.for", &[("n", &(i + 1).to_string())]),
            start.unwrap_or_else(|| "~/Documents/Repos".into()),
            move |dir, window, cx| {
                save(i, Some(Slot::new(&dir)), at, window, cx);
            },
            move |window, cx| open_flash(at, None, window, cx),
            window,
            cx,
        );
    }

    fn menu(&mut self, i: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.slots.get(i).cloned().flatten() else { return };
        let this = cx.weak_entity();
        let go = |f: fn(&mut Ring, usize, &mut Window, &mut Context<Ring>)| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |r, cx| f(r, i, window, cx));
            }
        };
        let mut items = vec![Item::off(format!("{}{}", s.display, if s.missing { t("shortcutsUi.menu.missing") } else { String::new() }).into())];
        if s.git && !s.missing && host(cx).worktrees() {
            items.push(Item::new(t("shortcutsUi.menu.worktree"), go(|r, i, window, cx| {
                let dir = r.slots[i].as_ref().map(|s| s.dir.clone()).unwrap_or_default();
                layer::close_sheet(window, cx);
                host(cx).new_worktree(&dir, None, window, cx);
            })));
        }
        items.push(Item::new(t("shortcutsUi.menu.change"), go(|r, i, window, cx| {
            let dir = r.slots[i].as_ref().map(|s| s.dir.clone());
            layer::close_sheet(window, cx);
            r.choose(i, dir, window, cx);
        })));
        items.push(Item::danger(tp("shortcutsUi.menu.remove", &[("n", &(i + 1).to_string())]), go(|r, i, window, cx| save(i, None, r.at, window, cx))));
        let menu = Menu::open(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }
}

/// Saves slice `i` and brings the Ring back with it lit; a refusal is told and the Ring comes back as it was.
fn save(i: usize, slot: Option<Slot>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let name = slot.as_ref().map(|s| s.name.clone());
    window
        .spawn(cx, async move |cx| {
            let done = cx.background_spawn(async move { slots::save(Set::Ring, i, slot) }).await;
            let _ = cx.update(|window, cx| match done {
                Ok(_) => {
                    if let Some(name) = &name {
                        layer::toast(tp("shortcutsUi.saved", &[("n", &(i + 1).to_string()), ("name", name)]), cx);
                    }
                    open_flash(at, name.map(|_| i), window, cx);
                }
                Err(e) => {
                    tracing::warn!("shortcuts.json: {e:#}");
                    layer::toast_error(tp("shortcutsUi.saveFailed", &[("error", &t("common.error.generic"))]), cx);
                    open_flash(at, None, window, cx);
                }
            });
        })
        .detach();
}

/// The wheel as it stands in this frame: its middle, how large and how far turned.
#[derive(Clone, Copy)]
struct Wheel {
    center: Point<Pixels>,
    scale: f32,
    turn: f32,
}

impl Wheel {
    /// A point at `r` from the middle in direction `deg`.
    fn at(&self, r: f32, deg: f32) -> Point<Pixels> {
        let a = (deg + self.turn).to_radians();
        self.center + point(px(r * self.scale * a.cos()), px(r * self.scale * a.sin()))
    }
}

/// How a slice stands beside its place: moved, and shrunk round its own middle.
#[derive(Clone, Copy)]
struct Away {
    by: Point<Pixels>,
    round: Point<Pixels>,
    scale: f32,
}

impl Away {
    fn of(&self, p: Point<Pixels>) -> Point<Pixels> {
        self.round + (p - self.round) * self.scale + self.by
    }
}

struct Piece {
    a0: f32,
    a1: f32,
    away: Away,
    fill: Hsla,
    stroke: Hsla,
    dashed: bool,
    /// An empty slice's plus: its middle, how far its ring is turned, how much it shows.
    plus: Option<(Point<Pixels>, f32, f32, bool)>,
}

fn circle(b: &mut PathBuilder, at: Point<Pixels>, r: f32, from: f32) {
    let end = |a: f32| at + point(px(r * a.cos()), px(r * a.sin()));
    b.move_to(end(from));
    b.arc_to(point(px(r), px(r)), px(0.0), false, true, end(from + TAU / 2.0));
    b.arc_to(point(px(r), px(r)), px(0.0), false, true, end(from + TAU));
}

fn stroke(window: &mut Window, width: f32, dashes: Option<[f32; 2]>, color: Hsla, draw: impl FnOnce(&mut PathBuilder)) {
    let mut b = PathBuilder::stroke(px(width));
    if let Some([on, off]) = dashes {
        b = b.dash_array(&[px(on), px(off)]);
    }
    draw(&mut b);
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

fn filled(window: &mut Window, color: Hsla, draw: impl FnOnce(&mut PathBuilder)) {
    let mut b = PathBuilder::fill();
    draw(&mut b);
    b.close();
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

/// The dimmed window: lighter round the pointer, darker from 360 px on.
fn veil(window: &mut Window, bounds: Bounds<Pixels>, center: Point<Pixels>, alpha: f32) {
    const STEPS: usize = 8;
    window.paint_quad(fill(bounds, black().opacity(0.38 * alpha)));
    let far = bounds.size.width + bounds.size.height;
    for i in 1..=STEPS {
        let r = px(360.0 * i as f32 / STEPS as f32);
        let all = r + far;
        window.paint_quad(outline(Bounds::from_corners(center - point(all, all), center + point(all, all)), black().opacity(0.04 * alpha), BorderStyle::Solid).corner_radii(all).border_widths(far));
    }
}

impl Render for Ring {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let calm = cx.reduce_motion();
        let since = self.opened.elapsed().as_secs_f32() * 1000.0;
        let gone = self.closing.map_or(0.0, |c| into(part(c, 0.0, CLOSING)));
        let came = if calm { 1.0 } else { bezier(0.18, 0.9, 0.25, 1.15, part(self.opened, 0.0, OPENING)) };
        let shown = came.min(1.0) * (1.0 - gone);
        let away = if calm { 0.0 } else { gone };
        let wheel = Wheel { center: self.center, scale: mix(0.35, 1.0, came) * mix(1.0, 0.6, away), turn: mix(-40.0, 0.0, came) + 25.0 * away };
        let lively = !calm && self.closing.is_none() && window.is_window_active() && self.moved.elapsed() < LIVELY;
        let quick = since < OPENING + SLICE || self.closing.is_some() || (self.flash.is_some() && since < 350.0 + FLASH) || self.pops.iter().any(|p| part(p.1, 0.0, HOT) < 1.0);
        if quick {
            window.request_animation_frame();
        } else if lively {
            self.tick = Some(slowly(cx));
        }
        let turned = |seconds: f32| if calm { 0.0 } else { (since / 1000.0 / seconds).fract() * TAU };
        let center = self.center;
        let step = 360.0 / SLICES as f32;
        let any = self.slots.iter().any(Option::is_some);

        let mut pieces = Vec::new();
        let mut parts: Vec<AnyElement> = Vec::new();
        for i in 0..SLICES {
            let slot = self.slots.get(i).cloned().flatten();
            let m = mid(i);
            let hot = self.hot == Some(i);
            // Each slice comes in from the hub a little after the one before.
            let x = if calm { 1.0 } else { bezier(0.2, 0.9, 0.3, 1.2, part(self.opened, 60.0 + i as f32 * 45.0, SLICE)) };
            let (cos, sin) = (m.to_radians().cos(), m.to_radians().sin());
            let reach = self.pop(i) - 30.0 * (1.0 - x);
            let away = Away { by: point(px(cos * reach), px(sin * reach)), round: wheel.at((R0 + R1) / 2.0, m), scale: mix(0.8, 1.0, x) };
            let alpha = x.min(1.0) * shown;
            let empty = slot.is_none();
            let (mut fill, mut line) = if empty { (ca("panel", 0.72), ca("accent", 0.45)) } else { (ca("panel", 0.94), ca("accent", 0.55)) };
            if hot {
                (fill, line) = (ca("accent", if empty { 0.16 } else { 0.24 }), c("accent-soft"));
            }
            if self.flash == Some(i) {
                let k = 1.0 - out(part(self.opened, 350.0, FLASH));
                (fill, line) = (fill.blend(ca("accent", 0.9 * k)), line.blend(c("hi").opacity(k)));
            }
            if self.picked == Some(i) {
                fill = ca("accent", 0.75);
            }
            let icon_at = away.of(wheel.at((R0 + R1) / 2.0 - 4.0, m));
            let num_at = away.of(wheel.at(R1 - 11.0, m));
            let plus = empty.then(|| (icon_at - point(px(0.0), px(6.0)), if hot { turned(2.4) } else { 0.0 }, alpha, hot));
            pieces.push(Piece { a0: m - step / 2.0 + GAP, a1: m + step / 2.0 - GAP, away, fill: fill.opacity(fill.a * alpha), stroke: line.opacity(line.a * alpha), dashed: empty && !hot, plus });

            let label = |p: Point<Pixels>, dy: f32, text: String, color: Hsla, size: f32| {
                div().absolute().left(p.x - px(60.0)).top(p.y + px(dy)).w(px(120.0)).flex().justify_center().text_size(px(size)).text_color(color.opacity(color.a * alpha)).font_weight(FontWeight::SEMIBOLD).child(text)
            };
            let told = |name: &str, sub: &str| format!("{}: {name}, {}", i + 1, t(sub));
            match &slot {
                Some(sl) => {
                    let dim = if sl.missing { 0.4 } else { 1.0 };
                    let name: String = if sl.name.chars().count() > 13 { sl.name.chars().take(12).collect::<String>() + "…" } else { sl.name.clone() };
                    parts.push(
                        div()
                            .absolute()
                            .left(icon_at.x - px(14.0))
                            .top(icon_at.y - px(20.0))
                            .size(px(28.0))
                            .opacity(alpha * dim)
                            .child(icon(crate::icons::FOLDER_FILL, 0.0, ca("accent", 0.18)).size(px(28.0)))
                            .child(div().absolute().inset_0().child(icon(crate::icons::FOLDER_LINE, 0.0, c(if hot { "hi" } else { "accent" })).size(px(28.0))))
                            .child(div().absolute().inset_0().flex().items_center().justify_center().pt(px(5.0)).text_size(px(7.0)).text_color(c("accent-soft")).child(">_"))
                            .into_any_element(),
                    );
                    let sub = if sl.missing { "shortcutsUi.slot.missing" } else { "shortcutsUi.slot.terminal" };
                    parts.push(label(icon_at, 18.0 - 7.0, name, c("txt").opacity(dim), 10.5).id(("slice", i)).role(Role::Button).aria_label(told(&sl.name, sub)).into_any_element());
                }
                None => parts.push(label(icon_at, 18.0 - 7.0, t("shortcutsUi.add"), c(if hot { "hi" } else { "dim" }), 10.5).id(("slice", i)).role(Role::Button).aria_label(told(&t("shortcutsUi.add"), "shortcutsUi.slot.choose")).into_any_element()),
            }
            parts.push(label(num_at, -4.0, (i + 1).to_string(), c("dim"), 8.5).into_any_element());
        }

        // The hub says what is under the pointer.
        let (title, sub) = match self.hot.map(|i| (i, self.slots.get(i).and_then(Option::as_ref))) {
            Some((_, Some(sl))) => (sl.name.chars().take(12).collect::<String>(), t(if sl.missing { "shortcutsUi.slot.missing" } else { "shortcutsUi.slot.terminal" })),
            Some((i, None)) => (tp("shortcutsUi.slot", &[("n", &(i + 1).to_string())]), t("shortcutsUi.slot.choose")),
            None => (t("shortcutsUi.hub.title"), t(if any { "shortcutsUi.hub.pick" } else { "shortcutsUi.hub.addAll" })),
        };
        // The circle is 82 wide: a longer line is set smaller to stay clear of its edge.
        let small = (100.0 / sub.chars().count().max(1) as f32).clamp(6.5, 8.5);
        let hub = |dy: f32, text: String, color: Hsla, size: f32, bold: bool| {
            div().absolute().left(center.x - px(45.0)).top(center.y + px(dy)).w(px(90.0)).flex().justify_center().whitespace_nowrap().text_size(px(size)).text_color(color.opacity(shown)).when(bold, |d| d.font_weight(FontWeight::BOLD)).child(text)
        };
        let hint = tp("shortcutsUi.hint", &[("how", &self.how)]);
        let dimmed = out(part(self.opened, 0.0, 250.0)) * (1.0 - gone);
        let (dots, beat) = (turned(12.0), if calm { None } else { Some(out((since / 1800.0).fract())) });

        let drawing = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                veil(window, bounds, center, dimmed);
                let s = wheel.scale;
                let r = px(R1 * s);
                let around = Bounds::from_corners(center - point(r, r), center + point(r, r));
                let glow = |color: Hsla, dy: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), px(dy)), blur_radius: px(blur), spread_radius: px(0.0), inset: false };
                // `filter: drop-shadow` of 40 and 22 px: its blur is twice as wide as a box-shadow's.
                window.paint_drop_shadows(around, Corners::all(r), &[glow(black().opacity(0.6 * shown), 18.0, 80.0), glow(ca("accent", 0.35 * shown), 0.0, 44.0)]);
                // The dotted ring round the wheel.
                stroke(window, 1.0, Some([3.0 * s, 7.0 * s]), ca("accent", 0.25 * shown), |b| circle(b, center, (R1 + 12.0) * s, dots));
                for p in &pieces {
                    let edge = |b: &mut PathBuilder| {
                        let on = |r: f32, deg: f32| p.away.of(wheel.at(r, deg));
                        let arc = |r: f32| point(px(r * s * p.away.scale), px(r * s * p.away.scale));
                        b.move_to(on(R1, p.a0));
                        b.arc_to(arc(R1), px(0.0), false, true, on(R1, p.a1));
                        b.line_to(on(R0, p.a1));
                        b.arc_to(arc(R0), px(0.0), false, false, on(R0, p.a0));
                        b.close();
                    };
                    filled(window, p.fill, edge);
                    stroke(window, 1.2, p.dashed.then_some([5.0, 4.0]), p.stroke, edge);
                    if let Some((at, turn, alpha, hot)) = p.plus {
                        filled(window, ca("accent", 0.08 * alpha), |b| circle(b, at, 11.0, 0.0));
                        stroke(window, 1.2, Some([3.0, 3.0]), if hot { c("accent-soft").opacity(alpha) } else { ca("accent", 0.6 * alpha) }, |b| circle(b, at, 11.0, turn));
                        stroke(window, 2.0, None, ca("accent", alpha), |b| {
                            b.move_to(at - point(px(5.0), px(0.0)));
                            b.line_to(at + point(px(5.0), px(0.0)));
                            b.move_to(at - point(px(0.0), px(5.0)));
                            b.line_to(at + point(px(0.0), px(5.0)));
                        });
                    }
                }
                let r = (R0 - 6.0) * s;
                if let Some(x) = beat {
                    stroke(window, 1.0, None, ca("accent", 0.6 * 0.9 * (1.0 - x) * shown), |b| circle(b, center, r * mix(1.0, 1.9, x), 0.0));
                }
                filled(window, ca("bg", 0.96 * shown), |b| circle(b, center, r, 0.0));
                stroke(window, 1.5, None, ca("accent", shown), |b| circle(b, center, r, 0.0));
            },
        )
        .absolute()
        .size_full();

        div()
            .id("ring")
            .role(Role::Dialog)
            .aria_label(t("shortcutsUi.hub.title"))
            .absolute()
            .inset_0()
            .size_full()
            .track_focus(&self.focus)
            .key_context("Ring")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = ev.keystroke.key.as_str();
                if k == "escape" {
                    this.close(window, cx);
                } else if let Some(n) = k.parse::<usize>().ok().filter(|n| (1..=SLICES).contains(n) && !ev.keystroke.modifiers.modified()) {
                    this.pick(n - 1, window, cx);
                } else {
                    return;
                }
                cx.stop_propagation();
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                let hot = match this.hit(ev.position) {
                    Hit::Slice(i) => Some(i),
                    _ => None,
                };
                // While it rests, a move sets it turning again.
                if this.menu.is_none() && this.closing.is_none() && (hot != this.hot || this.moved.elapsed() > LIVELY / 2) {
                    this.set_hot(hot, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                if this.menu.is_some() {
                    return;
                }
                match this.hit(ev.position) {
                    Hit::Slice(i) => this.pick(i, window, cx),
                    Hit::Hub | Hit::Outside => this.close(window, cx),
                    Hit::Gap => {}
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                if let Hit::Slice(i) = this.hit(ev.position)
                    && this.closing.is_none()
                {
                    this.menu(i, ev.position, window, cx);
                }
            }))
            .child(drawing)
            .children(parts)
            .child(hub(-18.0, "O R B I T E R M".into(), c("accent"), 6.5, false))
            .child(hub(-6.0, title, c("hi"), 11.0, true))
            .child(hub(8.5, sub, c("accent-soft"), small, true))
            .child(
                div()
                    .absolute()
                    .left(center.x - px(250.0))
                    .top(center.y + px(C + 8.0))
                    .w(px(500.0))
                    .flex()
                    .justify_center()
                    .opacity(shown)
                    .child(div().px(px(10.0)).py(px(3.0)).rounded(px(10.0)).border_1().border_color(ca("accent", 0.35)).bg(ca("bg", 0.9)).text_color(c("txt3")).text_size(px(9.5)).whitespace_nowrap().child(hint)),
            )
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}
