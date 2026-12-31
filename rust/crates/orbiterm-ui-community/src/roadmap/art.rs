//! The drawings of this page (the web page's inline SVGs) and the small shared pieces of its look.

use crate::common::{letter, upper};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::hand::{self, Looks, Pieces, either};
use orbiterm_ui::line::CssFont;
use orbiterm_ui::shape::spaced;
use orbiterm_ui::{c, em, icon, lit, tagged};

macro_rules! ic {
    ($name:ident, $view:literal, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"", $view,
            "\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
        );
    };
}

ic!(CHECK, "0 0 16 16", "2.8", r#"<path d="M3.2 8.5 6.5 11.6 12.8 4.8"/>"#);
ic!(CHECK_SMALL, "0 0 16 16", "1.8", r#"<path d="M3.2 8.5 6.5 11.6 12.8 4.8"/>"#);
ic!(X, "0 0 16 16", "1.8", r#"<path d="M4 4l8 8M12 4l-8 8"/>"#);
ic!(COPY, "0 0 24 24", "1.8", r#"<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"/>"#);
ic!(BELL, "0 0 24 24", "1.8", r#"<path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15zM10 21h4"/>"#);
ic!(LOCK, "0 0 24 24", "1.8", r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#);
ic!(INFO, "0 0 24 24", "1.8", r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7.5v.01"/>"#);
ic!(GO, "0 0 7 12", "1.8", r#"<path d="M1 1l5 5-5 5"/>"#);
pub const GITHUB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#000"><path d="M12 .5C5.65.5.5 5.65.5 12c0 5.08 3.29 9.39 7.86 10.91.57.11.78-.25.78-.55v-2.1c-3.2.7-3.88-1.36-3.88-1.36-.52-1.33-1.28-1.68-1.28-1.68-1.05-.71.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.71 1.26 3.37.96.1-.75.4-1.26.73-1.55-2.55-.29-5.24-1.28-5.24-5.69 0-1.26.45-2.29 1.19-3.09-.12-.29-.52-1.47.11-3.06 0 0 .97-.31 3.18 1.18a11 11 0 0 1 5.78 0c2.21-1.49 3.18-1.18 3.18-1.18.63 1.59.23 2.77.11 3.06.74.8 1.19 1.83 1.19 3.09 0 4.42-2.69 5.39-5.26 5.68.42.36.79 1.07.79 2.16v3.2c0 .31.21.67.79.55A11.5 11.5 0 0 0 23.5 12C23.5 5.65 18.35.5 12 .5Z"/></svg>"##;

// A status icon fills up as a task moves right.
ic!(ST_VOTE, "0 0 16 16", "1.5", r#"<circle cx="8" cy="8" r="6.25"/><path d="M5.2 9.2 8 6.4l2.8 2.8" stroke-width="1.6"/>"#);
ic!(ST_OPEN, "0 0 16 16", "1.5", r#"<circle cx="8" cy="8" r="6.25" stroke-dasharray="2.6 2"/>"#);
pub const ST_BUILD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.5"><circle cx="8" cy="8" r="6.25"/><path d="M8 3.5a4.5 4.5 0 0 1 0 9z" fill="#000" stroke="none"/></svg>"##;
pub const ST_REVIEW: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.5"><circle cx="8" cy="8" r="6.25"/><path d="M8 3.5a4.5 4.5 0 1 1-4.5 4.5H8z" fill="#000" stroke="none"/></svg>"##;
pub const ST_SHIPPED_DISC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="#000"/></svg>"##;
ic!(ST_SHIPPED_TICK, "0 0 16 16", "1.7", r#"<path d="M5 8.3 7.1 10.4 11 5.9"/>"#);

// Health.
ic!(HP_ON_TRACK, "0 0 16 16", "1.5", r#"<circle cx="8" cy="8" r="6.25"/><path d="M5.2 8.4 7.2 10.4 10.9 6" stroke-width="1.6"/>"#);
ic!(HP_AT_RISK, "0 0 16 16", "1.5", r#"<path d="M8 2.2 14.2 13H1.8z"/><path d="M8 6.3v3.2M8 11.2v.01" stroke-width="1.6"/>"#);
pub const HP_OFF_TRACK_BOX: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="2" y="2" width="12" height="12" rx="3" fill="#000"/></svg>"##;
ic!(HP_OFF_TRACK_X, "0 0 16 16", "1.6", r#"<path d="M5.6 5.6l4.8 4.8M10.4 5.6l-4.8 4.8"/>"#);

/// The tick in a box (css draws it with two borders, turned).
pub const TICK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="2"><path d="M3.55 8.21 7.09 11.74 13.45 5.38"/></svg>"##;

/// The roadmap's `--read`: the system's font, whatever the interface's is, but the theme's one face where it has only one.
pub fn read_font() -> SharedString {
    if hand::own() { orbiterm_ui::mono() } else { orbiterm_ui::shape::family_of("system") }
}

/// A size in the web page's pixels, in em of the app's text (12.5 px), so it grows with the text setting.
pub fn p(px_: f32) -> Rems {
    em(px_ / orbiterm_ui::TEXT)
}

/// A box's edge as these cards draw it (`inset 0 0 0 1px`): it takes no room from what is inside.
pub fn edge(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: true }]
}

/// A light all round, `blur` px wide.
pub fn glow(color: Hsla, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(blur), spread_radius: px(0.0), inset: false }]
}

/// The shadow of a sheet over the page, and its frame, `width` px outside it.
pub fn sheet_shadow(frame: Hsla, width: f32) -> Vec<BoxShadow> {
    vec![
        BoxShadow { color: black().opacity(0.9), offset: point(px(0.0), px(30.0)), blur_radius: px(80.0), spread_radius: px(-20.0), inset: false },
        BoxShadow { color: frame, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(width), inset: false },
    ]
}

/// How a text with `<b>` words looks: its size, its colour, theirs and their weight, the height of its lines.
pub struct Look {
    pub size: f32,
    pub ink: &'static str,
    pub bold: &'static str,
    pub weight: FontWeight,
    pub lines: f32,
}

pub const HINT: Look = Look { size: 12.0, ink: "txt3", bold: "txt2", weight: FontWeight::SEMIBOLD, lines: 1.45 };
pub const NOTE: Look = Look { size: 13.0, ink: "txt2", bold: "hi", weight: FontWeight::SEMIBOLD, lines: 1.5 };
pub const WHEN: Look = Look { lines: 1.35, ..NOTE };
pub const NUDGE: Look = Look { weight: FontWeight::BOLD, ..WHEN };
pub const IDEA: Look = Look { size: 14.0, ..NOTE };

/// A text of the catalogs with its `<b>` words, `values` put in afterwards.
pub fn rich(text: &str, values: &[(&str, &str)], look: &Look) -> Div {
    div().text_size(p(look.size)).text_color(c(look.ink)).line_height(relative(look.lines)).child(tagged::styled_as(text, values, c(look.bold), look.weight))
}

/// The small label over a title, in capitals (`.bld-lbl`).
pub fn label(text: &str) -> Div {
    let wide = if hand::blocks() { 0.16 } else { 0.06 };
    div().text_color(hand::heading(c("accent"))).css_font(orbiterm_ui::mono(), 12.0).font_weight(FontWeight::BOLD).child(spaced(&upper(text), wide))
}

/// A status icon at `size` px in a colour. Shipped is a disc with the check cut out of it.
pub fn status_icon(kind: &str, size: f32, color: Hsla) -> AnyElement {
    let one = |svg: &'static str| icon(svg, either(size, 16.0) / orbiterm_ui::TEXT, color).into_any_element();
    match kind {
        _ if hand::own() && !matches!(kind, "vote" | "open" | "build" | "review") => one(CHECK),
        "vote" => one(ST_VOTE),
        "open" => one(ST_OPEN),
        "build" => one(ST_BUILD),
        "review" => one(ST_REVIEW),
        _ => div()
            .relative()
            .flex_none()
            .size(p(size))
            .child(icon(ST_SHIPPED_DISC, size / orbiterm_ui::TEXT, color).absolute().top_0().left_0())
            .child(icon(ST_SHIPPED_TICK, size / orbiterm_ui::TEXT, c("panel")).absolute().top_0().left_0())
            .into_any_element(),
    }
}

/// The colour of a status ("--c" of the columns).
pub fn status_color(kind: &str) -> Hsla {
    match kind {
        "build" => c("amber"),
        "review" => c("violet"),
        "shipped" => c("green"),
        _ if hand::own() => c("sky"),
        _ => c("txt3"),
    }
}

/// A health icon at `size` px, lit with a group "seg" it stands in.
pub fn health_icon(kind: &str, size: f32, color: Hsla) -> AnyElement {
    let size = either(size, if size < 14.0 { 8.0 } else { 16.0 });
    let lit = |svg: &'static str| icon(svg, size / orbiterm_ui::TEXT, color).group_hover("seg", |s| s.text_color(either(c("hi"), hand::on())));
    let one = |svg: &'static str| lit(svg).into_any_element();
    match kind {
        "at_risk" => one(HP_AT_RISK),
        "off_track" if hand::own() => one(HP_OFF_TRACK_X),
        "off_track" => div()
            .relative()
            .flex_none()
            .size(p(size))
            .child(lit(HP_OFF_TRACK_BOX).absolute().top_0().left_0())
            .child(icon(HP_OFF_TRACK_X, size / orbiterm_ui::TEXT, c("panel")).absolute().top_0().left_0())
            .into_any_element(),
        _ => one(HP_ON_TRACK),
    }
}

/// The health's colour (`[data-h]` --hc).
pub fn health_color(kind: &str) -> Hsla {
    match kind {
        "at_risk" => either(c("accent-soft"), c("amber")),
        "off_track" => either(c("accent"), hand::letters(c("red"))),
        _ => either(c("txt2"), c("green")),
    }
}

/// A person's round letter, the picture over it when there is one. `you` draws the viewer's own letter in the accent.
pub fn person_av(name: &str, size: f32, picture: Option<&str>, you: bool, cx: &mut App) -> Div {
    let letter = if you { letter(&orbiterm_base::t("build.you")) } else { letter(name) };
    let pic = picture.and_then(|u| orbiterm_ui::pictures::picture(u, (size * 3.0) as u32, cx));
    div()
        .relative()
        .flex_none()
        .size(p(size))
        .rounded_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .font_family(read_font())
        .font_weight(FontWeight::BOLD)
        .text_size(p(size * 0.45))
        .when(you, |d| d.bg(c("accent")).text_color(c("ink")))
        .when(!you, |d| d.bg(orbiterm_ui::hand::wash(0.18)).text_color(c("accent-soft")))
        .when(hand::own(), |d| d.as_face(if you { hand::on() } else { orbiterm_ui::line() }).text_color(if you { hand::on() } else { c("txt2") }))
        .when(pic.is_some(), |d| d.text_color(gpui::transparent_black()))
        .child(letter)
        .when_some(pic, |d, pic| d.child(img(pic).absolute().inset_0().size_full().rounded_full().object_fit(ObjectFit::Cover)))
}

/// The dashed circle of "nobody yet".
pub fn nobody(size: f32) -> Div {
    div().flex_none().size(p(size)).rounded_full().border_dashed().border_color(either(c("txt3"), orbiterm_ui::line())).border(px(either(1.5, 1.0)))
}

/// The page's buttons (`.bld-btn`): in a frame, filled, filled but not to be used now, only words.
#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Framed,
    Filled,
    FilledOff,
    Plain,
}

pub fn bld_btn(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Btn) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(p(7.0))
        .min_h(p(36.0))
        .px(p(if kind == Btn::Plain { 8.0 } else { 16.0 }))
        .rounded(p(9.0))
        .border_1()
        .cursor_pointer()
        .group("btn")
        .whitespace_nowrap()
        .font_family(read_font())
        .text_size(p(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .aria_label(label.clone())
        .map(|d| match kind {
            _ if hand::own() => own_button(d, kind),
            Btn::Filled => {
                d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).hover(|s| s.border_color(lit(c("accent"), 1.08)).bg(lit(c("accent"), 1.08)).text_color(lit(c("ink"), 1.08)))
            }
            Btn::FilledOff => {
                orbiterm_ui::faded(d, c("accent"), c("ink"), c("panel"), 0.5).border_color(gpui::transparent_black()).cursor_default()
            }
            Btn::Plain => {
                d.border_color(gpui::transparent_black()).text_color(c("txt3")).hover(|s| s.text_color(c("hi")))
            }
            Btn::Framed => {
                d.border_color(orbiterm_ui::hand::rim(0.5)).text_color(c("accent-soft")).hover(|s| s.border_color(c("accent")).bg(orbiterm_ui::hand::touch(0.08)).text_color(c("hi")))
            }
        })
        .when(!label.is_empty(), |d| d.child(label))
}

/// The page's buttons in the two themes that have their own.
fn own_button(b: Stateful<Div>, kind: Btn) -> Stateful<Div> {
    let b = b.font_weight(FontWeight::BOLD).text_color(c("txt2"));
    match kind {
        Btn::Filled => b.as_main_key().hover(|s| s.as_main_key_over()),
        Btn::FilledOff => hand::resting(b).cursor_default(),
        Btn::Plain => b.border_0().hover(|s| s.as_key_over()),
        Btn::Framed => b.as_key().hover(|s| s.as_key_over()),
    }
}

/// The same with its icon in front of the words.
pub fn bld_icon(id: impl Into<ElementId>, ic: &'static str, label: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    let label: SharedString = label.into();
    let (rest, over) = match primary {
        true => (either(c("ink"), hand::main_ink()), either(c("ink"), hand::main_ink_over())),
        false => (either(c("accent-soft"), c("txt2")), either(c("hi"), hand::on())),
    };
    let mark = icon(ic, 16.0 / orbiterm_ui::TEXT, rest).group_hover("btn", move |s| s.text_color(over));
    bld_btn(id, "", if primary { Btn::Filled } else { Btn::Framed }).aria_label(label.clone()).child(mark).child(label)
}

/// The same, but one that can't be used now.
pub fn bld_off(b: Stateful<Div>) -> Stateful<Div> {
    b.opacity(0.5).cursor_default()
}
