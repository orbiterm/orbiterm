//! VS Code's icon font, by name: the same code points the pages draw (git.js `CP`).

use gpui::prelude::*;
use gpui::*;

/// VS Code's `codicon.ttf` (Microsoft, CC BY 4.0), with one change: it also maps "m" (to a dot), because gpui refuses a font that has no "m".
pub const FONT: &[u8] = include_bytes!("../assets/fonts/codicon.ttf");

/// Adds the font to the text system. Once, before the first window.
pub fn load(cx: &mut App) {
    if let Err(e) = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(FONT)]) {
        tracing::warn!("the icon font was not loaded: {e:#}");
    }
}

pub fn glyph(name: &str) -> char {
    let cp = match name {
        "chevron-down" => 0xeab4,
        "chevron-right" => 0xeab6,
        "repo" => 0xea62,
        "repo-selected" => 0xec69,
        "git-branch" => 0xec6f,
        "check" => 0xeab2,
        "refresh" => 0xeb37,
        "ellipsis" => 0xea7c,
        "add" => 0xea60,
        "remove" => 0xeb3b,
        "discard" => 0xeae2,
        "go-to-file" => 0xea94,
        "cloud" => 0xebaa,
        "cloud-upload" => 0xeac3,
        "sync" => 0xea77,
        "arrow-up" => 0xeaa1,
        "arrow-down" => 0xea9a,
        "close" => 0xea76,
        "tag" => 0xea66,
        "source-control" => 0xea68,
        "files" => 0xeaf0,
        "git-fetch" => 0xecb2,
        "collapse-all" => 0xeac5,
        "target" => 0xebf8,
        "bell" => 0xeaa2,
        "error" => 0xea87,
        "warning" => 0xea6c,
        "repo-pull" => 0xeb40,
        "repo-push" => 0xeb41,
        "git-commit" => 0xeafc,
        "whitespace" => 0xeb7d,
        "map" => 0xec05,
        "remote" => 0xeb3a,
        "split-horizontal" => 0xeb56,
        "diff-single" => 0xec22,
        "open-preview" => 0xeb28,
        "edit" => 0xea73,
        "folder-opened" => 0xeaf7,
        "save" => 0xeb4b,
        "rocket" => 0xeb44,
        "trophy" => 0xecf9,
        "color-mode" => 0xeac6,
        "symbol-color" => 0xeb5c,
        "feedback" => 0xeb96,
        "organization" => 0xea7e,
        "search" => 0xea6d,
        "arrow-right" => 0xea9c,
        "replace" => 0xeb3d,
        "replace-all" => 0xeb3c,
        "case-sensitive" => 0xeab1,
        "whole-word" => 0xeb7e,
        "regex" => 0xeb38,
        "selection" => 0xeb85,
        "preserve-case" => 0xeb2e,
        "symbol-text" => 0xea93,
        // "circle-filled"
        _ => 0xea71,
    };
    char::from_u32(cp).unwrap_or('?')
}

/// An icon of VS Code's, 16 px high like the page's, in the colour it is given.
pub fn ci(name: &str, color: Hsla) -> Div {
    at(glyph(name), color)
}

/// The icon at this place of the font, or the theme's own in its stead: as large as the box is made.
pub fn at(place: char, color: Hsla) -> Div {
    let own = crate::glyphs::at_place(place).map(|own| svg().data(own.as_bytes()).cells(crate::glyphs::cells()).size_full().text_color(color));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(crate::pt(16.0))
        .font_family("codicon")
        .text_size(crate::pt(16.0))
        .line_height(relative(1.0))
        .text_color(color)
        .map(|d| match own {
            Some(own) => d.child(own),
            None => d.child(place.to_string()),
        })
}

/// The same, with the size of its own.
pub fn ci_sized(name: &str, px_size: f32, color: Hsla) -> Div {
    ci(name, color).size(crate::pt(px_size)).text_size(crate::pt(px_size))
}
