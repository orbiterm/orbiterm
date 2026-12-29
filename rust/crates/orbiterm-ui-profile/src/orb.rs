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
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, hair, tip};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const COUNT: f32 = 0.5;

pub struct OrbChip {
    orb: Option<Orb>,
    open: bool,
    /// The number counts from this balance since then.
    count: Option<(i64, Instant)>,
    /// A change on show in the number's place, and the task that takes it away.
    change: Option<(i64, Task<()>)>,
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
        OrbChip { orb, open: false, count: None, change: None, at: Rc::default(), chip: cx.focus_handle(), pop: cx.focus_handle(), _sub: sub }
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
        if self.change.is_none() && had && from != self.balance() {
            self.count = Some((from, Instant::now()));
        }
        cx.notify();
    }

    /// The signed change in the number's place for 1.1 s. The balance itself came just before it, so the number has hardly
    /// left the old one.
    fn show(&mut self, delta: i64, cx: &mut Context<Self>) {
        let from = self.number();
        orbiterm_ui::announce::announce(tp("cloud.orb.live", &[("delta", &orbs::orb_text(delta, true)), ("balance", &orbs::orb_text(self.balance(), false))]), orbiterm_ui::announce::Weight::Soon, cx);
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1100)).await;
            let _ = this.update(cx, |this, cx| {
                this.change = None;
                this.count = Some((from, Instant::now()));
                cx.notify();
            });
        });
        self.change = Some((delta, wait));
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

fn units(v: Option<i64>) -> i64 {
    v.unwrap_or(0)
}

fn row(k: String, v: String, sub: Option<String>) -> Div {
    div()
        .py(u(7.0))
        .border_t_1()
        .border_color(hair())
        .child(div().flex().justify_between().gap(u(12.0)).child(div().min_w_0().text_color(c("txt2")).child(k)).child(div().flex_none().text_color(c("hi")).font_weight(FontWeight::BOLD).child(v)))
        .children(sub.map(|s| div().text_color(c("txt3")).text_size(u(12.0)).child(s)))
}

/// The popover's body (cloud.js `orbPopFill`).
fn details(o: &Orb) -> Div {
    let tx = |u: i64| orbs::orb_text(u, false);
    let cap = units(o.daily_cap_min) * 60;
    let done = cap > 0 && units(o.earned_today_seconds) >= cap;
    div()
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(6.0))
                .mb(u(10.0))
                .child(coin(24.0))
                .child(div().text_color(c("hi")).font_weight(FontWeight::EXTRA_BOLD).text_size(u(26.0)).line_height(relative(1.0)).child(tx(units(o.balance))))
                .child(div().text_color(c("txt3")).font_weight(FontWeight::BOLD).child("ORB")),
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
        let change = self.change.as_ref().map(|(d, _)| *d);
        let gain = change.is_some_and(|d| d > 0);
        let number = match change {
            Some(d) => div().text_color(c(if d > 0 { "amber" } else { "red-soft" })).font_weight(FontWeight::BOLD).child(format!("{}{}", if d < 0 { '\u{2212}' } else { '+' }, orbs::orb_num(d.abs()))),
            None => div().text_color(c("hi")).font_weight(FontWeight(650.0)).child(orbs::orb_num(self.number())),
        };
        let icon = coin(18.0);
        let icon = if gain {
            let pop = Animation::new(Duration::from_millis(420));
            // Bigger by a fifth, and back.
            let big = |k: f32| 1.0 + 0.22 * if k < 0.4 { k / 0.4 } else { (1.0 - k) / 0.6 };
            div().size(u(18.0)).flex().flex_none().items_center().justify_center().child(icon.with_animation("orb-pop", pop, move |d, k| d.size(u(18.0 * big(k))))).into_any_element()
        } else {
            icon.into_any_element()
        };
        let light = gain.then(|| {
            let warm = |a: f32| Hsla::from(rgb(0xffdea0)).opacity(a);
            let half = |from: f32, to: f32| div().flex_1().h_full().bg(linear_gradient(90.0, linear_color_stop(warm(from), 0.0), linear_color_stop(warm(to), 1.0)));
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(0.36))
                .flex()
                .child(half(0.0, 0.42))
                .child(half(0.42, 0.0))
                .with_animation("orb-light", Animation::new(Duration::from_millis(760)).with_easing(ease_out_quint()), |d, k| d.left(relative(-0.36 + 1.4 * k)))
        });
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
            .bg(linear_gradient(180.0, linear_color_stop(ca("panel", 0.78), 0.0), linear_color_stop(ca("panel", 0.46), 1.0)))
            .border_1()
            .border_color(if self.open { ca("accent", 0.8) } else if gain { ca("amber", 0.7) } else { ca("accent", 0.3) })
            .font_family(sans())
            .line_height(relative(1.0))
            .whitespace_nowrap()
            .hover(|s| s.border_color(ca("accent", 0.55)))
            .focus_visible(|s| s.border_color(c("accent-soft")))
            .role(Role::Button)
            .tab_index(0)
            .aria_label(tp("cloud.orb.aria", &[("amount", &orbs::orb_text(self.balance(), false))]))
            .aria_expanded(self.open)
            .tooltip(tip(t("cloud.orb.title")))
            .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx)))
            .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0())
            .child(icon)
            .child(number.text_size(u(14.0)).font_features(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))))
            .children(light);
        let at = self.at.get();
        let pop = self.open.then(|| {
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
                .border_1()
                .border_color(ca("accent", 0.45))
                .bg(c("panel"))
                .shadow_lg()
                .text_color(c("txt"))
                .font_family(sans())
                .text_size(u(13.0))
                .line_height(relative(1.4))
                .child(details(&o));
            deferred(anchored().position(point(at.left(), at.bottom() + px(8.0))).snap_to_window_with_margin(px(8.0)).child(card)).with_priority(2)
        });
        div().relative().flex_none().child(chip).children(pop).into_any_element()
    }
}
