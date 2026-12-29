//! Viktoria, the figure that walks on the windows: drawn in-process (`draw`) on the 3D kit, her behaviour in `brain`, her window
//! in `overlay`. This file is her switch, her mischief level, her download (`asset`) and what the app tells her.

pub mod anim;
pub mod brain;
pub mod clips;
pub mod draw;
pub mod fbx;
mod face;
pub mod figure;
pub mod gltf;
pub mod pak;
pub mod rig;
pub mod spring;
pub mod tree;
pub mod vrm;

mod asset;
#[cfg(target_os = "macos")]
mod mac;
mod overlay;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use overlay::{Probe, edges_of, probe, takes_click_at};

/// How large the bubble with this text is (what the figure is told), for a run that checks it.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn bubble_size(text: &str, cx: &gpui::App) -> (f32, f32) {
    face::measurer(cx.text_system().clone())(text)
}
mod place;
#[cfg(windows)]
mod win;

use gpui::*;
use orbiterm_base::prefs;
use orbiterm_cloud::client::STAGING;
use orbiterm_engine::view::{NativeEvent, SessionBrief};
use serde_json::Value;
use std::rc::Rc;

pub use asset::State as Download;
pub use overlay::beside_main;

/// What her actions do in the app. Each one is only asked while she is on.
pub trait Host {
    /// She opened a view of the app (`dash`, or another by name); in the background only the way back to the dashboard.
    fn open_view(&self, view: &str, cx: &mut App);
    /// She tapped something of the app's (a tab, a pane of Settings, `settings:close`).
    fn nav_tap(&self, id: &str, cx: &mut App);
    /// She pressed a terminal's X; false when the keyboard could not be parked, so she asks again.
    fn press_close(&self, id: &str, cx: &mut App) -> bool;
    /// She hid a terminal.
    fn hide_terminal(&self, id: &str, cx: &mut App);
}

struct Hosted(Rc<dyn Host>);
impl Global for Hosted {}

/// What Settings' screens see of the download, in the shape of `orbiterm_ui_settings::MascotAsset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asset {
    Missing,
    Downloading { got: u64, total: u64 },
    Failed,
    Ready,
}

type Listener = Rc<dyn Fn(&mut App)>;
struct Listeners(Vec<Listener>);
impl Global for Listeners {}

/// Starts her. Once, with the app: the download is checked, and she comes up if she is on and downloaded. `host` says what her
/// actions do; `on_change` is told whenever her switch or her download changes, so the screens that show them draw again
/// (`orbiterm_ui_settings::redraw`).
pub fn init(host: Rc<dyn Host>, on_change: impl Fn(&mut App) + 'static, cx: &mut App) {
    cx.set_global(Hosted(host));
    cx.set_global(Listeners(vec![Rc::new(on_change)]));
    asset::init(cx);
    asset::on_change(
        |cx| {
            overlay::refresh(cx);
            changed(cx);
        },
        cx,
    );
    overlay::init(cx);
    overlay::refresh(cx);
}

fn changed(cx: &mut App) {
    let calls = cx.try_global::<Listeners>().map(|l| l.0.clone()).unwrap_or_default();
    for f in calls {
        f(cx);
    }
}

/// What the user chose with the switch; on its own it doesn't bring her up: without her download there is no Viktoria.
/// A release starts with her off, a build for testers with her on.
pub fn stored_enabled() -> bool {
    prefs::bool("mascotEnabled", STAGING)
}

/// Whether she is up: switched on and downloaded.
pub fn is_enabled(cx: &App) -> bool {
    stored_enabled() && asset::is_ready(cx)
}

/// The switch (Settings, and the menu's "Show Viktoria").
pub fn set_enabled(on: bool, cx: &mut App) {
    if stored_enabled() == on {
        return;
    }
    prefs::set("mascotEnabled", on);
    switched(cx);
}

/// Her switch was turned where it is kept (`mascotEnabled`): she comes up or goes.
pub fn switched(cx: &mut App) {
    overlay::release_cursor(cx);
    overlay::refresh(cx);
    changed(cx);
}

/// 0 Calm, 1 Playful, 2 Naughty, 3 Crazy.
pub fn mischief() -> u8 {
    prefs::number("mascotMischief").map_or(if STAGING { 3 } else { 1 }, |v| (v as i64).clamp(0, 3) as u8)
}

pub fn set_mischief(level: u8, cx: &mut App) {
    let level = level.min(3);
    prefs::set("mascotMischief", level);
    overlay::send(serde_json::json!({ "type": "mischief", "level": level }), cx);
    changed(cx);
}

// ---- the download, as Settings' host asks for it ----

pub fn mascot_asset(cx: &App) -> Option<Asset> {
    Some(match asset::state(cx)? {
        Download::Missing => Asset::Missing,
        Download::Downloading { got, total } => Asset::Downloading { got, total },
        Download::Failed(_) => Asset::Failed,
        Download::Ready => Asset::Ready,
    })
}

/// Why the last download failed ("no answer", "disk", "checksum", "unreadable", "http 404", "network").
pub fn mascot_failure(cx: &App) -> Option<String> {
    match asset::state(cx)? {
        Download::Failed(reason) => Some(reason),
        _ => None,
    }
}

pub fn mascot_get(cx: &mut App) {
    asset::get(cx);
}

pub fn mascot_cancel(cx: &mut App) {
    asset::cancel(cx);
}

/// Switches her off and deletes what was downloaded.
pub fn mascot_remove(cx: &mut App) {
    overlay::release_cursor(cx);
    asset::remove(cx);
    overlay::refresh(cx);
    changed(cx);
}

// ---- what the app tells her ----

/// The main window: the screen she starts on and what she walks on are laid out against it. Call it with the window once it is
/// open, and `main_moved` whenever it moves, resizes, is minimised or comes back.
pub fn set_main(window: &mut Window, cx: &mut App) {
    overlay::set_main(window, cx);
}

pub fn main_moved(cx: &mut App) {
    overlay::main_moved(cx);
}

/// The terminals and panels the main window shows, in points from its top left (as the old `mascotTerminalSnapshots`, web panels
/// and nav targets were): `x`, `y`, `w` (and `h`), a terminal also `id`, `cwd`, `canClose`, `cx`/`cy`/`cw`/`ch` (its X button) and
/// `floating`, a panel an `id`. Told again when they change.
pub fn set_surfaces(terminals: Vec<Value>, panels: Vec<Value>, nav: Vec<Value>, cx: &mut App) {
    overlay::set_surfaces(terminals, panels, nav, cx);
}

/// The sessions as they stand: she reacts to one that waits, finishes or fails.
pub fn on_sessions(list: &[SessionBrief], cx: &mut App) {
    overlay::sessions(list, cx);
}

/// The engine's calls and results: a failed tool or an error line makes her wince.
pub fn on_native_events(events: &[NativeEvent], cx: &mut App) {
    overlay::native_events(events, cx);
}

/// A social event as the cloud sent it (JSON): a level or rank up, a badge.
pub fn on_social(json: &str, cx: &mut App) {
    overlay::social(json, cx);
}

/// The user typed into a chat terminal.
pub fn on_typing(chat: &str, cx: &mut App) {
    overlay::typing(chat, cx);
}

/// Seconds since the user last touched anything.
pub fn update_idle(seconds: f64, cx: &mut App) {
    overlay::idle(seconds, cx);
}

/// The user opened the theme chooser or Settings' appearance: by the mischief level's odds she runs to the cursor.
pub fn theme_chooser_opened(cx: &mut App) {
    overlay::theme_chooser_opened(cx);
}

/// ⌘R.
pub fn reload(cx: &mut App) {
    overlay::reload(cx);
}

/// Whether her window is up now.
pub fn is_shown(cx: &App) -> bool {
    overlay::is_shown(cx)
}

/// The download's state for a page: `{state, got, total, reason}`.
pub fn asset_json(cx: &App) -> Value {
    asset::json(cx)
}
