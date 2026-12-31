//! What a note is written in. LuNiZz and Marcus7z have colours of their own for what the words are; the sizes and the space round
//! them are the same in every theme, so the lines of a shared note break in the same places for everybody.
use crate::c;
use gpui::*;
use orbiterm_notes::document::Block;
use orbiterm_ui::hand;
use orbiterm_ui::shape::{Hand, hand as kind_of_hand};

/// The system's own font.
pub(crate) const SYSTEM: &str = ".SystemUIFont";

/// The font of a note: the system's, or in the two themes the interface's for one that nobody else sees.
pub(crate) fn family(shared: bool) -> SharedString {
    if hand::own() && !shared { orbiterm_ui::mono() } else { SYSTEM.into() }
}

/// The font of a block of code in it.
pub(crate) fn code_family(shared: bool) -> SharedString {
    if hand::own() && !shared { orbiterm_ui::mono() } else { crate::CODE_FONT.into() }
}

/// A heading's text.
pub(crate) fn heading(kind: &str) -> Hsla {
    match (kind_of_hand(), kind) {
        (Hand::Usual, _) => c("hi"),
        (_, "h1") => hand::heading(c("hi")),
        (Hand::Characters, "h2") => c("accent"),
        (Hand::Blocks, "h2") => hand::on(),
        _ => c("violet"),
    }
}

/// A block's words.
pub(crate) fn words(b: &Block) -> Hsla {
    match b.kind.as_str() {
        kind @ ("h1" | "h2" | "h3") => heading(kind),
        "quote" => quote().1,
        "todo" if b.checked => c("dim"),
        "code" => code().0,
        _ => c("txt"),
    }
}

/// The line beside a quote, and its text.
pub(crate) fn quote() -> (Hsla, Hsla) {
    if hand::own() { (c("amber"), c("txt")) } else { (c("accent"), c("hi")) }
}

/// The text of a block of code, and its ground.
pub(crate) fn code() -> (Hsla, Hsla) {
    if hand::own() { (c("green"), transparent_black()) } else { (c("code-fg"), c("code-bg")) }
}

/// A list's number.
pub(crate) fn number() -> Hsla {
    c(if hand::own() { "sky" } else { "accent" })
}

pub(crate) fn link() -> Hsla {
    c(if hand::own() { "sky" } else { "accent" })
}

/// The box of a thing to do, and its tick.
pub(crate) fn task(done: bool) -> Hsla {
    c(if done || !hand::own() { "accent" } else { "txt2" })
}

/// The ground of selected words.
pub(crate) fn selected() -> Hsla {
    hand::marked(crate::ca("accent", 0.35))
}

/// The markdown sign of a heading, which LuNiZz writes in the margin.
pub(crate) fn sign(kind: &str) -> Option<&'static str> {
    if kind_of_hand() != Hand::Characters {
        return None;
    }
    Some(match kind {
        "h1" => "#",
        "h2" => "##",
        "h3" => "###",
        _ => return None,
    })
}
