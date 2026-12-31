//! Your ORB: the capsule in the top bar and the popover under it (cloud.js `ensureOrb`, `paintOrb`, `orbPop`).
//!
//! The capsule follows the balance. The minute's pay, a change too small to read and a refresh count the number up in half a
//! second. Any other change (a refund, a grant, an attack's cost) shows signed in the number's place for 1.1 s, amber with a
//! light for a gain and red for a spend, and then the old balance counts to the new one. The popover lists what earns and
//! what costs; `GET v1/orb/me` is asked when it opens.

use crate::common::{self, sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::orbs::{self, Orb};
use orbiterm_cloud::xp;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::backdrop::{BackdropExt, MENU};
use orbiterm_ui::notice::light;
use orbiterm_ui::ease::{bezier, ease_out, frames};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::{self, pointer, spaced};
use orbiterm_ui::{c, ca, hair, pictures, tip};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const COUNT: f32 = 0.5;

/// A change: signed in the number's place for 1.1 s, its colour on the capsule for a moment more.
struct Change {
    delta: i64,
    shown: bool,
}

pub struct OrbChip {
    orb: Option<Orb>,
    open: bool,
    /// The number counts from this balance since then.
    count: Option<(i64, Instant)>,
    change: Option<Change>,
    /// Takes the change away again.
    wait: Option<Task<()>>,
    /// How many changes there were: each plays from its start.
    turn: usize,
    at: Rc<Cell<Bounds<Pixels>>>,
    chip: FocusHandle,
    pop: FocusHandle,
    _sub: Option<Subscription>,
}

impl OrbChip {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let online = Online::global(cx);
        let orb = online.as_ref().and_then(|o| o.read(cx).state.orb.clone());
        let sub = online.map(|o| {
            cx.subscribe(&o, |this: &mut Self, o, ev: &OnlineEvent, cx| match ev {
                OnlineEvent::State => {
                    let now = o.read(cx).state.orb.clone();
                    if now != this.orb {
                        this.take(now, cx);
                    }
                }
                OnlineEvent::Live(v) if v["type"] == "orb" => {
                    let delta = v["delta"].as_i64().unwrap_or(0);
                    if v["kind"] != "earn" && delta.abs() >= 100 {
                        this.show(delta, cx);
                    }
                }
                _ => {}
            })
        });
        OrbChip { orb, open: false, count: None, change: None, wait: None, turn: 0, at: Rc::default(), chip: cx.focus_handle(), pop: cx.focus_handle(), _sub: sub }
    }

    fn balance(&self) -> i64 {
        self.orb.as_ref().map_or(0, |o| units(o.balance))
    }

    /// The number as it stands now, counting or not.
    fn number(&self) -> i64 {
        let to = self.balance();
        let Some((from, since)) = self.count else { return to };
        let k = (since.elapsed().as_secs_f32() / COUNT).min(1.0);
        from + ((to - from) as f64 * f64::from(1.0 - (1.0 - k).powi(3))) as i64
    }

    fn take(&mut self, orb: Option<Orb>, cx: &mut Context<Self>) {
        let (from, had) = (self.number(), self.orb.is_some());
        self.orb = orb;
        // While a change is on show it plays to its end, and counts from where it stood.
        if !self.change.as_ref().is_some_and(|c| c.shown) && had && from != self.balance() {
            self.count = Some((from, Instant::now()));
        }
        cx.notify();
    }

    /// The signed change in the number's place for 1.1 s. The balance itself came just before it, so the number has hardly
    /// left the old one.
    fn show(&mut self, delta: i64, cx: &mut Context<Self>) {
        let from = self.number();
        orbiterm_ui::announce::announce(tp("cloud.orb.live", &[("delta", &orbs::orb_text(delta, true)), ("balance", &orbs::orb_text(self.balance(), false))]), orbiterm_ui::announce::Weight::Soon, cx);
        self.wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1100)).await;
            let _ = this.update(cx, |this, cx| {
                this.change = Some(Change { delta, shown: false });
                this.count = Some((from, Instant::now()));
                cx.notify();
            });
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let _ = this.update(cx, |this, cx| {
                this.change = None;
                cx.notify();
            });
        }));
        self.change = Some(Change { delta, shown: true });
        self.turn += 1;
        cx.notify();
    }

    fn close(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        if back {
            window.focus(&self.chip, cx);
        }
        cx.notify();
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            return self.close(true, window, cx);
        }
        self.open = true;
        window.focus(&self.pop, cx);
        // Its own reload: the balance, the prices, today's earnings.
        let ask = online::ask(cx, orbs::orb_me);
        cx.spawn(async move |_, cx| {
            if let Ok(orbs::OrbMe { orb: Some(fresh), .. }) = ask.await {
                cx.update(|cx| {
                    if let Some(online) = Online::global(cx) {
                        online.read(cx).cloud.take_orb(&fresh);
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }
}

/// The ORB, `size` CSS pixels wide.
fn coin(size: f32) -> Div {
    static PICTURE: LazyLock<Option<Arc<RenderImage>>> = LazyLock::new(|| common::picture_of(include_bytes!("../../../../mac/Resources/web/orb.png"), 96));
    div().flex_none().size(u(size)).children(PICTURE.clone().map(|p| img(p).size_full()))
}

/// The capsule's: css `filter: drop-shadow(0 0 4px rgba(255, 46, 70, 0.35))` round it, a Gaussian of 4 css pixels.
fn coin_lit(size: f32) -> Div {
    const PAD: usize = 28;
    static LIGHT: LazyLock<Option<(Arc<RenderImage>, f32)>> = LazyLock::new(|| {
        let coin = common::picture_of(include_bytes!("../../../../mac/Resources/web/orb.png"), 96)?;
        let (src, of) = (coin.as_bytes(0)?, coin.size(0));
        let (w, h) = (of.width.0 as usize, of.height.0 as usize);
        let (cw, ch) = (w + 2 * PAD, h + 2 * PAD);
        let mut a = vec![0f32; cw * ch];
        for y in 0..h {
            for x in 0..w {
                a[(y + PAD) * cw + x + PAD] = f32::from(src[(y * w + x) * 4 + 3]) / 255.0;
            }
        }
        pictures::soften(&mut a, cw, ch, 4.0 * w as f32 / 18.0);
        a.iter_mut().for_each(|a| *a *= 0.35);
        Some((pictures::stain(&a, cw, ch, (255, 46, 70))?, PAD as f32 / w as f32))
    });
    let light = LIGHT.clone().map(|(p, pad)| img(p).absolute().top(u(-pad * size)).left(u(-pad * size)).size(u((1.0 + 2.0 * pad) * size)));
    div().relative().flex_none().size(u(size)).children(light).child(coin(size).absolute().inset_0())
}

fn units(v: Option<i64>) -> i64 {
    v.unwrap_or(0)
}

fn row(k: String, v: String, sub: Option<String>) -> Div {
    let own = hand::own();
    div()
        .py(u(7.0))
        .map(|d| if own { d.relative().children(hand::parting()) } else { d.border_t_1().border_color(hair()) })
        .child(div().flex().justify_between().gap(u(12.0)).child(div().min_w_0().text_color(c("txt2")).child(k)).child(div().flex_none().text_color(c(hand::either("hi", "accent"))).font_weight(FontWeight::BOLD).font_features(common::tabular()).child(v)))
        .children(sub.map(|s| div().text_color(c("txt3")).text_size(u(12.0)).line_height(u(16.0)).child(s)))
}

/// The popover's body (cloud.js `orbPopFill`).
fn details(o: &Orb) -> Div {
    let tx = |u: i64| orbs::orb_text(u, false);
    let cap = units(o.daily_cap_min) * 60;
    let done = cap > 0 && units(o.earned_today_seconds) >= cap;
    let balance = tx(units(o.balance));
    let balance = if let Some(digits) = hand::digits(30.0) {
        digits(div().text_color(c("amber")).line_height(relative(1.0)).child(balance))
    } else {
        spaced(&balance, hand::either(0.01, 0.0)).text_color(c(hand::either("hi", "amber"))).font_weight(FontWeight::EXTRA_BOLD).font_features(common::tabular()).text_size(u(26.0)).line_height(relative(1.0))
    };
    div()
        .child(
            div()
                .flex()
                .gap(u(6.0))
                .mb(u(10.0))
                .child(coin(24.0).mt(u(1.5)))
                .child(balance)
                // Its line begins lower, so that both words stand on one line.
                .child(spaced("ORB", 0.08).mt(u(8.7)).text_color(c("txt3")).font_weight(FontWeight::BOLD)),
        )
        .child(row(t("cloud.orb.earning"), format!("{} ORB/h", tx(units(o.rate_per_hour))), Some(t(if done { "cloud.orb.limitReached" } else { "cloud.orb.onlyWork" }))))
        .children(o.earned_today.map(|e| {
            let sub = (cap > 0).then(|| tp("cloud.orb.ofCap", &[("a", &xp::dur(units(o.earned_today_seconds).min(cap))), ("b", &xp::dur(cap))]));
            row(t("cloud.orb.earnedToday"), format!("+{}", tx(e)), sub)
        }))
        .child(row(t("cloud.orb.attackPrice"), format!("{} ORB", tx(units(o.attack_price))), Some(t("cloud.orb.attackRefund"))))
        .children(o.nudge_price.filter(|p| *p > 0).map(|p| row(t("cloud.orb.nudgePrice"), format!("{} ORB", tx(p)), Some(t("cloud.orb.nudgeNote")))))
        .children(o.shield_min.filter(|m| *m > 0).map(|m| {
            let mut sub = t("cloud.orb.afterHit");
            if let Some(h) = o.hits_per_day_max.filter(|h| *h > 0) {
                sub = format!("{sub} · {}", tp("cloud.orb.hitsPerDay", &[("count", &h.to_string())]));
            }
            row(t("cloud.orb.shield"), tp("cloud.orb.minutes", &[("n", &m.to_string())]), Some(sub))
        }))
}

/// The capsule's shadows: the one round it, its line, and the light on its upper edge. None takes room.
fn rim(line: Hsla, round: BoxShadow) -> Vec<BoxShadow> {
    vec![round, common::inner(1.0, 0.0, line), common::inner(0.0, 1.0, Hsla::from(rgb(0xffecd6)).opacity(0.13))]
}

/// `id-pop`: the icon bigger by a fifth, and back, each way with the pages' small overshoot (`--id-pop`).
fn popping(turn: usize) -> impl IntoElement {
    const POP: [f32; 25] = [0.0, 0.042, 0.143, 0.275, 0.415, 0.55, 0.672, 0.774, 0.858, 0.922, 0.969, 1.001, 1.022, 1.033, 1.038, 1.038, 1.035, 1.03, 1.025, 1.02, 1.015, 1.011, 1.007, 1.004, 1.0];
    let ease = |k: f32| {
        let at = k * (POP.len() - 1) as f32;
        let i = (at as usize).min(POP.len() - 2);
        POP[i] + (POP[i + 1] - POP[i]) * (at - i as f32)
    };
    div().flex().flex_none().items_center().justify_center().size(u(18.0)).with_animation(("orb-pop", turn), Animation::new(Duration::from_millis(420)), move |d, k| {
        let [big] = frames(&[(0.0, [1.0]), (0.4, [1.22]), (1.0, [1.0])], ease, k);
        d.child(coin_lit(18.0 * big))
    })
}

/// The light that crosses the capsule when something came in (`id-sweep`, 700 ms after 80): `linear-gradient(100deg, transparent
/// 32%, light 50%, transparent 68%)`, drawn row by row so that it ends where the capsule's round ends do.
fn crossing(turn: usize) -> impl IntoElement {
    div().absolute().inset_0().with_animation(("orb-light", turn), Animation::new(Duration::from_millis(780)), |d, k| {
        let way = -1.2 + 2.4 * bezier(0.22, 1.0, 0.36, 1.0, ((k * 780.0 - 80.0) / 700.0).max(0.0));
        d.child(canvas(|_, _, _| (), move |b, _, window, _| sweep(b, way, window)).absolute().inset_0())
    })
}

/// That light `way` widths to the right of its place.
fn sweep(b: Bounds<Pixels>, way: f32, window: &mut Window) {
    let (w, h) = (b.size.width.as_f32(), b.size.height.as_f32());
    let (sin, cos) = 100f32.to_radians().sin_cos();
    let long = w * sin - h * cos;
    let warm = |a: f32| Hsla::from(rgb(0xffdea0)).opacity(a);
    for row in 0..h.ceil() as usize {
        let y = row as f32 + 0.5 - h / 2.0;
        let round = h / 2.0 - (h * h / 4.0 - y * y).max(0.0).sqrt();
        let line = Bounds::new(b.origin + point(px(round), px(row as f32)), size(px(w - 2.0 * round), px(1.0)));
        let middle = w / 2.0 + way * w + y * cos / sin;
        let half = 0.18 * long / sin;
        window.with_content_mask(Some(ContentMask { bounds: line }), |window| {
            for (left, from, to) in [(middle - half, 0.0, 0.42), (middle, 0.42, 0.0)] {
                let part = Bounds::new(point(b.left() + px(left), line.top()), size(px(half), px(1.0)));
                window.paint_quad(fill(part, linear_gradient(90.0, linear_color_stop(warm(from), 0.0), linear_color_stop(warm(to), 1.0))));
            }
        });
    }
}

impl OrbChip {
    /// The number, and a change in its place.
    fn figures(&self) -> Div {
        let (change, turn) = (self.change.as_ref(), self.turn);
        // The change stands in the number's place, so nothing moves: one fades as the other comes.
        let fade = || Animation::new(Duration::from_millis(160)).with_easing(ease_out);
        let number = spaced(&orbs::orb_num(self.number()), 0.01).font_weight(FontWeight(650.0));
        let number = match change {
            Some(c) if c.shown => number.with_animation(("orb-out", turn), fade(), |d, k| d.opacity(1.0 - k)).into_any_element(),
            Some(_) => number.with_animation(("orb-back", turn), fade(), |d, k| d.opacity(k)).into_any_element(),
            None => number.into_any_element(),
        };
        let tick = change.map(|change| {
            let shown = change.shown;
            let text = format!("{}{}", if change.delta < 0 { '\u{2212}' } else { '+' }, orbs::orb_num(change.delta.abs()));
            let text = spaced(&text, 0.01).text_color(c(if change.delta > 0 { "amber" } else { "red-soft" })).font_weight(FontWeight(750.0));
            div().absolute().inset_0().flex().justify_center().child(text).with_animation((if shown { "tick" } else { "tick-out" }, turn), fade(), move |d, k| d.opacity(if shown { k } else { 1.0 - k }))
        });
        let row = div().relative().text_size(u(14.0)).text_color(c("hi")).font_features(common::tabular());
        let row = if let Some(digits) = hand::digits(15.0) { digits(row) } else { row };
        row.child(number).children(tick)
    }

    /// What a press on the capsule opens under it.
    fn popup(&self, o: &Orb, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let at = self.at.get();
        let card = div()
            .id("orb-pop")
            .track_focus(&self.pop)
            .role(Role::Dialog)
            .aria_label(t("cloud.orb.title"))
            .occlude()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close(true, window, cx);
                }
            }))
            // A click on the capsule closes it by itself.
            .on_mouse_down_out(cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                if !this.at.get().contains(&ev.position) {
                    this.close(false, window, cx);
                }
            }))
            .w(u(280.0))
            .px(u(16.0))
            .pt(u(14.0))
            .pb(u(12.0))
            .rounded(u(12.0))
            // No line and no shadow: main's name a colour that isn't set there.
            .bg(ca("surface", 0.94))
            .when(hand::own(), |d| d.border_1().as_float())
            .text_color(c("txt"))
            .font_family(sans())
            .text_size(u(13.0))
            // 1.4 of it, in whole pixels as WebKit has it.
            .line_height(u(18.0))
            .child(details(o))
            .backdrop(MENU.0, MENU.1, u(12.0));
        let card = div().relative().child(card).with_animation("orb-pop-in", Animation::new(Duration::from_millis(120)).with_easing(ease_out), |d, k| d.opacity(k).top(px(6.0 * (1.0 - k))));
        deferred(anchored().position(point(at.left(), at.bottom() + px(8.0))).snap_to_window_with_margin(px(8.0)).child(card)).with_priority(2)
    }
}

impl Render for OrbChip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The economy can be off on a server: then the capsule never appears.
        let Some(o) = self.orb.clone() else { return div().into_any_element() };
        if cx.reduce_motion() || self.count.is_some_and(|(_, since)| since.elapsed().as_secs_f32() >= COUNT) {
            self.count = None;
        }
        if self.count.is_some() {
            window.request_animation_frame();
        }
        let gain = self.change.as_ref().is_some_and(|c| c.delta > 0);
        let turn = self.turn;
        let own = hand::own();
        let icon = if own {
            // The word stands where the coin is.
            let tint = c(if shape::hand() == shape::Hand::Blocks { "magenta" } else { "red" });
            div().flex_none().mr(u(2.0)).text_color(tint).font_weight(FontWeight::BOLD).text_size(u(12.0)).child("ORB").into_any_element()
        } else if gain { popping(turn).into_any_element() } else { coin_lit(18.0).into_any_element() };
        // A press opens it over everything else; a gain warms it.
        let under = BoxShadow { offset: point(px(0.0), px(1.0)), ..light(black().opacity(0.45), 2.0) };
        let rest = match (gain, self.open) {
            (true, _) => rim(ca("amber", 0.7), light(ca("amber", 0.28), 12.0)),
            (_, true) => rim(ca("accent", 0.8), light(ca("accent", 0.25), 10.0)),
            _ => rim(ca("accent", 0.3), under.clone()),
        };
        let focused = common::outline(2.0, c("accent-soft"), c("panel")).into_iter().chain(rest.iter().skip(1).cloned()).collect();
        let seen = self.at.clone();
        let chip = div()
            .id("orb-chip")
            .track_focus(&self.chip)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(5.0))
            .h(u(28.0))
            .pl(u(5.0))
            .pr(u(11.0))
            .rounded_full()
            .overflow_hidden()
            .cursor(pointer())
            .bg(linear_gradient(180.0, linear_color_stop(ca("glass-top", 0.78), 0.0), linear_color_stop(ca("glass-top", 0.46), 1.0)))
            .shadow(rest)
            .transition(orbiterm_ui::motion::ms_out(160).calm())
            .font_family(sans())
            .line_height(relative(1.0))
            .whitespace_nowrap()
            .when(!self.open && !gain && !own, |d| d.hover(|s| s.shadow(rim(ca("accent", 0.55), under))))
            .focus_visible(|s| s.shadow(focused))
            .role(Role::Button)
            .tab_index(0)
            .aria_label(tp("cloud.orb.aria", &[("amount", &orbs::orb_text(self.balance(), false))]))
            .aria_expanded(self.open)
            .tooltip(tip(t("cloud.orb.title")))
            .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx)))
            .when(own, |d| d.shadow(Vec::new()).text_color(hand::on()).as_key().hover(|s| s.bg(hand::touch(0.0))))
            .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0())
            .child(icon)
            .child(self.figures())
            .children(gain.then(|| crossing(turn)));
        let pop = self.open.then(|| self.popup(&o, cx));
        // `id-in`: it comes in 200 ms.
        let chip = chip.with_animation("orb-in", Animation::new(Duration::from_millis(200)).with_easing(ease_out), |d, k| d.opacity(k));
        div().relative().flex_none().child(chip).children(pop).into_any_element()
    }
}
