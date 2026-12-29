//! css's `font: 12px …`: such a text's line is as tall as its font asks (`line-height: normal`), not the 1.35 the pages'
//! texts inherit.

use gpui::*;
use std::sync::{Arc, OnceLock};

static FONTS: OnceLock<Arc<TextSystem>> = OnceLock::new();

pub fn init(cx: &App) {
    let _ = FONTS.set(cx.text_system().clone());
}

/// The height of a line of `family` at `size` points (`line-height: normal`): ascent and descent each on a whole pixel, as
/// WebKit adds them up.
pub fn normal(family: &SharedString, size: f32) -> Pixels {
    tall(family, px(size * crate::scope::zoom()))
}

/// The same for a text of `size` on the screen (a page the text size setting leaves alone).
pub fn tall(family: &SharedString, size: Pixels) -> Pixels {
    let Some(fonts) = FONTS.get() else { return size * 1.2 };
    let id = fonts.resolve_font(&font(family.clone()));
    fonts.ascent(id, size).round() + fonts.descent(id, size).abs().round()
}

pub trait CssFont: Styled {
    /// `font: <size>px <family>`.
    fn css_font(self, family: SharedString, size: f32) -> Self {
        let line = normal(&family, size);
        self.font_family(family).text_size(crate::pt(size)).line_height(line)
    }
}

impl<E: Styled> CssFont for E {}
