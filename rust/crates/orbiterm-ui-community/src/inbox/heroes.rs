//! The inbox's pictures: the plate a badge or a level lands on, the version's molten numerals, an invite handed over, the
//! empty inbox's planet.

use super::hooks;
use super::items::Who;
use super::parts::*;
use crate::common::{drawing, hex, letter};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::ease::bezier;
use orbiterm_ui::gradient::{self, Far};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::{sans, spaced};
use orbiterm_ui::{c, ca, em};
use std::time::Duration;

/// css `cubic-bezier(.22, 1, .36, 1)`, how everything here comes in.
pub fn out(t: f32) -> f32 {
    bezier(0.22, 1.0, 0.36, 1.0, t)
}

/// The hero of a badge's or a level's sheet: what it is, landing on its own light, a shine crossing it once. `fire`: flames
/// rise behind it, the hottest ones when true.
pub fn hero(id: &str, k: Hsla, what: impl IntoElement, fire: Option<bool>) -> Div {
    let play = |part: &str| ElementId::from(SharedString::from(format!("hero-{part}-{id}")));
    let light = vec![(0.0, k.opacity(0.42)), (0.58, k.opacity(0.07)), (1.0, rgba(0x0a0603e6).into())];
    let land = Animation::new(Duration::from_millis(540)).with_easing(out);
    if hand::own() {
        let what = div().absolute().inset_0().flex().items_center().justify_center().child(what);
        return div()
            .relative()
            .h(em(16.0))
            .mt(em(1.25))
            .overflow_hidden()
            .bg(c("bg"))
            .border_1()
            .border_color(k.opacity(0.7))
            .children(fire.map(|hot| div().absolute().inset_0().child(orbiterm_flame::flame(play("fire"), hot, 60.0, 9.0).life(2600.0))))
            .child(what.with_animation(play("land"), land, |d, t| d.opacity(t.min(1.0)).top(em(0.6 - t)).bottom(em(t - 0.6))));
    }
    let shine = Animation::new(Duration::from_millis(1150)).with_easing(|t| out(((t * 1.15 - 0.25) / 0.9).clamp(0.0, 1.0)));
    div()
        .relative()
        .h(em(16.0))
        .mt(em(1.25))
        .rounded(em(1.25))
        .overflow_hidden()
        .bg(rgb(0x0d0805))
        .shadow(vec![shade(black().opacity(0.45), 16.0, 40.0)])
        .child(gradient::radial((0.5, 0.46), Far::Parts(0.58, 0.72), light, 20.0 * orbiterm_ui::TEXT / 16.0))
        .child(div().absolute().inset_0().rounded(em(1.25)).shadow(vec![line_in(white().opacity(0.08), 1.0), edge(k.opacity(0.45))]))
        .children(fire.map(|hot| div().absolute().inset_0().child(orbiterm_flame::flame(play("fire"), hot, 60.0, 9.0).life(2600.0))))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(what)
                .with_animation(play("land"), land, |d, t| d.opacity(t.min(1.0)).top(em(0.6 - t)).bottom(em(t - 0.6))),
        )
        .child(div().absolute().top_0().size_full().child(shine_light()).with_animation(play("shine"), shine, |d, t| d.left(relative(2.0 * t - 1.0)).opacity(if t < 1.0 { 1.0 } else { 0.0 })))
}

/// `linear-gradient(105deg, transparent 38%, warm white 50%, transparent 62%)`.
fn shine_light() -> Img {
    drawing(r##"<svg xmlns="http://www.w3.org/2000/svg" width="656" height="256" viewBox="0 0 656 256" preserveAspectRatio="none"><defs><linearGradient id="l" gradientUnits="userSpaceOnUse" x1="-10" y1="37.4" x2="666" y2="218.6"><stop offset=".38" stop-color="#fffaeb" stop-opacity="0"/><stop offset=".5" stop-color="#fffaeb" stop-opacity=".16"/><stop offset=".62" stop-color="#fffaeb" stop-opacity="0"/></linearGradient></defs><rect width="656" height="256" fill="url(#l)"/></svg>"##.into())
        .size_full()
        .object_fit(ObjectFit::Fill)
}

/// The level on a six-sided plate in its rank's colour.
pub fn emblem(level: i64, k: Hsla) -> Div {
    if hand::own() {
        return div().flex().items_center().justify_center().w(em(9.0)).h(em(6.5)).border_1().as_sheet(k).text_color(k).child(div().text_size(em(4.0)).font_weight(FontWeight::BOLD).child(level.to_string()));
    }
    let plate = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="288" height="320" viewBox="0 0 144 160"><defs><linearGradient id="b" gradientUnits="userSpaceOnUse" x1="37.9" y1="-13.8" x2="106.1" y2="173.8"><stop offset="0" stop-color="{k}"/><stop offset=".6" stop-color="{k}" stop-opacity=".5"/><stop offset="1" stop-color="#3c1905"/></linearGradient><radialGradient id="w" gradientUnits="userSpaceOnUse" cx="72" cy="48" r="133.1"><stop offset="0" stop-color="#fff" stop-opacity=".55"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></radialGradient></defs><path d="M72 0 133.9 40V120L72 160 10.1 120V40Z" fill="{k}" opacity=".45"/><path d="M72 0 133.9 40V120L72 160 10.1 120V40Z" fill="url(#b)"/><path d="M72 0 133.9 40V120L72 160 10.1 120V40Z" fill="url(#w)"/></svg>"##,
        k = hex(k)
    );
    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(em(9.0))
        .h(em(10.0))
        .child(drawing(plate).absolute().inset_0().size_full())
        .child(div().relative().text_color(dark()).text_size(em(4.0)).font_weight(FontWeight::EXTRA_BOLD).child(spaced(&level.to_string(), -0.04)))
}

/// The little roof over the number on a level's tile.
pub fn roof() -> Div {
    if hand::own() {
        return div();
    }
    const ROOF: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-7 -7 14 14"><path transform="rotate(-45)" d="M-6-3.5H6V3.5H4V-1.5H-6Z"/></svg>"##;
    div().absolute().top(u(0.5)).left(u(13.0)).opacity(0.55).child(orbiterm_ui::icon(ROOF, 0.875, dark()))
}

/// The version, its letters filled with four colours from top to bottom (`.nf-ver`), `tall` css pixels high, on its own light.
pub fn molten_version(version: &str, tall: f32) -> Stateful<Div> {
    const STOPS: [(f32, u32); 4] = [(0.0, 0xfff3cf), (0.3, 0xffd23f), (0.62, 0xff9a1f), (1.0, 0xe2520a)];
    const BY: f32 = -0.045;
    if hand::own() {
        return div().id("nf-ver").role(Role::Heading).mt(u(2.0)).text_size(u(tall)).line_height(relative(1.0)).text_color(c("amber")).font_weight(FontWeight::BOLD).aria_label(version.to_owned()).child(version.to_owned());
    }
    // The letters are painted once for each strip this high: none sees the next one's colour.
    const STRIP: f32 = 2.0;
    let text: SharedString = version.to_owned().into();
    let light = orbiterm_ui::glow::glow(text.clone(), 48.0, rgba(0xf8800859).into()).spaced(BY).down(4.0);
    let letters = canvas(|_, _, _| {}, move |b, _, window, cx| {
        let font = Font { weight: FontWeight::EXTRA_BOLD, ..font(sans()) };
        let shaped = |s: SharedString, size: Pixels, color: Hsla, window: &Window| {
            let run = TextRun { len: s.len(), font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(s, size, &[run], None)
        };
        let size = b.size.height;
        let whole = shaped(text.clone(), size, black(), window);
        let places: Vec<(Pixels, SharedString)> = text.char_indices().map(|(i, ch)| (whole.x_for_index(i) + size * BY * text[..i].chars().count() as f32, ch.to_string().into())).collect();
        for i in 0..(tall / STRIP).ceil() as usize {
            let at = i as f32 * STRIP / tall;
            let strip = Bounds::new(point(b.left() - size, b.top() + size * at), gpui::size(b.size.width + size * 2.0, size * (STRIP / tall)));
            let next = STOPS.iter().position(|s| s.0 >= at + STRIP / tall / 2.0).unwrap_or(STOPS.len() - 1).max(1);
            let ((a, from), (z, to)) = (STOPS[next - 1], STOPS[next]);
            let color = orbiterm_ui::mix(rgb(from).into(), rgb(to).into(), ((at + STRIP / tall / 2.0 - a) / (z - a)).clamp(0.0, 1.0));
            window.with_content_mask(Some(ContentMask { bounds: strip }), |window| {
                for (x, ch) in &places {
                    let _ = shaped(ch.clone(), size, color, window).paint(point(b.left() + *x, b.top()), size, TextAlign::Left, None, window, cx);
                }
            });
        }
    });
    div()
        .id("nf-ver")
        .role(Role::Heading)
        .relative()
        .mt(u(2.0))
        .h(u(tall))
        .text_size(u(tall))
        .line_height(relative(1.0))
        .font_family(sans())
        .font_weight(FontWeight::EXTRA_BOLD)
        .aria_label(version.to_owned())
        .child(div().absolute().top_0().left_0().text_color(transparent_black()).child(light))
        .child(letters.absolute().inset_0().size_full())
}

/// An env's project tile and its sender's face, as the env's own pages draw them; plain ones without the app.
pub fn env_tile(id: &str, title: &str, side: f32, waiting: bool, cx: &mut App) -> AnyElement {
    match hooks::get(cx).env_tile.clone() {
        Some(f) => f(id, title, side, waiting, cx),
        None => div().flex().flex_none().items_center().justify_center().size(em(side)).rounded(em(side * 0.3)).bg(c("accent")).text_color(c("ink")).child(letter(title)).into_any_element(),
    }
}

pub fn env_face(w: &Who, side: f32, cx: &mut App) -> AnyElement {
    match hooks::get(cx).env_face.clone() {
        Some(f) => f(&w.id, &w.name, w.avatar.as_deref(), side, cx),
        None => av_tile(w, side * 16.0, side * 8.0, side * 6.0, cx).into_any_element(),
    }
}

/// The way from one picture to another: a dashed bow with a head.
pub fn bow() -> Img {
    let (k, ends) = if hand::own() { (hex(c("accent")), r#"stroke-linecap="butt" stroke-linejoin="miter""#) } else { (hex(c("accent-soft")), r#"stroke-linecap="round" stroke-linejoin="round""#) };
    drawing(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="80" viewBox="0 0 72 40"><g fill="none" stroke="{k}" stroke-width="1.5" {ends}><path stroke-dasharray="3 4" d="M4 30C20 4 52 4 68 30"/><path d="M62 24l6 6-8 2"/></g></svg>"##)).flex_none().w(em(4.5)).h(em(2.5)).mx(em(-0.25))
}

/// The empty inbox's drawing: a small planet with the bell on it, its ring, and an ember going round on the ring.
pub fn orbit(offline: bool, still: bool) -> Div {
    let (k, soft) = (hex(c("accent")), hex(c("accent-soft")));
    let mark = if offline {
        r#"<path d="M7 18.5h10.5a4 4 0 0 0 .6-7.95A6 6 0 0 0 6.6 9.1 4.75 4.75 0 0 0 7 18.5z"/><path d="M4 4l16 16"/>"#
    } else {
        r#"<path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15z"/><path d="M10 20.5a2 2 0 0 0 4 0"/>"#
    };
    // The Mac's browser leaves a filter on a part of a drawing out: no glow round the planet and the ember there.
    let glow = cfg!(windows);
    let light = if glow { r##" filter="url(#s)""## } else { "" };
    let own = hand::own();
    let glow = glow && !own;
    let lines = || {
        let (line, hair, ground, accent, amber) = (hex(orbiterm_ui::line()), hex(c("bg").blend(orbiterm_ui::hair())), hex(c("bg")), hex(c("accent")), hex(c("amber")));
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="336" viewBox="0 0 160 112"><g fill="none" stroke-width=".8"><ellipse cx="80" cy="56" rx="78" ry="30" stroke="{hair}" stroke-dasharray="1.5 4"/><ellipse cx="80" cy="56" rx="72" ry="24" stroke="{line}"/></g><circle cx="80" cy="56" r="22" fill="{ground}" stroke="{accent}" stroke-width=".8" stroke-dasharray="2 1.5"/><path d="M8 56a72 24 0 0 0 144 0" fill="none" stroke="{line}" stroke-width=".8"/><g transform="translate(68 44)" fill="none" stroke="{amber}" stroke-width="1.4">{mark}</g></svg>"##
        )
    };
    let picture = drawing(if own { lines() } else { format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="336" viewBox="0 0 160 112"><defs><radialGradient id="p" cx=".4" cy=".32" r=".7"><stop offset="0" stop-color="#ffe2b0"/><stop offset=".45" stop-color="#ffa53a"/><stop offset="1" stop-color="#b8420a"/></radialGradient><filter id="s" x="-1" y="-1" width="3" height="3"><feDropShadow dx="0" dy="0" stdDeviation="10" flood-color="{k}" flood-opacity=".5"/></filter></defs><g fill="none" stroke-width=".8"><ellipse cx="80" cy="56" rx="78" ry="30" stroke="{k}" stroke-opacity=".16" stroke-dasharray="1.5 4"/><ellipse cx="80" cy="56" rx="72" ry="24" stroke="{k}" stroke-opacity=".4"/></g><circle cx="80" cy="56" r="22" fill="url(#p)"{light}/><path d="M8 56a72 24 0 0 0 144 0" fill="none" stroke="{soft}" stroke-opacity=".55" stroke-width=".8"/><g transform="translate(68 44)" fill="none" stroke="#1a0d00" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{mark}</g></svg>"##
    ) });
    // From the ring's left end, over its near side.
    let at = |t: f32| {
        let turn = std::f32::consts::PI - std::f32::consts::TAU * t;
        (u((80.0 + 72.0 * turn.cos()) * 1.6), u((56.0 + 24.0 * turn.sin()) * 1.6))
    };
    let light = |color: u32, blur: f32| BoxShadow { spread_radius: px(1.0), ..shade(rgba(color).into(), 0.0, blur) };
    let spark = div().absolute().child(div().absolute().left(u(-5.12)).top(u(-5.12)).size(u(10.24)).rounded_full().bg(if own { c("warn") } else { rgb(0xfff1c2).into() }).when(glow, |d| d.shadow(vec![light(0xf88008cc, 22.0), light(0xffb057ff, 10.0)])));
    let spark = if still {
        let (x, y) = at(0.22);
        spark.left(x).top(y).into_any_element()
    } else {
        let round = Animation::new(Duration::from_secs(9)).repeat().with_max_fps(20.0);
        spark.with_animation("nf-ember", round, move |d, t| { let (x, y) = at(t); d.left(x).top(y) }).into_any_element()
    };
    div()
        .relative()
        .w(em(16.0))
        .h(em(11.2))
        .when(!own, |d| d.child(div().absolute().top(relative(-0.2)).bottom(relative(-0.2)).left(relative(-0.1)).right(relative(-0.1)).child(gradient::spot(ca("accent", 0.16), (0.5, 0.5), Far::Parts(0.5, 0.5), 1.0))))
        .child(picture.absolute().inset_0().size_full())
        .child(spark)
}
