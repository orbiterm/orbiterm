//! The engine's `CleanupHost::tell` comes from any thread; the open page takes it here.

use crate::cleanup_page::CleanupPage;
use gpui::{App, AsyncApp, Entity};
use orbiterm_engine::cleanup::News;
use parking_lot::Mutex;

static OPEN: Mutex<Option<async_channel::Sender<News>>> = Mutex::new(None);

/// What the app's `CleanupHost::tell` calls. Cheap when no page is open.
pub fn push(news: News) {
    if let Some(tx) = OPEN.lock().as_ref() {
        let _ = tx.try_send(news);
    }
}

pub(crate) fn attach(page: &Entity<CleanupPage>, cx: &mut App) {
    let (tx, rx) = async_channel::unbounded();
    *OPEN.lock() = Some(tx.clone());
    let mine = tx.downgrade();
    drop(tx);
    let page = page.downgrade();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok(news) = rx.recv().await {
            let alive = page.update(cx, |p, cx| match news {
                News::List(list) => p.update(list, cx),
                News::Step(step) => p.step(step, cx),
                News::Done { freed, trashed } => p.done(freed, trashed, cx),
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
