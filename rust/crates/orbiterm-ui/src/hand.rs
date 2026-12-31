//! LuNiZz and Marcus7z, the two themes with a hand of their own: a terminal drawn in characters, and a desk of boxes and rails. What a
//! screen draws of its own takes its colours by their role here (`rim`, `touch`, `pick`, `wash`, `well`), and its buttons, fields,
//! menus and tabs their frame (`Looks`); in every other theme these are the accent's shades the screen names, and no frame at all.

mod draw;
mod frames;
mod parts;
mod window;

pub use draw::*;
pub use frames::*;
pub use parts::*;
pub use window::*;

use crate::shape::{Hand, hand};
use crate::{c, ca, hair, line};
use gpui::*;
use gpui_base::input::InputEditorStyle;

/// Whether the theme has a hand of its own.
pub fn own() -> bool {
    hand() != Hand::Usual
}

/// Whether it is LuNiZz's: all characters.
pub fn characters() -> bool {
    hand() == Hand::Characters
}

/// Whether it is Marcus7z's: boxes and rails.
pub fn blocks() -> bool {
    hand() == Hand::Blocks
}

/// The words of the button for the one thing to do here (`as_main_key`), for an icon in it.
pub fn main_ink() -> Hsla {
    c(if blocks() { "ink" } else { "accent" })
}

/// The same under the pointer.
pub fn main_ink_over() -> Hsla {
    c(if blocks() { "ink" } else { "hi" })
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// The role's colour: the accent at `k`, or what the two themes have for it.
fn role(k: f32, characters: impl FnOnce() -> Hsla, blocks: impl FnOnce() -> Hsla) -> Hsla {
    match hand() {
        Hand::Usual => ca("accent", k),
        Hand::Characters => characters(),
        Hand::Blocks => blocks(),
    }
}

/// A box's border: `ca("accent", k)`. The two themes' lines have a colour of their own, but what is lit stays lit.
pub fn rim(k: f32) -> Hsla {
    let lines = || if k < 0.25 { hair() } else if k < 0.72 { line() } else { on() };
    role(k, lines, lines)
}

/// What the pointer is over: `ca("accent", k)`.
pub fn touch(k: f32) -> Hsla {
    role(k, || on().opacity(0.09), || on().opacity(0.1))
}

/// What is picked: `ca("accent", k)`.
pub fn pick(k: f32) -> Hsla {
    role(k, || hex(0x423c45), || hex(0x361a31))
}

/// A box that is a little lighter than what it lies on: `ca("accent", k)`.
pub fn wash(k: f32) -> Hsla {
    role(k, transparent_black, || ca("rule", 0.08))
}

/// What stands where something is still on its way: `ca("accent", k)`.
pub fn bone(k: f32) -> Hsla {
    role(k, || ca("rule", 0.12), || ca("rule", 0.12))
}

/// The ground of a field: black at `k`.
pub fn well(k: f32) -> Hsla {
    if own() { transparent_black() } else { black().opacity(k) }
}

/// The colour of what is on.
pub fn on() -> Hsla {
    match hand() {
        Hand::Usual => c("accent"),
        Hand::Characters => c("amber"),
        Hand::Blocks => c("magenta"),
    }
}

/// The text of what is picked.
pub fn picked_ink() -> Hsla {
    match hand() {
        Hand::Usual => c("hi"),
        Hand::Characters => hex(0xffe9c4),
        Hand::Blocks => white(),
    }
}

/// Behind selected text: `usual`, or the theme's own.
pub fn marked(usual: Hsla) -> Hsla {
    match hand() {
        Hand::Usual => usual,
        Hand::Characters => hex(0x7a5a2c),
        Hand::Blocks => hex(0x7a2257),
    }
}

/// A field's colours, with the caret and the selection of the two themes.
pub fn typed(usual: InputEditorStyle) -> InputEditorStyle {
    if own() { InputEditorStyle { caret: on(), selection: marked(usual.selection), ..usual } } else { usual }
}

/// The caret of a field: `usual`, or the theme's own.
pub fn caret(usual: Hsla) -> Hsla {
    if own() { on() } else { usual }
}

/// The lines of a tree.
pub fn tree() -> Hsla {
    hex(if hand() == Hand::Characters { 0x5d5f7e } else { 0x463b61 })
}

/// A heading's text: `usual`, amber where all is characters.
pub fn heading(usual: Hsla) -> Hsla {
    match hand() {
        Hand::Usual => usual,
        Hand::Characters => c("amber"),
        Hand::Blocks => c("hi"),
    }
}

/// The ground of what lies over the page: `usual`, but nothing shines through it in the two themes.
pub fn over_page(usual: Hsla) -> Hsla {
    match hand() {
        Hand::Usual => usual,
        Hand::Characters => c("bg"),
        Hand::Blocks => c("panel"),
    }
}

/// What lies over the page behind a window of its own.
pub fn scrim(usual: Hsla) -> Hsla {
    match hand() {
        Hand::Usual => usual,
        Hand::Characters => c("bg").opacity(0.78),
        Hand::Blocks => hex(0x0b0810).opacity(0.72),
    }
}

/// How the two themes frame what a screen draws. Each comes after the screen's own ground, border and colours, and changes nothing
/// in the other themes.
pub trait Looks: Styled + Sized {
    /// A button: `[ ]`, or a thin box in the text's own colour.
    fn as_key(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(transparent_black()).rim(Rim::Brackets(cpx4())),
            Hand::Blocks => self.bg(transparent_black()).rim(Rim::Own(0.46)),
        }
    }

    /// The same under the pointer.
    fn as_key_over(self) -> Self {
        if own() { self.bg(touch(0.0)).text_color(on()) } else { self }
    }

    /// The button for the one thing to do here.
    fn as_main_key(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.text_color(c("accent")).as_key(),
            Hand::Blocks => self.bg(c("accent")).text_color(c("ink")).rim(Rim::Own(0.0)),
        }
    }

    /// The same under the pointer.
    fn as_main_key_over(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.text_color(c("hi")).bg(touch(0.0)),
            Hand::Blocks => self.bg(c("accent-soft")).text_color(c("ink")),
        }
    }

    /// A field to write in: a line over it and one under it, or a thin box. The border's own colour says whether it is in use.
    fn as_field(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(transparent_black()).rim(Rim::OverUnder),
            Hand::Blocks => self.bg(transparent_black()),
        }
    }

    /// A menu, a note under the pointer: what lies over the page for a moment.
    fn as_float(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(over_page(black())).border_color(line()).rim(Rim::Double),
            Hand::Blocks => self.bg(over_page(black())).border_color(on().opacity(0.6)),
        }
    }

    /// A window over the page: a double frame in `color`, or a thin one.
    fn as_sheet(self, color: Hsla) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(c("bg")).border_color(color).rim(Rim::Double),
            Hand::Blocks => self.bg(c("bg")).border_color(color),
        }
    }

    /// One of several words side by side that is on, where each has a line between it and the next: a band in its own colour.
    fn as_chosen_word(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(pick(0.0)),
            Hand::Blocks => self.bg(on()).text_color(c("ink")),
        }
    }

    /// The one of several that is on: a tab, a part of a switch with words.
    fn as_chosen(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.text_color(on()).bg(pick(0.0)).rim(Rim::Brackets(cpx4())),
            Hand::Blocks => self.text_color(c("ink")).bg(on()).border_color(on()),
        }
    }

    /// The row of a list that is picked.
    fn as_picked(self) -> Self {
        if own() { self.bg(pick(0.0)).text_color(picked_ink()) } else { self }
    }

    /// A box with nothing behind it and no frame in LuNiZz, a lighter tile in Marcus7z.
    fn as_tile(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(transparent_black()).border_color(hair()),
            Hand::Blocks => self.bg(wash(0.0)).border_color(transparent_black()),
        }
    }
}

impl<E: Styled> Looks for E {}

fn cpx4() -> Pixels {
    crate::scope::cpx(4.0)
}
