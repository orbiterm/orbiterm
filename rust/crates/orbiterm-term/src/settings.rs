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
    pub zoom: f32,
    pub font_weight: u16,
    pub font_weight_bold: u16,
    pub font_ligatures: bool,
    pub terminal_rtl: bool,
    /// Times the font's own line height and cell width.
    pub terminal_line_height: f32,
    pub terminal_cell_width: f32,
    pub terminal_scroll_speed: f32,
    pub terminal_padding: [f32; 2],
    pub pane_scrollbars: bool,
    /// Whether a program may write to the clipboard (OSC 52).
    pub clipboard_write: bool,
    pub copy_on_select: bool,
    /// The cursor until a program picks another.
    pub cursor: CursorShape,
    pub cursor_blink: bool,
    /// Text never fades into its background: 4.5 is WCAG AA.
    pub minimum_contrast: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_family: DEFAULT_FONT.into(),
            font_size: 13.0,
            zoom: 1.0,
            font_weight: 400,
            font_weight_bold: 700,
            font_ligatures: false,
            terminal_rtl: true,
            terminal_line_height: 1.0,
            terminal_cell_width: 1.0,
            terminal_scroll_speed: 1.0,
            terminal_padding: [10.0, 8.0],
            pane_scrollbars: true,
            clipboard_write: true,
            // Windows copies what the mouse selects as the button comes up; the Mac doesn't.
            copy_on_select: cfg!(windows),
            cursor: CursorShape::Block,
            cursor_blink: true,
            minimum_contrast: 4.5,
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

pub fn zoom() -> f32 {
    get().zoom
}

pub fn font_size() -> f32 {
    let s = get();
    s.font_size * s.zoom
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
    match FONTS.read().as_ref() {
        Some(have) if !have.contains(&family.to_lowercase()) => DEFAULT_FONT.into(),
        _ => family,
    }
}

pub const DEFAULT_FONT: &str = "JetBrains Mono";
/// Nerd Font icons under any font (MIT, nerd-fonts).
pub const SYMBOLS_FONT: &str = "Symbols Nerd Font";
pub const SYMBOLS_FONT_FILE: &[u8] = include_bytes!("../assets/SymbolsNerdFont-Regular.ttf");

/// A colour of the view's own parts (its find bar, its scroll thumb), from the theme.
pub fn color(name: &str) -> Hsla {
    let theme = themes::current();
    let (token, alpha) = match name {
        "foreground" => ("txt", 1.0),
        "muted" => ("dim", 1.0),
        "accent" => ("accent", 1.0),
        "border" => ("accent", 0.22),
        "hover" => ("accent", 0.14),
        "input" => ("bg", 1.0),
        "popover" => ("panel", 1.0),
        "selection" => ("selection", 1.0),
        other => (other, 1.0),
    };
    let c = theme.rgb(token);
    Rgba { r: c.r as f32, g: c.g as f32, b: c.b as f32, a: alpha }.into()
}

/// Whether this computer (or the app) has a font family.
pub fn has_font(family: &str) -> bool {
    FONTS.read().as_ref().is_some_and(|h| h.contains(&family.to_lowercase()))
}

/// Whether this computer has a font family of its own, the bundled files not counted.
pub fn computer_has(family: &str) -> bool {
    OWN_FONTS.read().as_ref().is_some_and(|f| f.contains(&family.to_lowercase()))
}

/// The first of these font families this computer has itself, else the first bundled one.
pub fn installed(families: &[&'static str]) -> &'static str {
    families.iter().find(|f| computer_has(f)).copied().unwrap_or(DEFAULT_FONT)
}
