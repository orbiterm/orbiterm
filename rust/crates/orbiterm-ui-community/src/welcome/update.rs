//! The update button and "what's new, then install" (cloud.js renderUpdate / openUpdate). The corner's notes about a build are in
//! `notices.rs`.

use super::{current, notes, rich};
use crate::chrome::{held, pk, pk_body, pk_button, pk_foot, pk_off, pk_title};
use crate::common::app_version;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::{State, Updating};
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::{self as ui, c, ca, em, layer};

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
            .child(pk_title(t("cloud.update.title"), format!("{from} {arrow} {version}").trim_start_matches([' ', '→']).to_owned(), Some(c("green"))))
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
