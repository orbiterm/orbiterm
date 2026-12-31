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
mod headnote;
pub mod home;
pub mod joins;
pub mod keys;
pub mod legacy;
pub mod look;
mod map;
mod marks;
pub mod mcp;
mod me;
mod menubar;
pub mod menustate;
pub mod native;
pub mod pin;
pub mod args;
mod outside;
pub mod quit;
pub mod panel;
pub mod moments;
pub mod openlink;
mod reader;
pub mod ride;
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

/// Everything the older app kept is here: nothing but a look at the settings at each start from then on.
pub fn taken_over() -> bool {
    orbiterm_model::webstore::done() && orbiterm_model::import::done() && orbiterm_notes::takeover::done()
}

/// The settings and the notes of the older Orbiterm, copied before anything here reads its own. Takes a while the first time (big
/// notebooks, slow disks): not on the main thread then.
pub fn take_over() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let same_server = orbiterm_cloud::takeover::same_server();
        // First: what its pages kept (the folded folders among it) is newer than the copy of the same settings in its preferences.
        if let Err(e) = orbiterm_model::webstore::run(same_server) {
            tracing::error!("what the pages of the older Orbiterm kept was not taken over, the next start tries again: {e:#}");
        }
        if let Err(e) = orbiterm_model::import::run(false, same_server) {
            tracing::error!("the settings of the older Orbiterm were not taken over, the next start tries again: {e:#}");
            orbiterm_cloud::takeover::settings_unknown();
        }
        let page = || Ok(orbiterm_model::webstore::read_legacy()?.and_then(|mut kept| kept.remove("notes.pad")));
        orbiterm_notes::takeover::run(&orbiterm_notes::store::Store::open_default(), same_server, page);
    });
}

/// What every start of the app does before its first window: fonts, keys, menus, the engine. `read_only`: the engine only
/// looks, it installs nothing in the AIs' settings.
pub fn init(read_only: bool, cx: &mut App) {
    cx.set_app_identity(APP_ID, "Orbiterm");
    gpui_base::init(cx);
    orbiterm_term::settings::load_fonts(cx);
    take_over();
    look::apply();
    hub::Hub::init(read_only, Some(Box::new(mcp::ForEngine)), cx);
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
    let shown = !orbiterm_base::paths::hidden();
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
        window_min_size: Some(window::LEAST),
        app_id: Some(APP_ID.into()),
        // The map keeps its 60 a second beside a chat in a window of its own; behind another app it asks for fewer itself.
        inactive_frame_interval: Some(std::time::Duration::from_micros(16_667)),
        ..Default::default()
    }
}
