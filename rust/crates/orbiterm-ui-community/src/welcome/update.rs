//! The update button, "what's new, then install", and the corner's notes about a build (cloud.js renderUpdate / openUpdate,
//! messages.js update, updated and restart notices).

use super::{current, notes, rich};
use crate::chrome::{held, pk, pk_body, pk_button, pk_foot, pk_off, pk_title};
use crate::common::app_version;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::{State, Updating};
use orbiterm_cloud::feed;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::{self as ui, c, ca, em, layer};
use std::time::Duration;

/// A download arrow over a tray.
const ARROW: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" fill=\"none\" stroke=\"#000\" stroke-width=\"1.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M8 2.5v7.5M4.6 6.8 8 10.2l3.4-3.4\"/><path d=\"M3 13.5h10\"/></svg>";

/// " 42%", nothing when it isn't downloading.
fn pct(s: &State) -> String {
    s.update_progress.map(|p| format!(" {}", ui::fmt::percent(p, 0))).unwrap_or_default()
}

fn updating_word(s: &State) -> Option<String> {
    s.updating.as_ref().map(|u| match u {
        Updating::Downloading(v) | Updating::Restarting(v) => format!("{} {v}{}", t("cloud.update.updating"), pct(s)),
    })
}

/// The button asks for the update window.
pub struct OpenUpdate;

// ---------- the top bar's button ----------

pub struct UpdateButton {
    /// A state to show instead of the app's (pictures).
    pub over: Option<State>,
    _sub: Option<Subscription>,
}

impl EventEmitter<OpenUpdate> for UpdateButton {}

impl UpdateButton {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let sub = Online::global(cx).map(|o| {
            cx.subscribe(&o, |_, _, ev: &OnlineEvent, cx| {
                if matches!(ev, OnlineEvent::State) {
                    cx.notify();
                }
            })
        });
        UpdateButton { over: None, _sub: sub }
    }
}

impl Render for UpdateButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = current(&self.over, cx);
        let busy = s.updating.is_some();
        if s.update.is_none() && !busy {
            return div().into_any_element();
        }
        let paused = !busy && s.xp_paused;
        let tint = if paused { c("red") } else { c("green") };
        let label = if busy {
            format!("{}{}", t("cloud.update.updating"), if pct(&s).is_empty() { "…".into() } else { pct(&s) })
        } else if paused {
            t("cloud.update.btnPaused")
        } else {
            t("cloud.update.btn")
        };
        let version = s.update.as_ref().map(|u| u.version.clone()).unwrap_or_default();
        let tip = if busy {
            updating_word(&s).unwrap_or_default()
        } else if paused {
            tp("cloud.update.tipPaused", &[("version", &version)])
        } else if s.update_ready {
            tp("cloud.update.tipReady", &[("version", &version)])
        } else {
            tp("cloud.update.tipOut", &[("version", &version)])
        };
        let button = div()
            .id("update")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(em(1.9))
            .px(em(0.7))
            .border_1()
            .border_color(tint.opacity(0.6))
            .text_color(tint)
            .font_weight(FontWeight::BOLD)
            .aria_label(tip.clone())
            .tooltip(ui::tip(tip))
            .child(ui::icon(ARROW, 1.0, tint))
            .child(label);
        if busy {
            return button.cursor_default().into_any_element();
        }
        button
            .cursor_pointer()
            .hover(|d| d.bg(tint).text_color(c("ink")).border_color(tint))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(OpenUpdate)))
            .into_any_element()
    }
}

// ---------- the window: what's new, then install ----------

pub struct UpdateDialog {
    over: Option<State>,
    lines: Vec<String>,
    version: String,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _sub: Option<Subscription>,
}

/// Opens the update window as a sheet: the new version and what changed in it, then "update now". Nothing when no build is on
/// offer.
pub fn open_update(window: &mut Window, cx: &mut App) {
    let s = current(&None, cx);
    if s.update.is_none() {
        return;
    }
    let view = cx.new(|cx| UpdateDialog::new(s, None, window, cx));
    layer::sheet_bare(view, window, cx);
}

impl UpdateDialog {
    /// `over`: a state to show instead of the app's (pictures); `s` is the one the window opens with.
    pub fn new(s: State, over: Option<State>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let u = s.update.clone().unwrap_or_default();
        let lines = notes::lines(&u.notes);
        let sub = Online::global(cx).map(|o| {
            cx.subscribe_in(&o, window, |this, _, ev: &OnlineEvent, window, cx| {
                if matches!(ev, OnlineEvent::State) {
                    let s = current(&this.over, cx);
                    // A build that is gone and nothing under way: the window has nothing to say.
                    if s.update.is_none() && s.updating.is_none() {
                        layer::close_sheet(window, cx);
                    }
                    cx.notify();
                }
            })
        });
        UpdateDialog { over, lines, version: u.version, scroll: ScrollHandle::new(), focus: cx.focus_handle(), _sub: sub }
    }
}

impl Focusable for UpdateDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UpdateDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = current(&self.over, cx);
        let busy = s.updating.is_some();
        let version = s.update.as_ref().map(|u| u.version.clone()).unwrap_or_else(|| self.version.clone());
        let lines: Vec<String> = if self.lines.is_empty() { vec![t("cloud.update.fixes")] } else { self.lines.clone() };
        let (from, arrow) = (app_version(cx), "→");
        let go = pk_button("up-go", if busy { t("cloud.update.updatingDots") } else { t("cloud.update.now") }, true);
        let later = pk_button("up-later", t("cloud.update.later"), false);
        let progress = s.update_progress.filter(|_| busy);
        let dialog = pk(36.8)
            .id("update-dialog")
            .track_focus(&self.focus)
            .role(Role::Dialog)
            .aria_label(t("cloud.update.title"))
            .child(pk_title(t("cloud.update.title"), format!("{from} {arrow} {version}").trim_start_matches([' ', '→']).to_owned(), Some(c("green")), cx))
            .child(
                pk_body()
                    .child(div().mb(px(7.0)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.82)).child(tp("cloud.update.whatsNew", &[("version", &version)])))
                    .child(
                        div().id("up-notes").max_h(px(f32::from(window.viewport_size().height) * 0.42)).overflow_y_scroll().track_scroll(&self.scroll).flex().flex_col().children(lines.into_iter().enumerate().map(|(i, l)| {
                            div()
                                .relative()
                                .mb(px(7.0))
                                .pl(px(16.0))
                                .text_color(c("hi"))
                                .line_height(relative(1.45))
                                .child(div().absolute().left(px(2.0)).text_color(c("green")).font_weight(FontWeight::BOLD).child("›"))
                                .child(rich::text(("up-line", i), &l))
                        })),
                    )
                    .when_some(progress, |d, p| {
                        d.child(div().mt(px(12.0)).mb(px(4.0)).h(px(6.0)).rounded(px(3.0)).bg(ca("accent", 0.15)).overflow_hidden().child(div().h_full().w(relative(p as f32)).rounded(px(3.0)).bg(c("accent"))))
                    })
                    .child(div().min_h(em(1.4)).text_color(if busy { c("green") } else { c("dim") }).child(if busy { updating_word(&s).unwrap_or_default() } else { String::new() })),
            )
            .child(
                pk_foot()
                    .child(ui::one_line(t("cloud.update.restartNote")).flex_1().text_color(c("dim")))
                    .child(if busy { pk_off(later) } else { later.on_click(|_, window, cx| layer::close_sheet(window, cx)) })
                    .child(if busy {
                        pk_off(go)
                    } else {
                        go.on_click(|_, _, cx| install(cx))
                    }),
            )
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "enter" && current(&this.over, cx).updating.is_none() {
                    install(cx);
                    cx.stop_propagation();
                }
            }));
        held(busy, dialog)
    }
}

/// "Update now": at once, downloading first if the build isn't here yet. A failure shows as the state's `update_error`.
pub fn install(cx: &mut App) {
    let Some(online) = Online::global(cx) else { return };
    let cloud = online.read(cx).cloud.clone();
    cx.background_spawn(async move { cloud.install_update() }).detach();
}

// ---------- the corner's notes ----------

#[derive(Clone, PartialEq)]
enum Kind {
    /// A build is out.
    Update(String),
    /// The app updated by itself: its top changes, once the notes came.
    Updated { version: String, lines: Option<Vec<String>> },
    /// A required build restarts the app at this time.
    Restart { version: String, at_ms: f64 },
}

/// What a click on a note asks of the app.
pub enum NoticeEvent {
    /// Show the update window (`open_update`).
    OpenUpdate,
    /// Show what's new in the version you are on (`whatsnew::open_whats_new`).
    OpenWhatsNew,
}

pub struct Notices {
    shown: Option<Kind>,
    queue: Vec<Kind>,
    /// Do not disturb: a build that is out waits (a required restart never does).
    pub quiet: bool,
    timer: Option<Task<()>>,
    seen_error: Option<String>,
    seen_name_error: Option<String>,
    _sub: Option<Subscription>,
}

impl EventEmitter<NoticeEvent> for Notices {}

const SHOW_FOR: Duration = Duration::from_secs(12);

impl Notices {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let sub = Online::global(cx).map(|o| {
            cx.subscribe(&o, |this, _, ev: &OnlineEvent, cx| this.take(ev, cx))
        });
        Notices { shown: None, queue: Vec::new(), quiet: false, timer: None, seen_error: None, seen_name_error: None, _sub: sub }
    }

    /// What the line to the server says: a build is out, a forced restart is near or off, the state changed.
    pub fn take(&mut self, ev: &OnlineEvent, cx: &mut Context<Self>) {
        match ev {
            OnlineEvent::UpdateReady { version, .. } => self.add(Kind::Update(version.clone()), cx),
            OnlineEvent::ForceWarning { version, at_ms } => self.add(Kind::Restart { version: version.clone(), at_ms: *at_ms }, cx),
            OnlineEvent::ForceOver => self.over(cx),
            OnlineEvent::State => {
                if let Some(o) = Online::global(cx) {
                    let s = o.read(cx).state.clone();
                    self.errors(&s, cx);
                }
            }
            OnlineEvent::Live(_) => {}
        }
    }

    /// An update that failed, a name the API refused once it was back: said once each.
    fn errors(&mut self, s: &State, cx: &mut Context<Self>) {
        if s.update_error != self.seen_error {
            if let Some(e) = &s.update_error {
                layer::toast_error(t(if e == "not_writable" { "cloud.update.notWritable" } else { "cloud.update.failed" }), cx);
            }
            self.seen_error = s.update_error.clone();
        }
        if s.name_error != self.seen_name_error {
            if let Some(e) = &s.name_error {
                layer::toast_error(
                    t(match e.as_str() {
                        "name_full" => "cloud.name.fullSaved",
                        "name_reserved" => "cloud.name.reservedSaved",
                        _ => "cloud.name.saveFailed",
                    }),
                    cx,
                );
            }
            self.seen_name_error = s.name_error.clone();
        }
    }

    /// The app updated by itself since it last ran: the note at once, its top changes as soon as the notes come.
    pub fn updated(&mut self, version: &str, build: i64, cx: &mut Context<Self>) {
        self.add(Kind::Updated { version: version.to_owned(), lines: None }, cx);
        if !notes::ON {
            return;
        }
        let version = version.to_owned();
        cx.spawn(async move |this, cx| {
            let ask = |cx: &mut AsyncApp| cx.update(|cx| online::ask(cx, move |c| feed::release_of_build(c, build)));
            let mut got = ask(cx).await.ok().flatten();
            if got.is_none() {
                // One more try a little later: the network may still be waking up.
                cx.background_executor().timer(Duration::from_secs(8)).await;
                got = ask(cx).await.ok().flatten();
            }
            let Some(r) = got else { return };
            let (top, _) = notes::arrange(&r.notes, &[]);
            let lines: Vec<String> = top.iter().map(|l| notes::short(&l.text)).collect();
            let _ = this.update(cx, |this, cx| {
                for k in this.queue.iter_mut().chain(this.shown.iter_mut()) {
                    if let Kind::Updated { version: v, lines: l } = k
                        && *v == version
                    {
                        *l = Some(lines.clone());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The "updated by itself" note with its lines already in (a picture).
    pub fn set_updated_demo(&mut self, version: &str, lines: Vec<String>, cx: &mut Context<Self>) {
        self.add(Kind::Updated { version: version.to_owned(), lines: Some(lines) }, cx);
    }

    fn add(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if self.quiet && matches!(kind, Kind::Update(_)) {
            return;
        }
        if self.shown.as_ref() == Some(&kind) || self.queue.contains(&kind) {
            return;
        }
        let restart = matches!(kind, Kind::Restart { .. });
        if restart {
            ui::sound::play("wait");
        }
        match &self.shown {
            // Nothing goes over a restart. What a newer note covers comes back after it, but a build that is out was said.
            Some(Kind::Restart { .. }) if !restart => self.queue.push(kind),
            Some(old) => {
                if !matches!(old, Kind::Update(_) | Kind::Restart { .. }) || (restart && matches!(old, Kind::Update(_))) {
                    self.queue.insert(0, old.clone());
                }
                self.show(Some(kind), cx);
            }
            None => self.show(Some(kind), cx),
        }
        cx.notify();
    }

    fn show(&mut self, kind: Option<Kind>, cx: &mut Context<Self>) {
        self.timer = None;
        self.shown = kind;
        // The "updated" note and the restart stay until they're closed; the others go by themselves.
        if matches!(self.shown, Some(Kind::Update(_))) {
            self.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SHOW_FOR).await;
                let _ = this.update(cx, |this, cx| this.close(cx));
            }));
        }
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let next = if self.queue.is_empty() { None } else { Some(self.queue.remove(0)) };
        self.show(next, cx);
    }

    /// The required restart isn't coming any more.
    fn over(&mut self, cx: &mut Context<Self>) {
        self.queue.retain(|k| !matches!(k, Kind::Restart { .. }));
        if matches!(self.shown, Some(Kind::Restart { .. })) {
            self.close(cx);
        }
    }
}

/// The note's frame: a tag and who on the strip, `body` under it.
fn card(tint: Hsla, tag: String, who: String, sub: Option<String>, close: Option<AnyElement>, body: impl IntoElement) -> Div {
    // The strip's own corners: a box doesn't clip to its round ones. Alone, the strip has the lower ones too.
    let alone = sub.is_some();
    div()
        .relative()
        .flex()
        .flex_col()
        .w(px(372.0))
        .overflow_hidden()
        .rounded(px(10.0))
        .border_2()
        .border_color(tint)
        .bg(linear_gradient(170.0, linear_color_stop(c("glass-top").opacity(0.97), 0.0), linear_color_stop(c("bg").opacity(0.97), 1.0)))
        .shadow(vec![BoxShadow { color: tint.opacity(0.32), offset: point(px(0.0), px(0.0)), blur_radius: px(26.0), spread_radius: px(0.0), inset: false }])
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .min_h(px(28.0))
                .pr(px(6.0))
                .rounded_t(px(8.0))
                .when(alone, |d| d.rounded_b(px(8.0)))
                .bg(linear_gradient(180.0, linear_color_stop(tint.opacity(0.16), 0.0), linear_color_stop(tint.opacity(0.0), 1.0)))
                .child(div().flex().flex_none().items_center().self_stretch().pl(px(9.0)).pr(px(14.0)).rounded_tl(px(8.0)).when(alone, |d| d.rounded_bl(px(8.0))).bg(tint).text_color(c("ink")).font_weight(FontWeight::BOLD).text_size(em(0.86)).child(tag))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .items_center()
                        .gap(px(6.0))
                        // Alone it may take a second line: a restart's time is at its end.
                        .child(div().map(|d| if alone { d.flex_none().whitespace_nowrap() } else { d.flex_1().min_w_0() }).text_color(c("hi")).font_weight(FontWeight::BOLD).child(who))
                        .children(sub.map(|s| div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c("dim")).child(s))),
                )
                .children(close),
        )
        .child(body)
}

impl Render for Notices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(kind) = self.shown.clone() else { return div().into_any_element() };
        let x = |id: &'static str, cx: &mut Context<Self>| -> AnyElement {
            ui::icon_button(id, ui::icons::CLOSE, t("messages.close"))
                .size(px(20.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    // Not a click on the note itself.
                    cx.stop_propagation();
                    this.close(cx);
                }))
                .into_any_element()
        };
        match kind {
            Kind::Update(version) => {
                let tint = c("cyan");
                let who = tp("messages.update.out", &[("version", &version)]);
                div()
                    .id("note-update")
                    .cursor_pointer()
                    .aria_label(t("messages.update.title"))
                    .hover(|d| d.opacity(0.92))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close(cx);
                        cx.emit(NoticeEvent::OpenUpdate);
                    }))
                    .child(card(tint, t("messages.update.tag"), who, Some(t("messages.update.see")), None, div()))
                    .into_any_element()
            }
            Kind::Updated { version, lines } => {
                let tint = c("cyan");
                let news = lines.unwrap_or_default();
                div()
                    .id("note-updated")
                    .cursor_pointer()
                    .aria_label(t("messages.update.title"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close(cx);
                        cx.emit(NoticeEvent::OpenWhatsNew);
                    }))
                    .child(card(
                        tint,
                        t("messages.updated.tag"),
                        tp("messages.updated.on", &[("version", &version)]),
                        None,
                        Some(x("note-updated-x", cx)),
                        div()
                            .flex()
                            .flex_col()
                            .when(!news.is_empty(), |d| {
                                d.child(div().px(px(12.0)).pt(px(8.0)).flex().flex_col().children(news.into_iter().map(|l| {
                                    div().relative().pl(px(14.0)).text_color(c("hi")).line_height(relative(1.55)).child(div().absolute().left(px(1.0)).text_color(tint).font_weight(FontWeight::BOLD).child("›")).child(ui::one_line(l))
                                })))
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap(px(10.0))
                                    .px(px(12.0))
                                    .pt(px(5.0))
                                    .pb(px(9.0))
                                    .child(ui::one_line(t("messages.updated.foot")).flex_1().text_color(c("dim")))
                                    .child(div().flex_none().text_color(tint).child(t("messages.update.see"))),
                            ),
                    ))
                    .into_any_element()
            }
            Kind::Restart { version, at_ms } => {
                let tint = c("warn");
                div()
                    .child(card(
                        tint,
                        t("messages.restart.tag"),
                        tp("messages.restart.at", &[("time", &ui::fmt::hour(at_ms))]),
                        None,
                        Some(x("note-restart-x", cx)),
                        div()
                            .flex()
                            .flex_col()
                            .child(div().px(px(12.0)).pt(px(9.0)).pb(px(4.0)).text_color(c("hi")).text_size(px(13.0)).line_height(relative(1.45)).child(tp("messages.restart.text", &[("version", &version)])))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.0))
                                    .px(px(12.0))
                                    .pt(px(6.0))
                                    .pb(px(12.0))
                                    .child(pk_button("restart-now", t("messages.restart.now"), true).h(px(26.0)).rounded(px(4.0)).px(px(12.0)).on_click(cx.listener(|this, _, _, cx| {
                                        this.queue.retain(|k| !matches!(k, Kind::Restart { .. }));
                                        this.close(cx);
                                        install(cx);
                                    })))
                                    .child(pk_button("restart-ok", t("messages.ok"), false).h(px(26.0)).rounded(px(4.0)).px(px(12.0)).on_click(cx.listener(|this, _, _, cx| this.close(cx)))),
                            ),
                    ))
                    .into_any_element()
            }
        }
    }
}
