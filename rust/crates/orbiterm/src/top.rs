//! The bar at the top: the clock, the day's counters, every AI's limits, what goes by, and the buttons.

use crate::home::layout::{Area, Layout};
use crate::hub::{Hub, HubEvent};
use crate::look;
use crate::pages;
use crate::ui::{self, c, ca, controls, em, fmt, icons, one_line};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_engine::view::{Event, EventC};
use orbiterm_model::streamer;
use serde_json::Value;
use std::time::Duration;

/// Room for the window's own buttons at the left.
const LIGHTS: f32 = 78.0;

pub struct TopBar {
    hub: Entity<Hub>,
    layout: Entity<Layout>,
    panels: bool,
    _subs: Vec<Subscription>,
}

impl TopBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (hub, layout) = (Hub::global(cx), Layout::global(cx));
        let subs = vec![cx.subscribe(&hub, |_, _, _: &HubEvent, cx| cx.notify()), cx.observe(&layout, |_, _, cx| cx.notify())];
        cx.spawn_in(window, async move |this, cx| {
            loop {
                // On the second, so the clock never skips one.
                cx.background_executor().timer(Duration::from_millis(1000 - (now_ms() as u64) % 1000)).await;
                let gone = this.update_in(cx, |_: &mut Self, window, cx| {
                    if window.is_window_active() {
                        cx.notify();
                    }
                });
                if gone.is_err() {
                    break;
                }
            }
        })
        .detach();
        TopBar { hub, layout, panels: false, _subs: subs }
    }

    fn counters(&self, cx: &App) -> Div {
        let state = self.hub.read(cx).state.clone();
        let row = div().flex().flex_initial().min_w_0().gap(px(16.0)).overflow_hidden();
        let Some(s) = state else { return row };
        let k = &s.totals;
        let today = |n: i64| tp("app.kpi.today", &[("n", &n.to_string())]);
        let one = |label: &str, value: String, note: String, hot: bool| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .min_w(px(58.0))
                .line_height(relative(1.15))
                .whitespace_nowrap()
                .child(div().text_color(c("dim")).text_size(em(0.78)).child(t(label)))
                .child(div().text_color(c(if hot { "amber" } else { "hi" })).text_size(em(1.28)).font_weight(FontWeight::BOLD).child(value))
                .child(div().text_color(c("dim")).text_size(em(0.74)).child(note))
        };
        row.child(one("app.kpi.sessions", k.live.to_string(), today(k.sessions_today), false))
            .child(one("app.kpi.agents", k.running_agents.to_string(), today(k.agents_today), false))
            .child(one("app.kpi.tools", format!("{:.1}", k.tools_per_min), t("app.kpi.last5"), false))
            .child(one("app.kpi.tokens", fmt::tokens(k.tok_per_min), t("app.kpi.inclCache"), false))
            .child(one("app.kpi.cost", fmt::usd(k.cost), tp("app.kpi.burn", &[("usd", &fmt::usd(k.cost_per_hour))]), true))
            .child(one("app.kpi.cache", fmt::percent(k.cache_hit, 1), tp("app.kpi.saved", &[("usd", &fmt::usd(k.saved))]), false))
            .child(one("app.kpi.web", k.web.to_string(), t("app.kpi.todaySub"), false))
            .child(one("app.kpi.ok", fmt::percent(k.ok_rate, 1), tp("app.kpi.failed", &[("n", &k.errors.to_string())]), false))
    }

    /// What is left of every AI's limits, all at once: a column for each, its 5 hours over its week.
    fn limits(&self, cx: &App) -> Option<Div> {
        const ROWS: [(&str, &str, &str); 2] = [("fiveHour", "app.limit.5h.short", "app.limit.5h.long"), ("week", "app.limit.week.short", "app.limit.week.long")];
        let state = self.hub.read(cx).state.clone()?;
        if state.limits_by_ai.is_empty() {
            return None;
        }
        let head = |text: String, color: &str| div().h(em(1.05)).text_color(c(color)).text_size(em(0.78)).whitespace_nowrap().child(text);
        let columns = state.limits_by_ai.iter().enumerate().map(|(i, a)| {
            let monthly = a["monthly"] == true;
            let text = |k: &str| a[k].as_str().unwrap_or_default().to_owned();
            let reset = |at: f64, full: bool| {
                if monthly {
                    fmt::date(at).to_lowercase()
                } else if at - now_ms() < 20.0 * 3_600_000.0 {
                    fmt::hour(at)
                } else if full {
                    format!("{} {}", fmt::weekday(at).to_lowercase(), fmt::hour(at))
                } else {
                    fmt::weekday(at).to_lowercase()
                }
            };
            let group = text("group");
            let mut tip = vec![if group.is_empty() { text("tool") } else { format!("{} · {group}", text("tool")) }];
            let mut cells = Vec::new();
            for (key, _, long) in ROWS {
                let long = a["labels"][key].as_str().map_or_else(|| t(long), str::to_owned);
                let left = left(&a[key]);
                let at = a[key]["resetsAt"].as_f64().filter(|at| *at > 0.0);
                let none = a["windows"].as_array().is_some_and(|w| !w.iter().any(|k| k == key));
                tip.push(if none {
                    tp("app.limit.none", &[("long", &long)])
                } else if a[key].is_null() {
                    tp("app.limit.nodata", &[("long", &long)])
                } else if let Some(left) = left {
                    tp("app.limit.left", &[("long", &long), ("pct", &format!("{left:.0}")), ("when", &at.map(|at| reset(at, true)).unwrap_or_default())])
                } else {
                    tp("app.limit.waiting", &[("long", &long), ("tool", &text("tool"))])
                });
                let color = c(match left {
                    None => "dim",
                    Some(l) if l >= 50.0 => "green",
                    Some(l) if l >= 20.0 => "amber",
                    _ => "red",
                });
                cells.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .h(em(1.15))
                        .text_size(em(0.94))
                        .text_color(color)
                        .whitespace_nowrap()
                        .child(div().flex_none().w(px(24.0)).h(px(4.0)).when_some(left, |d, l| d.bg(ca("dim2", 0.9)).child(div().h_full().w(relative(l as f32 / 100.0)).bg(color))))
                        .child(div().flex_none().w(em(2.5)).text_right().font_weight(FontWeight::BOLD).child(left.map_or_else(|| "—".into(), |l| fmt::percent(l / 100.0, 0))))
                        .when_some(at.filter(|_| left.is_some_and(|l| l < 50.0)), |d, at| d.child(div().text_size(em(0.84)).opacity(0.85).child(format!("↻{}", reset(at, false))))),
                );
            }
            if let Some(at) = a["at"].as_f64().filter(|at| *at > 0.0) {
                tip.push(tp("app.limit.asOf", &[("time", &fmt::hour(at))]));
            }
            let mark = a["accounts"].as_array().and_then(|l| l.first()).and_then(|a| a["initial"].as_str()).map(|i| format!(" {i}")).unwrap_or_default();
            let name = format!("{}{mark}{}", text("name"), if monthly { t("app.limit.monthly") } else { String::new() });
            div().id(("limit", i)).flex().flex_col().flex_none().gap(px(1.0)).tooltip(ui::tip(tip.join("\n"))).child(head(name, "txt2")).children(cells)
        });
        Some(
            div()
                .flex()
                .flex_none()
                .gap(px(10.0))
                .child(div().flex().flex_col().gap(px(1.0)).child(head(String::new(), "dim")).children(ROWS.map(|(_, short, _)| head(t(short), "dim").h(em(1.15)).flex().items_center())))
                .children(columns),
        )
    }

    /// The last prompts, searches, edits and subagents, the newest first.
    fn goes_by(&self, cx: &App) -> Div {
        let hub = self.hub.read(cx);
        let mut texts: Vec<String> = hub.log.iter().rev().filter_map(|e| going(hub, e)).take(6).collect();
        if texts.is_empty() {
            texts.push(t("app.marquee.wait"));
        }
        one_line(texts.join("   ·   ")).flex_1().text_color(c("dim"))
    }

    fn panels_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.layout.read(cx);
        let name = |id: &str| t(&format!("app.panel.{}", id.trim_start_matches("p-")));
        let part = |head: &str, area: Area| {
            let rows: Vec<_> = l.all(area).iter().map(|id| (*id, !l.hidden(id))).collect();
            div().child(div().px(px(12.0)).pt(px(6.0)).pb(px(3.0)).text_color(c("dim")).text_size(em(0.82)).child(t(head))).children(rows.into_iter().map(|(id, on)| {
                let layout = self.layout.clone();
                let toggle = self.layout.clone();
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .px(px(12.0))
                    .py(px(4.0))
                    .cursor_pointer()
                    .text_color(c(if on { "txt" } else { "txt3" }))
                    .hover(|s| s.bg(ca("accent", 0.08)).text_color(c("hi")))
                    .child(controls::switch("on", on, name(id), move |on, _, cx| {
                        cx.stop_propagation();
                        layout.update(cx, |l, cx| l.hide(id, !on, cx));
                    }))
                    .child(name(id))
                    .on_click(move |_, _, cx| toggle.update(cx, |l, cx| l.hide(id, on, cx)))
            }))
        };
        let layout = self.layout.clone();
        deferred(
            div()
                .id("panels-menu")
                .absolute()
                .top(em(2.6))
                .right_0()
                .w(px(240.0))
                .py(px(6.0))
                .occlude()
                .border_1()
                .border_color(ui::line())
                .bg(c("panel"))
                .shadow_lg()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.panels = false;
                    cx.notify();
                }))
                .child(part("layout.menu.right", Area::Right))
                .child(part("layout.menu.bottom", Area::Bottom))
                .child(
                    div().mx(px(12.0)).mt(px(8.0)).pt(px(8.0)).border_t_1().border_color(ui::hair()).child(
                        controls::button("reset", t("layout.menu.reset"), controls::Look::Plain).w_full().on_click(move |_, _, cx| layout.update(cx, |l, cx| l.reset(cx))),
                    ),
                )
                .child(div().px(px(12.0)).pt(px(6.0)).text_color(c("dim2")).text_size(em(0.82)).child(t("layout.menu.tip"))),
        )
        .with_priority(2)
    }
}

/// What is left of a limit, in %. A passed reset voids the number: nothing until the AI reports again.
fn left(w: &Value) -> Option<f64> {
    let pct = w["pct"].as_f64()?;
    let passed = w["resetsAt"].as_f64().is_some_and(|at| at > 0.0 && at <= now_ms());
    (!passed).then(|| 100.0 - pct.clamp(0.0, 100.0))
}

fn going(hub: &Hub, e: &Event) -> Option<String> {
    let real = e.l.clone().unwrap_or_default();
    let cat = match &e.c {
        Some(EventC::Cat(c)) => c.as_str(),
        _ => "",
    };
    let label = |kind: &str| if streamer::on() { streamer::call(kind, &real) } else { real.clone() };
    let who = hub.session_name(&e.s);
    let who = if streamer::on() { streamer::project(&who) } else { who };
    match (e.k.as_str(), cat, e.n.as_deref().unwrap_or("")) {
        ("prompt", ..) if e.cmd != Some(true) => Some(format!("{who} › {}", fmt::clip(&label("prompt"), 90))),
        ("tool", "web", n) => Some(format!("{who} {} {}", if n == "WebSearch" { "⌕" } else { "↓" }, label("web"))),
        ("tool", "edit", _) => Some(format!("{who} ✎ {}", label("edit"))),
        ("tool", _, "Agent" | "Task") => Some(format!("{who} ◆ {}", label("agent"))),
        _ => None,
    }
}

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let left = if cfg!(target_os = "macos") && !window.is_fullscreen() { px(LIGHTS) } else { px(10.0) };
        let button = |id: &'static str, svg: &'static str, tip: String| {
            ui::icon_button(id, svg, tip).border_1().border_color(ui::line()).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        div()
            .id("top")
            .size_full()
            .flex()
            .items_center()
            .gap(px(16.0))
            .pl(left)
            .pr(px(10.0))
            .border_b_1()
            .border_color(ui::line())
            .bg(c("panel"))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count == 2 { window.titlebar_double_click() } else { window.start_window_move() }
            })
            .child(div().flex_none().font_weight(FontWeight::BOLD).text_size(em(1.15)).text_color(c("hi")).child("ORBITERM"))
            .child(div().flex_none().text_color(c("accent-soft")).text_size(em(1.15)).child(fmt::time(now_ms())))
            .child(self.counters(cx))
            .children(self.limits(cx))
            .child(self.goes_by(cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.0))
                    .child(
                        ui::icon_main("new", icons::PLUS, t("app.newTerminal")).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(|_, window, cx| {
                            if let Some(w) = pages::workspace(cx) {
                                w.update(cx, |w, cx| w.new_tab(false, window, cx));
                            }
                        }),
                    )
                    .child(
                        div().relative().child(button("panels", icons::DASHBOARD, t("layout.menu.title")).on_click(cx.listener(|this, _, _, cx| {
                            this.panels = !this.panels;
                            cx.notify();
                        })))
                        .when(self.panels, |d| d.child(self.panels_menu(cx))),
                    ),
            )
    }
}

/// How tall the bar is: three lines of small text.
pub fn height() -> Pixels {
    px((ui::TEXT * look::ui_scale() * 4.1).round())
}
