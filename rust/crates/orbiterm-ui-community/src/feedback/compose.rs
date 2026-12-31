//! The feedback window: the words, the photos and videos under them, the count, sending with each file's progress. Ports
//! cloud.js `openFeedback`, the Swift FeedbackFiles and the Windows feedbackfiles.js. How it looks: `field`, `tiles`, `foot`.

mod field;
mod foot;
mod tiles;

use super::files::{self, Have, Note, Source, Taken};
use super::parts::{self, rem};
use crate::chrome;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Enter, InputEvent, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::feedback::{self, Going, Kind, Sent};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::online::Online;
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{self as ui, c, ca, layer};
use std::path::PathBuf;
use std::time::Duration;

/// The one feedback window: what is typed, attached and going up stays while it is closed (cloud.js `feedbackDraft`).
struct Kept {
    view: Entity<FeedbackWindow>,
    window: AnyWindowHandle,
    shown: WeakEntity<Shown>,
}
impl Global for Kept {}

/// The window while it is open: it goes with its sheet.
struct Shown(Entity<FeedbackWindow>);

impl Focusable for Shown {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.focus_handle(cx)
    }
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

/// How far each file is; None: its turn hasn't come.
type Up = Vec<Option<Going>>;

pub struct FeedbackWindow {
    body: Entity<TextareaState>,
    files: Vec<Taken>,
    notes: Vec<Note>,
    /// The file a "same picture" note points at: its tile has an amber ring.
    same: Option<u64>,
    next_id: u64,
    /// The picker, or files being looked at: one at a time, so the count can't be gone around.
    picking: bool,
    sending: bool,
    /// While files go up.
    up: Option<Up>,
    /// What the API or a file said at send time.
    error: Option<String>,
    /// Files dragged over the window that could go: how many, how many more fit, whether one may be a video.
    drag: Option<(usize, usize, bool)>,
    _subs: Vec<Subscription>,
}

impl FeedbackWindow {
    fn new(text: String, files: Vec<Taken>, next_id: u64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let body = cx.new(|cx| TextareaState::new(window, cx).rows(1));
        body.update(cx, |b, cx| b.set_value(SharedString::from(text), window, cx));
        let subs = vec![cx.subscribe_in(&body, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let v = input.read(cx).value();
                if v.chars().count() > feedback::TEXT_MAX {
                    let cut: String = v.chars().take(feedback::TEXT_MAX).collect();
                    input.update(cx, |b, cx| b.set_value(SharedString::from(cut), window, cx));
                    return;
                }
                this.error = None;
                cx.notify();
            }
            // A paste with no text on the clipboard: a picture, or files copied in the file manager.
            InputEvent::PasteWithoutText => {
                let from = files::from_clipboard(cx);
                this.add(from, cx);
            }
            _ => {}
        })];
        FeedbackWindow {
            body,
            files,
            notes: Vec::new(),
            same: None,
            next_id,
            picking: false,
            sending: false,
            up: None,
            error: None,
            drag: None,
            _subs: subs,
        }
    }

    fn busy(&self) -> bool {
        self.picking || self.sending
    }

    fn text(&self, cx: &App) -> String {
        self.body.read(cx).value().to_string()
    }

    pub(super) fn files(&self) -> &[Taken] {
        &self.files
    }

    pub(super) fn locked(&self) -> bool {
        self.busy()
    }

    /// Takes a file out (its small picture goes, a pasted one's file is deleted). Its place, or None.
    pub(super) fn remove(&mut self, id: u64, cx: &mut Context<Self>) -> Option<usize> {
        if self.busy() {
            return None;
        }
        let at = self.files.iter().position(|f| f.id == id)?;
        let f = self.files.remove(at);
        if f.temp {
            files::remove_temp(&f.path);
        }
        if self.same == Some(id) {
            self.same = None;
        }
        ui::announce::announce(tp("cloud.feedback.say.removed", &[("name", &f.name)]), ui::announce::Weight::Soon, cx);
        cx.notify();
        Some(at)
    }

    // ---- adding ----

    fn pick(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.files.len() >= feedback::MAX_FILES {
            return;
        }
        self.picking = true;
        cx.notify();
        let answer = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t("attach.pick.add").into()), title: None, message: Some(t("cloud.feedback.pick").into()) });
        cx.spawn(async move |this, cx| {
            let paths = answer.await.ok().and_then(Result::ok).flatten().unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.picking = false;
                this.add(paths.into_iter().map(Source::File).collect(), cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Looks at files from a pick, a paste or a drop, in the background, then puts them in.
    fn add(&mut self, from: Vec<Source>, cx: &mut Context<Self>) {
        if from.is_empty() || self.busy() {
            return;
        }
        self.picking = true;
        self.drag = None;
        cx.notify();
        let (have, id) = (Have::of(&self.files), self.next_id);
        let task = cx.background_spawn(async move { files::take(from, have, id) });
        cx.spawn(async move |this, cx| {
            let out = task.await;
            let _ = this.update(cx, |this, cx| {
                this.picking = false;
                this.next_id += out.files.len() as u64;
                if let Some(first) = out.files.first() {
                    let said = tp("cloud.feedback.say.added", &[("count", &out.files.len().to_string()), ("name", &first.name)]);
                    ui::announce::announce(said, ui::announce::Weight::Soon, cx);
                }
                this.files.extend(out.files);
                this.same = out.notes.iter().find_map(|n| n.same);
                this.notes = out.notes;
                cx.notify();
            });
        })
        .detach();
    }

    /// Files dragged over the window: only the ones that could go count.
    fn dragging(&mut self, paths: &ExternalPaths, over: bool, cx: &mut Context<Self>) {
        let was = self.drag;
        self.drag = None;
        if over && !self.busy() {
            let room = feedback::MAX_FILES.saturating_sub(self.files.len());
            let kinds: Vec<Option<Kind>> = paths.paths().iter().map(|p| kind_of(p)).collect();
            let n = kinds.iter().flatten().count();
            let video = !self.files.iter().any(|f| f.kind == Kind::Video) && kinds.contains(&Some(Kind::Video));
            if n > 0 && room > 0 {
                self.drag = Some((n, room, video));
            }
        }
        if was != self.drag {
            cx.notify();
        }
    }

    // ---- sending ----

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx).trim().to_owned();
        if text.is_empty() || self.busy() {
            return;
        }
        self.sending = true;
        self.error = None;
        let list: Vec<(PathBuf, String)> = self.files.iter().map(|f| (f.path.clone(), f.name.clone())).collect();
        self.up = (!list.is_empty()).then(|| vec![None; list.len()]);
        cx.notify();
        let client = Online::global(cx).map(|o| o.read(cx).cloud.client().clone());
        let (tx, rx) = async_channel::unbounded::<(usize, Going)>();
        let task = cx.background_spawn(async move {
            match client {
                Some(client) => feedback::send(&client, &text, &list, &mut |i, going| {
                    let _ = tx.try_send((i, going));
                }),
                None => Sent::Api(orbiterm_cloud::ApiError::offline()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            // The channel closes when the send ends. A file is read in many small pieces: what came is drawn ten times a second.
            while let Ok(first) = rx.recv().await {
                let news: Vec<_> = std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok())).collect();
                let _ = this.update(cx, |this, cx| {
                    let Some(up) = this.up.as_mut() else { return };
                    for (i, going) in news {
                        up[i] = Some(going);
                    }
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(100)).await;
            }
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| this.sent(result, window, cx));
        })
        .detach();
    }

    fn sent(&mut self, result: Sent, window: &mut Window, cx: &mut Context<Self>) {
        self.sending = false;
        self.up = None;
        cx.notify();
        let failed = match result {
            Sent::Ok { failed } => failed > 0,
            Sent::File { name, error } => return self.error = Some(files::file_error(&error, &name)),
            Sent::Api(e) => {
                if e.code == "feedback_banned" {
                    super::restrictions::refresh(cx);
                }
                return self.error = Some(files::api_error(&e));
            }
        };
        for f in self.files.drain(..).filter(|f| f.temp) {
            files::remove_temp(&f.path);
        }
        self.notes.clear();
        self.same = None;
        self.body.update(cx, |b, cx| b.set_value(SharedString::default(), window, cx));
        layer::toast(t(if failed { "cloud.feedback.sentSome" } else { "cloud.feedback.sent" }), cx);
        if let Some(shown) = cx.try_global::<Kept>().and_then(|k| k.shown.upgrade()) {
            cx.defer_in(window, move |_, window, cx| layer::close_view(shown.entity_id(), window, cx));
        }
    }
}

impl Focusable for FeedbackWindow {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.body.focus_handle(cx)
    }
}

/// The kind an allowed file name has, by its end.
fn kind_of(p: &std::path::Path) -> Option<Kind> {
    match p.extension()?.to_str()?.to_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" => Some(Kind::Image),
        "mp4" | "mov" | "webm" => Some(Kind::Video),
        _ => None,
    }
}

impl Render for FeedbackWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.text(cx);
        let notes: Vec<Div> = self.notes.iter().enumerate().map(|(i, note)| self.note(i, note, cx)).collect();
        let focused = self.body.focus_handle(cx).is_focused(window);
        let (field, foot, drop_overlay) = (self.field(&text, focused, cx), self.foot(&text, cx), self.drop_overlay(cx));
        let title = parts::title_bar(parts::BUBBLE, t("cloud.feedback.title"), layer::close_sheet, cx);

        let dialog = chrome::pk(41.6)
            .id("feedback")
            .key_context("Feedback")
            .role(Role::Dialog)
            .aria_label(t("cloud.feedback.title"))
            // Cmd+Enter (Ctrl+Enter on Windows) sends, before the field makes a new line of it.
            .capture_action(cx.listener(|this, key: &Enter, window, cx| {
                if key.secondary {
                    cx.stop_propagation();
                    this.submit(window, cx);
                }
            }))
            .on_drag_move::<ExternalPaths>(cx.listener(|this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                let inside = ev.bounds.contains(&ev.event.position);
                let paths = ev.drag(cx).clone();
                this.dragging(&paths, inside, cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.drag = None;
                this.add(paths.paths().iter().cloned().map(Source::File).collect(), cx);
                cx.notify();
            }))
            .child(title)
            .child(chrome::pk_body().child(field).when(!notes.is_empty(), |d| d.child(div().flex().flex_col().gap(rem(0.375)).mt(rem(0.5)).children(notes))))
            .child(foot)
            .children(drop_overlay)
            .child(chrome::pk_edge());
        chrome::framed(dialog)
    }
}

/// Opens the feedback window over this window (the activity bar's speech bubble, the menu's Feedback). Nothing with another
/// dialog open, as today.
pub fn open(window: &mut Window, cx: &mut App) -> Entity<FeedbackWindow> {
    let here = window.window_handle();
    let view = match cx.try_global::<Kept>().map(|k| (k.view.clone(), k.window)) {
        Some((view, of)) if of == here => view,
        // The app's window was closed and is another one now: the draft goes over.
        Some((old, _)) => {
            let (text, files, next_id) = (old.read(cx).text(cx), old.read(cx).files.clone(), old.read(cx).next_id);
            cx.new(|cx| FeedbackWindow::new(text, files, next_id, window, cx))
        }
        None => cx.new(|cx| FeedbackWindow::new(String::new(), Vec::new(), 1, window, cx)),
    };
    if layer::has_sheet(window, cx) {
        return view;
    }
    view.update(cx, |v, _| (v.notes, v.same, v.error, v.drag) = (Vec::new(), None, None, None));
    let shown = cx.new(|_| Shown(view.clone()));
    cx.set_global(Kept { view: view.clone(), window: here, shown: shown.downgrade() });
    layer::sheet_screen(shown, window, cx);
    view
}
