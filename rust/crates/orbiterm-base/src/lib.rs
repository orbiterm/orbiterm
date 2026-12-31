//! What every part of Orbiterm shares: its folders, its settings, its languages and its themes, and how it starts other
//! programs, names a folder and masks a secret.
//! The languages and themes are the same files the Swift and Electron apps read (mac/Resources/web).

pub mod ais;
pub mod color;
pub mod dates;
#[cfg(windows)]
pub mod dpapi;
pub mod folders;
pub mod git;
pub mod i18n;
pub mod json;
pub mod links;
pub mod mask;
pub mod paths;
pub mod prefs;
pub mod proc;
pub mod program;
pub mod remote;
pub mod report;
pub mod screen;
pub mod shell;
pub mod streamer;
pub mod text;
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
