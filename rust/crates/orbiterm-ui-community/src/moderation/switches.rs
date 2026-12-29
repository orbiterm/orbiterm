//! The two controls a profile page wears for an admin: the mode's switch and their own shield.

use super::Mode;
use super::parts::*;
use super::words::text;
use crate::common::{self, read_font};
use gpui::prelude::*;
use gpui::*;
use orbiterm_cloud::social;
use orbiterm_ui::person::{Mark, admin_mark};
use orbiterm_ui::{c, ca, icon, layer, online, tip};

/// The mode's switch, for the top row of a profile page: the plate, "Moderation", and the toggle. After the idle limit closed
/// the mode it says so.
pub fn mode_switch(mode: &Entity<Mode>, cx: &App) -> Div {
    let m = mode.read(cx);
    let (on, timed_out) = (m.on, m.timed_out);
    let label = text(if on { "admin.mode.on" } else { "admin.mode" });
    let tip_text = text(if on { "admin.mode.off.tip" } else { "admin.mode.tip" });
    let mode = mode.clone();
    div()
        .flex()
        .items_center()
        .gap(rem(0.5))
        .when(timed_out && !on, |d| d.child(div().px(rem(0.25)).text_color(c("txt3")).text_size(fs(12.0)).whitespace_nowrap().child(text("admin.mode.timedOut"))))
        .child(
            div()
                .id("mode-switch")
                .flex()
                .flex_none()
                .items_center()
                .gap(rem(0.5))
                .h(rem(2.0))
                .pl(rem(0.625))
                .pr(rem(0.5))
                .rounded_full()
                .cursor_pointer()
                .whitespace_nowrap()
                .role(Role::Switch)
                .aria_label(label.clone())
                .tooltip(tip(tip_text))
                .map(|d| {
                    if on {
                        d.bg(bg()).text_color(cream(1.0)).border_1().border_color(orange().opacity(0.75))
                    } else {
                        d.bg(ca("accent", 0.1)).text_color(c("txt2")).border_1().border_color(orbiterm_ui::hair()).hover(|s| s.text_color(c("hi")))
                    }
                })
                .child(admin_mark(Mark::Small).mx_0())
                .child(label)
                .child(toggle(on))
                .on_click(move |_, _, cx| {
                    mode.update(cx, |m, cx| if m.on { m.turn_off(false, cx) } else { m.turn_on(cx) });
                }),
        )
}

/// The little switch of the console's colours.
fn toggle(on: bool) -> Div {
    div()
        .relative()
        .flex_none()
        .w(rem(2.0))
        .h(rem(1.125))
        .rounded_full()
        .bg(if on { orange() } else { black().opacity(0.5) })
        .border_1()
        .border_color(if on { orange() } else { cream(0.46) })
        .child(div().absolute().top(rem(0.1)).left(if on { rem(0.95) } else { rem(0.15) }).size(rem(0.75)).rounded_full().bg(if on { ink() } else { txt3() }))
}

/// Your own admin shield: a switch in its own row (it only touches you, and the switch is its own way back).
pub struct OwnShield {
    pub on: bool,
    busy: bool,
}

impl OwnShield {
    /// `on`: `me.adminShield` of the social snapshot.
    pub fn new(on: bool) -> Self {
        OwnShield { on, busy: false }
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let want = !self.on;
        let task = online::ask(cx, move |c| social::set_admin_shield(c, want));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match &r {
                    Ok(on) => this.on = *on,
                    Err(e) => layer::toast_error(common::error_text(&e.code), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Words that break only between each other: in a card too narrow for one it runs over, as on the pages, and isn't cut in two.
fn words(said: &str) -> Div {
    div().flex().flex_wrap().children(said.split_inclusive(' ').map(|w| div().flex_none().whitespace_nowrap().child(w.to_owned())))
}

impl Render for OwnShield {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.on;
        let state = text(if on { "admin.shield.isOn" } else { "admin.shield.isOff" });
        div()
            .id("own-shield")
            .flex()
            .items_center()
            .pt(rem(0.5))
            .pr(rem(0.75))
            .pb(rem(0.5625))
            .pl(rem(0.5))
            .rounded(rem(0.5))
            .bg(bg())
            .shadow(vec![BoxShadow { color: if on { orange().opacity(0.6) } else { line() }, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: true }])
            .text_color(cream(1.0))
            .font_family(read_font())
            .text_size(fs(13.0))
            .line_height(fs(18.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(rem(2.0))
                    .rounded(rem(0.375))
                    .bg(if on { orange().opacity(0.14) } else { cream(0.14) })
                    .border_1()
                    .border_color(if on { orange().opacity(0.32) } else { cream(0.32) })
                    .child(icon(SHIELD, 1.28, if on { orange() } else { cream(1.0) })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mx(rem(0.625))
                    .child(words(&text("admin.shield")).font_weight(FontWeight::SEMIBOLD))
                    .child(words(&state).text_color(txt3()).text_size(fs(12.0)).line_height(fs(16.0))),
            )
            .child(
                div()
                    .id("own-shield-switch")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(rem(2.75))
                    .my(rem(-0.5))
                    .mr(rem(-0.375))
                    .cursor_pointer()
                    .role(Role::Switch)
                    .aria_label(format!("{}: {state}", text("admin.shield")))
                    .tooltip(tip(text("admin.shield.tip")))
                    .when(self.busy, |d| d.opacity(0.5))
                    .child(toggle(on))
                    .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
            )
    }
}
