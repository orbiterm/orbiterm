//! What the env screens are made of (Swift EnvKit): capsule buttons, faces, a project's tile and its orbit of people, chips,
//! cards, bands. Sizes are EnvKit's rem (`r`) or points (`u`), both of the app's text size.

mod bands;
mod buttons;
mod choosing;
mod light;
mod motion;
mod people;
mod project;
mod words;

pub use bands::{band, either, pair, say};
pub use buttons::{Kind, Size, Step, Btn, btn, round, spinner, bar};
pub use choosing::{section, ends, card, listed, part, tick, radio, toggled, search, friend, segments, Confirm, asking, bubble, count, names};
pub use light::{bloom, dashes, edges, fade_in, focused, ground, molten_accent, shade, sheet_ground, win_bottom, win_top};
pub use motion::{Leaving, Move, Opens, Stands, anew, beam, fold as unfold, drop_in, leaves, moving, rise, risen, turning_on, under};
use motion::{Ember, Moving, fold, glint, more};
use people::{face_of, face_waiting_of};
pub use people::{face, face_mine, face_waiting, faces, role_chip, tag};
pub use project::{Tile, tile, handoff, ago, Orbit, Lap};
pub use words::{status, chip, path, folder, var, strong, code_medium, name_tag, name_tag_history, MARK, Rich, rich, stress, dot, note, sentence, trouble};
use buttons::turn;
use words::worded;
use light::{Stop, accent_stops, molten, round_light};
use project::*;
use crate::icons;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_env::api::Msg;
use orbiterm_env::editor::Tone;
use orbiterm_env::hub::PillKind;
use orbiterm_env::kit::{self as ek, Role};
use orbiterm_env::types::EnvPerson;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::{c, ca, em, hair, icon, mix, shape, sysmono as mono, tip};
use std::rc::Rc;
use std::time::Duration;

/// What differs by system: the Mac's, and Windows'.
pub fn os<T>(mac: T, win: T) -> T {
    if cfg!(windows) { win } else { mac }
}

/// `x` rem of the Swift kit: 16 points each, at the app's smallest text.
pub fn r(x: f32) -> Rems {
    em(x * 16.0 / orbiterm_ui::TEXT)
}

/// A size in points, at the app's smallest text.
pub fn u(points: f32) -> Rems {
    em(points / orbiterm_ui::TEXT)
}

/// An icon `x` rem tall; on the Mac the sign its symbol font has at that size. The themes with icons of their own have two sizes.
pub fn ic(svg: &'static str, x: f32, color: Hsla) -> Svg {
    if hand::own() {
        return icon(svg, if x < 0.95 { 0.75 } else { x } * 16.0 / orbiterm_ui::TEXT, color);
    }
    #[cfg(not(windows))]
    if let Some((own, w, h)) = icons::apple::of(svg) {
        return icon(own, 1.0, color).w(r(x * w)).h(r(x * h));
    }
    icon(svg, x * 16.0 / orbiterm_ui::TEXT, color)
}

/// The sign of a share without a folder here; its size on the Mac (its font's) and on Windows.
pub fn unlinked(mac: f32, win: f32, color: Hsla) -> Svg {
    if cfg!(windows) || hand::own() { ic(icons::UNLINKED, win, color) } else { ic(icons::UNLINKED_MAC, mac, color).w(r(mac * 1.65)).h(r(mac * 1.36)) }
}

/// `x` rem less `n` css pixels: a border of ours that main's SwiftUI shape doesn't have in its layout.
pub fn less_px(x: f32, n: f32) -> Rems {
    em((x * 16.0 - n / orbiterm_ui::scope::zoom()) / orbiterm_ui::TEXT)
}

/// Room inside an edge of 1 px: SwiftUI draws the edge over the room, css beside it.
pub fn inside(x: f32) -> Rems {
    if cfg!(windows) { r(x) } else { less_px(x, 1.0) }
}

/// How far apart lines of text stand: on the Mac the font's own height and `more` of a size between them (Swift's `lineSpacing`),
/// on Windows css's `line-height`.
pub fn lines(more: f32, css: f32) -> DefiniteLength {
    relative(if cfg!(windows) { css } else { 1.19 + more })
}

/// A text of several lines, `x` rem tall. On the Mac a line is `line` points high and `more` of its size is between two of them
/// (Swift's `lineSpacing`: none above the first, none under the last), on Windows css's `line-height`.
pub fn spread<T: Styled>(text: T, x: f32, line: f32, more: f32, css: f32) -> T {
    let text = text.text_size(r(x));
    if cfg!(windows) { text.line_height(relative(css)) } else { text.line_height(relative(line / (x * 16.0) + more)).my(r(-more * x / 2.0)) }
}

pub fn sans() -> SharedString {
    if hand::own() { mono() } else { shape::family_of("system") }
}

/// A name's colour: a person's, a file's, a variable's.
pub fn name_ink() -> Hsla {
    hand::either(c("hi"), c("txt"))
}

/// A page's title, `usual` rem tall; `own` rem tall and in capitals where the theme writes everything in one font.
pub fn title(text: String, usual: f32, own: f32) -> Div {
    let line = if hand::own() {
        crate::track::tight(shape::upper(&text), if hand::blocks() { 0.08 } else { 0.04 }).text_size(r(own))
    } else {
        crate::track::tight(text, -0.02).text_size(r(usual))
    };
    line.font_weight(FontWeight::BOLD).text_color(hand::heading(c("hi")))
}

/// A project's name over its page: its letters stay as they are everywhere.
pub fn project_title(text: String) -> Div {
    let line = crate::track::tight(text, hand::either(-0.025, 0.0)).line_height(relative(1.2)).text_color(hand::heading(c("hi")));
    if hand::own() { line.text_size(r(1.125)).font_weight(FontWeight::BOLD) } else { line.text_size(r(1.75)).font_weight(FontWeight::EXTRA_BOLD) }
}

/// A stronger hairline, for what can be pressed.
pub fn hair2() -> Hsla {
    hand::rim(0.28)
}

fn ansi(i: usize) -> Hsla {
    c(&format!("a{i}"))
}

fn blend(a: Hsla, b: Hsla) -> Background {
    linear_gradient(155.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0))
}

pub use orbiterm_ui::down;

/// The chosen row or tile: warm glass.
pub fn chosen() -> Background {
    if hand::own() {
        return hand::pick(0.0).into();
    }
    down(ca("accent", 0.24), ca("accent", 0.11))
}

pub fn ring() -> Hsla {
    hand::rim(0.46)
}

// ---------- buttons ----------

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// ---------- people ----------

// ---------- a project ----------

// ---------- words ----------

// ---------- choosing ----------

// ---------- questions ----------

// ---------- bands ----------
