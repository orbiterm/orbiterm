//! The Claude accounts popover: each account with what it has left, to put under the top bar's limits.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_ui::controls::meter;
use orbiterm_ui::{c, ca, em, fmt, hair, one_line};
use serde_json::Value;

/// "r, g, b" as a colour.
pub fn hue_color(hue: &str) -> Hsla {
    let n: Vec<f32> = hue.split(',').filter_map(|p| p.trim().parse::<f32>().ok()).collect();
    if n.len() == 3 { rgb(((n[0] as u32) << 16) | ((n[1] as u32) << 8) | n[2] as u32).into() } else { c("accent") }
}

/// What is left of a window, in percent.
fn left(window: &Value) -> Option<f64> {
    window["pct"].as_f64().map(|p| (100.0 - p).clamp(0.0, 100.0))
}

fn level(left: f64) -> Hsla {
    if left >= 50.0 { c("green") } else if left >= 20.0 { c("amber") } else { c("red") }
}

/// "5h 80% · week 60%": what an account has left, or nothing when none is seen.
pub fn limits_text(limits: &Value) -> String {
    let part = |key: &str, name: &str| left(&limits[key]).map(|l| format!("{} {:.0}%", t(name), l));
    [part("fiveHour", "accounts.lim.5h"), part("week", "accounts.lim.week")].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
}

pub struct AccountsPopover {
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for AccountsPopover {}

impl AccountsPopover {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        AccountsPopover { focus: cx.focus_handle() }
    }
}

impl Focusable for AccountsPopover {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AccountsPopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let data = ClaudeAccounts::web_json();
        let accounts = data["accounts"].as_array().cloned().unwrap_or_default();
        let multiple = data["multiple"].as_bool().unwrap_or(false);
        let seen = accounts.iter().filter_map(|a| a["limits"]["at"].as_f64()).fold(0.0, f64::max);
        let now = now_ms();
        let mut orgs: Vec<String> = Vec::new();
        let blocks = accounts.iter().enumerate().map(|(i, a)| {
            let org = a["orgId"].as_str().unwrap_or_default().to_owned();
            let shared = !org.is_empty() && orgs.contains(&org);
            if !org.is_empty() {
                orgs.push(org);
            }
            let sub = {
                let plan = a["plan"].as_str().filter(|p| !p.is_empty()).map(|p| tp("accounts.plan", &[("plan", p)]));
                [a["email"].as_str().filter(|e| !e.is_empty()).map(str::to_owned), plan, a["orgName"].as_str().filter(|o| !o.is_empty()).map(str::to_owned)].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
            };
            let limits = &a["limits"];
            let windows: Vec<AnyElement> = [("fiveHour", "accounts.w.5h"), ("week", "accounts.w.week")]
                .into_iter()
                .filter_map(|(key, name)| {
                    let w = &limits[key];
                    let l = left(w)?;
                    let reset = w["resetsAt"].as_f64().filter(|r| *r > now).map(|r| fmt::duration(r - now));
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(0.7))
                            .child(div().w(em(4.5)).flex_none().text_color(c("txt2")).child(t(name)))
                            .child(div().flex_1().child(meter(l as f32 / 100.0, level(l))))
                            .child(div().w(em(3.0)).flex_none().text_color(level(l)).font_weight(FontWeight::BOLD).flex().justify_end().child(format!("{l:.0}%")))
                            .when_some(reset, |d, when| {
                                d.child(div().flex_none().text_color(c("dim")).text_size(em(0.85)).child(tp(if l <= 0.0 { "accounts.fillsAgain" } else { "accounts.resets" }, &[("when", &when)])))
                            })
                            .into_any_element(),
                    )
                })
                .collect();
            div()
                .flex()
                .flex_col()
                .gap(em(0.5))
                .py(em(0.8))
                .when(i > 0, |d| d.border_t_1().border_color(hair()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(0.7))
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(em(1.9))
                                .rounded_full()
                                .bg(hue_color(a["hue"].as_str().unwrap_or("")))
                                .text_color(rgb(0x1a0d05))
                                .font_weight(FontWeight::BOLD)
                                .child(a["initial"].as_str().unwrap_or("?").to_owned()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(0.5))
                                        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(a["label"].as_str().unwrap_or_default().to_owned()))
                                        .when(multiple && a["forNew"].as_bool().unwrap_or(false), |d| d.child(orbiterm_ui::controls::pill(t("accounts.default"), c("accent-soft")))),
                                )
                                .when(!sub.is_empty(), |d| d.child(one_line(sub).text_color(c("txt3")).text_size(em(0.88)))),
                        ),
                )
                .children(windows.is_empty().then(|| div().text_color(c("dim")).text_size(em(0.9)).child(t("accounts.noLimits")).into_any_element()))
                .children(windows)
                .when(shared, |d| d.child(div().text_color(c("dim")).text_size(em(0.85)).child(t("accounts.sharedLimit"))))
        });
        let action = |id: &'static str, text: String, sub: Option<String>| {
            div()
                .id(id)
                .flex()
                .flex_col()
                .px(em(0.5))
                .py(em(0.45))
                .rounded(em(0.3))
                .cursor_pointer()
                .text_color(c("accent-soft"))
                .hover(|s| s.bg(ca("accent", 0.14)).text_color(c("hi")))
                .aria_label(text.clone())
                .child(text)
                .when_some(sub, |d, s| d.child(div().text_color(c("dim")).text_size(em(0.85)).child(s)))
        };
        let more = accounts.len() > 1;
        div()
            .id("accounts-popover")
            .track_focus(&self.focus)
            .w(em(25.0))
            .max_h(em(40.0))
            .overflow_y_scroll()
            .p(em(1.0))
            .rounded(em(1.0))
            .border_1()
            .border_color(ca("accent", 0.45))
            .bg(c("panel").opacity(0.96))
            .shadow_lg()
            .text_color(c("txt"))
            .aria_label(t("accounts.limits.aria"))
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.emit(DismissEvent);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .pb(em(0.4))
                    .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(t("accounts.limits.title")))
                    .when(seen > 0.0, |d| d.child(div().text_color(c("dim")).text_size(em(0.85)).child(tp("accounts.asOf", &[("time", &fmt::time(seen))])))),
            )
            .children(blocks)
            .child(
                div()
                    .mt(em(0.4))
                    .pt(em(0.5))
                    .border_t_1()
                    .border_color(hair())
                    .flex()
                    .flex_col()
                    .child(
                        action(
                            "pop-add",
                            t(if more { "accounts.add.another" } else { "accounts.add.more" }),
                            more.then(|| t("accounts.add.another.sub")),
                        )
                        .on_click(cx.listener(|_, _, window, cx| {
                            cx.emit(DismissEvent);
                            crate::open_settings(Some("claude"), window, cx);
                        })),
                    )
                    .child(action("pop-manage", t("accounts.manage"), None).on_click(cx.listener(|_, _, window, cx| {
                        cx.emit(DismissEvent);
                        crate::open_settings(Some("claude"), window, cx);
                    }))),
            )
    }
}
