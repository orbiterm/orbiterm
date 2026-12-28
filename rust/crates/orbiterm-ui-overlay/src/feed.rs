//! The engine's `CleanupHost::push(name, json)` comes from any thread; the open page takes it here.

use crate::cleanup_page::CleanupPage;
use gpui::{App, AsyncApp, Entity};
use parking_lot::Mutex;

static OPEN: Mutex<Option<async_channel::Sender<(String, String)>>> = Mutex::new(None);

/// What the app's `CleanupHost::push` calls ("cleanup", "cleanupStep"; other names are ignored). Cheap when no page is open.
pub fn push(name: &str, json: &str) {
    if let Some(tx) = OPEN.lock().as_ref() {
        let _ = tx.try_send((name.to_owned(), json.to_owned()));
    }
}

pub(crate) fn attach(page: &Entity<CleanupPage>, cx: &mut App) {
    let (tx, rx) = async_channel::unbounded();
    *OPEN.lock() = Some(tx.clone());
    let mine = tx.downgrade();
    drop(tx);
    let page = page.downgrade();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok((name, json)) = rx.recv().await {
            let alive = page.update(cx, |p, cx| match name.as_str() {
                "cleanup" => p.update(&json, cx),
                "cleanupStep" => p.step(&json, cx),
                _ => {}
            });
            if alive.is_err() {
                break;
            }
        }
        // Only its own: the page may have been opened again since.
        let mut open = OPEN.lock();
        if open.as_ref().zip(mine.upgrade()).is_some_and(|(a, b)| a.same_channel(&b)) {
            *open = None;
        }
    })
    .detach();
}

pub(crate) fn event(ev: crate::Event, cx: &mut App) {
    crate::host::host(cx).event(ev, cx);
}
