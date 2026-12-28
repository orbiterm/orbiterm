//! The feedback window: the words, the photos and videos under them, the count, sending with each file's progress. Ports
//! cloud.js `openFeedback`, the Swift FeedbackFiles and the Windows feedbackfiles.js.

use super::files::{self, Have, Note, Taken};
use super::parts::{self, rem};
use crate::chrome;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::feedback::{self, Kind, Sent};
use orbiterm_ui::online::Online;
use orbiterm_ui::{self as ui, c, ca, em, layer};
use std::collections::HashMap;
use std::path::PathBuf;

/// What was typed and attached, kept while the window is closed and opened again (cloud.js `feedbackDraft`).
#[derive(Default)]
struct Draft {
    text: String,
    files: Vec<Taken>,
    next_id: u64,
}
impl Global for Draft {}

/// How far one file's upload is.
#[derive(Clone, Copy, Default)]
struct Up {
    sent: u64,
    total: u64,
}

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
    /// While files go up: each one's progress, by its place.
    up: Option<HashMap<usize, Up>>,
    /// What the API or a file said at send time.
    error: Option<String>,
    /// Files dragged over the window that could go: how many, how many more fit, whether one may be a video.
    drag: Option<(usize, usize, bool)>,
    _subs: Vec<Subscription>,
}

impl FeedbackWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.default_global::<Draft>();
        let (text, files, next_id) = (draft.text.clone(), draft.files.clone(), draft.next_id);
        let body = cx.new(|cx| TextareaState::new(window, cx).rows(6));
        body.update(cx, |b, cx| b.set_value(SharedString::from(text), window, cx));
        let subs = vec![cx.subscribe_in(&body, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let v = input.read(cx).value();
                if v.chars().count() > feedback::TEXT_MAX {
                    let cut: String = v.chars().take(feedback::TEXT_MAX).collect();
                    input.update(cx, |b, cx| b.set_value(SharedString::from(cut), window, cx));
                    return;
                }
                this.keep(cx);
                cx.notify();
            }
            // Cmd+Enter (Ctrl+Enter on Windows) sends; the line it also made is taken off again.
            InputEvent::PressEnter { secondary: true, .. } => {
                let v = input.read(cx).value();
                if v.ends_with('\n') {
                    let cut = v.trim_end_matches('\n').to_owned();
                    input.update(cx, |b, cx| b.set_value(SharedString::from(cut), window, cx));
                }
                this.submit(window, cx);
            }
            // A paste with no text on the clipboard: a picture, or files copied in the file manager.
            InputEvent::PasteWithoutText => {
                let paths = files::from_clipboard(cx);
                this.add(paths, window, cx);
            }
            _ => {}
        })];
        FeedbackWindow {
            body,
            files,
            notes: Vec::new(),
            same: None,
            next_id: next_id.max(1),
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

    /// What is typed and attached, for the next time the window opens.
    fn keep(&self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let d = cx.default_global::<Draft>();
        d.text = text;
        d.files = self.files.clone();
        d.next_id = self.next_id;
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
        self.keep(cx);
        cx.notify();
        Some(at)
    }

    // ---- adding ----

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.files.len() >= feedback::MAX_FILES {
            return;
        }
        self.picking = true;
        cx.notify();
        let answer = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t("attach.pick.add").into()) });
        cx.spawn_in(window, async move |this, cx| {
            let paths = answer.await.ok().and_then(Result::ok).flatten().unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                this.picking = false;
                this.add(paths.into_iter().map(|p| (p, false)).collect(), window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Looks at files from a pick, a paste or a drop, in the background, then puts them in.
    fn add(&mut self, paths: Vec<(PathBuf, bool)>, window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        if self.sending {
            for (p, temp) in paths {
                if temp {
                    files::remove_temp(&p);
                }
            }
            return;
        }
        self.picking = true;
        self.drag = None;
        cx.notify();
        let (have, id) = (Have::of(&self.files), self.next_id);
        let task = cx.background_spawn(async move { files::take(paths, have, id) });
        cx.spawn_in(window, async move |this, cx| {
            let out = task.await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.picking = false;
                this.next_id = out.files.iter().map(|f| f.id + 1).max().unwrap_or(this.next_id).max(this.next_id);
                this.files.extend(out.files);
                this.same = out.notes.iter().find_map(|n| n.same);
                this.notes = out.notes;
                this.keep(cx);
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
        self.up = (!list.is_empty()).then(HashMap::new);
        cx.notify();
        let client = Online::global(cx).map(|o| o.read(cx).cloud.client().clone());
        let (tx, rx) = async_channel::unbounded::<(usize, u64, u64)>();
        let task = cx.background_spawn(async move {
            match client {
                Some(client) => feedback::send(&client, &text, &list, &mut |i, sent, total| {
                    let _ = tx.try_send((i, sent, total));
                }),
                None => Sent::Api(orbiterm_cloud::ApiError::offline()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            // The channel closes when the send ends.
            while let Ok((i, sent, total)) = rx.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(up) = this.up.as_mut() {
                        up.insert(i, Up { sent, total });
                        cx.notify();
                    }
                });
            }
            let result = task.await;
            let ok = matches!(result, Sent::Ok { .. });
            let failed = matches!(result, Sent::Ok { failed } if failed > 0);
            let message = match &result {
                Sent::Ok { .. } => None,
                Sent::File { name, error } => Some(files::file_error(error, name)),
                Sent::Api(e) => Some(parts::error_text(&e.code, e.until.as_deref())),
            };
            let banned = matches!(&result, Sent::Api(e) if e.code == "feedback_banned");
            let _ = cx.update(|window, cx| {
                if ok {
                    // Said whether or not the window is still open.
                    let d = cx.default_global::<Draft>();
                    for f in d.files.drain(..) {
                        if f.temp {
                            files::remove_temp(&f.path);
                        }
                    }
                    d.text.clear();
                    layer::toast(t(if failed { "cloud.feedback.sentSome" } else { "cloud.feedback.sent" }), cx);
                    if this.update(cx, |this, _| (this.sending = false, this.up = None)).is_ok() {
                        layer::close_sheet(window, cx);
                    }
                } else {
                    if banned {
                        super::restrictions::refresh(cx);
                    }
                    let _ = this.update(cx, |this, cx| {
                        this.sending = false;
                        this.up = None;
                        this.error = message;
                        cx.notify();
                    });
                }
            });
        })
        .detach();
    }

    /// For a program that draws the window without a person at it: types, adds files, drags, looks at one, sends.
    #[doc(hidden)]
    pub fn shot_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.body.update(cx, |b, cx| b.set_value(SharedString::from(text.to_owned()), window, cx));
    }

    #[doc(hidden)]
    pub fn shot_add(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.add(paths.into_iter().map(|p| (p, false)).collect(), window, cx);
    }

    #[doc(hidden)]
    pub fn shot_drag(&mut self, paths: &ExternalPaths, over: bool, cx: &mut Context<Self>) {
        self.dragging(paths, over, cx);
    }

    #[doc(hidden)]
    pub fn shot_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(cx);
        layer::close_sheet(window, cx);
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

/// The key that pastes, as it is written on its cap.
fn paste_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘V" } else { "Ctrl+V" }
}

fn send_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘↩" } else { "Ctrl+↩" }
}

/// A ring that fills as `percent` goes up (a file's upload).
fn ring(percent: u32) -> impl IntoElement {
    let d = rem(2.375);
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(c("deep").opacity(0.58))
        .text_color(c("hi"))
        .font_weight(FontWeight::BOLD)
        .text_size(rem(0.6875))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let centre = bounds.center();
                    let r = bounds.size.width.min(bounds.size.height) * 0.4;
                    let stroke = bounds.size.width.min(bounds.size.height) * 0.075;
                    let mut full = PathBuilder::stroke(stroke);
                    full.move_to(point(centre.x, centre.y - r));
                    full.arc_to(point(r, r), px(0.0), false, true, point(centre.x, centre.y + r));
                    full.arc_to(point(r, r), px(0.0), false, true, point(centre.x, centre.y - r));
                    if let Ok(path) = full.build() {
                        window.paint_path(path, hsla(0.09, 1.0, 0.95, 0.16));
                    }
                    let p = percent.min(99) as f32 / 100.0;
                    if p > 0.0 {
                        let a = p * std::f32::consts::TAU;
                        let end = point(centre.x + r * a.sin(), centre.y - r * a.cos());
                        let mut arc = PathBuilder::stroke(stroke);
                        arc.move_to(point(centre.x, centre.y - r));
                        arc.arc_to(point(r, r), px(0.0), p > 0.5, true, end);
                        if let Ok(path) = arc.build() {
                            window.paint_path(path, c("accent-soft"));
                        }
                    }
                },
            )
            .absolute()
            .size(d),
        )
        .child(div().child(format!("{percent}%")))
}

impl Render for FeedbackWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let n = self.files.len();
        let full = n >= feedback::MAX_FILES;
        let busy = self.busy();
        let text = self.text(cx);
        let chars = text.chars().count();
        let has_video = self.files.iter().any(|f| f.kind == Kind::Video);

        // ---- the tiles ----
        let tiles = self.files.iter().enumerate().map(|(i, f)| {
            let id = f.id;
            let meta = size_text_of(f);
            let st = self.up.as_ref().map(|up| up.get(&i).copied());
            let mark: Option<AnyElement> = match st {
                Some(None) => Some(
                    div().absolute().inset_0().flex().items_center().justify_center().bg(c("deep").opacity(0.62)).text_color(c("txt3")).font_weight(FontWeight::SEMIBOLD).text_size(rem(0.625)).child(t("cloud.feedback.wait")).into_any_element(),
                ),
                Some(Some(u)) if u.total > 0 && u.sent >= u.total => Some(
                    div().absolute().right(rem(0.3125)).top(rem(0.3125)).size(rem(1.125)).rounded_full().bg(c("green")).flex().items_center().justify_center().child(ui::icon(parts::CHECK, 0.7, c("ink"))).into_any_element(),
                ),
                Some(Some(u)) => Some(ring((u.sent * 100 / u.total.max(1)) as u32).into_any_element()),
                None => None,
            };
            let ring_on = self.same == Some(id);
            let picture = div()
                .id(("fbk-pic", id as usize))
                .relative()
                .block()
                .w(rem(6.5))
                .h(rem(4.875))
                .overflow_hidden()
                .rounded(rem(0.375))
                .bg(c("deep"))
                .cursor_pointer()
                .aria_label(tp("cloud.feedback.openAria", &[("name", &f.name), ("meta", &meta)]))
                .when(ring_on, |d| d.border_2().border_color(c("amber")))
                .when(!ring_on, |d| d.border_1().border_color(c("txt").opacity(0.1)))
                .child(match &f.thumb {
                    Some(t) => img(t.clone()).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                    None => div().size_full().flex().items_center().justify_center().text_color(c("txt3")).font_weight(FontWeight::BOLD).text_size(rem(0.625)).child(files::doc_label(f)).into_any_element(),
                })
                .when(f.kind == Kind::Video, |d| {
                    d.child(
                        div().absolute().inset_0().flex().items_center().justify_center().child(
                            div().size(rem(1.75)).rounded_full().bg(c("bg").opacity(0.62)).border_1().border_color(white().opacity(0.22)).flex().items_center().justify_center().child(ui::icon(parts::PLAY, 0.8, white())),
                        ),
                    )
                })
                .children(mark)
                .on_click({
                    let this = this.clone();
                    move |_, window, cx| {
                        if this.read_with(cx, |t, _| t.sending).unwrap_or(true) {
                            return;
                        }
                        super::quick::open(this.clone(), id, window, cx);
                    }
                });
            let remove = div()
                .id(("fbk-x", id as usize))
                .absolute()
                .top(rem(-0.4375))
                .right(rem(-0.4375))
                .size(rem(1.25))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(c("bg").opacity(0.78))
                .border_1()
                .border_color(white().opacity(0.2))
                .text_color(c("txt"))
                .cursor_pointer()
                .hover(|s| s.bg(c("red")).text_color(white()))
                .aria_label(tp("cloud.feedback.removeAria", &[("name", &f.name)]))
                .tooltip(ui::tip(t("cloud.feedback.remove")))
                .child(ui::icon(parts::X, 0.7, c("txt")))
                .when(self.sending, |d| d.invisible())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove(id, cx);
                }));
            div()
                .relative()
                .flex_none()
                .w(rem(6.5))
                .child(picture)
                .child(remove)
                .child(
                    div()
                        .mt(rem(0.3125))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(rem(0.65625))
                        .text_color(if ring_on { c("amber") } else { c("txt2") })
                        .child(parts::mid(&f.name, 16))
                        .child(div().text_color(if ring_on { c("amber") } else { c("dim") }).child(meta)),
                )
        });

        // ---- notes ----
        let notes = self.notes.iter().enumerate().map(|(i, note)| {
            let same = note.same.is_some();
            let tone = if same { c("amber") } else { c("red-soft") };
            let line = if same { ca("amber", 0.4) } else { ca("red", 0.38) };
            let bg = if same { ca("amber", 0.07) } else { ca("red", 0.08) };
            let name = div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(parts::mid(&note.name, 30));
            div()
                .flex()
                .items_start()
                .gap(rem(0.5))
                .pl(rem(0.625))
                .pr(rem(0.25))
                .py(rem(0.5))
                .rounded(rem(0.375))
                .border_1()
                .border_color(line)
                .bg(bg)
                .text_color(tone)
                .text_size(rem(0.71875))
                .child(div().mt(rem(0.125)).child(ui::icon(if same { parts::SAME } else { parts::WARN }, 1.1, tone)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(if note.name.is_empty() { div() } else { parts::with_piece("cloud.feedback.notAdded", "name", &[], name) })
                        .child(div().child(note.why.clone())),
                )
                .child(
                    div()
                        .id(("fbk-nx", i))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(rem(1.5))
                        .rounded(rem(0.25))
                        .text_color(c("txt3"))
                        .cursor_pointer()
                        .hover(|s| s.bg(white().opacity(0.08)).text_color(c("hi")))
                        .aria_label(t("cloud.feedback.dismiss"))
                        .child(ui::icon(parts::X, 0.8, c("txt3")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if i < this.notes.len() {
                                let gone = this.notes.remove(i);
                                if gone.same.is_some() && this.same == gone.same {
                                    this.same = None;
                                }
                                cx.notify();
                            }
                        })),
                )
        });

        // ---- the bar under the box ----
        let add_off = busy || full;
        let add = div()
            .id("fbk-add")
            .flex()
            .flex_none()
            .items_center()
            .gap(rem(0.4375))
            .h(rem(1.75))
            .pl(rem(0.5))
            .pr(rem(0.625))
            .rounded(rem(0.375))
            .border_1()
            .whitespace_nowrap()
            .text_size(rem(0.75))
            .aria_label(t("cloud.feedback.attach"))
            .child(ui::icon(parts::PLUS, 0.9, if add_off { c("dim") } else { c("accent-soft") }))
            .child(t("cloud.feedback.attach"));
        let add = if add_off {
            add.border_color(c("dim2")).text_color(c("dim")).cursor_default()
        } else {
            add.border_color(ca("accent", 0.35))
                .bg(ca("accent", 0.08))
                .text_color(c("accent-soft"))
                .cursor_pointer()
                .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.16)).text_color(c("hi")))
                .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)))
        };
        let kbd = div().px(rem(0.25)).rounded(rem(0.1875)).bg(white().opacity(0.08)).text_color(c("txt2")).child(paste_key());
        let hint = if full {
            div().child(t("cloud.feedback.full"))
        } else if n > 0 && has_video {
            div().child(tp("cloud.feedback.morePhotos", &[("count", &(feedback::MAX_FILES - n).to_string())]))
        } else {
            parts::with_piece("cloud.feedback.hint", "key", &[], kbd)
        };
        let count = if n > 0 {
            parts::with_piece("cloud.feedback.count", "n", &[], div().text_color(if full { c("accent-soft") } else { c("hi") }).font_weight(FontWeight::BOLD).child(n.to_string()))
        } else {
            div().child(t("cloud.feedback.upTo"))
        };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(rem(0.625))
            .h(rem(2.25))
            .px(rem(0.375))
            .border_t_1()
            .border_color(ca("accent", 0.16))
            .bg(ca("accent", 0.035))
            .child(add)
            .child(ui::one_line("").flex_1().h_full().flex().items_center().text_size(rem(0.6875)).text_color(c("dim")).child(hint))
            .child(div().flex_none().pr(rem(0.375)).text_size(rem(0.6875)).text_color(c("txt3")).child(count));

        let area = div()
            .h(if n > 0 { rem(5.5) } else { rem(9.375) })
            .overflow_hidden()
            .px(rem(0.75))
            .pt(rem(0.625))
            .text_color(c("hi"))
            .text_size(em(1.04))
            .relative()
            .child(Textarea::new(&self.body))
            // The hint is drawn here, not by the field: it is two lines that wrap, as on the page.
            .when(text.is_empty(), |d| d.child(div().absolute().top(rem(0.625)).left(rem(0.75)).right(rem(0.75)).text_color(c("dim2")).text_size(em(1.04)).line_height(relative(1.5)).child(t("cloud.feedback.placeholder"))));
        let field = div()
            .flex()
            .flex_col()
            .border_1()
            .border_color(ca("accent", 0.4))
            .bg(black().opacity(0.42))
            .child(area)
            .when(n > 0, |d| d.child(div().id("fbk-tray").flex().gap(rem(0.5)).px(rem(0.75)).py(rem(0.625)).overflow_x_scroll().children(tiles)))
            .child(bar);

        // ---- the foot ----
        let up_done = self.up.as_ref().map(|up| up.values().filter(|u| u.total > 0 && u.sent >= u.total).count());
        let status: Div = if let (true, Some(done)) = (self.sending, up_done) {
            parts::with_piece("cloud.feedback.sendingN", "done", &[("n", &n.to_string())], div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(done.to_string())).text_color(c("accent-soft"))
        } else if self.sending {
            div().text_color(c("accent-soft")).child(t("cloud.feedback.sending"))
        } else if let Some(e) = &self.error {
            div().text_color(c("red")).child(format!("✕ {e}"))
        } else if chars >= feedback::TEXT_MAX {
            div().text_color(c("amber")).child(format!("{chars} / {}", feedback::TEXT_MAX))
        } else if chars > feedback::TEXT_MAX - 400 {
            div().text_color(c("dim")).child(format!("{chars} / {}", feedback::TEXT_MAX))
        } else {
            div()
        };
        let all: u64 = self.files.iter().map(|f| f.size).sum::<u64>().max(1);
        let sent: u64 = match (&self.up, self.sending) {
            (Some(up), true) => up.iter().map(|(i, u)| if u.total > 0 && u.sent >= u.total { self.files.get(*i).map_or(0, |f| f.size) } else { u.sent.min(self.files.get(*i).map_or(0, |f| f.size)) }).sum(),
            _ => 0,
        };
        let can_send = !text.trim().is_empty() && !busy;
        let send = chrome::pk_button("fbk-send", t("cloud.feedback.send"), true).min_w(rem(4.25)).justify_center().tooltip(ui::tip(send_key()));
        let send = if can_send { send.on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))) } else { chrome::pk_off(send) };
        let foot = chrome::pk_foot()
            .relative()
            .when(self.sending && self.up.is_some() && n > 0, |d| {
                d.child(
                    div().absolute().left_0().right_0().top(px(-1.0)).h(px(2.0)).bg(ca("accent", 0.18)).child(div().h_full().w(relative(sent as f32 / all as f32)).bg(c("accent"))),
                )
            })
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(status))
            .child(send);

        let drop_overlay = self.drag.map(|(count, room, video)| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .top(px(34.0))
                .p(rem(0.75))
                .bg(c("panel").opacity(0.82))
                .child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(rem(0.5))
                        .rounded(rem(0.625))
                        .border_2()
                        .border_color(ca("accent", 0.75))
                        .bg(ca("accent", 0.08))
                        .child(ui::icon(parts::DROP, 2.9, c("accent")))
                        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(rem(1.0)).child(tp("cloud.feedback.drop", &[("count", &count.to_string())])))
                        .child(div().text_color(c("txt3")).text_size(rem(0.75)).child(tp(if video { "cloud.feedback.dropFitVideo" } else { "cloud.feedback.dropFit" }, &[("count", &room.to_string())]))),
                )
        });

        let weak = cx.weak_entity();
                // A share of the screen in pixels: a percentage of a box that is as wide as its content leaves the content off centre.
        let widest = window.viewport_size().width * 0.92;
        chrome::pk(41.6)
            .max_w(widest)
            .id("feedback")
            .key_context("Feedback")
            .role(Role::Dialog)
            .aria_label(t("cloud.feedback.title"))
            .on_drag_move::<ExternalPaths>(cx.listener(|this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                let inside = ev.bounds.contains(&ev.event.position);
                let paths = ev.drag(cx).clone();
                this.dragging(&paths, inside, cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.drag = None;
                let list = paths.paths().iter().map(|p| (p.clone(), false)).collect();
                this.add(list, window, cx);
            }))
            .child(parts::title_bar(parts::BUBBLE, t("cloud.feedback.title"), move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.close(window, cx));
            }))
            .child(chrome::pk_body().gap(rem(0.5)).child(field).child(div().flex().flex_col().gap(rem(0.375)).children(notes)))
            .child(foot)
            .children(drop_overlay)
    }
}

fn size_text_of(f: &Taken) -> String {
    parts::size_text(f.size)
}

/// Opens the feedback window over this window (the activity bar's speech bubble, the menu's Feedback).
pub fn open(window: &mut Window, cx: &mut App) -> Entity<FeedbackWindow> {
    let view = cx.new(|cx| FeedbackWindow::new(window, cx));
    layer::sheet(view.clone(), window, cx);
    view
}

/// For a program that draws the window without a person at it: the big view of the file at `at`.
#[doc(hidden)]
pub fn shot_view(win: &Entity<FeedbackWindow>, at: usize, window: &mut Window, cx: &mut App) {
    let id = win.read(cx).files.get(at).map(|f| f.id);
    if let Some(id) = id {
        super::quick::open(win.downgrade(), id, window, cx);
    }
}
