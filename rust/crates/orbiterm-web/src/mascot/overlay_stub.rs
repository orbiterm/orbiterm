//! Viktoria's window is made on the Mac only so far: here every call is a no-op and she never comes up.

use gpui::{App, Window};
use orbiterm_engine::view::{NativeEvent, SessionBrief};
use serde_json::Value;

pub fn init(_: &mut App) {}
pub fn refresh(_: &mut App) {}
pub fn reload(_: &mut App) {}
pub fn set_main(_: &mut Window, _: &mut App) {}
pub fn set_surfaces(_: Vec<Value>, _: Vec<Value>, _: Vec<Value>, _: &mut App) {}
pub fn main_moved(_: &mut App) {}
pub fn send(_: Value, _: &mut App) {}
pub fn sessions(_: &[SessionBrief], _: &mut App) {}
pub fn native_events(_: &[NativeEvent], _: &mut App) {}
pub fn social(_: &str, _: &mut App) {}
pub fn typing(_: &str, _: &mut App) {}
pub fn idle(_: f64, _: &mut App) {}
pub fn theme_chooser_opened(_: &mut App) {}
pub fn release_cursor(_: &mut App) {}
pub fn is_shown(_: &App) -> bool {
    false
}
