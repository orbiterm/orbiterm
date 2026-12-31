//! The one question of the settings that follow the account: this computer and the account differ the first time.

use super::{ESC, KEYS, MAC, RING};
use crate::ui::askbox::{self, Tone};
use crate::ui::scope::cpx;
use crate::ui::hand::{self, Looks};
use crate::ui::{c, ca, fmt, hair, layer, one_line, shape};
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
    /// The text's size, in CSS pixels.
    size: f32,
    focus: FocusHandle,
}

impl Question {
    pub(super) fn new(all: Vec<Conflict>, cx: &mut Context<Self>) -> Self {
        Question { all, device: HashSet::new(), open: HashSet::new(), size: 0.0, focus: cx.focus_handle() }
    }

    fn group(&self, cat: &'static str, cx: &mut Context<Self>) -> Option<Div> {
        let list: Vec<&Conflict> = self.all.iter().filter(|x| x.cat == cat).collect();
        if list.is_empty() {
            return None;
        }
        let size = self.size;
        let names = list.iter().map(|x| label(&x.key)).collect::<Vec<_>>().join(" · ");
        let open = self.open.contains(cat);
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(cpx(12.0))
            .min_h(cpx(28.0))
            .when(!hand::own(), |d| d.border_b_1().border_color(ca("accent", 0.1)))
            .child(div().min_w_0().text_color(c(hand::either("dim", "hi"))).child(t(&format!("sync.cat.{cat}"))).child(div().text_color(c(hand::either("dim2", "txt3"))).text_size(cpx(size * 0.86)).child(names)))
            .child(self.sides(cat, cx));
        let summary = div()
            .id(cat)
            .flex()
            .gap(cpx(size * 0.4))
            .role(Role::Button)
            .aria_label(t("sync.ask.details"))
            .aria_expanded(open)
            .tab_index(0)
            .map(|d| {
                if hand::own() {
                    return d.min_h(cpx(24.0)).items_center().cursor(shape::pointer()).text_color(c("sky")).hover(|s| s.text_color(hand::on())).child(hand::fold_sign(open).text_color(c("amber")));
                }
                d.child(if open { "\u{25bc}\u{fe0e}" } else { "\u{25b6}\u{fe0e}" })
            })
            .child(t("sync.ask.details"))
            .on_click(cx.listener(move |q, _, _, cx| {
                if !q.open.remove(cat) {
                    q.open.insert(cat);
                }
                cx.notify();
            }));
        let last = CATS.iter().rev().find(|x| self.all.iter().any(|a| a.cat == **x)) == Some(&cat);
        let whole = div().when(hand::own(), |d| d.relative().pt(cpx(6.0)).pb(cpx(4.0)).children((!last).then(|| hand::dashes().absolute().left_0().bottom_0())));
        Some(whole.child(row).child(summary).children(open.then(|| differs(&list, size))))
    }

    /// The account's or this computer's (`.ui-seg`).
    fn sides(&self, cat: &'static str, cx: &mut Context<Self>) -> Div {
        let now = self.device.contains(cat);
        div().flex().flex_none().rounded(cpx(6.0)).border_1().border_color(if hand::own() { hair() } else { ca("accent", 0.45) }).children([(false, "sync.ask.account"), (true, "sync.ask.device")].map(|(device, key)| {
            let (on, text) = (now == device, t(key));
            div()
                .id((cat, usize::from(device)))
                .flex()
                .items_center()
                .h(cpx(24.0))
                .px(cpx(10.0))
                .map(|d| if device { d.rounded_r(cpx(5.0)) } else { d.rounded_l(cpx(5.0)) })
                .font_weight(FontWeight::BOLD)
                .cursor(shape::pointer())
                .role(Role::RadioButton)
                .aria_label(text.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .tab_index(0)
                .when(device && hand::own(), |d| d.border_l_1().border_color(hair()))
                .map(|d| match (on, hand::own()) {
                    (true, true) => d.text_color(hand::on()).as_chosen_word(),
                    (false, true) => d.text_color(c("txt3")).hover(|s| s.bg(hand::touch(0.16)).text_color(hand::on())),
                    (true, _) => d.bg(c("accent")).text_color(c("ink")),
                    _ => d.text_color(c("dim")).hover(|s| s.bg(ca("accent", 0.16)).text_color(c("hi"))),
                })
                .child(shape::spaced(&text, 0.06))
                .on_click(cx.listener(move |q, _, _, cx| {
                    if device { q.device.insert(cat) } else { q.device.remove(cat) };
                    cx.notify();
                }))
        }))
    }
}

/// Each setting with the account's value and this computer's (`.acct-diff`).
fn differs(list: &[&Conflict], size: f32) -> Div {
    let line = |text: String| one_line(text).line_height(relative(1.35));
    let head = |text: String| {
        let small = cpx(size * 0.8);
        shape::spaced(&shape::upper(&text), 0.08).text_color(c(hand::either("dim", "amber"))).text_size(small)
    };
    let column = |grows: bool, first: Div, rows: Vec<Div>| div().flex().flex_col().gap(cpx(6.0)).map(|d| if grows { d.flex_1().min_w_0() } else { d.flex_none() }).child(first).children(rows);
    let values = |of: fn(&Conflict) -> &Value| list.iter().map(|x| line(said(&x.key, of(x))).map(|d| if hand::own() { d.text_color(c("sky")) } else { d.text_color(c("hi")).font_weight(FontWeight::BOLD) })).collect();
    div()
        .flex()
        .gap(cpx(14.0))
        .mt(cpx(12.0))
        .mb(cpx(16.0))
        .child(column(false, head("\u{a0}".into()), list.iter().map(|x| line(label(&x.key)).text_color(c("txt2"))).collect()))
        .child(column(true, head(t("sync.ask.account")), values(|x| &x.account)))
        .child(column(true, head(t("sync.ask.device")), values(|x| &x.here)))
}

impl Focusable for Question {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Question {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.size = askbox::size(window);
        let groups: Vec<Div> = CATS.into_iter().filter_map(|cat| self.group(cat, cx)).collect();
        let ok = askbox::button("ok", t("sync.ask.ok"), Tone::Go).on_click(cx.listener(|q, _, window, cx| {
            let account = CATS.into_iter().filter(|cat| !q.device.contains(cat)).map(str::to_owned).collect();
            super::settle(account, cx);
            layer::close_sheet(window, cx);
        }));
        askbox::veiled(
            askbox::over(t("sync.ask.title"), 480.0, window)
                .max_h_full()
                .track_focus(&self.focus)
                .child(askbox::text(t("sync.ask.body")))
                .child(div().id("differs").flex_1().min_h_0().overflow_y_scroll().children(groups))
                .child(askbox::buttons().child(ok)),
        )
    }
}
