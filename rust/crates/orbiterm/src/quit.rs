//! Quitting: asked about while terminals run, then every one of them ends with all it started.

use crate::ui::ask::{self, Kind};
use crate::server;
use crate::window::{self, MainWindow};
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_term::session;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

/// Everything has ended: the system may close the app.
static MAY_GO: AtomicBool = AtomicBool::new(false);
/// A quit is being asked about or carried out.
static LEAVING: AtomicBool = AtomicBool::new(false);
static ASKED: OnceLock<async_channel::Sender<()>> = OnceLock::new();

/// The Dock's Quit, a logout and the like come here as well as ⌘Q.
pub fn init(cx: &mut App) {
    let (tx, asked) = async_channel::bounded(1);
    if ASKED.set(tx).is_err() {
        return;
    }
    #[cfg(target_os = "macos")]
    gpui_macos::ask_before_quitting(|| {
        let go = MAY_GO.load(Ordering::Relaxed);
        if !go && let Some(asked) = ASKED.get() {
            let _ = asked.try_send(());
        }
        go
    });
    cx.spawn(async move |cx| {
        while asked.recv().await.is_ok() {
            cx.update(|cx| quit(false, cx));
        }
    })
    .detach();
}

/// `for_update`: the terminals come back with the next build, so it only asks when the restart would cut something off.
pub fn quit(for_update: bool, cx: &mut App) {
    if LEAVING.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(handle) = window::main_window(cx) else { return leave(for_update, cx) };
    let asked = handle.update(cx, |_, window, cx| {
        if for_update && server::overdue(cx) {
            return false;
        }
        let running = session::live().len();
        let lost = if for_update { window::interrupted(cx) } else { Vec::new() };
        let (title, text, yes) = if !lost.is_empty() {
            let shown = lost.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            let shown = if lost.len() > 3 { tp("dialog.quit.andMore", &[("list", &shown), ("count", &(lost.len() - 3).to_string())]) } else { shown };
            (t("dialog.quit.restart.title"), tp("dialog.quit.restart.body", &[("shown", &shown)]), t("dialog.quit.restart"))
        } else if running > 0 && !for_update {
            (tp("dialog.quit.running", &[("count", &running.to_string())]), t("dialog.quit.running.body"), t("dialog.quit.quit"))
        } else {
            return false;
        };
        window.activate_window();
        let buttons = vec![(t("common.cancel"), Kind::Plain), (yes, Kind::Danger)];
        ask::ask(title, text, buttons, window, cx, move |answer, _, cx| match answer {
            Some(1) => leave(for_update, cx),
            _ => {
                LEAVING.store(false, Ordering::Relaxed);
                server::stays(cx);
            }
        });
        true
    });
    if !matches!(asked, Ok(true)) {
        leave(for_update, cx);
    }
}

fn leave(for_update: bool, cx: &mut App) {
    window::with_main_app(cx, |main: &mut MainWindow, cx| main.leave(for_update, cx));
    // Gone from the screen at once: ending everything takes up to three seconds.
    cx.hide();
    cx.spawn(async move |cx| {
        let cloud = cx.update(|cx| server::cloud(cx));
        cx.background_spawn(async move {
            session::end_all();
            // The last step: a build that is in place takes over once this process is gone.
            if let Some(cloud) = cloud {
                cloud.install_on_quit();
            }
        })
        .await;
        MAY_GO.store(true, Ordering::Relaxed);
        cx.update(|cx| cx.quit());
    })
    .detach();
}
