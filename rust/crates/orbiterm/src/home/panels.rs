//! What is in each of the dashboard's panels.

mod feed;
mod spend;

use spend::*;
use super::layout::Area;
use super::{Home, shown, who};
use crate::ui::{self, c, ca, chart, em, fmt, mono, one_line};
use crate::ui::scope::cpx;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_engine::view::{Event, ModelView, StateView};
use orbiterm_model::streamer;
use orbiterm_ui::modes::made_up_event;
use orbiterm_ui::shape;
use serde_json::Value;
use std::sync::Arc;

pub const RANGES: [&str; 5] = ["today", "7d", "30d", "12w", "12m"];
pub const CATS: [&str; 9] = ["web", "browser", "read", "search", "edit", "bash", "agent", "mcp", "plan"];
/// The names an AI's session has when it has no other: they are no secret.
const TOOLS: [&str; 9] = ["Claude", "Claude Code", "Codex", "Antigravity", "Gemini", "OpenCode", "Aider", "Cursor", "Copilot"];

/// A session's name as the screen shows it: the streamer's made-up project name, except an AI's own.
pub fn session_shown(name: &str) -> String {
    if streamer::on() && !TOOLS.contains(&name) { streamer::project(name) } else { name.to_owned() }
}
/// The AIs in spend.ledger, in this order.
const AI_ORDER: [&str; 4] = ["Claude Code", "Codex", "Antigravity", "Cursor"];

/// Each kind of call's colour.
pub fn cat_color(cat: &str) -> Hsla {
    c(match cat {
        "web" => "sky",
        "browser" => "blue",
        "read" => "green",
        "search" => "lime",
        "edit" => "amber",
        "bash" => "orange",
        "agent" => "violet",
        "mcp" => "magenta",
        _ => "lavender",
    })
}

pub fn cat_label(cat: &str) -> String {
    if CATS.contains(&cat) { t(&format!("app.cat.{cat}")) } else { cat.to_owned() }
}

/// A panel's empty frame, with the theme's marks at its corners.
pub fn box_() -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .min_w_0()
        .min_h_0()
        .border_1()
        .border_color(shape::frame())
        .bg(c("panel"))
        .children(shape::corner_marks())
}

/// A panel's name; `n` is its number, for a theme that numbers them.
pub fn tag(text: impl Into<SharedString>, n: Option<usize>) -> Div {
    shape::tag(text, n).h(cpx(19.0))
}

fn meta(text: String) -> AnyElement {
    one_line(text).text_color(shape::meta_color().unwrap_or_else(|| c("dim"))).text_size(em(0.9)).into_any_element()
}

fn list(id: &'static str) -> Stateful<Div> {
    div().id(id).size_full().overflow_y_scroll().px(cpx(8.0)).py(cpx(5.0))
}

fn nothing(text: String) -> AnyElement {
    div().px(cpx(10.0)).py(cpx(12.0)).text_color(c("dim2")).child(text).into_any_element()
}

fn since(at: f64) -> String {
    tp("app.since", &[("time", &fmt::hour(at))])
}

/// The minute buckets (the last one this minute's) up to the clearing go blank.
fn since_spark(spark: Vec<f64>, at: Option<f64>) -> Vec<f64> {
    let Some(at) = at else { return spark };
    let (now, cut, n) = ((now_ms() / 60_000.0).floor(), (at / 60_000.0).floor(), spark.len());
    spark.into_iter().enumerate().map(|(i, v)| if now - (n - 1 - i) as f64 <= cut { 0.0 } else { v }).collect()
}

fn dot(color: Hsla) -> Div {
    div().flex_none().size(cpx(6.0)).bg(color)
}

fn underline(d: Div) -> Div {
    d.border_b_1().border_dashed().border_color(ui::hair())
}

/// What an AI waits for, with the engine's own words in the app's language.
pub fn waiting_text(what: &str) -> String {
    for kind in ["approval", "question"] {
        if let Some(rest) = what.strip_prefix(kind).and_then(|r| r.strip_prefix(": ")) {
            return tp(&format!("notify.waiting.prefix.{kind}"), &[("what", rest)]);
        }
    }
    what.to_owned()
}

impl Home {
    fn state(&self, cx: &App) -> Option<Arc<StateView>> {
        self.hub.read(cx).state.clone()
    }

    pub(super) fn panel(&mut self, id: &'static str, area: Area, cx: &mut Context<Self>) -> AnyElement {
        let name = t(match id {
            "p-research" => "app.panel.research",
            "p-files" => "app.panel.files",
            "p-mix" => "app.panel.mix",
            "p-log" => "app.panel.log",
            "p-workers" => "app.panel.workers",
            "p-spend" => "app.panel.spend",
            _ => "app.panel.call",
        });
        let Some(state) = self.state(cx) else { return self.frame(id, area, name, None, div(), div(), cx) };
        let (meta, body) = match id {
            "p-research" => self.research(&state, cx),
            "p-files" => self.files(&state, cx),
            "p-mix" => self.mix(&state, cx),
            "p-log" => self.log(cx),
            "p-workers" => self.workers(&state, cx),
            "p-spend" => self.spend(&state, cx),
            _ => self.call(&state),
        };
        let alert = match id {
            "p-files" => state.files.iter().any(|f| f.collision).then_some("red"),
            "p-call" => state.sessions.iter().any(|s| s.status == "waiting").then_some("warn"),
            _ => None,
        };
        self.frame(id, area, name, alert, meta, body, cx)
    }

    fn open_row(&self, id: String) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        move |_, window, cx| crate::pages::open_chat(&id, window, cx)
    }

    fn research(&self, s: &StateView, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let cleared = self.cleared("p-research", cx);
        let head = match &cleared {
            Some(c) => tp("app.research.webCalls", &[("n", &(s.totals.web - c.web).max(0).to_string()), ("since", &since(c.at))]),
            None => tp("app.research.webCallsToday", &[("n", &s.totals.web.to_string())]),
        };
        let items: Vec<_> = s.research.iter().filter(|r| cleared.as_ref().is_none_or(|c| r.t >= c.at)).collect();
        if items.is_empty() {
            let text = cleared.map_or_else(|| t("app.research.empty"), |c| tp("app.research.cleared", &[("since", &since(c.at))]));
            return (meta(head), nothing(text));
        }
        let hub = self.hub.read(cx);
        let rows = items.into_iter().enumerate().map(|(i, r)| {
            let search = r.kind == "search";
            let text = shown(if search { "search" } else { "url" }, &r.l);
            let mut bits = Vec::new();
            if !r.hosts.is_empty() {
                bits.push(format!("→ {}", r.hosts.iter().map(|h| shown("host", h)).collect::<Vec<_>>().join(", ")));
            }
            if !r.m.is_empty() {
                bits.push(made_meta(&r.m));
            }
            if let Some(d) = r.d {
                bits.push(fmt::duration(d));
            }
            bits.push(fmt::ago(r.t));
            // A call whose result never shows up (an interrupted turn) must not look busy for ever.
            let pending = r.ok.is_none() && now_ms() - r.t < 120_000.0;
            let bad = r.ok == Some(false) || (r.m.len() >= 3 && r.m.starts_with(['4', '5']) && r.m.as_bytes()[1..3].iter().all(u8::is_ascii_digit));
            underline(div())
                .id(("research", i))
                .flex()
                .gap(cpx(7.0))
                .py(cpx(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(ca("accent", 0.07)))
                .on_click(self.open_row(r.s.clone()))
                .child(
                    div()
                        .flex_none()
                        .self_start()
                        .mt(cpx(1.0))
                        .px(cpx(4.0))
                        .text_size(em(0.8))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c("ink"))
                        .bg(c(if search { "sky" } else { "blue" }))
                        .child(t(if search { "app.research.search" } else { "app.research.fetch" })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child({
                            let (text, ink) = (if search { format!("“{text}”") } else { text }, c(if bad { "red" } else { "hi" }));
                            if pending {
                                // `.rf.pending .q::after`: a sky ring that blinks, 0.8 s in two steps.
                                ui::motion::looping(std::time::Duration::from_millis(800), move |k| {
                                    let ring = c("sky").opacity(if k < 0.5 { 1.0 } else { 0.25 });
                                    ui::runs(vec![(text, ink), ("◌".into(), ring)]).into_any_element()
                                })
                                .into_any_element()
                            } else {
                                one_line(text).text_color(ink).into_any_element()
                            }
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(cpx(5.0))
                                .text_size(em(0.88))
                                .text_color(c("dim"))
                                .child(dot(hub.hue(&r.s)))
                                .child(who(hub, &r.s, r.a.is_some()).flex_none().max_w(relative(0.4)).text_color(c("dim")))
                                .child(one_line(format!("· {}", bits.join(" · ")))),
                        ),
                )
        });
        (meta(head), list("research").children(rows).into_any_element())
    }

    fn files(&self, s: &StateView, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let cleared = self.cleared("p-files", cx);
        let mut items: Vec<(&orbiterm_engine::view::FileView, i64, i64)> = s.files.iter().map(|f| (f, f.r, f.w)).collect();
        if let Some(c) = &cleared {
            items = items
                .into_iter()
                .filter(|(f, ..)| f.last >= c.at)
                .map(|(f, r, w)| {
                    let (r0, w0) = c.files.get(&f.p).copied().unwrap_or_default();
                    (f, (r - r0).max(0), (w - w0).max(0))
                })
                .filter(|(_, r, w)| r + w > 0)
                .collect();
            items.sort_by_key(|(_, r, w)| -(r + w));
        }
        let clash = items.iter().filter(|(f, ..)| f.collision).count();
        let n = items.len().to_string();
        let head = if clash > 0 {
            one_line(tp("app.files.clash", &[("count", &clash.to_string())])).text_color(c("red")).font_weight(FontWeight::BOLD).text_size(em(0.9)).into_any_element()
        } else {
            meta(match &cleared {
                Some(c) => tp("app.files.touched", &[("n", &n), ("since", &since(c.at))]),
                None => tp("app.files.mostToday", &[("n", &n)]),
            })
        };
        if items.is_empty() {
            return (head, nothing(cleared.map_or_else(|| t("app.files.empty"), |c| tp("app.files.cleared", &[("since", &since(c.at))]))));
        }
        let max = items.iter().map(|(_, r, w)| r + w).max().unwrap_or(1).max(1) as f32;
        let hub = self.hub.read(cx);
        let rows = items.into_iter().enumerate().map(|(i, (f, r, w))| {
            let mut editors: Vec<&str> = f.editors.iter().map(|e| e.s.as_str()).collect();
            editors.sort_unstable();
            editors.dedup();
            let (name, full) = if streamer::on() { (shown("file", &f.p), format!("~/code/{}", shown("file", &f.p))) } else { (f.short.clone(), f.p.clone()) };
            div()
                .id(("file", i))
                .flex()
                .items_center()
                .gap(cpx(6.0))
                .py(cpx(2.0))
                .when(f.collision, |d| d.px(cpx(4.0)).bg(ca("red", 0.14)))
                .tooltip(ui::tip(full))
                .child(one_line(if f.collision { format!("⚠ {name}") } else { name }).flex_1())
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .w(relative(0.34))
                        .h(cpx(6.0))
                        .bg(white().opacity(0.05))
                        .child(div().h_full().w(relative(r as f32 / max)).bg(c("green")))
                        .child(div().h_full().w(relative(w as f32 / max)).bg(c("amber"))),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(cpx(2.0))
                        .text_size(em(0.82))
                        .text_color(c("dim"))
                        .child(format!("r{r} w{w}"))
                        .children(editors.into_iter().map(|e| div().size(cpx(5.0)).bg(hub.hue(e)))),
                )
        });
        (head, list("files").children(rows).into_any_element())
    }

    fn mix(&self, s: &StateView, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let cleared = self.cleared("p-mix", cx);
        let count = |cat: &str| (s.by_cat.get(cat).copied().unwrap_or(0) - cleared.as_ref().and_then(|c| c.cats.get(cat).copied()).unwrap_or(0)).max(0);
        let total: i64 = CATS.iter().map(|c| count(c)).sum();
        let head = match &cleared {
            Some(c) => tp("app.mix.cleared", &[("n", &(s.totals.tools - c.tools).max(0).to_string()), ("since", &since(c.at))]),
            None => tp("app.mix.today", &[("n", &s.totals.tools.to_string())]),
        };
        let spark = since_spark(s.tool_spark.iter().map(|v| *v as f64).collect(), cleared.as_ref().map(|c| c.at));
        let body = div()
            .px(cpx(8.0))
            .py(cpx(5.0))
            .child(
                div().flex().h(cpx(9.0)).overflow_hidden().bg(white().opacity(0.05)).children(CATS.map(|cat| {
                    div().h_full().w(relative(if total > 0 { count(cat) as f32 / total as f32 } else { 0.0 })).bg(cat_color(cat))
                })),
            )
            .child(
                div().grid().grid_cols(3).gap_x(cpx(8.0)).gap_y(cpx(2.0)).mt(cpx(6.0)).text_size(em(0.88)).children(CATS.map(|cat| {
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(c("dim"))
                        .child(div().flex_none().size(cpx(7.0)).mr(cpx(4.0)).bg(cat_color(cat)))
                        .child(div().flex_none().child(cat_label(cat)))
                        .child(div().flex_none().ml(em(0.5)).text_color(c("txt")).font_weight(FontWeight::BOLD).child(count(cat).to_string()))
                })),
            )
            .child(div().mt(cpx(6.0)).h(cpx(34.0)).child(chart::area(spark, c("accent"))));
        (meta(head), body.into_any_element())
    }

    fn call(&self, s: &StateView) -> (AnyElement, AnyElement) {
        let mut need: Vec<_> = s.sessions.iter().filter(|s| s.status == "waiting" || s.status == "idle").collect();
        need.sort_by(|a, b| (a.status != "waiting").cmp(&(b.status != "waiting")).then(a.status_since.total_cmp(&b.status_since)));
        let blocked = need.iter().filter(|s| s.status == "waiting").count();
        let head = if blocked > 0 {
            one_line(tp("app.call.blocked", &[("n", &blocked.to_string())])).text_color(c("warn")).text_size(em(0.9)).into_any_element()
        } else if need.is_empty() {
            meta(t("app.call.none"))
        } else {
            meta(tp("app.call.waiting", &[("n", &need.len().to_string())]))
        };
        if need.is_empty() {
            let live = s.totals.live > 0;
            let why = if live { Some("app.call.quiet.hint".to_owned()) } else { s.totals.live_hint.map(|w| format!("app.call.quiet.why.{w}")) };
            let body = div()
                .px(cpx(10.0))
                .py(cpx(12.0))
                .text_color(c("green"))
                .child(t(if live { "app.call.quiet.live" } else { "app.call.quiet.none" }))
                .when_some(why, |d, why| d.child(div().mt(cpx(3.0)).text_color(c("dim2")).text_size(em(0.86)).child(t(&why))));
            return (head, body.into_any_element());
        }
        let rows = need.into_iter().enumerate().map(|(i, s)| {
            let waits = s.status == "waiting";
            let why = if waits {
                let what = s.waiting_for.as_deref().filter(|w| !w.is_empty()).map(|w| waiting_text(&shown("wait", w)));
                tp("app.call.jump", &[("what", &what.unwrap_or_else(|| t("app.call.waitingDefault")))])
            } else {
                shown("title", if s.title.is_empty() { &s.last_prompt } else { &s.title })
            };
            let name = session_shown(&s.name);
            underline(div())
                .id(("call", i))
                .px(cpx(4.0))
                .py(cpx(5.0))
                .cursor_pointer()
                .hover(|s| s.bg(ca("accent", 0.07)))
                .on_click(self.open_row(s.id.clone()))
                .flex()
                .items_center()
                .gap(cpx(8.0))
                .child(
                    div()
                        .flex_none()
                        .self_start()
                        .mt(cpx(1.5))
                        .px(cpx(5.0))
                        .text_size(em(0.82))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c("ink"))
                        .bg(c(if waits { "warn" } else { "cyan" }))
                        .child(t(if waits { "app.status.waiting" } else { "app.status.idle" })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(cpx(8.0))
                                .child(one_line(name).flex_1().text_color(c("hi")).font_weight(FontWeight::BOLD))
                                .child(div().flex_none().text_color(c("accent-soft")).text_size(em(1.05)).child(fmt::clock(crate::hub::Hub::since(s)))),
                        )
                        .child(one_line(why).text_color(c("dim")).text_size(em(0.88))),
                )
        });
        (head, list("call").children(rows).into_any_element())
    }
}
