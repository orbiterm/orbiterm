//! The small pieces the inbox is drawn with: the pill buttons, the picture tiles, the eyebrow, text with links.

use super::hooks;
use super::items::Who;
use crate::common::{drawing, hex, letter, upper};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{c, ca, em, icon, icons, mono, pictures};
use std::time::Duration;

/// The developer's avatar: the app's logo in a dark round tile (`.nf-ic-dev`). `img` is the logo's side in em.
pub fn dev_avatar(size: f32, img_side: f32, cx: &mut App) -> Div {
    tile(size, size / 2.0, rgb(0x3a1d08).into(), rgb(0x140a03).into())
        .border_1()
        .border_color(ca("accent", 0.45))
        .children(crate::chrome::logo(cx).map(|l| img(l).size(em(img_side)).flex_none()))
}

/// A tile with a gradient of one colour: the avatars, the level, the version.
pub fn tile(size: f32, round: f32, from: Hsla, to: Hsla) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(em(size))
        .rounded(em(round))
        .overflow_hidden()
        .bg(linear_gradient(135.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0)))
}

/// A person's picture on a tile in their rank's colour, the first letter until the picture is there.
pub fn av_tile(w: &Who, size: f32, cx: &mut App) -> Div {
    let pic = w.avatar.as_deref().and_then(|u| pictures::picture(u, (size * 32.0) as u32, cx));
    tile(size, 0.5, w.rc.opacity(0.7), w.rc.opacity(0.25))
        .text_color(c("hi"))
        .font_weight(FontWeight::BOLD)
        .text_size(em(size * 0.4))
        .child(letter(&w.name))
        .when_some(pic, |d, p| d.child(img(p).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)))
}

/// A small round sticker on a picture's corner.
pub fn sub(inner: impl IntoElement) -> Div {
    div()
        .absolute()
        .right(em(-0.31))
        .bottom(em(-0.31))
        .flex()
        .items_center()
        .justify_center()
        .size(em(1.375))
        .rounded_full()
        .bg(c("panel"))
        .border_2()
        .border_color(c("panel"))
        .text_size(em(0.75))
        .child(inner)
}

/// A badge's picture: the app's art when it gave one, else a plain hexagon in the badge's colour.
pub fn art(id: &str, tier: i64, side: f32, cx: &mut App) -> AnyElement {
    let h = hooks::get(cx);
    match h.badge_art.clone() {
        Some(f) => f(id, tier, side, cx),
        None => {
            let k = super::items::metal(id, tier, cx);
            div().flex().items_center().justify_center().size(em(side)).child(icon(icons::HEX, side * 0.85, k)).into_any_element()
        }
    }
}

/// A pill button: the loud one is filled with the accent, the other one is glass. notes.css's `.nf-btn` comes after the inbox's
/// and wins its font size (0.9 of the dashboard's em), padding, border and corners; the inbox keeps the height, the weight,
/// the fills and the shadows.
pub fn pill_btn(id: impl Into<ElementId>, label: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    let label = label.into();
    let z = orbiterm_ui::scope::zoom();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(5.0 * z))
        .h(em(2.25))
        .min_w(px(28.0 * z))
        .px(px(10.0 * z))
        .rounded(px(6.0 * z))
        .border_1()
        .border_color(ca("accent", 0.32))
        .cursor_pointer()
        .whitespace_nowrap()
        .font_weight(FontWeight(650.0))
        .aria_label(label.clone())
        .map(|d| {
            if primary {
                d.bg(linear_gradient(180.0, linear_color_stop(Hsla::from(rgb(0xff9a2a)), 0.0), linear_color_stop(c("accent"), 1.0)))
                    .text_color(c("ink"))
                    .shadow(vec![BoxShadow { color: ca("accent", 0.3), offset: point(px(0.0), px(6.0 * z)), blur_radius: px(16.0 * z), spread_radius: px(0.0), inset: false }])
                    .hover(|s| s.opacity(0.92))
            } else {
                d.bg(ca("glass-top", 0.55)).text_color(c("txt")).hover(|s| s.bg(ca("glass-top", 0.8)).text_color(c("hi")).border_color(ca("accent", 0.6)))
            }
        })
        .child(orbiterm_ui::scope::fs(div().text_size(em(0.9)).child(label)))
}

/// The "N new" pill over the list (`.nf-fresh`).
pub fn fresh_pill(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(em(0.375))
        .h(em(1.75))
        .px(em(0.875))
        .rounded_full()
        .cursor_pointer()
        .whitespace_nowrap()
        .text_size(em(0.75))
        .font_weight(FontWeight::BOLD)
        .aria_label(label.clone())
        .bg(linear_gradient(180.0, linear_color_stop(Hsla::from(rgb(0xff9a2a)), 0.0), linear_color_stop(c("accent"), 1.0)))
        .text_color(c("ink"))
        .hover(|s| s.opacity(0.92))
        .child(label)
}

/// The small caps line over a sheet: its kind at the left, its time at the right.
pub fn eyebrow(label: &str, at: f64, k: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(em(0.5))
        .child(div().text_color(k).font_family(mono()).font_weight(FontWeight::BOLD).text_size(em(0.69)).child(upper(label)))
        .child(div().flex_1())
        .when(at > 0.0, |d| d.child(div().text_color(c("txt3")).text_size(em(0.75)).child(super::items::full_time(at))))
}

/// A small heading inside a sheet.
pub fn h_small(text: impl Into<SharedString>) -> Div {
    div().mt(em(2.0)).mb(em(0.75)).text_color(c("txt3")).text_size(em(0.69)).font_weight(FontWeight::BOLD).child(upper(&text.into()))
}

/// A pale pill with a note: "Rare", "Installed".
pub fn note_pill(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().flex().flex_none().items_center().h(em(1.5)).px(em(0.625)).rounded_full().border_1().border_color(color.opacity(0.4)).bg(color.opacity(0.12)).text_color(color).text_size(em(0.75)).font_weight(FontWeight::BOLD).child(text.into())
}

/// A card as the sheets use: raised a little, with a hairline.
pub fn raised() -> Div {
    div().rounded(em(1.0)).bg(rgba(0xfff4e609)).border_1().border_color(ca("accent", 0.14))
}

/// A light in the middle of a dark plate, as the sheets' heroes have it: `k` fades out towards the edges.
pub fn glow(k: Hsla, strength: f32, ground: Hsla) -> Img {
    let (k, ground) = (hex(k), hex(ground));
    drawing(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="256" viewBox="0 0 640 256"><defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="translate(320 118) scale(371 184)"><stop offset="0" stop-color="{k}" stop-opacity="{strength}"/><stop offset=".58" stop-color="{k}" stop-opacity="{}"/><stop offset="1" stop-color="{k}" stop-opacity="0"/></radialGradient></defs><rect width="640" height="256" fill="{ground}"/><rect width="640" height="256" fill="url(#g)"/></svg>"##,
        strength / 6.0
    ))
    .absolute()
    .inset_0()
    .size_full()
    .rounded(em(1.25))
    .object_fit(ObjectFit::Fill)
}

/// The way from one picture to another: a dashed bow with a head.
pub fn bow() -> Img {
    let k = hex(c("accent-soft"));
    drawing(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="80" viewBox="0 0 72 40"><g fill="none" stroke="{k}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path stroke-dasharray="3 4" d="M4 30C20 4 52 4 68 30"/><path d="M62 24l6 6-8 2"/></g></svg>"##)).w(em(4.5)).h(em(2.5))
}

/// The hero of a badge's or a level's sheet: what it is, landing on its own light the first time, a shine crossing it once.
pub fn hero(id: &str, k: Hsla, what: impl IntoElement) -> Div {
    let play = |part: &str| ElementId::from(SharedString::from(format!("hero-{part}-{id}")));
    div()
        .relative()
        .h(em(16.0))
        .mt(em(1.25))
        .rounded(em(1.25))
        .overflow_hidden()
        .child(glow(k, 0.42, rgb(0x0d0805).into()))
        .child(
            div().absolute().inset_0().flex().items_center().justify_center().child(what).with_animation(play("land"), Animation::new(Duration::from_millis(420)).with_easing(ease_out_quint()), |d, t| {
                d.opacity(t).top(em(1.0 - t))
            }),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(0.3))
                .bg(linear_gradient(100.0, linear_color_stop(transparent_black(), 0.0), linear_color_stop(hsla(0.12, 1.0, 0.96, 0.14), 1.0)))
                .with_animation(play("shine"), Animation::new(Duration::from_millis(900)).with_easing(ease_in_out), |d, t| d.left(relative(-0.3 + 1.6 * t)).opacity(if t < 1.0 { 1.0 } else { 0.0 })),
        )
        .child(div().absolute().inset_0().rounded(em(1.25)).border_1().border_color(k.opacity(0.45)))
}

/// The empty inbox's drawing: a small planet with the bell on it, its ring and an ember on the ring.
pub fn orbit(offline: bool) -> Img {
    let (k, soft) = (hex(c("accent")), hex(c("accent-soft")));
    let mark = if offline {
        r#"<path d="M7 18.5h10.5a4 4 0 0 0 .6-7.95A6 6 0 0 0 6.6 9.1 4.75 4.75 0 0 0 7 18.5z"/><path d="M4 4l16 16"/>"#
    } else {
        r#"<path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15z"/><path d="M10 20.5a2 2 0 0 0 4 0"/>"#
    };
    drawing(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="336" viewBox="0 0 160 112"><defs><radialGradient id="p" cx=".4" cy=".32" r=".7"><stop offset="0" stop-color="#ffe2b0"/><stop offset=".45" stop-color="#ffa53a"/><stop offset="1" stop-color="#b8420a"/></radialGradient><radialGradient id="g"><stop offset="0" stop-color="{k}" stop-opacity=".2"/><stop offset="1" stop-color="{k}" stop-opacity="0"/></radialGradient><radialGradient id="e"><stop offset="0" stop-color="#ffb057" stop-opacity=".9"/><stop offset="1" stop-color="#f88008" stop-opacity="0"/></radialGradient></defs><ellipse cx="80" cy="56" rx="80" ry="56" fill="url(#g)"/><g fill="none" stroke-width=".8"><ellipse cx="80" cy="56" rx="78" ry="30" stroke="{k}" stroke-opacity=".16" stroke-dasharray="1.5 4"/><ellipse cx="80" cy="56" rx="72" ry="24" stroke="{k}" stroke-opacity=".4"/></g><circle cx="80" cy="56" r="22" fill="url(#p)"/><path d="M8 56a72 24 0 0 0 144 0" fill="none" stroke="{soft}" stroke-opacity=".55" stroke-width=".8"/><g transform="translate(68 44)" fill="none" stroke="#1a0d00" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{mark}</g><circle cx="132" cy="39.5" r="8" fill="url(#e)"/><circle cx="132" cy="39.5" r="3" fill="#fff1c2"/></svg>"##
    ))
    .w(em(16.0))
    .h(em(11.2))
}

/// The plate the server marks an admin with.
pub fn admin_mark() -> Div {
    div().flex_none().px(em(0.35)).rounded(em(0.2)).bg(ca("red", 0.18)).border_1().border_color(ca("red", 0.5)).text_color(c("red")).font_family(mono()).text_size(em(0.65)).font_weight(FontWeight::BOLD).child("root #")
}

/// A shared env's project tile, in one of its five looks (EnvKit): dashed and hollow while it isn't yours yet.
pub fn env_tile(id: &str, title: &str, size: f32, waiting: bool) -> Div {
    let (from, to) = [("accent-soft", "accent"), ("a11", "a3"), ("a7", "a6"), ("a13", "a5"), ("a10", "a2")][orbiterm_env::kit::tile_variant(id)];
    let letter = div().font_weight(FontWeight::EXTRA_BOLD).text_size(em(size * 0.46)).child(letter(title));
    if waiting {
        return div().flex().flex_none().items_center().justify_center().size(em(size)).rounded(em(size * 0.26)).border_1().border_dashed().border_color(ca("accent-soft", 0.7)).text_color(c("accent-soft")).child(letter);
    }
    tile(size, size * 0.26, c(from), c(to)).text_color(c("ink")).child(letter)
}
