//! The runaway alarm in the middle of the screen (messages.css `.dg`): DANGER, how many programs burn a core, Ignore and Details.
//! Red whatever the theme. It shakes when it sounds and pulses while it stays.

use crate::model::Moments;
use crate::ease::{bezier, ease_in_out, track};
use crate::screen::glow;
use crate::words::{Look, Pose, Shade, Shelf};
use crate::{hex, rgb, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::{TEXT, c, ca, notice};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::tagged::plain;

/// The card and 48 points around it for its light, in em.
pub const SIZE: (f32, f32) = (476.0 / TEXT, 310.0 / TEXT);

pub struct Alarm {
    moments: Entity<Moments>,
    /// The big words' pictures.
    shelf: Shelf,
    _watch: Subscription,
}

/// `dg-shake`: how far to the side, by the part of its 0.6 s.
const SHAKE: [(f32, f32); 11] = [(0.0, 0.0), (0.1, -2.0), (0.2, 4.0), (0.3, -7.0), (0.4, 7.0), (0.5, -7.0), (0.6, 7.0), (0.7, -7.0), (0.8, 4.0), (0.9, -2.0), (1.0, 0.0)];

impl Alarm {
    pub fn new(moments: Entity<Moments>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&moments, |_, _, cx| cx.notify());
        Self { moments, shelf: Shelf::default(), _watch: watch }
    }
}

impl Render for Alarm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.moments.read(cx);
        if !m.alarm_on {
            return div().into_any_element();
        }
        let (count, top) = m.alarm_text();
        let line = if count > 1 { tp("messages.danger.many", &[("count", &count.to_string()), ("top", &top.to_string())]) } else { tp("messages.danger.one", &[("top", &top.to_string())]) };
        let line = plain(&line, &[]);
        let ms = m.alarm_rang.map_or(600.0, |r| r.elapsed().as_secs_f32() * 1000.0);
        // Main has no rule for reduced motion here: it is an alarm.
        let shake = track(&SHAKE, |t| bezier(0.36, 0.07, 0.19, 0.97, t), ms / 600.0);
        let beat = ((ms - 600.0).max(0.0) / 500.0) % 2.0;
        let pulse = ease_in_out(if beat > 1.0 { 2.0 - beat } else { beat });
        let sign = if (ms / 250.0) as i64 % 2 == 1 { 0.2 } else { 1.0 };
        window.request_animation_frame();
        let own = hand::own();
        let red = if own { c("red") } else { hex(0xff2e2e) };
        let size = u(hand::either(40.0, 32.0)).to_pixels(window.rem_size()).as_f32();
        let mut big = |place, text: String| {
            let light = Shade::new(size * 0.45, rgb(255, 40, 40).opacity(0.9));
            let look = || Look { family: orbiterm_ui::mono(), size, weight: FontWeight::EXTRA_BOLD, apart: 0.22, tall: 1.1, shades: vec![light], blur: 0.0, fine: 1.0 };
            self.shelf.words(("alarm", place), &[(text, if own { red } else { hex(0xff4d4d) })], look, size, window).view(Pose::default())
        };
        let (mark, danger) = (big(0, "\u{26A0}\u{fe0e}".into()), big(1, format!(" {}", t("messages.danger.big"))));
        let edge: Hsla = Rgba { r: 1.0, g: (46.0 + 92.0 * pulse) / 255.0, b: (46.0 + 92.0 * pulse) / 255.0, a: 1.0 }.into();
        let button = |id: &'static str, key: &str, main: bool| {
            let label = t(key);
            if own {
                let key = div().id(id).flex().items_center().justify_center().h(u(30.0)).min_w(u(104.0)).px(u(14.0)).border_1().border_color(transparent_black()).cursor(pointer()).text_size(u(12.0)).font_weight(FontWeight::BOLD);
                let key = key.text_color(if main { red } else { c("txt2") }).as_key().hover(|s| if main { s.bg(ca("red", 0.14)) } else { s.as_key_over() });
                return key.aria_label(label.clone()).child(label);
            }
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .h(u(30.0))
                .min_w(u(104.0))
                .px(u(14.0))
                .rounded(u(6.0))
                .border_1()
                .cursor(pointer())
                .text_size(u(13.0))
                .map(|d| if main { d.bg(red).border_color(red).text_color(hex(0x1a0000)).font_weight(FontWeight::BOLD).hover(|s| s.border_color(hex(0xff8a8a))) } else { d.border_color(rgb(255, 90, 90).opacity(0.45)).text_color(hex(0xf5e0e0)).hover(|s| s.border_color(hex(0xff8a8a))) })
                .aria_label(label.clone())
                .child(label)
        };
        let (ignore, details) = (self.moments.clone(), self.moments.clone());
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(orbiterm_ui::mono())
            .child(
                div()
                    .id("alarm")
                    .relative()
                    .left(u(shake))
                    .occlude()
                    .w(u(380.0))
                    .pt(u(22.0))
                    .px(u(24.0))
                    .pb(u(18.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .rounded(u(12.0))
                    .border_2()
                    .border_color(edge)
                    .bg(rgb(24, 4, 4).opacity(0.95))
                    .shadow(vec![
                        BoxShadow { spread_radius: px(1.0), ..glow(red.opacity(0.4 + 0.4 * pulse), px(0.0)) },
                        notice::light(rgb(255, 30, 30).opacity(0.55 + 0.35 * pulse), 26.0 + 14.0 * pulse),
                        BoxShadow { inset: true, ..notice::light(rgb(255, 30, 30).opacity(0.2 + 0.15 * pulse), 30.0 + 10.0 * pulse) },
                    ])
                    .text_color(hex(0xf5e0e0))
                    // Its frame blinks.
                    .when(own, |d| d.border_1().shadow(Vec::new()).as_sheet(if beat.fract() >= 0.5 { c("warn") } else { red }))
                    .aria_label(format!("{} {line}", t("messages.danger.big")))
                    .child(div().flex().child(mark.opacity(sign)).child(danger))
                    .child(div().mt(u(10.0)).text_size(u(hand::either(14.0, 12.0))).line_height(relative(1.45)).text_center().text_color(if own { c("hi") } else { hex(0xffd6d6) }).child(line))
                    .child(
                        div()
                            .flex()
                            .gap(u(10.0))
                            .mt(u(16.0))
                            .child(button("alarm-ignore", "messages.danger.ignore", false).on_click(move |_, _, cx| ignore.update(cx, |m, cx| m.alarm_ignore(cx))))
                            .child(button("alarm-details", "messages.danger.details", true).on_click(move |_, _, cx| details.update(cx, |m, cx| m.alarm_details(cx)))),
                    ),
            )
            .into_any_element()
    }
}
