//! Orbiterm's two web pages, the orbit map and Viktoria, each in a web view that exists only while it is open.

mod boot;
pub mod map;
pub mod mascot;
#[cfg(target_os = "macos")]
mod native_mac;
#[cfg(windows)]
pub mod native_win;
mod power;
mod view;
