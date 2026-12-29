//! What a theme changes besides its colours: the corners of a panel, how its tag and header look, the font, the mouse pointer and the
//! marks drawn over the window. One `Shape` for each such theme, all in this file, taken from web/themes/{mur47,hk416,emir}.css and
//! `ThemeSpec.ui` (`--font`, `--theme-id`). Every screen reads `current()`, so a theme's structure follows everywhere. The default
//! look is `DEFAULT`; a theme with no entry here is the default look in its own colours.
//!
//! Not drawn: the mouse pointer's own picture (GPUI has only the system's, the nearest is taken). Text with letter spacing (`spaced`) is drawn letter by letter, so it is only for the few
//! words of a tag or a mark.

use super::scope::cpx;
use super::{c, ca, em, mono};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, themes};
use std::sync::atomic::{AtomicBool, Ordering};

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
    /// The reticle's size and the mark's, as shares of the window's height.
    pub size: f32,
    pub text: f32,
    /// The ring's and the lines' width, and how far the lines reach in.
    pub stroke: f32,
    pub reach: f32,
    /// How strong the ring, the lines, the mark and the caption are.
    pub ink: [f32; 4],
    /// How far under the reticle the caption ends, and the space between its letters in its own size.
    pub under: f32,
    pub spacing: f32,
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
    /// The space between a tag's letters, in its own size.
    pub tag_spacing: f32,
    /// Panels are numbered tracks, "01 TAG" (Emir): use `panel_numbered`.
    pub numbered: bool,
    /// Frames of panels and buttons are the soft hairline, not the accent's line.
    pub soft_lines: bool,
    /// What stands in a terminal's head in place of the hexagon, on the theme's header ground (MUR47's "47").
    pub stamp: Option<&'static str>,
    /// Every clickable thing has the cross hair for a pointer (MUR47).
    pub crosshair: bool,
    pub watermark: Option<Watermark>,
    /// A time ruler along the top bar's lower edge (Emir).
    pub ruler: bool,
    /// No bloom behind the page, no scan lines and no vignette over it (Emir).
    pub flat: bool,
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
    tag_spacing: 0.0,
    numbered: false,
    soft_lines: false,
    stamp: None,
    crosshair: false,
    watermark: None,
    ruler: false,
    flat: false,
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
    tag_spacing: 0.12,
    stamp: Some("47"),
    crosshair: true,
    watermark: Some(Watermark {
        big: "47",
        caption: "AKM-47 // SN 1947-0047 // CAL 7.62x39",
        font: Some("Black Ops One"),
        size: 0.32,
        text: 0.15,
        stroke: 2.0,
        reach: 0.28,
        ink: [0.07, 0.08, 0.06, 0.16],
        under: 20.0,
        spacing: 0.18,
    }),
    ..DEFAULT
};

const HK416: Shape = Shape {
    id: "hk416",
    font: &["JetBrains Mono", "SF Mono", "Cascadia Code", "Cascadia Mono", "Menlo", "Consolas"],
    corners: Corners::Crosshair,
    header: Header::Steel,
    tag_upper: true,
    tag_spacing: 0.12,
    watermark: Some(Watermark {
        big: "416",
        caption: "HK-416 // 5.56 NATO",
        font: None,
        size: 0.3,
        text: 0.11,
        stroke: 1.0,
        reach: 0.25,
        ink: [0.12, 0.12, 0.1, 0.28],
        under: 22.0,
        spacing: 0.24,
    }),
    ..DEFAULT
};

const EMIR: Shape = Shape {
    id: "emir",
    font: &["Geist Mono", "SF Mono", "JetBrains Mono", "Menlo", "Consolas"],
    corners: Corners::Bar,
    tag_upper: true,
    tag_flat: true,
    tag_spacing: 0.12,
    numbered: true,
    soft_lines: true,
    ruler: true,
    flat: true,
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

/// The fonts that come with the themes (all SIL Open Font License, their licences beside them). Emir's two cuts were web fonts, which
/// GPUI can't read: assets/fonts has them as TrueType.
const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../../../../mac/Resources/web/themes/fonts/ShareTechMono-Regular.ttf"),
    include_bytes!("../../../../mac/Resources/web/themes/fonts/BlackOpsOne-Regular.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../assets/fonts/GeistMono-SemiBold.ttf"),
];
const FAMILIES: [&str; 3] = ["Share Tech Mono", "Black Ops One", "Geist Mono"];
static LOADED: AtomicBool = AtomicBool::new(false);

/// Adds the themes' fonts, once.
pub fn load_fonts(cx: &mut App) {
    if LOADED.load(Ordering::Relaxed) {
        return;
    }
    match cx.text_system().add_fonts(FONT_FILES.into_iter().map(std::borrow::Cow::Borrowed).collect()) {
        Ok(()) => LOADED.store(true, Ordering::Relaxed),
        Err(e) => tracing::warn!("theme fonts not loaded: {e:#}"),
    }
}

/// Whether text can be drawn in this family: it came with a theme, or this computer has it.
fn has(family: &str) -> bool {
    (FAMILIES.contains(&family) && LOADED.load(Ordering::Relaxed)) || orbiterm_term::settings::has_font(family)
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

/// The font of what is read as text (the pages' `--font-sans`): the interface font, and the system's where that is the
/// monospaced one.
pub fn sans() -> SharedString {
    ui_font().unwrap_or_else(|| family_of("system"))
}

/// The theme's own font, if this computer has one of its families.
pub fn theme_font() -> Option<SharedString> {
    current().font.iter().find(|f| has(f)).map(|f| SharedString::from(*f))
}

/// Semibold text. Emir's font has its 600 cut as a family of its own, so the weight alone would draw the regular one.
pub fn semibold<T: Styled>(el: T) -> T {
    if theme_font().as_deref() == Some("Geist Mono") { el.font_family("Geist Mono SemiBold").font_weight(FontWeight::SEMIBOLD) } else { el.font_weight(FontWeight::SEMIBOLD) }
}

/// The pointer over something that can be clicked.
pub fn pointer() -> CursorStyle {
    if current().crosshair { CursorStyle::Crosshair } else { CursorStyle::PointingHand }
}

/// The colour of a panel's frame.
pub fn frame() -> Hsla {
    if current().soft_lines { super::hair() } else { super::line() }
}

/// A cross hair mark, `size` points wide, in the accent, with a little of its light around it.
fn reticle(size: f32) -> Div {
    let at = px((size - 1.0) / 2.0);
    let bar = || div().absolute().bg(c("accent")).shadow(vec![BoxShadow { color: ca("accent", 0.7), offset: point(px(0.0), px(0.0)), blur_radius: px(6.0), spread_radius: px(0.0), inset: false }]);
    div().absolute().size(px(size)).child(bar().left(at).top_0().w(px(1.0)).h_full()).child(bar().top(at).left_0().h(px(1.0)).w_full())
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

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// A gradient of more colours than GPUI's two: parts side by side, each from one stop to the next. `down`: from the top, else from
/// the left. The stops start at 0 and end at 1.
fn ramp(down: bool, stops: &[(Hsla, f32)]) -> Div {
    let parts = stops.windows(2).map(|w| {
        let share = relative(w[1].1 - w[0].1);
        let part = div().flex_none().bg(linear_gradient(if down { 180.0 } else { 90.0 }, linear_color_stop(w[0].0, 0.0), linear_color_stop(w[1].0, 1.0)));
        if down { part.w_full().h(share) } else { part.h_full().w(share) }
    });
    div().absolute().inset_0().flex().when(down, |d| d.flex_col()).children(parts)
}

/// Thin marks painted over a ground: `each` gives them for its size, as places in it with their colour.
fn marks(each: impl Fn(Size<Pixels>, &mut dyn FnMut(f32, f32, f32, f32, Hsla)) + 'static) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            each(b.size, &mut |x, y, w, h, color| {
                let at = Bounds { origin: b.origin + point(px(x), px(y)), size: size(px(w), px(h)) };
                let inside = at.intersect(&b);
                if inside.size.width > px(0.0) && inside.size.height > px(0.0) {
                    window.paint_quad(fill(inside, color));
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// The grain of the walnut: thin lines that lean a little, drawn as steps of a point.
fn grain(size: Size<Pixels>, put: &mut dyn FnMut(f32, f32, f32, f32, Hsla)) {
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    for x in (0..w as usize).step_by(230) {
        put(x as f32 + 60.0, 0.0, 80.0, h, black().opacity(0.1));
    }
    // How often a line comes, how far it goes before it moves a point, which way, and where its colours are.
    let rows = [(9.0, 41.0, -1.0, 2.0, 0x190a03, 0.38), (9.0, 41.0, -1.0, 5.0, 0x964e22, 0.3), (11.0, 48.0, 1.0, 4.0, 0x140802, 0.22)];
    for (every, run, lean, at, color, alpha) in rows {
        for step in 0..(w / run).ceil() as usize {
            let mut y = (at + lean * step as f32).rem_euclid(every);
            while y < h {
                put(step as f32 * run, y, run, 1.0, hex(color).opacity(alpha));
                y += every;
            }
        }
    }
}

/// A header's ground, laid under its content.
pub fn header_ground() -> Option<AnyElement> {
    let ground = div().absolute().inset_0();
    Some(match current().header {
        Header::Plain => return None,
        Header::Steel => ground
            .child(ramp(true, &[(hex(0x32353a), 0.0), (hex(0x1c1e22), 0.55), (hex(0x131417), 1.0)]))
            .child(marks(|size, put| {
                for x in (0..f32::from(size.width) as usize).step_by(45) {
                    put(x as f32 + 36.0, 0.0, 3.0, f32::from(size.height), black().opacity(0.25));
                }
                put(0.0, 0.0, f32::from(size.width), 1.0, white().opacity(0.08));
            }))
            .into_any_element(),
        Header::Walnut => {
            let light = |a: f32| hex(0xffd6aa).opacity(a);
            ground
                .child(ramp(false, &[(hex(0x5e3018), 0.0), (hex(0x74401f), 0.22), (hex(0x5a2b13), 0.48), (hex(0x6f3b1c), 0.74), (hex(0x58290f), 1.0)]))
                .child(marks(grain))
                .child(ramp(true, &[(light(0.16), 0.0), (light(0.04), 0.35), (light(0.0), 0.55)]))
                .child(div().absolute().left_0().right_0().bottom_0().h(relative(0.45)).bg(linear_gradient(180.0, linear_color_stop(black().opacity(0.0), 0.0), linear_color_stop(black().opacity(0.28), 1.0))))
                .into_any_element()
        }
    })
}

/// What a theme lays on the top bar's ground, under what stands in it: gunmetal or steel with a line along its foot, or a time ruler,
/// which goes red while a session waits for you. None for the others. The bar must be `relative`.
pub fn top_ground(waiting: bool) -> Option<AnyElement> {
    let s = current();
    if s.ruler {
        let tick = if waiting { ca("warn", 0.72) } else { ca("accent", 0.275) };
        return Some(
            marks(move |size, put| {
                let foot = f32::from(size.height);
                for x in (0..f32::from(size.width) as usize).step_by(8) {
                    let tall = if x % 64 == 0 { 6.0 } else { 3.0 };
                    put(x as f32, foot - tall, 1.0, tall, tick);
                }
            })
            .into_any_element(),
        );
    }
    // The colours down the bar, the brushed lines on it (how strong, how often), its line at the foot and its light at the top.
    let (stops, brush, every, foot, top) = match s.header {
        Header::Plain => return None,
        Header::Steel => ([(hex(0x2a2c30), 0.0), (hex(0x17181b), 0.65), (hex(0x0f1012), 1.0)], 0.03, 3, c("accent"), 0.08),
        Header::Walnut => ([(hex(0x252b28), 0.0), (hex(0x161a18), 0.6), (hex(0x121513), 1.0)], 0.022, 2, hex(0x6b3a1e), 0.05),
    };
    Some(
        div()
            .absolute()
            .inset_0()
            .child(ramp(true, &stops))
            .child(marks(move |size, put| {
                let (w, h) = (f32::from(size.width), f32::from(size.height));
                for y in (0..h as usize).step_by(every) {
                    put(0.0, h - 1.0 - y as f32, w, 1.0, white().opacity(brush));
                }
                put(0.0, 0.0, w, 1.0, white().opacity(top));
                put(0.0, h - 2.0, w, 2.0, foot);
            }))
            .into_any_element(),
    )
}

/// In capitals, as the user's language writes them.
pub fn upper(text: &str) -> String {
    if i18n::lang() == "tr" { text.replace('i', "\u{130}").to_uppercase() } else { text.to_uppercase() }
}

/// A few words with space between their letters (`by` em of the text's own size, as CSS `letter-spacing`, after the last
/// one too). Each letter is placed by itself, so the widths are the text's own, not rounded.
pub fn spaced(text: &str, by: f32, _text_size: impl Into<AbsoluteLength>) -> Div {
    div().flex().flex_none().whitespace_nowrap().child(Spaced { text: text.to_owned(), by })
}

struct Spaced {
    text: String,
    by: f32,
}

impl Spaced {
    /// The letters shaped at the current text style, and the room one takes.
    fn letters(&self, window: &Window) -> (Vec<ShapedLine>, Pixels, Pixels) {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let step = size * self.by;
        let font = style.font();
        let lines = self
            .text
            .chars()
            .map(|ch| {
                let s: SharedString = if ch == ' ' { "\u{a0}".into() } else { ch.to_string().into() };
                let run = TextRun { len: s.len(), font: font.clone(), color: style.color, background_color: None, underline: None, strikethrough: None };
                window.text_system().shape_line(s, size, &[run], None)
            })
            .collect::<Vec<_>>();
        let width = lines.iter().map(|l| l.width + step).fold(px(0.0), |a, b| a + b);
        (lines, width, style.line_height_in_pixels(window.rem_size()))
    }
}

impl Element for Spaced {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let (_, width, height) = self.letters(window);
        let mut style = Style::default();
        style.size = size(width.into(), height.into());
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let (lines, _, height) = self.letters(window);
        let step = window.text_style().font_size.to_pixels(window.rem_size()) * self.by;
        let mut x = bounds.left();
        for line in lines {
            let _ = line.paint(point(x, bounds.top()), height, TextAlign::Left, None, window, cx);
            x += line.width + step;
        }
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
    let size = if s.tag_flat { em(0.86) } else { em(1.0) };
    let name = match (s.tag_upper, s.tag_spacing > 0.0) {
        (_, true) => spaced(&upper(&text), s.tag_spacing, size),
        (true, _) => div().child(upper(&text)),
        // style.css `.tag`: `letter-spacing: 0.04em`.
        _ => spaced(&text, 0.04, size),
    };
    let base = div().flex().flex_none().items_center().h_full().when_some(s.tag_font, |d, font| d.font_family(font));
    if s.tag_flat {
        base.px(cpx(10.0))
            .text_color(c("hi"))
            .map(semibold)
            .text_size(size)
            .when_some(n.filter(|_| s.numbered), |d, n| d.child(div().mr(cpx(9.0)).text_color(c("dim")).font_weight(FontWeight::NORMAL).child(spaced(&format!("{n:02}"), s.tag_spacing, size))))
            .child(name)
    } else {
        base.px(cpx(8.0)).bg(c("accent")).text_color(c("ink")).font_weight(if s.tag_font.is_some() { FontWeight::NORMAL } else { FontWeight::BOLD }).child(name)
    }
}

/// A note's name on a tag: the writer's own text, so a flat theme neither capitalises nor tracks it (`.tag.np-name`).
pub fn tag_written(text: impl Into<SharedString>) -> Div {
    let s = current();
    if !s.tag_flat {
        return tag(text, None);
    }
    let size = em(0.86);
    div()
        .flex()
        .flex_none()
        .items_center()
        .h_full()
        .when_some(s.tag_font, |d, font| d.font_family(font))
        .px(cpx(10.0))
        .text_color(c("hi"))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(size)
        .child(div().child(text.into()))
}

/// A note's name in the strip of its own window: that page has no Emir rules (only its colours and font), so the tag keeps the
/// plain look: filled, bold, as written (no tracking: the page's `.npw-name` has none).
pub fn tag_window(text: impl Into<SharedString>) -> Div {
    let s = current();
    if !s.tag_flat {
        return tag(text, None);
    }
    let size = em(1.0);
    div()
        .flex()
        .flex_none()
        .items_center()
        .h_full()
        .px(cpx(8.0))
        .bg(c("accent"))
        .text_color(c("ink"))
        .text_size(size)
        .child(semibold(div().child(text.into())))
}

/// The chats' tag: `#chats > header .tag` keeps the filled look (accent ground, bold, `letter-spacing: 0.04em`, 8 px) in the
/// themes whose other tags are flat; what they add (small capitals, the track number) stays.
pub fn tag_filled(text: impl Into<SharedString>, n: Option<usize>) -> Div {
    let s = current();
    let text: SharedString = text.into();
    if !s.tag_flat {
        // `#chats > header .tag` keeps the base tag: accent ground, 700, `letter-spacing: 0.04em`, in the theme's tag font and case.
        let name = spaced(&if s.tag_upper { upper(&text) } else { text.to_string() }, 0.04, em(1.0));
        let weight = if s.tag_font.is_some() { FontWeight::NORMAL } else { FontWeight::BOLD };
        return div().flex().flex_none().items_center().h_full().when_some(s.tag_font, |d, font| d.font_family(font)).px(cpx(8.0)).bg(c("accent")).text_color(c("ink")).font_weight(weight).child(name);
    }
    let size = em(1.0);
    let name = spaced(&if s.tag_upper { upper(&text) } else { text.to_string() }, 0.04, size);
    div()
        .flex()
        .flex_none()
        .items_center()
        .h_full()
        .when_some(s.tag_font, |d, font| d.font_family(font))
        .px(cpx(8.0))
        .bg(c("accent"))
        .text_color(c("ink"))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(size)
        .when_some(n.filter(|_| s.numbered), |d, n| d.child(div().mr(cpx(9.0)).text_color(c("dim")).font_weight(FontWeight::NORMAL).child(spaced(&format!("{n:02}"), 0.04, size))))
        .child(name)
}

/// The scope reticle and its line, laid at the window's lower right as the page does; None for a theme without it. Put it in the
/// window's `render`, over the screens and under the questions. It takes no clicks.
pub fn watermark(window: &Window) -> Option<AnyElement> {
    let w = current().watermark?;
    let view = window.viewport_size();
    let (width, height) = (f32::from(view.width), f32::from(view.height));
    let (size, face) = (height * w.size, w.font.map(SharedString::from).unwrap_or_else(mono));
    let [ring, lines, mark, caption] = w.ink;
    // The four lines from the ring towards the middle.
    let (mid, reach) = (px((size - w.stroke) / 2.0), px(size * w.reach));
    let line = || div().absolute().bg(ca("accent", lines));
    let down = || line().left(mid).w(px(w.stroke)).h(reach);
    let across = || line().top(mid).h(px(w.stroke)).w(reach);
    let bold = w.font.is_none();
    let box_ = || div().absolute().right(px(width * 0.03)).w(px(size)).flex().items_center().justify_center().font_family(face.clone());
    Some(
        div()
            .absolute()
            .inset_0()
            .child(
                box_()
                    .bottom(px(height * 0.06))
                    .h(px(size))
                    .child(down().top_0())
                    .child(down().bottom_0())
                    .child(across().left_0())
                    .child(across().right_0())
                    .child(div().absolute().inset_0().rounded_full().border(px(w.stroke)).border_color(ca("accent", ring)))
                    .text_color(ca("accent", mark))
                    .text_size(px(height * w.text))
                    .line_height(relative(1.0))
                    .font_weight(if bold { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .child(if bold { spaced(w.big, 0.08, px(height * w.text)) } else { div().child(w.big) }),
            )
            .child(
                box_()
                    .bottom(px(height * 0.06 - w.under))
                    .h(px(10.0))
                    .text_color(ca("accent", caption))
                    .text_size(px(10.0))
                    .line_height(relative(1.0))
                    .font_weight(if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .child(spaced(w.caption, w.spacing, px(10.0))),
            )
            .into_any_element(),
    )
}

/// The map's name, `.maptag span`: it is not a `.tag`, so a theme's case, spacing and font for tags do not reach it (only a flat-tag
/// theme restyles it as it does the others).
pub fn map_tag(text: impl Into<SharedString>, n: Option<usize>) -> Div {
    let s = current();
    if s.tag_flat {
        return tag(text, n);
    }
    div().flex().flex_none().items_center().h_full().px(cpx(8.0)).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD).child(text.into())
}
