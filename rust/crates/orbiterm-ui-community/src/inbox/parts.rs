//! The small pieces the inbox is drawn with: the lights, the pill buttons, the picture tiles, the eyebrow, the headings.

use super::hooks;
use super::items::Who;
use crate::common::{letter, upper};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::glow::glow;
use orbiterm_ui::gradient::{self, Far};
use orbiterm_ui::hand::{self, Looks, Pieces, either};
use orbiterm_ui::motion::ms;
use orbiterm_ui::pictures::{logo_glowing, picture};
use orbiterm_ui::shape::{spaced, tabular};
use orbiterm_ui::{c, ca, em, icon, icons, lit};

/// The signs of the pills and chips, the bubble on a comment's picture, and what an env's invite is marked with.
pub const CHECK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none" stroke="#000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 6.3l2.3 2.2 4.7-5"/></svg>"##;
pub const STAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path d="M6 .8l1.55 3.4 3.7.4-2.77 2.5.78 3.65L6 8.9 2.74 10.75l.78-3.65L.75 4.6l3.7-.4z"/></svg>"##;
pub const STAR_LINE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none" stroke="#000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M6 .8l1.55 3.4 3.7.4-2.77 2.5.78 3.65L6 8.9 2.74 10.75l.78-3.65L.75 4.6l3.7-.4z"/></svg>"##;
pub const BUBBLE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3h10a1.5 1.5 0 0 1 1.5 1.5v5.5A1.5 1.5 0 0 1 13 11.5H8.2L5 14v-2.5H3A1.5 1.5 0 0 1 1.5 10V4.5A1.5 1.5 0 0 1 3 3z"/></svg>"##;
pub const SHARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="8.2" cy="12" r="3"/><path d="M11.2 12h8.3M16.6 12v2.6M19.5 12v3"/><path d="M4.2 7.3A9.2 9.2 0 0 1 18.6 5.4"/><path d="M18.9 2.6v3h-3"/><path d="M19.8 16.7A9.2 9.2 0 0 1 5.4 18.6"/><path d="M5.1 21.4v-3h3"/></svg>"##;
pub const PAPER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M14 3H7.5A2.5 2.5 0 0 0 5 5.5v13A2.5 2.5 0 0 0 7.5 21h9a2.5 2.5 0 0 0 2.5-2.5V8z"/><path d="M14 3v3.5A1.5 1.5 0 0 0 15.5 8H19"/></svg>"##;
pub const LOCK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="10.5" width="14" height="10.5" rx="2.6"/><path d="M8.2 10.5V7.8a3.8 3.8 0 0 1 7.6 0v2.7"/><path d="M12 14.6v2.4"/></svg>"##;

/// A css pixel of the page, whose rem is 16 of them.
pub fn u(px: f32) -> Rems {
    em(px / 16.0)
}

/// The corners of a kit picture, which counts in the window's own em.
fn corner(px: f32) -> f32 {
    px * orbiterm_ui::TEXT / 16.0
}

/// A shadow or a light in css pixels, `down` under what casts it.
pub fn shade(color: Hsla, down: f32, blur: f32) -> BoxShadow {
    let z = orbiterm_ui::scope::zoom();
    BoxShadow { color, offset: point(px(0.0), px(down * z)), blur_radius: px(blur * z), spread_radius: px(0.0), inset: false }
}

/// `inset 0 0 0 1px`: an edge that takes no room.
pub fn edge(color: Hsla) -> BoxShadow {
    BoxShadow { spread_radius: px(orbiterm_ui::scope::zoom()), inset: true, ..shade(color, 0.0, 0.0) }
}

/// `inset 0 1px 0`: light along the upper edge (`-1`: the lower one).
pub fn line_in(color: Hsla, down: f32) -> BoxShadow {
    BoxShadow { inset: true, ..shade(color, down, 0.0) }
}

/// The warm white the page's glass and its cards are lit with.
pub fn warm_white(alpha: f32) -> Hsla {
    Hsla::from(rgb(0xfff4e6)).opacity(alpha)
}

pub fn dark() -> Hsla {
    rgb(0x1a0d00).into()
}

/// A dot in the accent with its light; a small square in the two themes that have a hand of their own.
pub fn dot(side: f32, light: f32) -> Div {
    if hand::own() {
        return div().flex_none().size(em(side)).bg(c("warn"));
    }
    div().flex_none().size(em(side)).rounded_full().bg(c("accent")).shadow(vec![shade(ca("accent", light), 0.0, side * 16.0)])
}

/// The developer's avatar: the app's logo in a dark round tile (`.nf-ic-dev`), the logo `wide` em wide.
pub fn dev_avatar(side: f32, wide: f32) -> Div {
    if hand::own() {
        return framed(side, orbiterm_ui::line()).children(logo_glowing(wide * 16.0 * 320.0 / 404.0, 4.0, 0.5, u));
    }
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(em(side))
        .rounded_full()
        .shadow(vec![shade(rgba(0xff880038).into(), 0.0, 12.0)])
        .child(gradient::radial((0.5, 0.35), Far::Corner, vec![(0.0, rgb(0x3a1d08).into()), (1.0, rgb(0x140a03).into())], corner(side * 8.0)))
        .child(div().absolute().inset_0().rounded_full().shadow(vec![edge(orbiterm_ui::hand::rim(0.45))]))
        .children(logo_glowing(wide * 16.0 * 320.0 / 404.0, 4.0, 0.5, u).map(|l| l.relative()))
}

/// A tile of one colour that ends dark, lit from above: a level, the weekly goal.
pub fn metal_tile(k: Hsla) -> Div {
    if hand::own() {
        return framed(2.5, k);
    }
    let half = c("panel").blend(k.opacity(0.55));
    glossy(&[(k, 0.0), (half, 0.7), (rgb(0x3c1905).into(), 1.0)], vec![line_in(white().opacity(0.4), 1.0)], k.opacity(0.3))
}

/// The two themes' tile: a thin square frame in a colour, what stands in it is in the same.
fn framed(side: f32, k: Hsla) -> Div {
    div().relative().flex().flex_none().items_center().justify_center().size(em(side)).border_1().border_color(k).text_color(k).font_weight(FontWeight::BOLD)
}

/// The version's: molten metal.
pub fn version_tile(version: &str) -> Div {
    if hand::own() {
        return framed(2.5, c("accent")).text_size(u(13.0)).child(version.to_owned());
    }
    let stops = [(0xffe08a, 0.0), (0xffb057, 0.28), (0xf88008, 0.62), (0xb83c00, 1.0)].map(|(k, at)| (Hsla::from(rgb(k)), at));
    glossy(&stops, vec![line_in(black().opacity(0.25), -1.0), line_in(white().opacity(0.45), 1.0)], rgba(0xf880084d).into())
        .text_size(u(13.0))
        .child(div().relative().child(spaced(version, -0.03)))
}

fn glossy(stops: &[(Hsla, f32)], lights: Vec<BoxShadow>, under: Hsla) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(em(2.5))
        .rounded(em(0.75))
        .text_color(dark())
        .font_weight(FontWeight::EXTRA_BOLD)
        .font_features(tabular())
        .shadow(vec![shade(under, 4.0, 12.0)])
        .child(gradient::ground(155.0, stops, em(0.75)))
        .child(div().absolute().inset_0().rounded(em(0.75)).shadow(lights))
}

/// Your place in a week that is over, in its medal's metal (`.nf-ic-week`).
pub fn week_tile(place: i64) -> Div {
    let k = match place {
        1 => rgb(0xf2b93b).into(),
        2 => rgb(0xc7d0d8).into(),
        3 => rgb(0xc98a55).into(),
        _ => c("amber"),
    };
    if hand::own() {
        let k = match place {
            2 => rgb(0xc9c4d8).into(),
            3 => c("warn"),
            _ => c("amber"),
        };
        return framed(2.5, k).font_family(orbiterm_ui::sysmono()).text_size(u(13.0)).child(format!("#{place}"));
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(em(2.5))
        .rounded(em(0.75))
        .bg(linear_gradient(180.0, linear_color_stop(k.opacity(0.32), 0.0), linear_color_stop(k.opacity(0.08), 1.0)))
        .shadow(vec![edge(k.opacity(0.5)), line_in(white().opacity(0.24), 1.0)])
        .text_color(k)
        .font_family(orbiterm_ui::sysmono())
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_size(u(13.0))
        .child(spaced(&format!("#{place}"), -0.02))
}

/// A person's picture on a tile in their rank's colour, the first letter until the picture is there: its side, its corners
/// and its letter's size in css pixels.
pub fn av_tile(w: &Who, side: f32, round: f32, text: f32, cx: &mut App) -> Div {
    let photo = w.avatar.as_deref().and_then(|a| picture(a, (side * 2.0) as u32, cx));
    if hand::own() {
        let tile = framed(side / 16.0, w.rc).text_size(u(text));
        return match photo {
            Some(p) => tile.child(img(p).size_full().object_fit(ObjectFit::Cover)),
            None => tile.child(letter(&w.name)),
        };
    }
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(side))
        .rounded(u(round))
        .bg(linear_gradient(135.0, linear_color_stop(w.rc.opacity(0.7), 0.0), linear_color_stop(w.rc.opacity(0.25), 1.0)))
        .text_color(c("hi"))
        .font_weight(FontWeight::BOLD)
        .text_size(u(text))
        .map(|d| match photo {
            Some(p) => d.child(img(p).size_full().rounded(u(round)).object_fit(ObjectFit::Cover)),
            None => d.child(glow(letter(&w.name), 2.0, black().opacity(0.5)).down(1.0)),
        })
}

/// A small round sticker on a picture's corner, cut out of it.
pub fn sub(inner: impl IntoElement) -> Div {
    if hand::own() {
        return div().absolute().right(u(-5.0)).bottom(u(-5.0)).flex().items_center().justify_center().size(u(20.0)).text_color(c("amber")).child(inner);
    }
    div()
        .absolute()
        .right(u(-7.0))
        .bottom(u(-7.0))
        .flex()
        .items_center()
        .justify_center()
        .size(u(26.0))
        .rounded_full()
        .bg(c("panel"))
        .text_size(em(0.75))
        .child(inner)
}

/// A badge's picture: the app's art when it gave one, else a plain hexagon in the badge's colour.
pub fn art(id: &str, tier: i64, side: f32, cx: &mut App) -> AnyElement {
    art_lit(id, tier, side, None, cx)
}

/// The same with a light of its metal round it, `(css pixels, strength)`.
pub fn art_lit(id: &str, tier: i64, side: f32, light: Option<(f32, f32)>, cx: &mut App) -> AnyElement {
    match hooks::get(cx).badge_art.clone() {
        Some(f) => f(id, tier, side, light, cx),
        None => {
            let k = super::items::metal(id, tier, cx);
            div().flex().items_center().justify_center().size(em(side)).child(icon(icons::HEX, side * 0.85, k)).into_any_element()
        }
    }
}

/// Which way a pill button looks.
#[derive(Clone, Copy, PartialEq)]
pub enum Pill {
    /// The one thing to do: filled with the accent.
    Main,
    Glass,
    /// "Message" on a friend's moment: lower, no ground of its own.
    Say,
}

/// A pill button. notes.css's `.nf-btn` comes after the inbox's and wins its font (0.9 of the dashboard's em, plain), padding,
/// border and corners; the inbox keeps the height, the fills and the shadows.
pub fn pill_btn(id: impl Into<ElementId>, label: impl Into<SharedString>, look: Pill) -> Stateful<Div> {
    pill(id.into(), label.into(), look, 1.0).cursor_pointer()
}

/// The same while it can't be pressed: all of it at 0.6, its letters too without the ground shining through them.
pub fn pill_off(id: impl Into<ElementId>, label: impl Into<SharedString>, look: Pill) -> Stateful<Div> {
    pill(id.into(), label.into(), look, 0.6).cursor_default()
}

fn pill(id: ElementId, label: SharedString, look: Pill, k: f32) -> Stateful<Div> {
    let (warm, ink) = (Hsla::from(rgb(0xffecd6)), c(if look == Pill::Main { "ink" } else { "txt" }));
    if hand::own() {
        let main = look == Pill::Main;
        let button = div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(u(5.0))
            .h(em(if look == Pill::Say { 2.0 } else { 2.25 }))
            .px(u(if look == Pill::Say { 10.0 } else { 18.0 }))
            .whitespace_nowrap()
            .aria_label(label.clone())
            .text_color(c("txt2"))
            .font_weight(FontWeight::BOLD)
            .child(orbiterm_ui::scope::fs(div().relative().text_size(em(0.9)).child(label)));
        return if k < 1.0 {
            hand::resting(button)
        } else if main {
            button.as_main_key().hover(|s| s.as_main_key_over())
        } else {
            button.as_key().hover(|s| s.as_key_over())
        };
    }
    // Inside the border, as css draws an inset light.
    let inner = div().absolute().inset_0().rounded(u(5.0)).shadow(match look {
        Pill::Main => vec![line_in(Hsla::from(rgb(0xfff0d2)).opacity(0.5 * k), 1.0)],
        Pill::Glass => vec![edge(warm.opacity(0.08 * k)), line_in(warm.opacity(0.12 * k), 1.0)],
        Pill::Say => vec![edge(warm.opacity(0.1 * k)), line_in(warm.opacity(0.12 * k), 1.0)],
    });
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(u(5.0))
        .h(em(if look == Pill::Say { 2.0 } else { 2.25 }))
        .min_w(u(28.0))
        .px(u(10.0))
        .rounded(u(6.0))
        .border_1()
        .border_color(orbiterm_ui::hand::rim(0.32 * k))
        .whitespace_nowrap()
        .aria_label(label.clone())
        .text_color(orbiterm_ui::mix(c("panel"), ink, k))
        .transition(ms(120).only(&[Fading::Background]).gradients().calm())
        .when(k == 1.0, |d| {
            d.hover(move |s| s.border_color(orbiterm_ui::hand::rim(0.6)).text_color(c("hi")).bg(match look {
                Pill::Main => molten(1.08, 1.0),
                Pill::Glass => ca("glass-top", 0.8).into(),
                Pill::Say => ca("accent", 0.2).into(),
            }))
        })
        .map(|d| match look {
            Pill::Main => d.bg(molten(1.0, k)).shadow(vec![shade(ca("accent", 0.3 * k), 6.0, 16.0)]),
            Pill::Glass => d.bg(ca("glass-top", 0.55 * k)),
            Pill::Say => d,
        })
        .child(inner)
        .child(orbiterm_ui::scope::fs(div().relative().text_size(em(0.9)).child(label)))
}

/// The ground of what is filled with the accent, `k` times as bright and `there` strong.
fn molten(k: f32, there: f32) -> Background {
    let at = |color: Hsla, at: f32| linear_color_stop(lit(color, k).opacity(there), at);
    linear_gradient(180.0, at(rgb(0xff9a2a).into(), 0.0), at(c("accent"), 1.0))
}

/// The "N new" pill over the list (`.nf-fresh`).
pub fn fresh_pill(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .occlude()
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
        .map(|d| match hand::own() {
            true => d.as_sheet(orbiterm_ui::line()).text_color(c("accent")).hover(|s| s.text_color(hand::on())),
            false => d.bg(molten(1.0, 1.0)).shadow(vec![shade(ca("accent", 0.35), 6.0, 16.0), line_in(Hsla::from(rgb(0xfff0d2)).opacity(0.5), 1.0)]).text_color(c("ink")),
        })
        .child(label)
}

/// The small caps line over a sheet: its kind at the left, its time at the right.
pub fn eyebrow(label: &str, at: f64, k: Hsla) -> Div {
    if let Some(name) = hand::section(&upper(label)) {
        return div().flex().items_center().text_size(u(12.0)).child(name).when(at > 0.0, |d| d.child(time(at)));
    }
    div()
        .flex()
        .items_center()
        .gap(em(0.5))
        .line_height(relative(1.0))
        .child(spaced(&upper(label), 0.14).text_color(k).font_family(orbiterm_ui::sysmono()).font_weight(FontWeight::BOLD).text_size(u(11.0)))
        .when(at > 0.0, |d| d.child(time(at).font_weight(FontWeight::MEDIUM)))
}

/// When it came, at the right end of its line.
pub fn time(at: f64) -> Div {
    div().ml_auto().text_color(c("txt3")).text_size(em(0.75)).font_features(tabular()).child(super::items::full_time(at))
}

/// A small heading inside a sheet.
pub fn h_small(text: &str) -> Div {
    if let Some(name) = hand::section(&upper(text)) {
        return div().mt(em(2.0)).mb(em(0.75)).text_size(u(12.0)).child(name);
    }
    div().mt(em(2.0)).mb(em(0.75)).text_color(c("txt3")).text_size(u(11.0)).font_weight(FontWeight::BOLD).child(spaced(&upper(text), 0.12))
}

/// A heading of a sheet, its letters `by` em closer: words that wrap, each piece in its colour.
pub fn heading(pieces: &[(&str, Hsla)], by: f32) -> Div {
    let words = pieces.iter().flat_map(|(text, k)| text.split_inclusive(' ').map(|word| spaced(word, either(by, 0.0)).text_color(*k)));
    div().flex().flex_wrap().font_weight(FontWeight(either(750.0, 700.0))).children(words)
}

/// A pale pill with a note: "Rare", "Installed", its sign first.
pub fn note_pill(sign: Option<&'static str>, text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(5.0))
        .h(em(1.5))
        .px(em(0.625))
        .rounded_full()
        .bg(color.opacity(0.12))
        .shadow(vec![edge(color.opacity(0.4))])
        .text_color(color)
        .text_size(em(0.75))
        .font_weight(FontWeight::BOLD)
        .when(hand::own(), |d| d.shadow(Vec::new()).as_word(color))
        .children(sign.map(|s| icon(s, either(0.75, 8.0 / orbiterm_ui::TEXT), color)))
        .child(text.into())
}

/// A card as the sheets use, in a thin edge of this colour: raised a little, lit from above.
pub fn raised(round: f32, line: Hsla) -> Div {
    if hand::own() {
        return div().border_1().border_color(orbiterm_ui::hair());
    }
    div().rounded(em(round)).bg(warm_white(0.035)).shadow(vec![edge(line), line_in(warm_white(0.07), 1.0)])
}
