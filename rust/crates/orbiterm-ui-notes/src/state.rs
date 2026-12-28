//! The notes the screens share: the library, the sharing and what the library tells, passed on as events.

use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_notes::library::{Event, Library};
use orbiterm_notes::store::Store;
use orbiterm_notes::sync::Sharing;
use std::sync::Arc;

pub enum NotesEvent {
    /// The list, its order, a name or a pin changed.
    Board,
    /// A note's blocks changed from outside the editor.
    Changed(String),
    Saved(bool),
    Deleted(String),
    /// Out of a shared note: its title and why ("removed", "unshared", "left").
    Gone { title: String, why: String },
    AiAsked { by: String, need: String },
}

pub struct Notes {
    pub lib: Arc<Library>,
    pub sharing: Option<Arc<Sharing>>,
}

impl EventEmitter<NotesEvent> for Notes {}

struct Handle(Entity<Notes>);
impl Global for Handle {}

/// Opens the notes of this app (its own folder) once; the screens ask for them with `global`.
pub fn init(cx: &mut App) -> Option<Entity<Notes>> {
    if let Some(n) = global(cx) {
        return Some(n);
    }
    match Library::open(Store::open_default()) {
        Ok(lib) => Some(install(lib, None, cx)),
        Err(e) => {
            tracing::error!("the notes could not be opened: {e:#}");
            None
        }
    }
}

/// The notes the app holds (and the sharing over them, when it has a server).
pub fn install(lib: Arc<Library>, sharing: Option<Arc<Sharing>>, cx: &mut App) -> Entity<Notes> {
    let rx = lib.events();
    let notes = cx.new(|_| Notes { lib, sharing });
    let weak = notes.downgrade();
    cx.spawn(async move |cx| {
        while let Ok(ev) = rx.recv().await {
            let told = weak.update(cx, |_, cx| {
                match ev {
                    Event::Board => cx.emit(NotesEvent::Board),
                    Event::Changed { id } => cx.emit(NotesEvent::Changed(id)),
                    Event::Saved(ok) => cx.emit(NotesEvent::Saved(ok)),
                    Event::Deleted { id } => cx.emit(NotesEvent::Deleted(id)),
                    Event::SharedGone { title, why, .. } => cx.emit(NotesEvent::Gone { title, why }),
                    Event::AiAsked { by, need } => cx.emit(NotesEvent::AiAsked { by, need }),
                    _ => {}
                }
                cx.notify();
            });
            if told.is_err() {
                break;
            }
        }
    })
    .detach();
    cx.set_global(Handle(notes.clone()));
    notes
}

pub fn global(cx: &App) -> Option<Entity<Notes>> {
    cx.try_global::<Handle>().map(|h| h.0.clone())
}

pub fn library(cx: &App) -> Option<Arc<Library>> {
    global(cx).map(|n| n.read(cx).lib.clone())
}

pub fn sharing(cx: &App) -> Option<Arc<Sharing>> {
    global(cx).and_then(|n| n.read(cx).sharing.clone())
}

/// "just now", "5 min ago", "2 h ago", else the date.
pub fn ago(at: f64) -> String {
    let s = ((now_ms() - at) / 1000.0).max(0.0);
    if s < 60.0 {
        t("common.time.now")
    } else if s < 3600.0 {
        tp("common.time.min", &[("count", &((s / 60.0) as i64).to_string())])
    } else if s < 86400.0 {
        tp("common.time.hour", &[("count", &((s / 3600.0) as i64).to_string())])
    } else {
        orbiterm_ui::fmt::date(at)
    }
}
