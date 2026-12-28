//! The terminals' font: the monospaced families of this computer, and the size and family the terminals draw in now.

use orbiterm_base::prefs;
use orbiterm_model::termlook::{ITermLook, TerminalFont};
use orbiterm_term::settings as term;
use std::sync::OnceLock;

pub const SIZES: std::ops::RangeInclusive<f64> = 9.0..=24.0;
const SIZE_KEY: &str = "terminalFontSize";

static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();

/// The monospaced families here, by name. None until `find` looked.
pub fn families() -> Option<&'static [String]> {
    FAMILIES.get().map(Vec::as_slice)
}

/// Looks for them, once (off the main thread: there can be hundreds of fonts).
pub fn find(text: &gpui::TextSystem) {
    FAMILIES.get_or_init(|| {
        let mut found: Vec<String> = monospaced(text).into_iter().filter(|f| term::has_font(f)).collect();
        found.sort_by_key(|f| f.to_lowercase());
        found.dedup();
        found
    });
}

#[cfg(target_os = "macos")]
fn monospaced(_: &gpui::TextSystem) -> Vec<String> {
    use core_text::font_descriptor::{SymbolicTraitAccessors, TraitAccessors};
    let Some(all) = core_text::font_collection::create_for_all_families().get_descriptors() else { return Vec::new() };
    all.iter().filter(|d| d.traits().symbolic_traits().is_monospace()).map(|d| d.family_name()).filter(|f| !f.starts_with('.')).collect()
}

/// Windows has no such mark: a font is monospaced when its "i" is as wide as its "W". The symbol fonts are too, and are left out.
#[cfg(not(target_os = "macos"))]
fn monospaced(text: &gpui::TextSystem) -> Vec<String> {
    const SYMBOLS: [&str; 10] = ["marlett", "wingdings", "wingdings 2", "wingdings 3", "webdings", "symbol", "mt extra", "holomdl2 assets", "segoe mdl2 icons", "segoe fluent icons"];
    let width = |id, ch| text.advance(id, gpui::px(100.0), ch).ok().map(|s| f32::from(s.width));
    text.all_font_names()
        .into_iter()
        .filter(|f| !f.starts_with(['.', '@']) && !SYMBOLS.contains(&f.to_lowercase().as_str()))
        .filter(|f| {
            let id = text.resolve_font(&gpui::font(f.clone()));
            matches!((width(id, 'i'), width(id, 'W')), (Some(i), Some(w)) if i > 0.0 && (i - w).abs() < 0.01)
        })
        .collect()
}

/// The family of the font iTerm2 is set to, which it names by its PostScript name ("MesloLGS-NF-Regular").
fn iterm_family() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        static FAMILY: OnceLock<Option<String>> = OnceLock::new();
        FAMILY
            .get_or_init(|| {
                let name = ITermLook::current()?.font_name?;
                let font = core_text::font::new_from_name(&name, 13.0).ok()?;
                // For a font that isn't here the system hands over a stand-in.
                (font.postscript_name() == name).then(|| font.family_name())
            })
            .clone()
    }
    #[cfg(not(target_os = "macos"))]
    None
}

/// What the terminals draw in while nothing is picked, and whether that comes from iTerm2.
pub fn usual() -> (String, bool) {
    let iterm = iterm_family();
    let from_iterm = iterm.is_some();
    (TerminalFont::usual(iterm, &term::has_font), from_iterm)
}

/// The family the terminals draw in now.
pub fn current() -> String {
    TerminalFont::current(iterm_family(), &term::has_font)
}

/// The size of the terminals' text in points.
pub fn size() -> f64 {
    prefs::number(SIZE_KEY).filter(|s| *s >= *SIZES.start()).or_else(|| ITermLook::current().and_then(|l| l.font_size)).unwrap_or(13.0).clamp(*SIZES.start(), *SIZES.end())
}

pub fn set_size(n: f64) {
    prefs::set(SIZE_KEY, n.clamp(*SIZES.start(), *SIZES.end()));
}
