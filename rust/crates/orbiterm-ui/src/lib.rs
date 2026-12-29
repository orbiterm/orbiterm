//! What every screen is drawn with: the theme's colours by the names the pages use, sizes in em of the app's text, the
//! icons, the buttons and the menus.

pub mod announce;
pub mod ask;
pub mod backdrop;
pub mod caption;
pub mod chart;
pub mod chrome;
pub mod code;
pub mod controls;
pub mod display;
pub mod ease;
pub mod edge;
pub mod fmt;
pub mod glow;
pub mod headband;
pub mod hub;
pub mod icons;
pub mod layer;
pub mod menu;
pub mod moderation;
pub mod modes;
pub mod motion;
pub mod notice;
pub mod online;
pub mod pages;
pub mod party;
pub mod person;
pub mod pictures;
pub mod scope;
pub mod screen;
pub mod shape;
pub mod sound;
mod system;
pub mod tagged;
pub mod textmenu;

use gpui::prelude::*;
use gpui::*;
use backdrop::BackdropExt;
use orbiterm_base::themes;

/// What the kit needs before the first window.
pub fn init(cx: &mut App) {
    ask::init(cx);
    layer::init(cx);
    textmenu::init(cx);
    #[cfg(windows)]
    system::dark_menus();
    cx.background_executor().spawn(async { pictures::clean() }).detach();
}

/// A theme colour by its token ("accent", "txt2", "panel").
pub fn c(token: &str) -> Hsla {
    let c = themes::current().rgb(token);
    Rgba { r: c.r as f32, g: c.g as f32, b: c.b as f32, a: 1.0 }.into()
}

/// The same, see-through.
pub fn ca(token: &str, alpha: f32) -> Hsla {
    c(token).opacity(alpha)
}

/// A colour under css's `filter: brightness(k)`: channel by channel.
pub fn lit(color: Hsla, k: f32) -> Hsla {
    let c = Rgba::from(color);
    Rgba { r: (c.r * k).min(1.0), g: (c.g * k).min(1.0), b: (c.b * k).min(1.0), a: c.a }.into()
}

/// One colour on its way to another.
pub fn mix(a: Hsla, b: Hsla, k: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let m = |a: f32, b: f32| a + (b - a) * k;
    Rgba { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: m(a.a, b.a) }.into()
}

/// The app's text size in points, before the user's text-size setting.
pub const TEXT: f32 = 12.5;

/// Sizes follow the text: 1 em is the app's text size.
pub fn em(n: f32) -> Rems {
    rems(n)
}

/// A size given in points of a page whose text is `TEXT`.
pub fn pt(points: f32) -> Rems {
    em(points / TEXT)
}

/// The font of names, numbers and code. "SF Mono" only where the user installed it.
pub fn mono() -> SharedString {
    if let Some(f) = shape::ui_font().or_else(shape::theme_font) {
        return f;
    }
    orbiterm_term::settings::installed(if cfg!(windows) { &["Consolas"] } else { &["SF Mono", "Menlo"] }).into()
}

/// The hairline between two parts of a panel.
pub fn hair() -> Hsla {
    ca("accent", 0.13)
}

/// A frame around a panel or a control.
pub fn line() -> Hsla {
    ca("accent", 0.32)
}

/// An icon in the text's colour, as tall as `size` em.
pub fn icon(svg_text: &'static str, size: f32, color: Hsla) -> Svg {
    svg().data(svg_text.as_bytes()).size(em(size)).flex_none().text_color(color)
}

/// A square button with only an icon. `label` is its tooltip and its name for VoiceOver.
pub fn icon_button(id: impl Into<ElementId>, svg_text: &'static str, label: String) -> Stateful<Div> {
    icon_button_in(id, svg_text, label, c("txt3"))
}

/// `icon_button` with its own colour for the picture (a folder's "+" is in the accent).
pub fn icon_button_in(id: impl Into<ElementId>, svg_text: &'static str, label: String, tint: Hsla) -> Stateful<Div> {
    let label = SharedString::from(label);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(em(2.0))
        .rounded(em(0.3))
        .map(|d| d.cursor(shape::pointer()))
        .text_color(tint)
        .hover(|s| s.bg(ca("accent", 0.16)).text_color(c("hi")))
        .aria_label(label.clone())
        .tooltip(tip(label))
        .child(icon(svg_text, 1.1, tint))
}

/// An icon button that is switched on: amber, and it stays amber under the pointer (a favourite's star).
pub fn icon_button_on(id: impl Into<ElementId>, svg_text: &'static str, label: String) -> Stateful<Div> {
    let label = SharedString::from(label);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(em(2.0))
        .rounded(em(0.3))
        .map(|d| d.cursor(shape::pointer()))
        .hover(|s| s.bg(ca("accent", 0.16)))
        .aria_label(label.clone())
        .tooltip(tip(label))
        .child(icon(svg_text, 1.1, c("amber")))
}

/// The one-line note under the pointer.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(em(34.0))
            .px(em(0.7))
            .py(em(0.4))
            .rounded(em(0.35))
            .border_1()
            .border_color(line())
            .bg(ca("surface", 0.8))
            .text_color(c("txt2"))
            .text_size(em(0.9))
            .font_family(mono())
            .shadow_md()
            .child(self.0.clone())
            .backdrop(backdrop::MENU.0, backdrop::MENU.1, em(0.35))
    }
}

/// A key as it is drawn on its cap.
pub fn kbd(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(em(0.4))
        .border_1()
        .border_color(ca("accent-soft", 0.45))
        .rounded(em(0.3))
        .bg(black().opacity(0.25))
        .text_color(c("txt2"))
        .text_size(em(0.85))
        .child(text.into())
}

/// Text on one line, cut with "…" where it no longer fits.
pub fn one_line(text: impl Into<SharedString>) -> Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text.into())
}

/// One of the window's panels: a thin frame with lit corners, its name on a tag at the top left, a note at the right.
pub fn panel(tag: impl Into<SharedString>, meta: impl Into<SharedString>) -> Div {
    panel_numbered(tag, meta, None)
}

/// The same for a theme that numbers its tracks ("01 TAG"): `n` is this panel's number, ignored by the other themes.
pub fn panel_numbered(tag: impl Into<SharedString>, meta: impl Into<SharedString>, n: Option<usize>) -> Div {
    panel_head(false, tag, meta, n, Vec::new())
}

/// The same with buttons at the right of its header (`header_button`): the chats' panel, whose tag stays filled in every theme.
pub fn panel_with(tag: impl Into<SharedString>, meta: impl Into<SharedString>, n: Option<usize>, buttons: Vec<AnyElement>) -> Div {
    panel_head(true, tag, meta, n, buttons)
}

fn panel_head(filled: bool, tag: impl Into<SharedString>, meta: impl Into<SharedString>, n: Option<usize>, buttons: Vec<AnyElement>) -> Div {
    let meta_color = shape::meta_color().unwrap_or_else(|| c("dim"));
    div()
        .relative()
        .flex()
        .flex_col()
        .min_w_0()
        .min_h_0()
        .border_1()
        .border_color(shape::frame())
        .bg(c("panel"))
        // The header's text is em of the dashboard's --fs on every page.
        .child(scope::fs(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .h(scope::cpx(19.0))
                .gap(scope::cpx(8.0))
                .border_b_1()
                .border_color(shape::header_rule())
                .children(shape::header_ground())
                .child(if filled { shape::tag_filled(tag, n) } else { shape::tag(tag, n) })
                .child(one_line(meta).ml_auto().pr(scope::cpx(7.0)).text_color(meta_color).text_size(em(0.9)))
                .children(buttons),
        ))
        .children(shape::corner_marks())
}

/// A button in a panel's header, as high as it.
pub fn header_button(id: impl Into<ElementId>, svg_text: &'static str, label: String) -> Stateful<Div> {
    icon_button(id, svg_text, label).h_full().rounded_none()
}

/// A text field with something before the text and something after it (the chats' search: a magnifier, then the shortcut).
pub fn field_around(lead: Option<AnyElement>, input: gpui_base::input::Input, trail: Option<AnyElement>) -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .gap(em(0.5))
        .w_full()
        .h(em(2.5))
        .px(em(0.7))
        .border_1()
        .border_color(hair())
        .rounded(em(0.35))
        .bg(black().opacity(0.22))
        .text_color(c("txt"))
        .children(lead)
        .child(div().flex_1().min_w_0().child(input))
        .children(trail)
}

/// A text field's frame.
pub fn field(input: gpui_base::input::Input) -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .w_full()
        .h(em(2.5))
        .px(em(0.7))
        .border_1()
        .border_color(hair())
        .rounded(em(0.35))
        .bg(black().opacity(0.22))
        .text_color(c("txt"))
        .child(div().flex_1().min_w_0().child(input))
}

/// Coloured runs of one line, joined by spaces, that gives way at its end with one ellipsis (css `.act`, `.rf .q`).
pub fn runs(parts: Vec<(String, Hsla)>) -> Div {
    let (mut text, mut runs) = (String::new(), Vec::new());
    for (part, color) in parts {
        if !text.is_empty() {
            text.push(' ');
        }
        runs.push((text.len()..text.len() + part.len(), HighlightStyle { color: Some(color), ..Default::default() }));
        text.push_str(&part);
    }
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(StyledText::new(text).with_highlights(runs))
}
