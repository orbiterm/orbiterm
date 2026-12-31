//! What the feedback screens share: sizes, icons, the words for an error code, dates, and the pieces of the `.pk` window.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::ease;
use orbiterm_ui::hand;
use orbiterm_ui::scope::{base, cpx};
use orbiterm_ui::{self as ui, c, ca};
use std::time::Duration;

/// A CSS rem: the page's root is 16px.
pub fn rem(n: f32) -> Pixels {
    cpx(n * 16.0)
}

/// `rgba(255, 244, 230, a)`: the page's own white, for hairlines on pictures.
pub fn cream(a: f32) -> Hsla {
    Hsla::from(rgb(0xfff4e6)).opacity(a)
}

/// An icon in the accent's colour with `filter: drop-shadow(0 0 <soft>px …)` of it, `strength` strong.
pub fn shining(svg: &'static str, size: f32, soft: f32, strength: f32, cx: &mut App) -> impl IntoElement {
    let accent = u32::from(Rgba::from(c("accent"))) >> 8;
    base(ui::pictures::shining(svg, (size, size), accent, soft, accent, strength, cx))
}

/// Before the words of a large field: `>`, or a caret. None in the other themes.
pub fn prompt(top: Pixels) -> Option<Div> {
    hand::prompt(false).map(|sign| sign.absolute().top(top).left(rem(0.25)).mr_0().text_size(cpx(13.0)).line_height(relative(1.5)))
}

/// What comes in, in so many milliseconds.
pub fn fade_in<E: IntoElement + Styled + 'static>(id: impl Into<ElementId>, ms: u64, el: E) -> AnimationElement<E> {
    el.with_animation(id, Animation::new(Duration::from_millis(ms)).with_easing(|k| ease::bezier(0.22, 1.0, 0.36, 1.0, k)), |el, k| el.opacity(k))
}

/// An icon `size` css px high in a dialog, whose em is 12.
pub fn glyph(svg: &'static str, size: f32, color: Hsla) -> Svg {
    ui::icon(svg, size / 12.0, color)
}

macro_rules! ic {
    ($name:ident, $view:literal, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"", $view,
            "\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
        );
    };
}

ic!(PLUS, "0 0 16 16", "1.6", r#"<path d="M8 3v10M3 8h10"/>"#);
ic!(X, "0 0 16 16", "2", r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#);
ic!(PLAY, "0 0 16 16", "0", r##"<path fill="#000" d="M5.2 3.4v9.2a.6.6 0 0 0 .9.5l7.3-4.6a.6.6 0 0 0 0-1L6.1 2.9a.6.6 0 0 0-.9.5z"/>"##);
ic!(CHECK, "0 0 16 16", "2.4", r#"<path d="M3.5 8.4l2.9 2.9 6.1-6.4"/>"#);
ic!(WARN, "0 0 16 16", "1.6", r##"<path d="M8 2.2 14.3 13H1.7z"/><path d="M8 6.4v3.1"/><circle fill="#000" stroke="none" cx="8" cy="11.3" r=".55"/>"##);
ic!(SAME, "0 0 16 16", "1.6", r#"<rect x="2.5" y="4.5" width="7.5" height="9" rx="1.4"/><path d="M6 4.5V3.6c0-.8.6-1.4 1.4-1.4h4.7c.8 0 1.4.6 1.4 1.4v6.3c0 .8-.6 1.4-1.4 1.4H10"/>"#);
ic!(DROP, "0 0 24 24", "1.4", r#"<path d="M12 3.5v10.5M7.8 10l4.2 4.2 4.2-4.2"/><path d="M3.5 14.5v3.2c0 1.2 1 2.3 2.3 2.3h12.4c1.3 0 2.3-1 2.3-2.3v-3.2"/>"#);
ic!(LEFT, "0 0 16 16", "1.6", r#"<path d="M10 3.5 5.5 8l4.5 4.5"/>"#);
ic!(RIGHT, "0 0 16 16", "1.6", r#"<path d="M6 3.5 10.5 8 6 12.5"/>"#);
ic!(BUBBLE, "0 0 24 24", "1.6", r##"<path d="M5 4.5h14a2 2 0 0 1 2 2V15a2 2 0 0 1-2 2h-7.5L6.5 21v-4H5a2 2 0 0 1-2-2V6.5a2 2 0 0 1 2-2z"/><circle fill="#000" stroke="none" cx="8.2" cy="10.8" r="1.1"/><circle fill="#000" stroke="none" cx="12" cy="10.8" r="1.1"/><circle fill="#000" stroke="none" cx="15.8" cy="10.8" r="1.1"/>"##);
ic!(SHIELD, "0 0 24 24", "1.6", r##"<path d="M12 3 4.5 6v5.5c0 4.6 3.2 8.4 7.5 9.5 4.3-1.1 7.5-4.9 7.5-9.5V6z"/><path d="M12 8v5"/><circle fill="#000" stroke="none" cx="12" cy="16.2" r="0.6"/>"##);

/// "6.5 MB" or "320 KB" (cloud.js `fbkSize`).
pub fn size_text(n: u64) -> String {
    if n >= 1_048_576 { format!("{:.1} MB", n as f64 / 1_048_576.0) } else { format!("{} KB", ((n as f64 / 1024.0).round() as u64).max(1)) }
}

/// A long name loses its middle: file names differ at their end.
pub fn mid(name: &str, n: usize) -> String {
    let c: Vec<char> = name.chars().collect();
    if c.len() <= n {
        return name.to_owned();
    }
    let tail = c.len().min((n as f32 * 0.72).round() as usize);
    c[..n - 1 - tail.min(n - 1)].iter().collect::<String>() + "…" + &c[c.len() - tail..].iter().collect::<String>()
}

/// A file's type from its name's end, in capitals ("PNG"), empty when it has none.
pub fn type_of(name: &str) -> String {
    if name.contains('.') { name.rsplit('.').next().unwrap_or_default().to_uppercase() } else { String::new() }
}

pub fn machine() -> &'static str {
    if cfg!(windows) { "PC" } else { "Mac" }
}

/// An API or app error code as a friendly line: `errors.<code>`, else the generic one (cloud.js `errMsg`).
pub fn err_msg(code: &str) -> String {
    let key = format!("errors.{code}");
    let found = tp(&key, &[("machine", machine())]);
    if code.is_empty() || found == key { t("common.error.generic") } else { found }
}

/// The same for the places that know a ban's end (`feedback_banned`) (cloud.js `errorText`).
pub fn error_text(code: &str, until: Option<&str>) -> String {
    if code == "feedback_banned" {
        return match until.map(long_date).filter(|d| !d.is_empty()) {
            Some(d) => tp("errors.feedback_banned.until", &[("date", &d)]),
            None => t("errors.feedback_banned"),
        };
    }
    err_msg(code)
}

/// "Dec 11, 2026 · 15:20", or empty for no date.
pub fn long_date(iso: &str) -> String {
    use chrono::{Local, TimeZone, Timelike};
    let Some(ms) = crate::common::iso_ms(iso) else { return String::new() };
    let Some(d) = Local.timestamp_millis_opt(ms as i64).single() else { return String::new() };
    format!("{} · {:02}:{:02}", ui::fmt::day_year(d.date_naive()), d.hour(), d.minute())
}

/// The restrictions window's date (cloud.js `longDate`): "January 2, 2027 at 2:10 AM", in Turkish "2 Ocak 2027 2:10" (Intl writes the hour without a zero).
pub fn sx_date(iso: &str) -> String {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    const TR: [&str; 12] = ["Ocak", "\u{15e}ubat", "Mart", "Nisan", "May\u{131}s", "Haziran", "Temmuz", "A\u{11f}ustos", "Eyl\u{fc}l", "Ekim", "Kas\u{131}m", "Aral\u{131}k"];
    const EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let Some(ms) = crate::common::iso_ms(iso) else { return String::new() };
    let Some(d) = Local.timestamp_millis_opt(ms as i64).single() else { return String::new() };
    let m = d.month0() as usize;
    if orbiterm_base::i18n::lang() == "tr" {
        return format!("{} {} {} {}:{:02}", d.day(), TR[m], d.year(), d.hour(), d.minute());
    }
    let (pm, h) = d.hour12();
    format!("{} {}, {} at {}:{:02} {}", EN[m], d.day(), d.year(), h, d.minute(), if pm { "PM" } else { "AM" })
}

/// A text with one `{name}` that is drawn in an element of its own (a bold file name, a key): the text before, the element,
/// the text after. The cut is made where the value stood.
pub fn with_piece(key: &str, name: &str, params: &[(&str, &str)], piece: impl IntoElement) -> Div {
    let mark = format!("\u{1}{name}\u{1}");
    let mut all = params.to_vec();
    all.push((name, &mark));
    let text = tp(key, &all);
    let mut parts = text.splitn(2, mark.as_str());
    let before = parts.next().unwrap_or_default().to_owned();
    let after = parts.next().unwrap_or_default().to_owned();
    div().flex().flex_wrap().items_center().child(before).child(piece).child(div().min_w_0().overflow_hidden().text_ellipsis().child(after))
}

/// The window's title bar: the three lights (only the red one does anything), the icon and the name.
pub fn title_bar(icon: &'static str, name: String, close: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) -> Div {
    if hand::own() {
        let close = hand::window_close("light-close").aria_label(t("common.close")).tooltip(ui::tip(t("common.close"))).on_click(move |_, window, cx| close(window, cx));
        let icon = ui::picture(icon).size(cpx(16.0)).text_color(hand::on()).into_any_element();
        return hand::window_title(Some(close), Some(icon), &name, None);
    }
    // Their signs show while the pointer is over any of them.
    let light = |color: u32, sign: &'static str| {
        div()
            .flex_none()
            .size(cpx(12.0))
            .rounded_full()
            .bg(rgb(color))
            .border(px(0.5))
            .border_color(black().opacity(0.35))
            .cursor(ui::shape::pointer())
            .child(div().size_full().flex().items_center().justify_center().text_size(cpx(9.0)).font_weight(FontWeight::BOLD).text_color(transparent_black()).group_hover("lights", |s| s.text_color(black().opacity(0.6))).child(sign))
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(cpx(9.0))
        .h(cpx(34.0))
        .px(cpx(14.0))
        .relative()
        .rounded_t(cpx(12.0))
        .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.0), 1.0)))
        // `repeating-linear-gradient(90deg, glow .07 0 1px, transparent 1px 18px)`.
        .child(ui::chrome::title_grid(cpx(1.0)))
        .child(
            div()
                .flex()
                .group("lights")
                .gap(cpx(8.0))
                .mr(cpx(4.0))
                .child(
                    light(0xff5f57, "\u{d7}")
                        .id("light-close")
                        .aria_label(t("common.close"))
                        .tooltip(ui::tip(t("common.close")))
                        .on_click(move |_, window, cx| close(window, cx)),
                )
                .child(light(0xfebc2e, "\u{2013}"))
                .child(light(0x28c840, "+")),
        )
        .child(shining(icon, 16.0, 6.0, 0.8, cx))
        .child(ui::shape::spaced(&crate::common::upper(&name), 0.14).text_color(c("hi")).font_weight(FontWeight::BOLD))
}
