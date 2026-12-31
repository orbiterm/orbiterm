//! A friend request while you are elsewhere in the app: a banner under the top bar that waits for an answer or for "Later".
//! The friends page has its shelf instead; do not disturb shows none (cloud.js renderBanner).

use crate::parts::{CHECK, Ring, act, portrait};
use crate::store::{Messages, MessagesEvent, NoticeKind, Place};
use crate::{sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::controls::Look;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::{c, ca, one_line};
use std::time::Duration;

pub struct RequestBanner {
    store: Entity<Messages>,
    request: Option<String>,
    /// The friends page is on the screen.
    friends: bool,
    _subs: [Subscription; 2],
}

impl RequestBanner {
    pub fn new(store: Entity<Messages>, cx: &mut Context<Self>) -> Self {
        let subs = [
            cx.subscribe(&store, |this, _, ev: &MessagesEvent, cx| {
                if let MessagesEvent::Notice(n) = ev
                    && let NoticeKind::Request(r) = &n.kind
                    && !this.friends
                {
                    this.request = Some(r.id.clone());
                    orbiterm_ui::announce::announce(tp("cloud.friends.wantsYou", &[("handle", &r.who.handle())]), orbiterm_ui::announce::Weight::Soon, cx);
                    cx.notify();
                }
            }),
            cx.observe(&store, |this, store, cx| {
                let Some(id) = &this.request else { return };
                let m = store.read(cx);
                if m.dnd() || !m.incoming.iter().any(|r| r.id == *id) {
                    this.request = None;
                }
                cx.notify();
            }),
        ];
        RequestBanner { store, request: None, friends: false, _subs: subs }
    }

    /// Tells it whether the friends page is on the screen: its shelf has the request.
    pub fn set_friends(&mut self, on_screen: bool, cx: &mut Context<Self>) {
        self.friends = on_screen;
        if on_screen && self.request.take().is_some() {
            cx.notify();
        }
    }
}

impl Render for RequestBanner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (r, more, going) = {
            let m = self.store.read(cx);
            let Some(r) = self.request.as_ref().and_then(|id| m.incoming.iter().find(|r| r.id == *id)).cloned() else { return div().into_any_element() };
            let going = m.answering.contains(&r.id);
            (r, m.incoming.len() - 1, going)
        };
        let p = &r.who;
        let mut bits = Vec::new();
        if p.level > 0 {
            bits.push(format!("{} · {}", xp::level_short(p.level), xp::rank(p.level).name()));
        }
        if let Some((n, _)) = &r.mutual {
            bits.push(if *n > 0 { tp("cloud.friends.mutual", &[("count", &n.to_string())]) } else { t("cloud.friends.mutualNone") });
        }
        if more > 0 {
            bits.push(tp("cloud.friends.moreWaiting", &[("count", &more.to_string())]));
        }
        let answer = |id: &'static str, icon, key: &str, look, yes: bool| {
            let b = act(id, icon, t(key), look, 30.0);
            if going {
                return b.opacity(0.45);
            }
            let (store, id) = (self.store.clone(), r.id.clone());
            b.on_click(move |_, _, cx| store.update(cx, |m, cx| m.answer(&id, yes, Place::Banner, cx)))
        };
        let card = div()
            .id(SharedString::from(format!("request-{}", r.id)))
            .occlude()
            .relative()
            .flex()
            .items_center()
            .gap(u(14.0))
            .max_w_full()
            .h(u(64.0))
            .px(u(12.0))
            .rounded(u(14.0))
            .border(px(hand::either(1.5, 1.0)))
            .border_color(c("accent"))
            .bg(linear_gradient(170.0, linear_color_stop(c("glass-top"), 0.0), linear_color_stop(c("surface"), 0.55)))
            .as_float()
            .shadow(vec![
                BoxShadow { color: black().opacity(0.5), offset: point(px(0.0), px(18.0)), blur_radius: px(40.0), spread_radius: px(0.0), inset: false },
                BoxShadow { color: ca("accent", 0.4), offset: point(px(0.0), px(0.0)), blur_radius: px(34.0), spread_radius: px(0.0), inset: false },
            ])
            .font_family(sans())
            .aria_label(t("cloud.friends.requestsTitle"))
            .child(portrait(p.avatar.as_deref(), &p.name, p.level, 44.0, Ring::Off, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(2.0))
                    .min_w_0()
                    .child(one_line(tp("cloud.friends.wantsYou", &[("handle", &p.handle())])).font_weight(FontWeight::SEMIBOLD).when(hand::own(), |d| d.font_weight(FontWeight::BOLD)).text_size(u(14.0)).line_height(u(19.0)).text_color(hand::heading(c("hi"))))
                    .when(!bits.is_empty(), |d| d.child(one_line(bits.join(" · ")).text_size(u(12.0)).line_height(u(16.0)).text_color(c("txt3")))),
            )
            .child(
                div().flex().flex_none().gap(u(8.0)).ml(u(18.0)).child(answer("accept", Some(CHECK), "cloud.friends.accept", Look::Main, true)).child(answer("decline", None, "cloud.friends.decline", Look::Plain, false)).child(
                    act("later", None, t("cloud.friends.later"), Look::Quiet, 30.0).on_click(cx.listener(|this, _, _, cx| {
                        this.request = None;
                        cx.notify();
                    })),
                ),
            );
        // `.fr-ban`: 8 px under the top bar, which ends where this (a row of no height in the window's column) begins, over the page.
        let row = div().absolute().top(u(8.0)).left(u(16.0)).right(u(16.0)).flex().justify_center();
        let row = if crate::native::reduce_motion() {
            row.child(card)
        } else {
            row.child(card.with_animation("in", Animation::new(Duration::from_millis(320)).with_easing(ease_out_quint()), |d, p| d.opacity(p).top(u(-12.0 * (1.0 - p)))))
        };
        div().relative().w_full().h_0().flex_none().child(deferred(row).with_priority(2)).into_any_element()
    }
}
