//! What a theme changes besides its colours: the corners of a panel, how its tag and header look, the font, the mouse pointer and the
//! marks drawn over the window. One `Shape` for each such theme, all in this file, taken from web/themes/{mur47,hk416,emir}.css and
//! `ThemeSpec.ui` (`--font`, `--theme-id`). Every screen reads `current()`, so a theme's structure follows everywhere. The default
//! look is `DEFAULT`; a theme with no entry here is the default look in its own colours.
//!
//! Not drawn (the page's CSS does it, GPUI can't): letter spacing of the tags, the walnut grain's slanted lines, the mouse pointer's
//! own picture (the nearest system one is taken), Emir's playhead that crosses the top bar once.

use super::{c, ca, em, mono};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::themes;

/// What stands at a panel's corners.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Corners {
    /// Two lit brackets, top left and bottom right (the default).
    Brackets,
    /// A small cross hair at those two corners (MUR47, Fazil416HK).
    Crosshair,
    /// A short bar at the top left (Emir's track marker).
    Bar,
}

/// A panel header's ground.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Header {
    Plain,
    /// Anodized steel, dark at the foot (Fazil416HK).
    Steel,
    /// A varnished walnut stock (MUR47).
    Walnut,
}

#[derive(Clone, Copy, Debug)]
pub struct Watermark {
    /// The big mark in a scope reticle ("47", "416").
    pub big: &'static str,
    /// The line of small capitals under it.
    pub caption: &'static str,
    /// Its font; None: the theme's.
    pub font: Option<&'static str>,
}

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub id: &'static str,
    /// The theme's own font families (`--font`), the first one this computer has wins; empty: the app's usual.
    pub font: &'static [&'static str],
    pub corners: Corners,
    pub header: Header,
    /// Tags in capitals.
    pub tag_upper: bool,
    /// A tag that is plain text, not a filled label (Emir).
    pub tag_flat: bool,
    /// The face of tags (MUR47's stencil).
    pub tag_font: Option<&'static str>,
    /// Panels are numbered tracks, "01 TAG" (Emir): use `panel_numbered`.
    pub numbered: bool,
    /// Frames of panels and buttons are the soft hairline, not the accent's line.
    pub soft_lines: bool,
    /// Every clickable thing has the cross hair for a pointer (MUR47).
    pub crosshair: bool,
    pub watermark: Option<Watermark>,
    /// A time ruler along the top bar's lower edge (Emir).
    pub ruler: bool,
    /// The terminals' cursor, `--cursor-style` / `--cursor-blink`: None leaves the app's.
    pub cursor_bar: bool,
    pub cursor_blink: Option<bool>,
}

pub const DEFAULT: Shape = Shape {
    id: "",
    font: &[],
    corners: Corners::Brackets,
    header: Header::Plain,
    tag_upper: false,
    tag_flat: false,
    tag_font: None,
    numbered: false,
    soft_lines: false,
    crosshair: false,
    watermark: None,
    ruler: false,
    cursor_bar: false,
    cursor_blink: None,
};

const FARUK: Shape = Shape { id: "farukiskender", font: &["Minecraftia", "VT323", "Cascadia Mono", "SF Mono", "Menlo"], ..DEFAULT };

const MUR47: Shape = Shape {
    id: "mur47",
    font: &["Share Tech Mono", "SF Mono", "JetBrains Mono", "Menlo", "Consolas"],
    corners: Corners::Crosshair,
    header: Header::Walnut,
    tag_upper: true,
    tag_font: Some("Black Ops One"),
    crosshair: true,
    watermark: Some(Watermark { big: "47", caption: "AKM-47 // SN 1947-0047 // CAL 7.62x39", font: Some("Black Ops One") }),
    ..DEFAULT
};

const HK416: Shape = Shape {
    id: "hk416",
    font: &["JetBrains Mono", "SF Mono", "Cascadia Code", "Cascadia Mono", "Menlo", "Consolas"],
    corners: Corners::Crosshair,
    header: Header::Steel,
    tag_upper: true,
    watermark: Some(Watermark { big: "416", caption: "HK-416 // 5.56 NATO", font: None }),
    ..DEFAULT
};

const EMIR: Shape = Shape {
    id: "emir",
    font: &["Geist Mono", "SF Mono", "JetBrains Mono", "Menlo", "Consolas"],
    corners: Corners::Bar,
    tag_upper: true,
    tag_flat: true,
    numbered: true,
    soft_lines: true,
    ruler: true,
    cursor_bar: true,
    cursor_blink: Some(false),
    ..DEFAULT
};

/// The shape of the theme the app shows now.
pub fn current() -> &'static Shape {
    match themes::current().spec.id.as_str() {
        "farukiskender" => &FARUK,
        "mur47" => &MUR47,
        "hk416" => &HK416,
        "emir" => &EMIR,
        _ => &DEFAULT,
    }
}

/// Fonts of the themes' own that GPUI can read (MUR47's two; Emir's Geist Mono comes as woff2 only, which it can't), added once.
pub fn load_fonts(cx: &mut App) {
    const DIR: &str = "../../../../mac/Resources/web/themes/fonts";
    let files: [&'static [u8]; 2] = [include_bytes!("../../../../mac/Resources/web/themes/fonts/ShareTechMono-Regular.ttf"), include_bytes!("../../../../mac/Resources/web/themes/fonts/BlackOpsOne-Regular.ttf")];
    let _ = DIR;
    if let Err(e) = cx.text_system().add_fonts(files.into_iter().map(std::borrow::Cow::Borrowed).collect()) {
        tracing::warn!("theme fonts not loaded: {e:#}");
    }
}

/// The face of one of the interface font choices ("mono", "system", "rounded").
pub fn family_of(kind: &str) -> SharedString {
    match kind {
        "system" => if cfg!(windows) { "Segoe UI".into() } else { ".SystemUIFont".into() },
        "rounded" => if orbiterm_term::settings::has_font("SF Pro Rounded") { "SF Pro Rounded".into() } else if cfg!(windows) { "Segoe UI".into() } else { ".SystemUIFont".into() },
        _ => orbiterm_term::settings::installed(if cfg!(windows) { &["Consolas"] } else { &["SF Mono", "Menlo"] }).into(),
    }
}

/// The font the interface was set to in Settings ("uiFont": mono, system, rounded): None for the usual one.
pub fn ui_font() -> Option<SharedString> {
    let pick = orbiterm_base::prefs::string("uiFont")?;
    matches!(pick.as_str(), "system" | "rounded").then(|| family_of(&pick))
}

/// The theme's own font, if this computer has one of its families.
pub fn theme_font() -> Option<SharedString> {
    current().font.iter().find(|f| orbiterm_term::settings::has_font(f)).map(|f| SharedString::from(*f))
}

/// The pointer over something that can be clicked.
pub fn pointer() -> CursorStyle {
    if current().crosshair { CursorStyle::Crosshair } else { CursorStyle::PointingHand }
}

/// The colour of a panel's frame.
pub fn frame() -> Hsla {
    if current().soft_lines { super::hair() } else { super::line() }
}

/// A cross hair mark, `size` points wide, in the accent.
fn reticle(size: f32) -> Div {
    let accent = c("accent");
    div()
        .absolute()
        .size(px(size))
        .child(div().absolute().left(px((size - 1.0) / 2.0)).top_0().w(px(1.0)).h_full().bg(accent))
        .child(div().absolute().top(px((size - 1.0) / 2.0)).left_0().h(px(1.0)).w_full().bg(accent))
}

/// What a panel puts over its frame: the two corner marks of the theme.
pub fn corner_marks() -> Vec<AnyElement> {
    match current().corners {
        Corners::Brackets => {
            let b = || div().absolute().size(px(8.0)).border_color(c("accent"));
            vec![b().top(px(-1.0)).left(px(-1.0)).border_t_2().border_l_2().into_any_element(), b().bottom(px(-1.0)).right(px(-1.0)).border_b_2().border_r_2().into_any_element()]
        }
        Corners::Crosshair => vec![reticle(11.0).top(px(-6.0)).left(px(-6.0)).into_any_element(), reticle(11.0).bottom(px(-6.0)).right(px(-6.0)).into_any_element()],
        Corners::Bar => vec![div().absolute().top(px(-1.0)).left(px(-1.0)).w(px(2.0)).h(px(20.0)).bg(c("accent")).into_any_element()],
    }
}

/// A header's ground, laid under its content.
pub fn header_ground() -> Option<AnyElement> {
    let stop = |hex: u32, a: f32, at: f32| linear_color_stop(Hsla::from(rgb(hex)).opacity(a), at);
    match current().header {
        Header::Plain => None,
        Header::Steel => Some(div().absolute().inset_0().bg(linear_gradient(180.0, stop(0x32353a, 1.0, 0.0), stop(0x131417, 1.0, 1.0))).into_any_element()),
        Header::Walnut => Some(
            div()
                .absolute()
                .inset_0()
                .bg(linear_gradient(90.0, stop(0x5e3018, 1.0, 0.0), stop(0x58290f, 1.0, 1.0)))
                .child(div().absolute().inset_0().bg(linear_gradient(180.0, linear_color_stop(Hsla::from(rgb(0xffd6aa)).opacity(0.16), 0.0), linear_color_stop(black().opacity(0.28), 1.0))))
                .into_any_element(),
        ),
    }
}

/// The colour of a header's note, when the theme sets one.
pub fn meta_color() -> Option<Hsla> {
    match current().header {
        Header::Plain => None,
        Header::Steel => Some(rgb(0xe2e5e8).into()),
        Header::Walnut => Some(rgb(0xe9d3bd).into()),
    }
}

/// The colour of the line under a header.
pub fn header_rule() -> Hsla {
    match current().header {
        Header::Plain => super::hair(),
        Header::Steel => c("accent"),
        Header::Walnut => rgb(0x2b1408).into(),
    }
}

/// A panel's tag: a filled label, or plain text on a track; `n` its track number (only where the theme numbers them).
pub fn tag(text: impl Into<SharedString>, n: Option<usize>) -> Div {
    let s = current();
    let text: SharedString = text.into();
    let text = if s.tag_upper { SharedString::from(text.to_uppercase()) } else { text };
    let base = div().flex().flex_none().items_center().h_full();
    let base = if let Some(font) = s.tag_font { base.font_family(font) } else { base };
    if s.tag_flat {
        base.px(px(10.0))
            .text_color(c("hi"))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(em(0.86))
            .when_some(n.filter(|_| s.numbered), |d, n| d.child(div().mr(px(9.0)).text_color(c("dim")).font_weight(FontWeight::NORMAL).child(format!("{n:02}"))))
            .child(text)
    } else {
        base.px(px(8.0)).bg(c("accent")).text_color(c("ink")).font_weight(if s.tag_font.is_some() { FontWeight::NORMAL } else { FontWeight::BOLD }).child(text)
    }
}

/// The scope reticle and its line, laid at the window's lower right as the page does; None for a theme without it. Put it in the
/// window's `render`, over the screens and under the questions. It takes no clicks.
pub fn watermark(window: &Window) -> Option<AnyElement> {
    let w = current().watermark?;
    let size = f32::from(window.viewport_size().height) * 0.3;
    let face = w.font.map(SharedString::from).unwrap_or_else(mono);
    Some(
        div()
            .absolute()
            .right(window.viewport_size().width * 0.03)
            .bottom(window.viewport_size().height * 0.06)
            .w(px(size))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .font_family(face)
            .child(
                div()
                    .relative()
                    .size(px(size))
                    .rounded_full()
                    .border_1()
                    .border_color(ca("accent", 0.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().absolute().left(px(size / 2.0)).top_0().w(px(1.0)).h(px(size * 0.25)).bg(ca("accent", 0.12)))
                    .child(div().absolute().left(px(size / 2.0)).bottom_0().w(px(1.0)).h(px(size * 0.25)).bg(ca("accent", 0.12)))
                    .child(div().absolute().top(px(size / 2.0)).left_0().h(px(1.0)).w(px(size * 0.25)).bg(ca("accent", 0.12)))
                    .child(div().absolute().top(px(size / 2.0)).right_0().h(px(1.0)).w(px(size * 0.25)).bg(ca("accent", 0.12)))
                    .child(div().text_color(ca("accent", 0.1)).text_size(px(size * 0.37)).font_weight(FontWeight::BOLD).child(w.big)),
            )
            .child(div().whitespace_nowrap().text_color(ca("accent", 0.28)).text_size(px(10.0)).child(w.caption))
            .into_any_element(),
    )
}
