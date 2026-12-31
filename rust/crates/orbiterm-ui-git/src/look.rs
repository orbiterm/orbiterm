//! The page's sizes and colours: its CSS in the theme's tokens (git.css `#git`).

use gpui::*;
use orbiterm_git::history::LaneColor;
pub use orbiterm_ui::scope::{cpx, zoom};
use orbiterm_ui::hand;
use orbiterm_ui::{c, ca};

/// A size of the page's CSS, in pixels at the app's usual text, that follows the text setting.
pub fn u(px_size: f32) -> Rems {
    rems(px_size / orbiterm_ui::TEXT)
}

/// The page's font.
pub fn font() -> SharedString {
    orbiterm_ui::shape::system()
}

/// The code's font: the terminals' own.
pub fn code_font() -> SharedString {
    orbiterm_term::settings::terminal_font().into()
}

/// The code's size: the terminals', grown with the text setting as all of the page.
pub fn code_size() -> f32 {
    orbiterm_term::settings::get().font_size * zoom()
}

/// The page's lines, as high as its font asks (`line-height: normal`).
pub fn line_height() -> DefiniteLength {
    let size = cpx(13.0);
    relative(orbiterm_ui::line::tall(&font(), size) / size)
}

/// The same for a text of another size.
pub fn line_of(css_px: f32) -> Pixels {
    orbiterm_ui::line::normal(&font(), css_px)
}

/// Where the code sits: the terminals' background and text.
pub fn code_bg() -> Hsla {
    c("code-bg")
}
pub fn code_fg() -> Hsla {
    c("code-fg")
}

/// `--side`: the side bar's panel colour.
pub fn side() -> Hsla {
    if hand::own() { transparent_black() } else { ca("panel", 0.8) }
}
/// The ground of a card of the two themes with a hand of their own.
pub fn card() -> Hsla {
    if hand::blocks() { c("panel") } else { transparent_black() }
}
pub fn hover() -> Hsla {
    hand::touch(0.08)
}
pub fn selected() -> Hsla {
    hand::pick(0.18)
}
pub fn tool_hover() -> Hsla {
    hand::touch(0.14)
}
pub fn input_bg() -> Hsla {
    if hand::own() { transparent_black() } else { ca("bg", 0.65) }
}
/// `--icon`.
pub fn icon_color() -> Hsla {
    c(hand::either("dim", "txt2"))
}
pub fn icon_hi() -> Hsla {
    if hand::own() { hand::on() } else { c("accent-soft") }
}
/// `--focus`: round what has the keyboard.
pub fn focus() -> Hsla {
    hand::on()
}
/// The page's text.
pub fn text() -> f32 {
    hand::either(13.0, 12.0)
}

/// A lane's or badge's colour by name.
pub fn lane(color: LaneColor) -> Hsla {
    c(match color {
        LaneColor::Amber => "amber",
        LaneColor::Orange => "orange",
        LaneColor::Green => "green",
        LaneColor::Sky => "sky",
        LaneColor::Magenta => "magenta",
        LaneColor::Ref => "accent",
        LaneColor::Remote => "violet",
        LaneColor::Base => "cyan",
    })
}

/// A file's letter and name in an editor tab: the terminals' colours (git.js `LETTER`).
pub fn letter(staged: bool, status: &str) -> Hsla {
    let token = if staged {
        match status {
            "M" | "T" => "a11",
            "A" => "a10",
            "D" => "a9",
            "R" | "C" => "a14",
            _ => "a3",
        }
    } else {
        match status {
            "M" | "T" => "a3",
            "A" | "U" => "a2",
            "D" => "a1",
            "R" => "a6",
            _ => "a3",
        }
    };
    c(token)
}

/// A line of the diff that was removed, inserted: their washes and the stronger ones under the words (git.css `--del`…).
pub fn del() -> Hsla {
    ca("a1", 0.13)
}
pub fn del_t() -> Hsla {
    ca("a1", 0.24)
}
pub fn ins() -> Hsla {
    ca("a2", 0.09)
}
pub fn ins_t() -> Hsla {
    ca("a2", 0.18)
}
pub fn fill() -> Hsla {
    ca("a7", 0.20)
}
/// Line numbers.
pub fn ln() -> Hsla {
    c("a8")
}
