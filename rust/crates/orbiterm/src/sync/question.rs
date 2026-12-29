//! The one question of the settings that follow the account: this computer and the account differ the first time.

use super::{ESC, KEYS, MAC, RING};
use crate::ui::controls::{self, Look};
use crate::ui::{c, ca, em, fmt, layer, one_line};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, themes, tp};
use orbiterm_cloud::account::Conflict;
use serde_json::{Map, Value};
use std::collections::HashSet;

const CATS: [&str; 4] = ["appearance", "keys", "layout", "other"];

fn label(key: &str) -> String {
    let id = if key == KEYS { "keys" } else if key == RING { "ring" } else if key == ESC { "escClose" } else { key };
    t(&format!("sync.label.{id}"))
}

fn said(key: &str, v: &Value) -> String {
    if let Some(on) = v.as_bool() {
        return t(if on { "common.on" } else { "common.off" });
    }
    let text = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    match key {
        "theme" => themes::all().iter().find(|x| x.spec.id == text).map_or(text, |x| x.spec.name.clone()),
        "uiScale" => fmt::percent(v.as_f64().unwrap_or(1.0), 0),
        "terminalFontSize" => format!("{text} pt"),
        "reader.wpm" => format!("{text} WPM"),
        "language" if text == "system" => t("sync.lang.system"),
        "language" => i18n::LANGUAGES.iter().find(|l| l.code == text).map_or(text, |l| l.name.clone()),
        "notes.ai" => t(&format!("sync.notesAi.{text}")),
        "layout.dashboard" => t(if v.is_null() { "sync.layout.default" } else { "sync.layout.custom" }),
        "view.spend" => v["range"].as_str().unwrap_or_default().to_owned(),
        k if k.starts_with("view.") => t("sync.custom"),
        k if k == KEYS => tp("sync.keysChanged", &[("count", &v.as_object().map_or(0, Map::len).to_string())]),
        k if k == RING && MAC && v.as_f64() == Some(0.0) => t("common.off"),
        k if k == RING && MAC => tp("sync.ring.fingers", &[("count", &text)]),
        k if k == RING => t(&format!("sync.ring.{text}")),
        _ => text,
    }
}

/// The settings that differ, once, by group: for each one the account's or this computer's. Esc and a click beside it don't
/// answer it.
pub(super) struct Question {
    all: Vec<Conflict>,
    /// The groups that keep this computer's.
    device: HashSet<&'static str>,
    open: HashSet<&'static str>,
    focus: FocusHandle,
}

impl Question {
    pub(super) fn new(all: Vec<Conflict>, cx: &mut Context<Self>) -> Self {
        Question { all, device: HashSet::new(), open: HashSet::new(), focus: cx.focus_handle() }
    }

    fn group(&self, cat: &'static str, cx: &mut Context<Self>) -> Option<Div> {
        let list: Vec<&Conflict> = self.all.iter().filter(|x| x.cat == cat).collect();
        if list.is_empty() {
            return None;
        }
        let names = list.iter().map(|x| label(&x.key)).collect::<Vec<_>>().join(" · ");
        let me = cx.weak_entity();
        let sides = [(false, t("sync.ask.account").into()), (true, t("sync.ask.device").into())];
        let pick = controls::segments(cat, &self.device.contains(cat), &sides, move |device: &bool, _, cx| {
            let _ = me.update(cx, |q, cx| {
                if *device { q.device.insert(cat) } else { q.device.remove(cat) };
                cx.notify();
            });
        });
        let open = self.open.contains(cat);
        let cell = |text: String| one_line(text).flex_1();
        let small = |text: String| cell(text).text_color(c("dim")).text_size(em(0.82));
        let rows = open.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(em(0.3))
                .pt(em(0.4))
                .child(div().flex().gap(em(0.8)).child(div().flex_1()).child(small(t("sync.ask.account"))).child(small(t("sync.ask.device"))))
                .children(list.iter().map(|x| {
                    let value = |v: &Value| cell(said(&x.key, v)).text_color(c("hi"));
                    div().flex().gap(em(0.8)).child(cell(label(&x.key))).child(value(&x.account)).child(value(&x.here))
                }))
        });
        Some(
            div()
                .py(em(0.7))
                .border_t_1()
                .border_color(ca("accent", 0.18))
                .child(controls::row(t(&format!("sync.cat.{cat}")), names, pick))
                .child(
                    div()
                        .id(cat)
                        .flex()
                        .gap(em(0.4))
                        .cursor_pointer()
                        .text_color(c("dim"))
                        .text_size(em(0.86))
                        .hover(|s| s.text_color(c("txt")))
                        .role(Role::Button)
                        .child(if open { "▾" } else { "▸" })
                        .child(t("sync.ask.details"))
                        .on_click(cx.listener(move |q, _, _, cx| {
                            if !q.open.remove(cat) {
                                q.open.insert(cat);
                            }
                            cx.notify();
                        })),
                )
                .children(rows),
        )
    }
}

impl Focusable for Question {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let groups: Vec<Div> = CATS.into_iter().filter_map(|cat| self.group(cat, cx)).collect();
        div().size_full().flex().items_center().justify_center().p(em(2.0)).bg(black().opacity(0.5)).child(
            layer::frame(t("sync.ask.title"), 42.0)
                .track_focus(&self.focus)
                .child(div().pb(em(0.8)).text_color(c("txt3")).child(t("sync.ask.body")))
                .child(div().id("differs").flex_1().min_h_0().overflow_y_scroll().children(groups))
                .child(div().flex().justify_end().pt(em(0.8)).child(controls::button("ok", t("sync.ask.ok"), Look::Main).on_click(cx.listener(|q, _, window, cx| {
                    let account = CATS.into_iter().filter(|cat| !q.device.contains(cat)).map(str::to_owned).collect();
                    super::settle(account, cx);
                    layer::close_sheet(window, cx);
                })))),
        )
    }
}
