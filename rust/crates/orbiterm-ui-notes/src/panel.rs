//! A note as a page: its strip, the editor, the share capsule. Used as the dashboard's notes panel, inside the board, and in a window of its own.

use crate::editor::{EditorEvent, NoteEditor};
use crate::state::{self, NotesEvent};
use crate::{c, ca, em};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_notes::sync::{Joined, ProviderEvent};
use orbiterm_ui::icons;
use std::sync::Arc;

pub enum PanelEvent {
    /// The board's "back".
    Back,
    Closed,
}

pub struct NotePanel {
    id: Option<String>,
    editor: Option<Entity<NoteEditor>>,
    window_note: bool,
    status: Arc<parking_lot::Mutex<(String, bool)>>,
    joined: Option<Joined>,
    saved: bool,
    row: Option<orbiterm_notes::library::NoteRow>,
    row_at: Option<std::time::Instant>,
    row_dirty: bool,
    can_back: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for NotePanel {}

impl Focusable for NotePanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.editor {
            Some(e) => e.read(cx).focus_handle(cx),
            None => cx.focus_handle(),
        }
    }
}

impl NotePanel {
    /// `id` None: the pinned note, else the first, else a new one.
    pub fn new(id: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut me = NotePanel { id: None, editor: None, window_note: false, status: Default::default(), joined: None, saved: true, row: None, row_at: None, row_dirty: true, can_back: false, _subs: Vec::new() };
        if let Some(notes) = state::global(cx) {
            let sub = cx.subscribe(&notes, |this, _, ev: &NotesEvent, cx| {
                match ev {
                    NotesEvent::Saved(ok) => this.saved = *ok,
                    NotesEvent::Board => this.row_dirty = true,
                    NotesEvent::Deleted(id) if this.id.as_deref() == Some(id) => {
                        this.editor = None;
                        this.id = None;
                        this.joined = None;
                        cx.emit(PanelEvent::Closed);
                    }
                    _ => {}
                }
                cx.notify();
            });
            me._subs.push(sub);
        }
        let id = id.or_else(|| {
            let lib = state::library(cx)?;
            let pinned = lib.pinned();
            if !pinned.is_empty() && lib.name_of(&pinned).is_some() {
                return Some(pinned);
            }
            lib.rows().first().map(|r| r.id.clone()).or_else(|| Some(lib.new_note(None)))
        });
        if let Some(id) = id {
            me.show(&id, window, cx);
        }
        me
    }

    pub fn windowed(mut self) -> Self {
        self.window_note = true;
        self
    }

    pub fn with_back(mut self) -> Self {
        self.can_back = true;
        self
    }

    pub fn note_id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn editor(&self) -> Option<&Entity<NoteEditor>> {
        self.editor.as_ref()
    }

    /// Shows another note.
    pub fn show(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.joined = None;
        self.id = Some(id.to_owned());
        let wn = self.window_note;
        let ed = cx.new(|cx| NoteEditor::new(id, wn, cx));
        let sub = cx.subscribe_in(&ed, window, |this, _, ev: &EditorEvent, window, cx| match ev {
            EditorEvent::Edited => {
                if let Some(lib) = state::library(cx) {
                    lib.changed();
                }
                this.send_cursor(cx);
                this.row_dirty = true;
                cx.notify();
            }
            EditorEvent::Caret => this.send_cursor(cx),
            EditorEvent::Say(s) => orbiterm_ui::layer::toast(s.clone(), cx),
            EditorEvent::Leave => {
                let _ = window;
            }
        });
        self._subs.push(sub);
        self.join_line(&ed, cx);
        ed.update(cx, |e, cx| e.focus(window, cx));
        self.editor = Some(ed);
        cx.notify();
    }

    fn join_line(&mut self, ed: &Entity<NoteEditor>, cx: &mut Context<Self>) {
        let (Some(id), Some(sharing), Some(lib)) = (self.id.clone(), state::sharing(cx), state::library(cx)) else { return };
        if lib.shared_of(&id).is_none() {
            return;
        }
        let (tx, rx) = async_channel::unbounded::<ProviderEvent>();
        let listener: orbiterm_notes::sync::Listener = Arc::new(move |e: &ProviderEvent| {
            let _ = tx.try_send(e.clone());
        });
        self.joined = sharing.join(&id, listener);
        let ed = ed.downgrade();
        let this = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            while let Ok(ev) = rx.recv().await {
                let ok = this.update(cx, |p, cx| {
                    match &ev {
                        ProviderEvent::Status(s) => {
                            let mut st = p.status.lock();
                            st.0 = s.clone();
                            if s == "live" {
                                st.1 = true;
                            }
                        }
                        ProviderEvent::Gone(_) => {}
                        _ => {}
                    }
                    p.pull_others(cx);
                    cx.notify();
                });
                if ok.is_err() || ed.upgrade().is_none() {
                    break;
                }
            }
        })
        .detach();
    }

    fn pull_others(&mut self, cx: &mut Context<Self>) {
        let (Some(j), Some(ed)) = (&self.joined, &self.editor) else { return };
        let others = j.others();
        ed.update(cx, |e, cx| {
            e.reload();
            e.set_others(&others, cx);
        });
    }

    fn send_cursor(&mut self, cx: &mut Context<Self>) {
        let (Some(j), Some(ed)) = (&self.joined, &self.editor) else { return };
        j.set_cursor(ed.read(cx).cursor_state());
    }

    fn strip(&mut self, cx: &mut Context<Self>) -> Div {
        let (Some(id), Some(lib)) = (self.id.clone(), state::library(cx)) else { return div() };
        // The list of every note is costly: asked again at most once a second while typing.
        let due = self.row_at.is_none_or(|t| t.elapsed() > std::time::Duration::from_millis(1000));
        if self.row.is_none() || (self.row_dirty && due) {
            self.row = lib.rows().into_iter().find(|r| r.id == id);
            self.row_at = Some(std::time::Instant::now());
            self.row_dirty = false;
        } else if self.row_dirty {
            let weak = cx.weak_entity();
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(1000)).await;
                let _ = weak.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        let row = self.row.clone();
        let name = row.as_ref().map_or_else(String::new, |r| if !r.title.is_empty() { r.title.clone() } else if !r.name.is_empty() { r.name.clone() } else { t("notes.tile.empty") });
        let mut meta = Vec::new();
        if let Some(r) = &row {
            if let Some((_, p)) = &r.project {
                meta.push(p.clone());
            }
            meta.push(tp("notes.edited", &[("when", &state::ago(r.changed))]));
        }
        let this = cx.weak_entity();
        let mut bar = div().flex().items_center().gap(em(0.8)).px(em(1.0)).py(em(0.5)).border_b_1().border_color(crate::hair());
        if self.can_back {
            let w = this.clone();
            bar = bar.child(orbiterm_ui::icon_button("note-back", icons::CHEVRON_RIGHT, t("notes.board.tag")).on_click(move |_, _, cx| {
                let _ = w.update(cx, |_, cx| cx.emit(PanelEvent::Back));
            }));
        }
        let (status, was_live) = self.status.lock().clone();
        let chip = match status.as_str() {
            "offline" => Some(t(if was_live { "notes.chip.reconnecting" } else { "notes.chip.offline" })),
            "connecting" if !was_live => Some(t("notes.chip.connecting")),
            "connecting" => Some(t("notes.chip.reconnecting")),
            "big" => Some(t("notes.sheet.bigLine")),
            _ => None,
        };
        let shared = row.as_ref().is_some_and(|r| r.shared);
        let sid = id.clone();
        let w = this.clone();
        bar.child(
            div()
                .flex_1()
                .min_w_0()
                .child(orbiterm_ui::one_line(name).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD))
                .child(orbiterm_ui::one_line(meta.join(" · ")).text_color(c("dim")).text_size(em(0.85))),
        )
        .when(!self.saved, |d| d.child(orbiterm_ui::controls::pill(t("notewin.unsaved.short"), c("red"))))
        .when_some(chip, |d, x| d.child(orbiterm_ui::controls::pill(x, c("dim"))))
        .child({
            let id = sid.clone();
            orbiterm_ui::icon_button("note-share", icons::PEOPLE, t(if shared { "notes.share.btnTip" } else { "notes.sheet.title" })).on_click(move |_, window, cx| crate::share::open(&id, window, cx))
        })
        .child({
            let id = sid.clone();
            orbiterm_ui::icon_button("note-ai", icons::ROCKET, t("notes.ai.chip.aria")).on_click(move |_, window, cx| crate::ai::open(&id, window, cx))
        })
        .child(orbiterm_ui::icon_button("note-del", icons::CLOSE, t("notes.delete.title")).on_click(move |_, window, cx| {
            let w = w.clone();
            let id = sid.clone();
            orbiterm_ui::ask::confirm(t("notes.delete.title"), t("notes.delete.text"), t("common.delete"), window, cx, move |_, cx| {
                if let Some(lib) = state::library(cx) {
                    lib.remove_note(&id, false);
                }
                let _ = w.update(cx, |_, cx| cx.emit(PanelEvent::Closed));
            });
        }))
    }
}

impl Render for NotePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let strip = self.strip(cx);
        let body = match &self.editor {
            Some(e) => div().flex_1().min_h_0().child(e.clone()).into_any_element(),
            None => orbiterm_ui::controls::empty(icons::NOTES, t("notes.board.tag"), t("notes.board.new")).into_any_element(),
        };
        div().flex().flex_col().size_full().bg(ca("panel", 0.0)).text_color(c("txt")).child(strip).child(body)
    }
}

/// The note in a window of its own. The app calls it from the board's menu and the "open in window" button.
pub fn open_window(id: &str, cx: &mut App) -> anyhow::Result<WindowHandle<NotePanel>> {
    let id = id.to_owned();
    if let Some(lib) = state::library(cx) {
        lib.set_out(&id, true);
    }
    let size = size(px(560.0), px(720.0));
    let opts = WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))), ..Default::default() };
    cx.open_window(opts, move |window, cx| cx.new(|cx| NotePanel::new(Some(id.clone()), window, cx).windowed()))
}
