//! The update sheet: what is in the new version, and the button that installs it.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::controls::{Look, button, meter, off};
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::{c, ca, em, layer};

pub struct UpdateSheet {
    focus: FocusHandle,
    _sub: Option<Subscription>,
}

pub fn open(window: &mut Window, cx: &mut App) {
    let sheet = cx.new(|cx| {
        let sub = Online::global(cx).map(|o| {
            cx.subscribe(&o, |_, _, _: &OnlineEvent, cx| {
                cx.notify();
            })
        });
        UpdateSheet { focus: cx.focus_handle(), _sub: sub }
    });
    layer::sheet(sheet, window, cx);
}

impl Focusable for UpdateSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UpdateSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let online = Online::global(cx);
        let state = online.as_ref().map(|o| o.read(cx).state.clone());
        let release = state.as_ref().and_then(|s| s.update.clone());
        let version = release.as_ref().map(|r| r.version.clone()).unwrap_or_default();
        let current = crate::host(cx).app_version();
        let updating = state.as_ref().is_some_and(|s| s.updating.is_some());
        let progress = state.as_ref().and_then(|s| s.update_progress);
        let error = state.as_ref().and_then(|s| s.update_error.clone());
        let lines: Vec<String> = release
            .as_ref()
            .map(|r| r.notes.lines().map(|l| l.trim().trim_start_matches(['-', '*', '\u{2022}']).trim().to_owned()).filter(|l| !l.is_empty()).collect())
            .unwrap_or_default();
        let forced = release.as_ref().is_some_and(|r| r.is_forced());
        let ready = state.as_ref().is_some_and(|s| s.update_ready);
        let _ = ready;
        let now = {
            let b = button("update-now", t(if updating { "cloud.update.updatingDots" } else { "cloud.update.now" }), Look::Main);
            if updating || release.is_none() {
                off(b)
            } else {
                b.on_click(|_, _, cx| {
                    if let Some(o) = Online::global(cx) {
                        o.read(cx).cloud.install_update();
                    }
                })
            }
        };
        layer::frame(t("cloud.update.title"), 44.0)
            .track_focus(&self.focus)
            .child(div().text_color(c("txt3")).child(format!("{current} \u{2192} {version}")))
            .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.9)).child(tp("cloud.update.whatsNew", &[("version", &version)])))
            .child(
                div()
                    .id("update-notes")
                    .max_h(em(20.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(em(0.4))
                    .children(if lines.is_empty() { vec![t("cloud.update.fixes")] } else { lines }.into_iter().map(|l| {
                        div().flex().gap(em(0.6)).child(div().flex_none().text_color(c("accent")).child("\u{2022}")).child(div().flex_1().min_w_0().child(l))
                    })),
            )
            .when_some(progress.filter(|_| updating), |d, p| d.child(meter(p as f32, c("accent"))))
            .when_some(error, |d, e| d.child(div().text_color(c("red")).child(t(if e == "not_writable" { "cloud.update.notWritable" } else { "cloud.update.failed" }))))
            .child(div().text_color(ca("txt3", 1.0)).text_size(em(0.9)).child(t("cloud.update.restartNote")))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(em(0.6))
                    .when(!forced, |d| d.child(button("update-later", t("cloud.update.later"), Look::Quiet).on_click(|_, window, cx| layer::close_sheet(window, cx))))
                    .child(now),
            )
    }
}
