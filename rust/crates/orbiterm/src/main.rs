#![cfg_attr(windows, windows_subsystem = "windows")]

use gpui::*;
use orbiterm_app::{args, init, joins, server, single, take_over, taken_over, window, window::MainWindow, window_options};

fn main() {
    // Started as the host of the terminals (Windows): they go on in it while the app is closed.
    if orbiterm_term::host::serve_if_asked() {
        return;
    }
    // Started by an AI: only the line between it and the running app's notes.
    if orbiterm_app::mcp::bridge() {
        return;
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("ORBITERM_LOG").unwrap_or_else(|_| "warn,orbiterm=info".into()))
        .init();
    if !single::only_one() {
        return;
    }
    #[cfg(windows)]
    orbiterm_term::host::warm_up(&orbiterm_model::session::prefix());
    // For trying things without a window, a Dock icon or the focus (`ORBITERM_HIDDEN`).
    let hidden = std::env::var_os("ORBITERM_HIDDEN").is_some();
    let app = gpui_platform::application();
    let app = if hidden { app.with_activation_policy(ActivationPolicy::Prohibited) } else { app };
    // The Dock's icon, with the window closed or behind.
    app.on_reopen(window::show_main);
    app.run(|cx| {
        if taken_over() {
            return start(cx);
        }
        // The first start after the older app: the system isn't kept waiting for an answer while it copies.
        let copied = cx.background_spawn(async { take_over() });
        cx.spawn(async move |cx| {
            copied.await;
            cx.update(start);
        })
        .detach();
    });
}

fn start(cx: &mut App) {
    // The installed Orbiterm owns the AIs' hooks and status line for as long as this one is a trial.
    init(orbiterm_app::TRIAL, cx);
    #[cfg(windows)]
    orbiterm_term::host::set_end_on_drop(orbiterm_app::quit::end_on_quit());
    server::init(cx);
    let place = window::last_place(cx);
    let options = WindowOptions { window_bounds: Some(place), display_id: orbiterm_ui::display::at(&place.get_bounds(), cx), ..window_options(place.get_bounds()) };
    let opened = cx.open_window(options, |window, cx| {
        let main = cx.new(|cx| MainWindow::new(window, cx));
        cx.new(|cx| gpui_base::Root::new(main, window, cx))
    });
    match opened {
        Ok(main) => {
            let _ = main.update(cx, |_, window, cx| joins::online(window, cx));
            args::init(cx);
        }
        Err(e) => {
            tracing::error!("cannot open the window: {e:#}");
            cx.quit();
        }
    }
    if std::env::var_os("ORBITERM_HIDDEN").is_none() {
        cx.activate(true);
    }
}
