//! The feedback window: the words, the photos and videos under them, the count, sending with each file's progress. Ports
//! cloud.js `openFeedback`, the Swift FeedbackFiles and the Windows feedbackfiles.js.

use super::files::{self, Have, Note, Source, Taken};
use super::parts::{self, rem};
use crate::chrome;
use crate::common::arrive;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Enter, InputEvent, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::feedback::{self, Kind, Sent};
use orbiterm_ui::online::Online;
use orbiterm_ui::{self as ui, c, ca, em, layer};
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

/// How far the files are: the one that goes up now, and what has gone of each.
struct Up {
    now: usize,
    sent: Vec<u64>,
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
        self.up = (!list.is_empty()).then(|| Up { now: 0, sent: vec![0; list.len()] });
        cx.notify();
        let client = Online::global(cx).map(|o| o.read(cx).cloud.client().clone());
        let (tx, rx) = async_channel::unbounded::<(usize, u64)>();
        let task = cx.background_spawn(async move {
            match client {
                Some(client) => feedback::send(&client, &text, &list, &mut |i, sent, _| {
                    let _ = tx.try_send((i, sent));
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
                    for (i, sent) in news {
                        up.now = i;
                        up.sent[i] = sent;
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
        if cx.try_global::<Kept>().is_some_and(|k| k.shown.upgrade().is_some()) {
            cx.defer_in(window, |_, window, cx| layer::close_sheet(window, cx));
        }
    }

    /// For a program that draws the window without a person at it: types, adds files, drags.
    #[doc(hidden)]
    pub fn shot_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.body.update(cx, |b, cx| b.set_value(SharedString::from(text.to_owned()), window, cx));
    }

    #[doc(hidden)]
    pub fn shot_add(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.add(paths.into_iter().map(Source::File).collect(), cx);
    }

    #[doc(hidden)]
    pub fn shot_drag(&mut self, paths: &ExternalPaths, over: bool, cx: &mut Context<Self>) {
        self.dragging(paths, over, cx);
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
            let meta = f.meta();
            let chip = |bg: Hsla, icon: &'static str, tint: Hsla| div().absolute().right(rem(0.3125)).top(rem(0.3125)).size(rem(1.125)).rounded_full().bg(bg).flex().items_center().justify_center().child(ui::icon(icon, 0.7, tint));
            let mark = self.up.as_ref().map(|up| {
                let sent = up.sent[i];
                if i > up.now || (sent == 0 && up.now == i) {
                    div().absolute().inset_0().flex().items_center().justify_center().bg(c("deep").opacity(0.62)).text_color(c("txt3")).font_weight(FontWeight::SEMIBOLD).text_size(rem(0.625)).child(t("cloud.feedback.wait")).into_any_element()
                } else if i == up.now {
                    ring((sent * 100 / f.size.max(1)).min(99) as u32).into_any_element()
                } else if sent >= f.size {
                    chip(c("green"), parts::CHECK, c("ink")).into_any_element()
                } else {
                    chip(c("red"), parts::WARN, white()).into_any_element()
                }
            });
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
                    // Its top shows, as a page's `object-position: 50% 0`.
                    Some(t) => {
                        let size = t.size(0);
                        let high = 6.5 * size.height.0 as f32 / size.width.0.max(1) as f32;
                        img(t.clone()).w_full().h(rem(high.max(4.875))).object_fit(ObjectFit::Cover).into_any_element()
                    }
                    None => div().size_full().flex().items_center().justify_center().text_color(c("txt3")).font_weight(FontWeight::BOLD).text_size(rem(0.625)).child(files::doc_label(f)).into_any_element(),
                })
                .when(f.kind == Kind::Video, |d| {
                    d.child(
                        div().absolute().inset_0().flex().items_center().justify_center().child(
                            div().size(rem(1.75)).rounded_full().bg(c("bg").opacity(0.62)).border_1().border_color(white().opacity(0.22)).flex().items_center().justify_center().child(ui::icon(parts::PLAY, 0.8, white())),
                        ),
                    )
                    .children(f.length().map(|l| div().absolute().right(rem(0.3125)).bottom(rem(0.3125)).px(rem(0.3125)).py(rem(0.125)).rounded(rem(0.25)).bg(black().opacity(0.7)).text_color(white()).font_weight(FontWeight::SEMIBOLD).text_size(rem(0.65625)).line_height(relative(1.0)).child(l)))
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
            let tile = div()
                .flex_none()
                .w(rem(6.5))
                .child(picture)
                .child(remove)
                .child(
                    div()
                        .id(("fbk-cap", id as usize))
                        .tooltip(ui::tip(f.name.clone()))
                        .mt(rem(0.3125))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(rem(0.65625))
                        .text_color(if ring_on { c("amber") } else { c("txt2") })
                        .child(parts::mid(&f.name, 16))
                        .child(div().text_color(if ring_on { c("amber") } else { c("dim") }).child(meta)),
                );
            arrive(("fbk-in", id as usize), 0, tile)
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
                .on_click(cx.listener(|this, _, _, cx| this.pick(cx)))
        };
        let kbd = div().px(rem(0.25)).rounded(rem(0.1875)).bg(white().opacity(0.08)).text_color(c("txt2")).child(paste_key());
        let hint = if full {
            div().child(t("cloud.feedback.full"))
        } else if n > 0 && has_video {
            div().child(tp("cloud.feedback.morePhotos", &[("count", &(feedback::MAX_FILES - n).to_string())]))
        } else {
            parts::with_piece("cloud.feedback.hint", "key", &[], kbd).flex_nowrap().whitespace_nowrap()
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
            .child(div().flex_1().min_w_0().overflow_hidden().h_full().flex().items_center().whitespace_nowrap().text_size(rem(0.6875)).text_color(c("dim")).child(hint.min_w_0().overflow_hidden().text_ellipsis()))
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
        let status: Div = if let Some(done) = self.up.as_ref().map(|up| up.now) {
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
        let all = self.files.iter().map(|f| f.size).sum::<u64>().max(1);
        let sent = self.up.as_ref().map(|up| self.files.iter().zip(&up.sent).enumerate().map(|(i, (f, sent))| if i < up.now { f.size } else { (*sent).min(f.size) }).sum::<u64>());
        let can_send = !text.trim().is_empty() && !busy;
        let send = chrome::pk_button("fbk-send", t("cloud.feedback.send"), true).min_w(rem(4.25)).justify_center().tooltip(ui::tip(send_key()));
        let send = if can_send { send.on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))) } else { chrome::pk_off(send) };
        let foot = chrome::pk_foot()
            .relative()
            .children(sent.map(|sent| div().absolute().left_0().right_0().top(px(-1.0)).h(px(2.0)).bg(ca("accent", 0.18)).child(div().h_full().w(relative(sent as f32 / all as f32)).bg(c("accent")))))
            .child(div().flex_1().min_w_0().child(status.line_height(relative(1.3)).line_clamp(2)))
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

        // A share of the screen in pixels: a percentage of a box that is as wide as its content leaves the content off centre.
        let widest = window.viewport_size().width * 0.92;
        chrome::pk(41.6)
            .max_w(widest)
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
            .child(parts::title_bar(parts::BUBBLE, t("cloud.feedback.title"), layer::close_sheet))
            .child(chrome::pk_body().gap(rem(0.5)).child(field).child(div().flex().flex_col().gap(rem(0.375)).children(notes)))
            .child(foot)
            .children(drop_overlay)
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
    layer::sheet(shown, window, cx);
    view
}
