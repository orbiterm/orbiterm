//! How the terminals look and behave: the app sets it from the user's settings, the view reads it while drawing.

use gpui::{Hsla, Rgba};
use crate::vt::CursorShape;
use orbiterm_base::themes;
use parking_lot::RwLock;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub font_family: String,
    pub font_size: f32,
    /// The cursor until a program picks another.
    pub cursor: CursorShape,
    pub cursor_blink: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_family: DEFAULT_FONT.into(),
            font_size: 13.0,
            cursor: CursorShape::Block,
            cursor_blink: true,
        }
    }
}

static CURRENT: LazyLock<RwLock<Arc<Settings>>> = LazyLock::new(Default::default);

pub fn get() -> Arc<Settings> {
    CURRENT.read().clone()
}

pub fn set(settings: Settings) {
    *CURRENT.write() = Arc::new(settings);
}

pub fn font_size() -> f32 {
    get().font_size
}

/// Font families on this computer, in small letters (the bundled ones included).
static FONTS: RwLock<Option<HashSet<String>>> = RwLock::new(None);
/// The same without the bundled ones: what the user has installed.
static OWN_FONTS: RwLock<Option<HashSet<String>>> = RwLock::new(None);
static FONTS_ADDED: AtomicU64 = AtomicU64::new(0);

/// Loads the fonts that come with the app and notes which ones this computer has.
pub fn load_fonts(cx: &mut gpui::App) {
    let families = |cx: &gpui::App| Some(cx.text_system().all_font_names().into_iter().map(|n| n.to_lowercase()).collect());
    *OWN_FONTS.write() = families(cx);
    let bundled = [
        // One file for each face: the Mac takes only the regular weight out of a variable font.
        include_bytes!("../assets/JetBrainsMono-Regular.ttf").as_slice(),
        include_bytes!("../assets/JetBrainsMono-Bold.ttf").as_slice(),
        include_bytes!("../assets/JetBrainsMono-Italic.ttf").as_slice(),
        include_bytes!("../assets/JetBrainsMono-BoldItalic.ttf").as_slice(),
        SYMBOLS_FONT_FILE,
    ];
    if let Err(e) = cx.text_system().add_fonts(bundled.into_iter().map(std::borrow::Cow::Borrowed).collect()) {
        tracing::warn!("bundled fonts not loaded: {e:#}");
    }
    *FONTS.write() = families(cx);
    FONTS_ADDED.fetch_add(1, Ordering::Relaxed);
}

/// How many times fonts were added while running: text shaped before may now fall back to other glyphs.
pub fn fonts_added() -> u64 {
    FONTS_ADDED.load(Ordering::Relaxed)
}

/// The terminal font, or the bundled one when this computer lacks it: the system's own stand-in is proportional and breaks
/// the grid.
pub fn terminal_font() -> String {
    let family = get().font_family.clone();
    if FONTS.read().is_some() && !has_font(&family) { DEFAULT_FONT.into() } else { drawn_as(&family).into() }
}

/// The Mac's system monospace, which no list of fonts names.
const SYSTEM_MAC: &str = "SF Mono";

/// The name to draw a family by.
pub fn drawn_as(family: &str) -> &str {
    if cfg!(target_os = "macos") && family == SYSTEM_MAC && !computer_has(family) { ".AppleSystemUIFontMonospaced" } else { family }
}

pub const DEFAULT_FONT: &str = "JetBrains Mono";
/// Nerd Font icons under any font (MIT, nerd-fonts).
pub const SYMBOLS_FONT: &str = "Symbols Nerd Font";
pub const SYMBOLS_FONT_FILE: &[u8] = include_bytes!("../assets/SymbolsNerdFont-Regular.ttf");

/// A colour of the view's own parts (its find bar), from the theme.
pub fn color(token: &str) -> Hsla {
    let c = themes::current().rgb(token);
    Rgba { r: c.r as f32, g: c.g as f32, b: c.b as f32, a: 1.0 }.into()
}

/// Whether this computer (or the app) has a font family.
pub fn has_font(family: &str) -> bool {
    (cfg!(target_os = "macos") && family == SYSTEM_MAC) || FONTS.read().as_ref().is_some_and(|h| h.contains(&family.to_lowercase()))
}

/// Whether this computer has a font family of its own, the bundled files not counted.
pub fn computer_has(family: &str) -> bool {
    OWN_FONTS.read().as_ref().is_some_and(|f| f.contains(&family.to_lowercase()))
}

/// The first of these font families this computer has itself, else the first bundled one.
pub fn installed(families: &[&'static str]) -> &'static str {
    families.iter().find(|f| computer_has(f)).copied().unwrap_or(DEFAULT_FONT)
}
