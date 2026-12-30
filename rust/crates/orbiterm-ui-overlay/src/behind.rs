//! What lies behind the picker and the Ring, and their size. On the Mac their page stands on a panel over the whole screen whose
//! `fullScreenUI` material (85 % of it) blurs and greys what is under it; on Windows the page dims by itself.

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::scope;
use std::time::Instant;

/// The material fades in for so long.
const MS: f32 = 220.0;

/// The material, `shown` of it (0 to 1).
pub(crate) fn material(shown: f32) -> Option<impl IntoElement> {
    let ground = Hsla::from(rgb(0x282828)).opacity(0.425);
    cfg!(target_os = "macos").then(|| div().absolute().inset_0().opacity(shown).child(div().size_full().bg(ground).backdrop(30.0, 1.8, px(0.0))))
}

/// How far it has come since `opened`.
pub(crate) fn come(opened: Instant) -> f32 {
    crate::motion::part(opened, 0.0, MS)
}

/// The overlay page isn't zoomed: the text size setting leaves the picker and the Ring as they are.
pub(crate) fn unzoomed(page: impl IntoElement) -> impl IntoElement {
    scope::scaled(page, 1.0 / scope::zoom())
}
