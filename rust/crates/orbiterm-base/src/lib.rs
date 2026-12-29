//! What every part of Orbiterm shares: its folders, its settings, its languages and its themes.
//! The languages and themes are the same files the Swift and Electron apps read (mac/Resources/web).

pub mod color;
#[cfg(windows)]
pub mod dpapi;
pub mod i18n;
pub mod paths;
pub mod prefs;
pub mod proc;
pub mod themes;

pub use i18n::{t, tp};

use include_dir::{Dir, include_dir};

pub(crate) static I18N_FILES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../../mac/Resources/web/i18n");
pub(crate) static THEMES_JSON: &str = include_str!("../../../../mac/Resources/web/themes/themes.json");

/// The version the app says it is.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Milliseconds since 1970.
pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}
