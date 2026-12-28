//! Orbiterm, one program for the Mac and Windows.

pub mod activity;
pub mod chats;
pub mod desk;
pub mod head;
pub mod home;
pub mod keys;
pub mod look;
pub mod quit;
mod reader;
pub mod restore;
pub mod server;
pub mod top;
mod vendor;
pub mod window;
pub mod workspace;

use gpui::*;
pub(crate) use orbiterm_ui as ui;
pub(crate) use orbiterm_ui::{hub, pages};

/// What every start of the app does before its first window: fonts, keys, menus, the engine. `read_only`: the engine only
/// looks, it installs nothing in the AIs' settings.
pub fn init(read_only: bool, cx: &mut App) {
    gpui_base::init(cx);
    orbiterm_term::settings::load_fonts(cx);
    if let Err(e) = orbiterm_model::import::run(false) {
        tracing::warn!("the settings of the older Orbiterm were not taken over: {e:#}");
    }
    look::apply();
    hub::Hub::init(read_only, cx);
    ui::init(cx);
    keys::init(cx);
    quit::init(cx);
    orbiterm_git::model_source::install();
}

pub fn window_options(bounds: Bounds<Pixels>) -> WindowOptions {
    // For trying things without a window on the screen.
    let shown = std::env::var_os("ORBITERM_HIDDEN").is_none();
    WindowOptions {
        show: shown,
        focus: shown,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Orbiterm".into()),
            appears_transparent: true,
            traffic_light_position: cfg!(target_os = "macos").then(|| point(px(14.0), px(12.0))),
        }),
        app_owns_titlebar_drag: cfg!(target_os = "macos"),
        window_min_size: Some(size(px(720.0), px(420.0))),
        app_id: Some("com.atalay.orbiterm-rust".into()),
        ..Default::default()
    }
}
