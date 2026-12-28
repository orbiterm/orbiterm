//! Your ORB: the capsule in the top bar and the popover under it (cloud.js `ensureOrb`, `paintOrb`, `orbPop`).
//!
//! The capsule shows the balance. A change that isn't the minute's pay (a grant, a refund, an attack's cost) shows signed in the
//! number's place for 1.1 s, in amber for a gain and red for a spend; that is the only thing that moves, and only after a
//! change. The popover lists what earns and what costs (`GET v1/orb/me` is asked when it opens).

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::orbs::{self, Orb};
use orbiterm_cloud::xp;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::{c, ca, em, hair};
use std::time::Duration;

pub struct OrbChip {
    orb: Option<Orb>,
    open: bool,
    /// A change on show: its signed amount in units, and whether the number is shown in the capsule's place.
    tick: Option<i64>,
    at: Bounds<Pixels>,
    focus: FocusHandle,
    seeded: bool,
    _sub: Option<Subscription>,
}

impl OrbChip {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let online = Online::global(cx);
        let orb = online.as_ref().and_then(|o| o.read(cx).state.orb.clone());
        let sub = online.map(|o| {
            cx.subscribe(&o, |this, o, ev: &OnlineEvent, cx| match ev {
                OnlineEvent::State if !this.seeded => {
                    this.orb = o.read(cx).state.orb.clone();
                    cx.notify();
                }
                OnlineEvent::Live(v) if v.get("type").and_then(|t| t.as_str()) == Some("orb") => {
                    let delta = v.get("delta").and_then(|d| d.as_i64()).unwrap_or(0);
                    let kind = v.get("kind").and_then(|k| k.as_str()).unwrap_or("");
                    if kind != "earn" && delta.abs() >= 100 {
                        this.show_change(delta, cx);
                    }
                }
                _ => {}
            })
        });
        OrbChip { orb, open: false, tick: None, at: Bounds::default(), focus: cx.focus_handle(), seeded: false, _sub: sub }
    }

    /// A chip with made-up data, for a picture.
    pub fn seed(orb: Orb, cx: &mut Context<Self>) -> Self {
        OrbChip { orb: Some(orb), open: false, tick: None, at: Bounds::default(), focus: cx.focus_handle(), seeded: true, _sub: None }
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        cx.notify();
    }

    /// The signed change in the capsule's place for 1.1 s.
    pub fn show_change(&mut self, delta: i64, cx: &mut Context<Self>) {
        self.tick = Some(delta);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1100)).await;
            let _ = this.update(cx, |this, cx| {
                this.tick = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = !self.open;
        if self.open {
            window.focus(&self.focus, cx);
            // The popover's own reload: the balance, the prices, today's earnings.
            let ask = online::ask(cx, |client| orbs::orb_me(client));
            cx.spawn(async move |this, cx| {
                if let Ok(me) = ask.await
                    && let Some(fresh) = me.orb
                {
                    let _ = this.update(cx, |this, cx| {
                        if let Some(o) = this.orb.as_mut() {
                            o.merge(&fresh);
                        }
                        if !this.seeded && let Some(online) = Online::global(cx) {
                            online.read(cx).cloud.take_orb(&fresh);
                        }
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        cx.notify();
    }
}

/// The coin: a red sphere with a light, standing in for orb.png.
pub fn coin(size: f32) -> Div {
    div()
        .relative()
        .flex_none()
        .size(em(size))
        .rounded_full()
        .bg(linear_gradient(150.0, linear_color_stop(rgb(0xff8a8a), 0.0), linear_color_stop(rgb(0xc4002a), 0.62)))
        .border_1()
        .border_color(rgb(0xff2e46).opacity(0.5))
        .child(div().absolute().top(em(size * 0.14)).left(em(size * 0.2)).size(em(size * 0.28)).rounded_full().bg(white().opacity(0.55)))
}

fn units(v: Option<i64>) -> i64 {
    v.unwrap_or(0)
}

fn row(k: String, v: String, sub: Option<String>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .justify_between()
        .gap_x(em(0.75))
        .py(em(0.44))
        .border_t_1()
        .border_color(hair())
        .child(div().text_color(c("txt2")).child(k))
        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(v))
        .children(sub.map(|s| div().w_full().text_color(c("txt3")).text_size(em(0.92)).child(s)))
}

/// The popover's body (cloud.js `orbPopFill`).
pub fn details(o: &Orb) -> Div {
    let tx = |u: i64| orbs::orb_text(u, false);
    let cap_s = units(o.daily_cap_min) * 60;
    let done = o.daily_cap_min.is_some() && units(o.earned_today_seconds) >= cap_s;
    div()
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(0.375))
                .mb(em(0.625))
                .child(coin(1.5))
                .child(div().text_color(c("hi")).font_weight(FontWeight::EXTRA_BOLD).text_size(em(2.0)).child(tx(units(o.balance))))
                .child(div().text_color(c("txt3")).font_weight(FontWeight::BOLD).child("ORB")),
        )
        .child(row(
            t("cloud.orb.earning"),
            format!("{} ORB/h", tx(units(o.rate_per_hour))),
            Some(t(if done { "cloud.orb.limitReached" } else { "cloud.orb.onlyWork" })),
        ))
        .children(o.earned_today.map(|e| {
            let sub = o.daily_cap_min.filter(|c| *c > 0).map(|_| {
                tp("cloud.orb.ofCap", &[("a", &xp::dur(units(o.earned_today_seconds).min(cap_s))), ("b", &xp::dur(cap_s))])
            });
            row(t("cloud.orb.earnedToday"), format!("+{}", tx(e)), sub)
        }))
        .child(row(t("cloud.orb.attackPrice"), format!("{} ORB", tx(units(o.attack_price))), Some(t("cloud.orb.attackRefund"))))
        .children(o.shield_min.filter(|m| *m > 0).map(|m| {
            let mut sub = t("cloud.orb.afterHit");
            if let Some(h) = o.hits_per_day_max.filter(|h| *h > 0) {
                sub = format!("{sub} · {}", tp("cloud.orb.hitsPerDay", &[("count", &h.to_string())]));
            }
            row(t("cloud.orb.shield"), tp("cloud.orb.minutes", &[("n", &m.to_string())]), Some(sub))
        }))
}

impl Focusable for OrbChip {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for OrbChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(o) = self.orb.clone() else {
            // The economy can be off on a server: then the capsule never appears.
            return div().into_any_element();
        };
        let balance = units(o.balance);
        let this = cx.weak_entity();
        let gain = self.tick.is_some_and(|d| d > 0);
        let number = match self.tick {
            Some(d) => div().text_color(if d > 0 { c("amber") } else { c("red-soft") }).font_weight(FontWeight::BOLD).child(format!("{}{}", if d < 0 { '\u{2212}' } else { '+' }, orbs::orb_num(d.abs()))),
            None => div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(orbs::orb_num(balance)),
        };
        let chip = div()
            .id("orb-chip")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(em(0.3125))
            .h(em(1.75))
            .pl(em(0.3125))
            .pr(em(0.6875))
            .rounded_full()
            .cursor_pointer()
            .bg(linear_gradient(180.0, linear_color_stop(ca("panel", 0.78), 0.0), linear_color_stop(ca("panel", 0.46), 1.0)))
            .border_1()
            .border_color(if self.open { ca("accent", 0.8) } else if gain { ca("amber", 0.7) } else { ca("accent", 0.3) })
            .hover(|s| s.border_color(ca("accent", 0.55)))
            .aria_label(tp("cloud.orb.aria", &[("amount", &orbs::orb_text(balance, false))]))
            .tooltip(orbiterm_ui::tip(t("cloud.orb.title")))
            .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx)))
            .child(coin(1.125))
            .child(number.text_size(em(0.875)))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = this.update(cx, |s, _| s.at = bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        let pop = self.open.then(|| {
            deferred(
                anchored().position(point(self.at.left(), self.at.bottom() + px(8.0))).snap_to_window_with_margin(px(8.0)).child(
                    div()
                        .id("orb-pop")
                        .track_focus(&self.focus)
                        .key_context("OrbPopover")
                        .role(Role::Dialog)
                        .aria_label(t("cloud.orb.title"))
                        .occlude()
                        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                            if ev.keystroke.key == "escape" {
                                cx.stop_propagation();
                                this.set_open(false, cx);
                            }
                        }))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| this.set_open(false, cx)))
                        .w(em(17.5))
                        .px(em(1.0))
                        .pt(em(0.875))
                        .pb(em(0.75))
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(ca("accent", 0.45))
                        .bg(c("panel"))
                        .shadow_lg()
                        .text_color(c("txt"))
                        .child(details(&o)),
                ),
            )
            .with_priority(2)
        });
        div().relative().flex_none().child(chip).children(pop).into_any_element()
    }
}
