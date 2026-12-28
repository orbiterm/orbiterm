#![cfg_attr(windows, windows_subsystem = "windows")]

use gpui::*;
use orbiterm_app::{init, window::MainWindow, window_options};

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("ORBITERM_LOG").unwrap_or_else(|_| "warn,orbiterm=info".into()))
        .init();
    gpui_platform::application().run(|cx| {
        // The installed Orbiterm owns the AIs' hooks and status line for as long as this one is a trial.
        init(true, cx);
        cx.on_app_quit(|_| async { orbiterm_term::session::end_all() }).detach();
        let bounds = Bounds::centered(None, size(px(1240.0), px(780.0)), cx);
        let opened = cx.open_window(window_options(bounds), |window, cx| {
            let main = cx.new(|cx| MainWindow::new(window, cx));
            main.read(cx).workspace.clone().update(cx, |w, cx| w.new_tab(false, window, cx));
            cx.new(|cx| gpui_base::Root::new(main, window, cx))
        });
        if let Err(e) = opened {
            tracing::error!("cannot open the window: {e:#}");
            cx.quit();
        }
        cx.activate(true);
    });
}
