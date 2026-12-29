//! Orbiterm, one program for the Mac and Windows.

pub mod accounts;
pub mod activity;
pub mod chats;
pub mod cleanup;
mod companion;
pub mod corner;
pub mod desk;
pub mod discord;
pub mod feed;
pub mod head;
pub mod home;
pub mod joins;
pub mod keys;
pub mod look;
mod map;
pub mod mcp;
mod me;
mod menubar;
mod menustate;
mod native;
mod pin;
pub mod args;
mod outside;
pub mod quit;
pub mod panel;
pub mod moments;
pub mod openlink;
mod reader;
pub mod restore;
pub mod server;
pub mod sharing;
pub mod single;
mod start;
mod sync;
pub mod top;
mod tray;
mod vendor;
pub mod watch;
mod windrag;
mod watchdog;
pub mod window;
pub mod workspace;
pub mod worktrees;

use gpui::*;

/// This build runs beside the installed Orbiterm, which owns the AIs' settings, their hooks and the updates.
pub const TRIAL: bool = option_env!("ORBITERM_RELEASE").is_none();
pub(crate) use orbiterm_ui as ui;
pub(crate) use orbiterm_ui::{hub, pages};

/// Who the app is to the system: Windows' notifications and taskbar go by it.
pub const APP_ID: &str = if TRIAL { "com.atalay.orbiterm-rust" } else { "com.atalaykarahan.atalay-terminal" };

/// What every start of the app does before its first window: fonts, keys, menus, the engine. `read_only`: the engine only
/// looks, it installs nothing in the AIs' settings.
pub fn init(read_only: bool, cx: &mut App) {
    cx.set_app_identity(APP_ID, "Orbiterm");
    gpui_base::init(cx);
    orbiterm_term::settings::load_fonts(cx);
    if let Err(e) = orbiterm_model::import::run(false) {
        tracing::warn!("the settings of the older Orbiterm were not taken over: {e:#}");
    }
    look::apply();
    hub::Hub::init(read_only, cx);
    ui::init(cx);
    watch::init(cx);
    joins::init(cx);
    accounts::init(cx);
    worktrees::init(cx);
    cleanup::init(cx);
    keys::init(cx);
    quit::init(cx);
    watchdog::init(cx);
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
        app_id: Some(APP_ID.into()),
        ..Default::default()
    }
}
