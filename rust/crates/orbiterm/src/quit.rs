//! Quitting: asked about while terminals run, then every one of them ends with all it started. On Windows they live in the
//! session host and go on, unless the user wants them ended with the app.

use crate::ui::ask::{self, Kind, Look};
use crate::ui::layer;
use crate::restore::Back;
use crate::window::{self, MainWindow};
use crate::{cleanup, mcp, server};
use gpui::*;
use crate::hub::Hub;
use orbiterm_base::{prefs, t, tp};
use orbiterm_model::names::ChatNames;
use orbiterm_term::{host, session};
use orbiterm_ui_env as env;
use orbiterm_ui_git::fileedit as files;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Everything has ended: the system may close the app.
static MAY_GO: AtomicBool = AtomicBool::new(false);
/// A quit is being asked about or carried out.
static LEAVING: AtomicBool = AtomicBool::new(false);
/// The windows are gone, what runs is being ended.
static GOING: AtomicBool = AtomicBool::new(false);
/// This quit ends the session host's terminals too (Quit and End All Sessions).
static ENDING_ALL: AtomicBool = AtomicBool::new(false);
static ASKED: OnceLock<async_channel::Sender<()>> = OnceLock::new();

/// The Dock's Quit, a logout and the like come here as well as ⌘Q.
pub fn init(cx: &mut App) {
    // Once everybody who hears of the end has set what it wants kept. A chat renamed just now still gets into its transcript.
    cx.on_app_quit(|_| async {
        ChatNames::flush();
        prefs::flush();
    })
    .detach();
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

/// Whether a quit ends every terminal: asked for, or always (Settings), or nothing but the app keeps them.
fn ends_all() -> bool {
    ENDING_ALL.load(Ordering::Relaxed) || end_on_quit() || !host::persistent()
}

/// The app is on its way out, for sure.
pub fn going() -> bool {
    GOING.load(Ordering::Relaxed)
}

/// Settings' "end the background sessions when the app closes".
pub fn end_on_quit() -> bool {
    prefs::bool("endSessionsOnQuit", false)
}

pub fn quit_ending_all(cx: &mut App) {
    ENDING_ALL.store(true, Ordering::Relaxed);
    quit(false, cx);
}

/// `for_update`: the terminals come back with the next build, so it only asks when the restart would cut something off.
pub fn quit(for_update: bool, cx: &mut App) {
    if LEAVING.swap(true, Ordering::Relaxed) {
        return;
    }
    cx.spawn(async move |cx| {
        if saved(cx).await && jobs_done(cx).await && agreed(for_update, cx).await {
            // What was typed into a file in the last second; it is given two.
            if let Some(files) = in_main(cx, files::quit) {
                let (tx, saved) = async_channel::bounded(1);
                let late = tx.clone();
                cx.spawn(async move |_| _ = tx.try_send(files.await.is_empty())).detach();
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let _ = late.try_send(false);
                })
                .detach();
                if saved.recv().await != Ok(true) {
                    tracing::warn!("a file was not saved at the quit");
                }
            }
            cx.update(|cx| leave(for_update, cx));
        } else {
            cx.update(|cx| {
                LEAVING.store(false, Ordering::Relaxed);
                ENDING_ALL.store(false, Ordering::Relaxed);
                server::stays(cx);
            });
        }
    })
    .detach();
}

fn in_main<R>(cx: &mut AsyncApp, act: impl FnOnce(&mut Window, &mut App) -> R) -> Option<R> {
    cx.update(|cx| window::main_window(cx)?.update(cx, |_, window, cx| act(window, cx)).ok())
}

/// Env edits that aren't saved are asked about first. False: the user keeps the app open.
async fn saved(cx: &mut AsyncApp) -> bool {
    if !cx.update(|cx| env::dirty(cx)) {
        return true;
    }
    let (tx, answer) = async_channel::bounded(1);
    cx.update(window::show_main);
    in_main(cx, |window, cx| env::ask_save(move |go| _ = tx.try_send(go), window, cx));
    answer.recv().await.unwrap_or(true)
}

/// A push, merge or delete under way ends first, however the quit was asked for; three minutes at most.
async fn jobs_done(cx: &mut AsyncApp) -> bool {
    let since = Instant::now();
    let ship = orbiterm_git::model_source::ship();
    while ship.running() && since.elapsed() < Duration::from_secs(180) {
        if since.elapsed().as_secs().is_multiple_of(8) {
            cx.update(|cx| layer::toast(tp("dialog.quit.finishing", &[("what", &ship.doing().unwrap_or_else(|| t("dialog.quit.worktreeBusy")))]), cx));
            cx.background_executor().timer(Duration::from_millis(700)).await;
        }
        cx.background_executor().timer(Duration::from_millis(300)).await;
    }
    true
}

/// The question about what still runs. True: nothing does, or the user said yes.
async fn agreed(for_update: bool, cx: &mut AsyncApp) -> bool {
    let (tx, answer) = async_channel::bounded(1);
    let asked = in_main(cx, |window, cx| {
        if for_update && server::overdue(cx) {
            return false;
        }
        let live = session::live();
        // With the session host only the chats that end are asked about.
        let kept = host::persistent();
        let hub = Hub::global(cx).read(cx);
        let running = if kept { live.iter().filter(|s| (ends_all() || !s.in_host()) && hub.brief_in(&s.name()).is_some()).count() } else { live.len() };
        let lost = if for_update && !kept { window::interrupted(cx) } else { Vec::new() };
        let (title, text, yes) = if !lost.is_empty() {
            let shown = lost.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            let shown = if lost.len() > 3 { tp("dialog.quit.andMore", &[("list", &shown), ("count", &(lost.len() - 3).to_string())]) } else { shown };
            (t("dialog.quit.restart.title"), tp("dialog.quit.restart.body", &[("shown", &shown)]), t("dialog.quit.restart"))
        } else if running > 0 && !for_update {
            let (title, text) = if kept { ("dialog.quit.chatsRunning", "dialog.quit.chatsRunning.body") } else { ("dialog.quit.running", "dialog.quit.running.body") };
            (tp(title, &[("count", &running.to_string())]), t(text), t("dialog.quit.quit"))
        } else {
            return false;
        };
        window::come_up(window, false, cx);
        let buttons = vec![(yes, Kind::Danger), (t("common.cancel"), Kind::Plain)];
        ask::system(Look::Warning).careful().ask(title, text, buttons, window, cx, move |answer, _, _| _ = tx.try_send(answer == Some(0)));
        true
    });
    if asked == Some(true) { answer.recv().await.unwrap_or(false) } else { true }
}

fn leave(for_update: bool, cx: &mut App) {
    GOING.store(true, Ordering::Relaxed);
    let back = match (for_update, ends_all()) {
        (true, _) => Back::AfterUpdate,
        (_, false) => Back::Attached,
        _ => Back::No,
    };
    window::with_main_app(cx, |main: &mut MainWindow, cx| main.leave(back, cx));
    mcp::stop(cx);
    cleanup::quit(cx);
    orbiterm_ui_notes::close(cx);
    // Gone from the screen at once: ending everything takes up to three seconds.
    cx.hide();
    cx.spawn(async move |cx| {
        let cloud = cx.update(|cx| server::cloud(cx));
        cx.background_spawn(async move {
            if back == Back::No { session::end_all() } else { session::detach_all() }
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
