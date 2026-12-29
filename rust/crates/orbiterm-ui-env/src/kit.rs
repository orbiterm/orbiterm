//! What the env screens are made of (Swift EnvKit): capsule buttons, faces, a project's tile and its orbit of people, chips,
//! cards, bands. Sizes are EnvKit's rem (`r`) or points (`u`), both of the app's text size.

mod bands;
mod buttons;
mod choosing;
mod people;
mod project;
mod words;

pub use bands::{band, say, pair};
pub use buttons::{Kind, Size, Step, Btn, btn, round, spinner, bar};
pub use choosing::{section, ends, card, tick, radio, toggled, search, friend, segments, Confirm, bubble, count, names};
pub use people::{face, face_waiting, faces, role_chip, tag};
pub use project::{Tile, tile, handoff, ago, Orbit};
pub use words::{status, chip, path, var, strong, code_medium, name_tag, name_tag_history, MARK, Rich, rich, stress, dot, note, trouble};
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
use orbiterm_ui::{c, ca, em, hair, icon, mono, shape, tip};
use std::rc::Rc;
use std::time::Duration;

/// `x` rem of the Swift kit: 16 points each, at the app's smallest text.
pub fn r(x: f32) -> Rems {
    em(x * 16.0 / orbiterm_ui::TEXT)
}

/// A size in points, at the app's smallest text.
pub fn u(points: f32) -> Rems {
    em(points / orbiterm_ui::TEXT)
}

/// An icon `x` rem tall.
pub fn ic(svg: &'static str, x: f32, color: Hsla) -> Svg {
    icon(svg, x * 16.0 / orbiterm_ui::TEXT, color)
}

/// `x` rem less `n` css pixels: a border of ours that main's SwiftUI shape doesn't have in its layout.
pub fn less_px(x: f32, n: f32) -> Rems {
    em((x * 16.0 - n / orbiterm_ui::scope::zoom()) / orbiterm_ui::TEXT)
}

pub fn sans() -> SharedString {
    shape::family_of("system")
}

/// A stronger hairline, for what can be pressed.
pub fn hair2() -> Hsla {
    ca("accent", 0.28)
}

fn ansi(i: usize) -> Hsla {
    c(&format!("a{i}"))
}

fn blend(a: Hsla, b: Hsla) -> Background {
    linear_gradient(155.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0))
}

fn down(a: Hsla, b: Hsla) -> Background {
    linear_gradient(180.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0))
}

/// The chosen row or tile: warm glass.
pub fn chosen() -> Background {
    down(ca("accent", 0.24), ca("accent", 0.11))
}

pub fn ring() -> Hsla {
    ca("accent", 0.46)
}

// ---------- buttons ----------

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// ---------- people ----------

// ---------- a project ----------

// ---------- words ----------

// ---------- choosing ----------

// ---------- questions ----------

// ---------- bands ----------
