//! The line under the terminals: what the AI in front is doing, and its last calls.
use super::{Facts, dark_second, frame, status_color, waits_for};
use crate::home::panels::{cat_color, cat_label};
use crate::ui::scope::cpx;
use crate::ui::{self, c, fmt, glow, hand, one_line};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_engine::view::NativeEvent;
use orbiterm_model::streamer;

/// `calls`: the last calls and lines, the newest last. `above`: the colour of the line over it, the window's head's.
pub fn foot<'a>(f: &Facts, above: Hsla, calls: impl Iterator<Item = &'a (f64, NativeEvent)>) -> Div {
    let (status, now) = (f.status(), now_ms());
    let color = status_color(status);
    let text = match status {
        "busy" => t("chat.status.working"),
        "idle" => t("chat.status.idle"),
        "waiting" => format!("{}{}", t("chat.status.waiting"), waits_for(f).map(|w| format!(" · {w}")).unwrap_or_default()),
        "starting" => tp("chat.status.starting", &[("ai", f.starting.unwrap_or("claude"))]),
        "terminal" => t("chat.status.terminal"),
        _ => t("chat.status.ended"),
    };
    let (text, above) = if hand::own() { (text.replace('\u{25cf}', "\u{25a0}"), ui::line()) } else { (text, above.opacity(0.3)) };
    let k = if status == "waiting" && dark_second(now) { 0.35 } else { 1.0 };
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(cpx(28.0))
        .w_full()
        .h(cpx(super::FOOT))
        .px(cpx(12.0))
        .overflow_hidden()
        .bg(orbiterm_ui::hand::well(0.2))
        .font_family(ui::sysmono())
        .text_size(cpx(10.5))
        .child(div().absolute().top_0().left_0().right_0().h(cpx(1.0)).bg(above))
        .child(div().flex_none().text_color(color.opacity(k)).font_weight(FontWeight::SEMIBOLD).child(glow::glow(text, 12.0, color.opacity(0.6 * k))))
        // The newest at the right end.
        .child(div().flex().flex_1().min_w_0().justify_end().gap(cpx(6.0)).children(calls.map(|(at, e)| chip(e, now - at < 1400.0))))
}

/// One call: all of them share the room, up to 230 points each.
fn chip(e: &NativeEvent, fresh: bool) -> Div {
    let cat = e.cat.as_deref().unwrap_or("");
    let (tag, color) = match e.kind.as_str() {
        "prompt" => (t("app.log.you"), c("accent-soft")),
        "say" => (if e.sid.starts_with("ai:") { t("app.log.reply") } else { "claude".into() }, c("txt2")),
        "tool" => (cat_label(cat), cat_color(cat)),
        other => (other.to_owned(), c("lavender")),
    };
    let text = if streamer::on() { streamer::call(cat, &e.label) } else { e.label.clone() };
    let light = BoxShadow { color: color.opacity(0.4), offset: point(px(0.0), px(0.0)), blur_radius: cpx(12.0), spread_radius: px(0.0), inset: false };
    div()
        .relative()
        .flex()
        .flex_1()
        .min_w_0()
        .max_w(cpx(230.0))
        .h(cpx(14.0))
        .items_center()
        .justify_center()
        .gap(cpx(5.0))
        .px(cpx(7.0))
        // Its light shines through its faint ground.
        .when(fresh && !hand::own(), |d| d.bg(color.opacity(0.37)).shadow(vec![light]))
        .text_size(cpx(9.5))
        .child(one_line(tag).flex_none().max_w_full().text_color(color).font_weight(FontWeight::BOLD))
        .child(one_line(fmt::clip(&text, 42)).text_color(c("txt")))
        .child(if hand::own() { div().absolute().left_0().top_0().bottom_0().w(cpx(1.0)).bg(ui::hair()) } else { frame(color) })
}
