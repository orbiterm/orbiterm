//! The update button (cloud.js renderUpdate). The corner's notes about a build are in `notices.rs`, the window it opens is the
//! settings' (`orbiterm_ui_settings::open_update`).

use super::current;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::{State, Updating};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{self as ui, c, ca};
use std::time::Duration;

/// A download arrow over a tray: the arrow drops into it while a build comes in.
const TRAY: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" fill=\"none\" stroke=\"#000\" stroke-width=\"1.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M3 13.5h10\"/></svg>";
const DROP: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" fill=\"none\" stroke=\"#000\" stroke-width=\"1.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M8 2.5v7.5M4.6 6.8 8 10.2l3.4-3.4\"/></svg>";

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

    /// Whether there is anything to say: without it the bar has no button, and no gap for one.
    pub fn wanted(&self, cx: &App) -> bool {
        let s = current(&self.over, cx);
        s.update.is_some() || s.updating.is_some()
    }
}

impl Render for UpdateButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        // `.topbtn.update`: a 13 px picture and 3 / 9 px of room.
        let side = ui::scope::css_em(window, 13.0);
        let button = div()
            .id("update")
            .group("update")
            .flex()
            .flex_none()
            .items_center()
            .gap(cpx(6.0))
            .py(cpx(3.0))
            .px(cpx(9.0))
            .border_1()
            .border_color(tint.opacity(if paused { 0.7 } else { 0.6 }))
            .text_color(tint)
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
            .aria_label(tip.clone())
            .tooltip(ui::tip(tip))
            .when(hand::own(), |d| d.border_color(transparent_black()).as_key());
        let part = move |svg: &'static str| ui::icon(svg, side, tint).group_hover("update", move |s| if busy || hand::own() { s } else { s.text_color(c("ink")) });
        if busy {
            // `upd-drop`
            let ease = ui::ease::ease_in;
            let arrow = ui::motion::looping(Duration::from_secs(1), move |k| {
                let seen = if k < 0.25 { ease(k / 0.25) } else if k < 0.7 { 1.0 } else { 1.0 - ease((k - 0.7) / 0.3) };
                div().absolute().left_0().top(cpx((11.0 * ease(k) - 8.0) * 13.0 / 16.0)).opacity(seen).child(part(DROP)).into_any_element()
            });
            return button.cursor_default().child(div().relative().flex_none().overflow_hidden().child(part(TRAY)).child(arrow)).child(label).into_any_element();
        }
        let button = button
            .cursor_pointer()
            .hover(|d| if hand::own() { d.bg(hand::touch(0.0)).text_color(c("hi")) } else { d.bg(tint).text_color(c("ink")).border_color(tint) })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(OpenUpdate)))
            .child(div().relative().flex_none().child(part(TRAY)).child(div().absolute().inset_0().child(part(DROP))))
            .child(label);
        if hand::own() {
            return button.into_any_element();
        }
        // `hk-glow`, over the frame's line, which is outside of what `inset_0` is.
        let glow = BoxShadow::new(px(0.0), px(0.0), ca("green", 0.5)).blur_radius(cpx(14.0));
        let glow = ui::motion::breathing(Duration::from_millis(2200), div().size_full().shadow(vec![glow]));
        button.child(div().absolute().inset(px(-1.0)).child(glow)).into_any_element()
    }
}

/// "Update now": at once, downloading first if the build isn't here yet. A failure shows as the state's `update_error`.
pub fn install(cx: &mut App) {
    let Some(online) = Online::global(cx) else { return };
    let cloud = online.read(cx).cloud.clone();
    cx.background_spawn(async move { cloud.install_update() }).detach();
}
