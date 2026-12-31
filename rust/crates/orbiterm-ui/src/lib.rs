//! What every screen is drawn with: the theme's colours by the names the pages use, sizes in em of the app's text, the
//! icons, the buttons and the menus.

pub mod announce;
pub mod ask;
pub mod askbox;
pub mod backdrop;
pub mod caption;
pub mod chart;
pub mod chrome;
pub mod code;
pub mod codicon;
pub mod controls;
pub mod crt;
pub mod display;
pub mod ease;
pub mod edge;
pub mod fade;
pub mod fmt;
pub mod front;
pub mod gradient;
pub mod glow;
pub mod glyphs;
pub mod hand;
pub mod headband;
pub mod hub;
pub mod icons;
pub mod layer;
pub mod line;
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
pub mod pinned;
pub mod scope;
pub mod screen;
pub mod scroll;
pub mod select;
pub mod shape;
pub mod sound;
pub mod symbol;
pub mod system;
pub mod tagged;
pub mod textmenu;

use gpui::prelude::*;
use gpui::*;
use backdrop::BackdropExt;
use orbiterm_base::themes;
use hand::Looks;
use shape::Hand;

/// What the kit needs before the first window.
pub fn init(cx: &mut App) {
    shape::follow_theme();
    codicon::load(cx);
    ask::init(cx);
    layer::init(cx);
    line::init(cx);
    textmenu::init(cx);
    front::init(cx);
    motion::start();
    scroll::init(cx);
    select::init(cx);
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

/// The panels' ground (`--panel`): the page's own shines through.
pub fn glass() -> Hsla {
    match shape::hand() {
        Hand::Usual => {}
        Hand::Characters => return transparent_black(),
        Hand::Blocks => return c("panel"),
    }
    ca("panel", 0.8)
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

/// A filled label at the strength `k`. GPUI thins a label's letters and its ground each for itself, so that the ground shines through
/// the letters; css fades both as one picture. `under`: the colour they lie on.
pub fn faded<E: Styled>(label: E, ground: Hsla, ink: Hsla, under: Hsla, k: f32) -> E {
    label.bg(ground.opacity(k)).text_color(mix(under.alpha(1.0), ink, k))
}

/// A ground that goes from one colour at its top to another at its foot.
pub fn down(from: Hsla, to: Hsla) -> Background {
    linear_gradient(180.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0))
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

/// The pages' monospaced fonts (style.css `--font`), the first this computer has: SF Mono and JetBrains Mono only where the user
/// installed them.
pub(crate) const MONO: &[&str] = &["SF Mono", "JetBrains Mono", "Menlo", "Consolas"];

/// The font of names, numbers and code.
pub fn mono() -> SharedString {
    if let Some(f) = shape::ui_font().or_else(shape::theme_font) {
        return f;
    }
    orbiterm_term::settings::installed(MONO).into()
}

/// The pages' `--font-mono` (`ui-monospace`): the system's monospaced font whatever the theme or the interface font is (small
/// figures, chips, dates). On the Mac that is SF Mono, which the system keeps under this name and in no list of fonts.
pub fn sysmono() -> SharedString {
    if let Some(face) = shape::one_face() {
        return face;
    }
    if cfg!(target_os = "macos") { ".AppleSystemUIFontMonospaced".into() } else { orbiterm_term::settings::installed(&["SF Mono", "JetBrains Mono", "Cascadia Mono", "Consolas"]).into() }
}

/// The hint of a field whose page gives it no colour: the browser's own.
pub fn plain_hint() -> Hsla {
    if cfg!(target_os = "macos") { rgb(0xa9a9a9).into() } else { rgb(0x757575).into() }
}

/// The hairline between two parts of a panel.
pub fn hair() -> Hsla {
    match shape::hand() {
        Hand::Usual => ca("accent", 0.13),
        Hand::Characters => ca("rule", 0.24),
        Hand::Blocks => ca("rule", 0.18),
    }
}

/// A frame around a panel or a control.
pub fn line() -> Hsla {
    match shape::hand() {
        Hand::Usual => ca("accent", 0.32),
        Hand::Characters => ca("rule", 0.6),
        Hand::Blocks => ca("rule", 0.34),
    }
}

/// An icon in the text's colour, as tall as `size` em.
pub fn icon(svg_text: &'static str, size: f32, color: Hsla) -> Svg {
    picture(svg_text).size(em(size)).flex_none().text_color(color)
}

/// A drawing of ours, or the theme's own icon in its place: give it its size and its colour.
pub fn picture(svg_text: &'static str) -> Svg {
    match glyphs::own(svg_text) {
        Some(own) => svg().data(own.as_bytes()).cells(glyphs::cells()),
        None => svg().data(svg_text.as_bytes()),
    }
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
        .hover(|s| s.bg(hand::touch(0.16)).text_color(if hand::own() { hand::on() } else { c("hi") }))
        .aria_label(label.clone())
        .tooltip(tip(label))
        .child(icon(svg_text, 1.1, tint))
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
            .text_selectable(false)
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
            .as_float()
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
        .when(hand::own(), |d| d.px_0().border_0().bg(transparent_black()).text_color(c("txt3")))
        .child(text.into())
}

/// Text on one line, cut with "…" where it no longer fits.
pub fn one_line(text: impl Into<SharedString>) -> Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text.into())
}

/// One of the window's panels: a thin frame with lit corners, its name on a tag at the top left, a note at the right. `n` is its number
/// for a theme that numbers its tracks ("01 TAG"), ignored by the other themes.
pub fn panel_numbered(tag: impl Into<SharedString>, meta: impl Into<SharedString>, n: Option<usize>) -> Div {
    let tag = tag.into();
    if hand::own() {
        return panel_of(hand::Header::new(tag).meta(one_line(meta)));
    }
    panel_with(shape::tag(tag, n), meta, Vec::new())
}

/// The same with the header of a theme that has its own hand.
pub fn panel_of(header: hand::Header) -> Div {
    let row = scope::fs(header.into_strip(div().font_family(mono())));
    div().relative().flex().flex_col().min_w_0().min_h_0().border_1().border_color(transparent_black()).bg(glass()).child(hand::panel_frame(line())).child(row)
}

/// The same with a tag of its own and buttons at the right of its header: the chats' panel.
pub fn panel_with(tag: impl IntoElement, meta: impl Into<SharedString>, buttons: Vec<AnyElement>) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .min_w_0()
        .min_h_0()
        .border_1()
        .border_color(shape::frame())
        .bg(glass())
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
                .font_family(mono())
                .children(shape::header_ground())
                .child(tag)
                .child(shape::meta_before(meta, scope::cpx(7.0)).ml_auto())
                .children(buttons)
                .child(motion::sweep()),
        ))
        .children(shape::corner_marks())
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
        .border_color(if hand::own() { line() } else { hair() })
        .rounded(em(0.35))
        .bg(black().opacity(0.22))
        .as_field()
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
        .border_color(if hand::own() { line() } else { hair() })
        .rounded(em(0.35))
        .bg(black().opacity(0.22))
        .as_field()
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
        // GPUI lays a see-through colour over the text's own one; here it is as see-through as it says.
        runs.push((text.len()..text.len() + part.len(), HighlightStyle { color: Some(color.alpha(1.0)), fade_out: Some(1.0 - color.a), ..Default::default() }));
        text.push_str(&part);
    }
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(StyledText::new(text).with_highlights(runs))
}
