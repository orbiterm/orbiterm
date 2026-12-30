//! The user's own look, from the settings: the terminals' font, its size and cursor, and the size of the interface.

use gpui::{App, Window};
use orbiterm_base::prefs;
use orbiterm_model::termlook::{self, ITermLook, TerminalFont, TerminalSize};
use orbiterm_term::settings::{self, has_font};
use orbiterm_term::vt::CursorShape;

/// Hands the user's choices to the terminals: at launch and after a change in Settings.
pub fn apply() {
    let iterm = ITermLook::current();
    let theme = orbiterm_ui::shape::current();
    let family = iterm.as_ref().and_then(|l| l.font_name.as_deref()).and_then(family_of);
    let family = TerminalFont::current(family, &has_font);
    let look = settings::Settings {
        font_family: if has_font(&family) { family } else { crate::ui::mono().into() },
        font_size: TerminalSize::current() as f32,
        // The theme's cursor when it asks for one, else the user's own of iTerm2.
        cursor: match iterm.as_ref().map(|l| l.cursor.shape) {
            _ if theme.cursor_bar => CursorShape::Bar,
            Some(termlook::CursorShape::Bar) => CursorShape::Bar,
            Some(termlook::CursorShape::Underline) => CursorShape::Underline,
            _ => CursorShape::Block,
        },
        cursor_blink: theme.cursor_blink.unwrap_or_else(|| iterm.as_ref().is_none_or(|l| l.cursor.blink)),
    };
    settings::set(look);
    #[cfg(target_os = "macos")]
    gpui_macos::set_option_as_alt(Some(if iterm.is_some_and(|l| l.option_as_meta) { gpui_macos::OptionAsAlt::Both } else { gpui_macos::OptionAsAlt::None }));
}

/// ⌘+ and ⌘-: every terminal's text, a point at a time. None: back to the usual size.
pub fn text_size(by: Option<f32>, window: &mut Window, cx: &mut App) {
    TerminalSize::set(by.map_or_else(TerminalSize::usual, |by| f64::from(settings::get().font_size + by)));
    settings::set(settings::Settings { font_size: TerminalSize::current() as f32, ..(*settings::get()).clone() });
    window.refresh();
    orbiterm_ui_settings::changed(orbiterm_ui_settings::Changed::TerminalLook, cx);
}

/// How large the interface draws, for text too small to read.
pub const UI_SCALES: [f64; 4] = [1.0, 1.1, 1.25, 1.4];

pub fn ui_scale() -> f32 {
    prefs::number("uiScale").filter(|s| UI_SCALES.contains(s)).unwrap_or(1.0) as f32
}

/// The family of a font iTerm2 names by its PostScript name ("MesloLGS-NF-Regular").
#[cfg(target_os = "macos")]
fn family_of(postscript: &str) -> Option<String> {
    let font = core_text::font::new_from_name(postscript, 13.0).ok()?;
    // For a font that isn't here the system hands over a stand-in.
    (font.postscript_name() == postscript).then(|| font.family_name())
}

#[cfg(not(target_os = "macos"))]
fn family_of(_: &str) -> Option<String> {
    None
}
