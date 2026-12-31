//! How a person is drawn wherever they come up: their picture, the dot of their state, their level, the plate of an admin.

use crate::hand::{self, Pieces};
use crate::scope::cpx;
use crate::{c, ca, mono, notice, pictures, pt, shape::sans, sysmono, tip};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use unicode_segmentation::UnicodeSegmentation;

/// A rank's colour (`xp::RANKS`), by the level.
pub fn rank_color(level: i64) -> Hsla {
    let (r, g, b) = xp::rank(level.max(1)).color;
    rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32).into()
}

/// A state in words: "Online", "AFK".
pub fn presence_label(presence: &str, afk: bool) -> String {
    if afk && presence == "idle" {
        return t("social.presence.afk");
    }
    match presence {
        "online" | "idle" | "dnd" | "invisible" | "offline" => t(&format!("social.presence.{presence}")),
        other => other.to_owned(),
    }
}

/// The colour token of a state (`--st` in messages.css).
pub fn presence_token(presence: &str) -> &'static str {
    match presence {
        "online" => "green",
        "idle" => "amber",
        "dnd" => "red",
        _ => "dim",
    }
}

pub fn presence_color(presence: &str) -> Hsla {
    c(presence_token(presence))
}

/// social.js's dot: online filled, idle with a hole, do not disturb with a bar, offline a ring. `ground`: what it stands on.
pub fn dot(presence: &str, size: f32, ground: Hsla) -> Div {
    let col = presence_color(presence);
    if hand::own() {
        // Eight px of the page, whatever the text's size.
        let base = div().relative().flex_none().size(cpx(8.0));
        return match presence {
            "online" => base.bg(col),
            "idle" => base.bg(col).child(div().absolute().top_0().left_0().size(cpx(5.0)).bg(ground)),
            "dnd" => base.bg(col).child(div().absolute().left(cpx(1.0)).right(cpx(1.0)).top(cpx(3.0)).h(cpx(2.0)).bg(ground)),
            _ => base.border_1().border_color(c("txt3")),
        };
    }
    let base = div().relative().flex_none().size(pt(size)).rounded_full().shadow(dot_light(presence, 8.0).into_iter().collect());
    match presence {
        "online" => base.bg(col),
        "idle" => base.bg(col).child(div().absolute().top(pt(size * -0.1)).left(pt(size * -0.1)).size(pt(size * 0.65)).rounded_full().bg(ground)),
        "dnd" => base.bg(col).child(div().absolute().left(pt(size * 2.0 / 9.0)).top(pt(size * 4.0 / 9.0)).w(pt(size * 5.0 / 9.0)).h(pt(size * 1.5 / 9.0)).rounded_full().bg(ground)),
        _ => base.border(px(1.5)).border_color(col),
    }
}

/// How many of somebody's messages are unread (`.cnt.hot`), beside words this big.
pub fn unread(n: i64, beside: f32) -> Div {
    if hand::own() {
        return div().flex_none().text_color(c("warn")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(pt(beside)).line_height(relative(1.0)).child(n.to_string());
    }
    div()
        .flex_none()
        .min_w(pt(16.0))
        .h(pt(16.0))
        .px(pt(4.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(pt(8.0))
        .bg(c("warn"))
        .text_color(white())
        .shadow(vec![notice::light(ca("warn", 0.6), 10.0)])
        .font_family(sans())
        .text_size(pt(beside * 0.82))
        .line_height(relative(1.0))
        .font_weight(FontWeight::BOLD)
        .child(n.to_string())
}

/// The light round a dot, `soft` its css blur.
fn dot_light(presence: &str, soft: f32) -> Option<BoxShadow> {
    let strength = match presence { "online" => 0.75, "idle" => 0.6, "dnd" => 0.65, _ => return None };
    Some(notice::light(presence_color(presence).opacity(strength), soft))
}

/// A dot on the corner of a picture: `ring` css pixels of the ground go round it, its light (`soft` its css blur) lies outside.
/// Through an offline one's hole the picture is seen.
pub fn ringed_dot(presence: &str, size: f32, ring: f32, soft: f32, ground: Hsla) -> Div {
    let light = dot_light(presence, soft).map(|l| BoxShadow { spread_radius: px(-ring), ..l });
    div().flex_none().border(pt(ring)).border_color(ground).rounded_full().when(light.is_some(), |d| d.bg(ground)).shadow(light.into_iter().collect()).child(dot(presence, size, ground).shadow(vec![]))
}

/// A person's picture with slightly round corners, or their first letter in their rank's colour (`.fc-pic`).
pub fn face(url: Option<&str>, name: &str, level: i64, side: f32, corner: f32, cx: &mut App) -> Div {
    let tint = if level > 0 { rank_color(level) } else { c("accent") };
    let picture = url.and_then(|a| pictures::picture(a, (side * 2.6) as u32, cx));
    let letter = name.graphemes(true).next().map(str::to_uppercase).unwrap_or_default();
    div()
        .relative()
        .flex_none()
        .size(pt(side))
        .flex()
        .items_center()
        .justify_center()
        .rounded(pt(corner))
        .overflow_hidden()
        .bg(tint.opacity(0.2))
        .text_color(tint)
        .font_family(mono())
        .font_weight(FontWeight::BOLD)
        .text_size(pt(side * 0.46))
        .line_height(relative(1.0))
        .when(hand::own(), |d| d.as_face(tint.opacity(0.5)).text_color(tint))
        .child(letter)
        .when_some(picture, |d, p| d.child(img(p).absolute().inset_0().size_full().rounded(pt(corner)).object_fit(ObjectFit::Cover)))
}

/// "LV 34" in the rank's colour.
pub fn level_chip(level: i64) -> Div {
    let col = rank_color(level);
    div()
        .flex_none()
        .flex()
        .items_center()
        .h(pt(15.0))
        .px(pt(5.0))
        .rounded(pt(3.0))
        .border_1()
        .border_color(col.opacity(0.7))
        .bg(col.opacity(0.13))
        .text_color(col)
        .font_family(mono())
        .text_size(pt(9.36))
        .line_height(relative(1.0))
        .font_weight(FontWeight::BOLD)
        .as_word(col)
        .child(crate::glow::glow(tp("xp.level.short", &[("level", &level.to_string())]), 8.0, col.opacity(0.55)).spaced(0.04))
}

/// The sizes of the admin's plate (social.css `.adm`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    /// In a row of a list.
    Row,
    /// Where it is tight.
    Small,
    /// On a chat's tab.
    Tab,
    /// Before the name on the red strip of an attack.
    Danger,
    /// On their profile.
    Large,
}

/// The plate an admin carries by their name: "root" on black with an orange "#" cell, both slanted. Fixed colours. Only the
/// server says who has it, never a name.
pub fn admin_mark(size: Mark) -> Stateful<Div> {
    const HASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1 0 10 10" fill="none" stroke="black" stroke-width="1.35" stroke-linecap="square"><path transform="matrix(1 0 -.2126 1 1.063 0)" d="M2.75 .7v8.6M5.25 .7v8.6M.7 3.55h6.6M.7 6.45h6.6"/></svg>"#;
    let (height, text, before, after) = match size {
        Mark::Row => (16.0, 10.0, 7.0, 4.0),
        Mark::Small => (14.0, 9.0, 5.0, 4.0),
        Mark::Tab => (14.0, 9.0, 3.0, 4.0),
        Mark::Danger => (20.0, 12.0, 0.0, 8.0),
        Mark::Large => (24.0, 13.0, 4.0, 4.0),
    };
    // `high`: only so many pixels from the top.
    let slanted = |color: Hsla, inside: f32, high: Option<f32>| {
        canvas(|_, _, _| {}, move |b, _, window, _| {
            let b = Bounds::new(b.origin + point(px(inside), px(inside)), gpui::size(b.size.width - px(2.0 * inside), b.size.height - px(2.0 * inside)));
            // CSS's skewX(-12deg) about the middle.
            let dx = b.size.height * 0.2126 / 2.0;
            let foot = high.map_or(b.size.height, px);
            let at_foot = dx - foot * 0.2126;
            let mut path = PathBuilder::fill();
            path.move_to(b.origin + point(dx, px(0.0)));
            path.line_to(b.top_right() + point(dx, px(0.0)));
            path.line_to(b.top_right() + point(at_foot, foot));
            path.line_to(b.origin + point(at_foot, foot));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        })
        .absolute()
        .inset_0()
        .size_full()
    };
    let label = t("social.adminAria");
    if hand::own() {
        let sign = crate::picture(HASH).size(cpx(8.0)).flex_none().text_color(c("warn"));
        return div()
            .id("admin")
            .flex()
            .flex_none()
            .items_center()
            .ml(pt(before))
            .mr(pt(after))
            .font_family(mono())
            .font_weight(FontWeight::BOLD)
            .text_size(pt(text * 1.15))
            .line_height(relative(1.0))
            .text_color(c("hi"))
            .aria_label(label.clone())
            .tooltip(tip(label))
            .child("root")
            .child(sign);
    }
    let hash = svg().data(HASH.as_bytes()).size(pt(height * 0.64)).text_color(rgb(0x1a0d00));
    div()
        .id("admin")
        .relative()
        .flex()
        .flex_none()
        .h(pt(height))
        .ml(pt(before))
        .mr(pt(after))
        .items_center()
        .font_family(sysmono())
        .text_size(pt(text))
        .line_height(relative(1.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0xfff1de))
        .aria_label(label.clone())
        .tooltip(tip(label))
        .child(slanted(rgba(0xfff1de42).into(), 0.0, None))
        .child(slanted(rgb(0x0f0907).into(), 1.0, None))
        .child(div().pl(pt(6.0)).pr(pt(5.0)).child("root"))
        .child(div().relative().h_full().w(pt(height * 0.68)).flex().items_center().justify_center().child(slanted(rgb(0xff8a1a).into(), 0.0, None)).child(slanted(rgba(0xffe8c48c).into(), 0.0, Some(1.0))).child(div().relative().child(hash)))
}
