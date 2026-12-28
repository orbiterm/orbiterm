//! The small pieces the inbox is drawn with: the pill buttons, the picture tiles, the eyebrow, text with links.

use super::hooks;
use super::items::Who;
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{c, ca, em, icon, icons, mono, pictures};
use std::ops::Range;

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
    let letter = w.name.trim().chars().next().map(|l| l.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    tile(size, 0.5, w.rc.opacity(0.7), w.rc.opacity(0.25))
        .text_color(c("hi"))
        .font_weight(FontWeight::BOLD)
        .text_size(em(size * 0.4))
        .child(letter)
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

/// A pill button: the loud one is filled with the accent, the other one is glass.
pub fn pill_btn(id: impl Into<ElementId>, label: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(em(0.5))
        .h(em(2.25))
        .px(em(1.125))
        .rounded_full()
        .cursor_pointer()
        .whitespace_nowrap()
        .text_size(em(0.875))
        .font_weight(FontWeight::SEMIBOLD)
        .aria_label(label.clone())
        .map(|d| {
            if primary {
                d.bg(linear_gradient(180.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0))).text_color(c("ink")).hover(|s| s.opacity(0.9))
            } else {
                d.bg(ca("glass-top", 0.55)).border_1().border_color(ca("accent", 0.14)).text_color(c("txt")).hover(|s| s.bg(ca("glass-top", 0.8)).text_color(c("hi")))
            }
        })
        .child(label)
}

/// The small caps line over a sheet: its kind at the left, its time at the right.
pub fn eyebrow(label: &str, time: &str, k: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(em(0.5))
        .child(div().text_color(k).font_family(mono()).font_weight(FontWeight::BOLD).text_size(em(0.69)).child(label.to_uppercase()))
        .child(div().flex_1())
        .when(!time.is_empty(), |d| d.child(div().text_color(c("txt3")).text_size(em(0.75)).child(time.to_owned())))
}

/// A small heading inside a sheet.
pub fn h_small(text: impl Into<SharedString>) -> Div {
    div().mt(em(2.0)).mb(em(0.75)).text_color(c("txt3")).text_size(em(0.69)).font_weight(FontWeight::BOLD).child(text.into().to_uppercase())
}

/// A pale pill with a note: "Rare", "Installed".
pub fn note_pill(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().flex().flex_none().items_center().h(em(1.5)).px(em(0.625)).rounded_full().border_1().border_color(color.opacity(0.4)).bg(color.opacity(0.12)).text_color(color).text_size(em(0.75)).font_weight(FontWeight::BOLD).child(text.into())
}

/// A card as the sheets use: raised a little, with a hairline.
pub fn raised() -> Div {
    div().rounded(em(1.0)).bg(rgba(0xfff4e609)).border_1().border_color(ca("accent", 0.14))
}

/// Text with its web addresses and @names as links.
pub fn rich(id: impl Into<ElementId>, text: &str) -> AnyElement {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut urls: Vec<String> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let link = rest.starts_with("https://") || rest.starts_with("http://");
        let user = rest.starts_with('@') && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || b"_@./-".contains(&bytes[i - 1])));
        if link {
            let end = rest.find(|c: char| c.is_whitespace() || "<>\"'`".contains(c)).unwrap_or(rest.len());
            let mut url = &rest[..end];
            while url.ends_with(['.', ',', ';', ':', '!', '?', '\'', '"', ']']) || (url.ends_with(')') && url.matches('(').count() < url.matches(')').count()) {
                url = &url[..url.len() - 1];
            }
            ranges.push(i..i + url.len());
            urls.push(url.to_owned());
            i += url.len().max(1);
        } else if user {
            let name: String = rest[1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
            if name.is_empty() {
                i += 1;
            } else {
                ranges.push(i..i + 1 + name.len());
                urls.push(format!("https://github.com/{name}"));
                i += 1 + name.len();
            }
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    let style = HighlightStyle { color: Some(c("accent-soft")), underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(c("accent-soft")), wavy: false }), ..Default::default() };
    let styled = StyledText::new(text.to_owned()).with_highlights(ranges.iter().cloned().map(|r| (r, style)));
    InteractiveText::new(id, styled)
        .on_click(ranges, move |ix, _, cx| {
            if let Some(u) = urls.get(ix) {
                crate::common::open_url(u, cx);
            }
        })
        .into_any_element()
}
