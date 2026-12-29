//! What is in each of the dashboard's panels.

use super::layout::Area;
use super::{Home, shown, who};
use crate::ui::{self, c, ca, chart, em, fmt, mono, one_line};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_engine::view::{Event, ModelView, StateView};
use orbiterm_model::streamer;
use orbiterm_ui::shape;
use serde_json::Value;
use std::sync::Arc;

pub const RANGES: [&str; 5] = ["today", "7d", "30d", "12w", "12m"];
pub const CATS: [&str; 9] = ["web", "browser", "read", "search", "edit", "bash", "agent", "mcp", "plan"];
/// The names an AI's session has when it has no other: they are no secret.
pub const TOOLS: [&str; 9] = ["Claude", "Claude Code", "Codex", "Antigravity", "Gemini", "OpenCode", "Aider", "Cursor", "Copilot"];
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
    shape::tag(text, n).h(px(19.0))
}

fn meta(text: String) -> AnyElement {
    one_line(text).text_color(shape::meta_color().unwrap_or_else(|| c("dim"))).text_size(em(0.86)).into_any_element()
}

fn list(id: &'static str) -> Stateful<Div> {
    div().id(id).size_full().overflow_y_scroll().px(px(8.0)).py(px(5.0))
}

fn nothing(text: String) -> AnyElement {
    div().px(px(10.0)).py(px(12.0)).text_color(c("dim2")).child(text).into_any_element()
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
    div().flex_none().size(px(6.0)).bg(color)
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
        let Some(state) = self.state(cx) else { return self.frame(id, area, name, div(), div(), cx) };
        let (meta, body) = match id {
            "p-research" => self.research(&state, cx),
            "p-files" => self.files(&state, cx),
            "p-mix" => self.mix(&state, cx),
            "p-log" => self.log(cx),
            "p-workers" => self.workers(&state, cx),
            "p-spend" => self.spend(&state, cx),
            _ => self.call(&state),
        };
        self.frame(id, area, name, meta, body, cx)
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
                .gap(px(7.0))
                .py(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(ca("accent", 0.07)))
                .on_click(self.open_row(r.s.clone()))
                .child(
                    div()
                        .flex_none()
                        .self_start()
                        .mt(px(1.0))
                        .px(px(4.0))
                        .text_size(em(0.77))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c("ink"))
                        .bg(c(if search { "sky" } else { "blue" }))
                        .child(t(if search { "app.research.search" } else { "app.research.fetch" })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(one_line(format!("{}{}", if search { format!("“{text}”") } else { text }, if pending { " ◌" } else { "" })).text_color(c(if bad { "red" } else { "hi" })))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_size(em(0.84))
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
            one_line(tp("app.files.clash", &[("count", &clash.to_string())])).text_color(c("red")).text_size(em(0.86)).into_any_element()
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
                .gap(px(6.0))
                .py(px(2.0))
                .when(f.collision, |d| d.px(px(4.0)).bg(ca("red", 0.14)))
                .tooltip(ui::tip(full))
                .child(one_line(if f.collision { format!("⚠ {name}") } else { name }).flex_1())
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .w(relative(0.34))
                        .h(px(6.0))
                        .bg(white().opacity(0.05))
                        .child(div().h_full().w(relative(r as f32 / max)).bg(c("green")))
                        .child(div().h_full().w(relative(w as f32 / max)).bg(c("amber"))),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(2.0))
                        .text_size(em(0.82))
                        .text_color(c("dim"))
                        .child(format!("r{r} w{w}"))
                        .children(editors.into_iter().map(|e| div().size(px(5.0)).bg(hub.hue(e)))),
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
            .px(px(8.0))
            .py(px(5.0))
            .child(
                div().flex().h(px(9.0)).overflow_hidden().bg(white().opacity(0.05)).children(CATS.map(|cat| {
                    div().h_full().w(relative(if total > 0 { count(cat) as f32 / total as f32 } else { 0.0 })).bg(cat_color(cat))
                })),
            )
            .child(
                div().flex().flex_wrap().mt(px(6.0)).text_size(em(0.84)).children(CATS.map(|cat| {
                    div()
                        .flex()
                        .items_center()
                        .w(relative(1.0 / 3.0))
                        .gap(px(4.0))
                        .py(px(1.0))
                        .text_color(c("dim"))
                        .child(div().flex_none().size(px(7.0)).bg(cat_color(cat)))
                        .child(one_line(cat_label(cat)))
                        .child(div().flex_none().text_color(c("txt")).font_weight(FontWeight::BOLD).child(count(cat).to_string()))
                })),
            )
            .child(div().mt(px(4.0)).h(px(34.0)).child(chart::area(spark, c("accent"))));
        (meta(head), body.into_any_element())
    }

    fn log(&mut self, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let from = self.cleared("p-log", cx).map_or(0.0, |c| c.at);
        let hub = self.hub.read(cx);
        let lines: Vec<usize> = hub.log.iter().enumerate().filter(|(_, e)| e.t >= from).map(|(i, _)| i).collect();
        let n = lines.len();
        if n > 0 && self.follow {
            self.log.scroll_to_item(n - 1, ScrollStrategy::Bottom);
        }
        let hub = self.hub.clone();
        let rows = uniform_list("log-lines", n, move |range, _, cx| {
            let hub = hub.read(cx);
            range.filter_map(|i| Some(log_line(hub, i, hub.log.get(*lines.get(i)?)?))).collect::<Vec<_>>()
        })
        .track_scroll(&self.log)
        .size_full();
        let this = cx.weak_entity();
        let handle = self.log.clone();
        let body = div()
            .size_full()
            .px(px(8.0))
            .py(px(5.0))
            // Scrolled up, it stays where it is; back at its end, it follows again.
            .on_scroll(move |ev, window, cx| {
                let up = f32::from(ev.delta.pixel_delta(px(20.0)).y) > 0.0;
                let base = handle.0.borrow().base_handle.clone();
                let near = base.offset().y - px(30.0) <= -base.max_offset().y;
                let _ = this.update(cx, |h, _| h.follow = !up && (h.follow || near));
                window.refresh();
            })
            .relative()
            .children(crate::companion::mark("scroll:log"))
            .child(rows);
        let live = if from > 0.0 { tp("app.log.m.liveSince", &[("since", &since(from))]) } else { t("app.log.m.live") };
        (meta(live), body.into_any_element())
    }

    fn workers(&self, s: &StateView, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let from = self.cleared("p-workers", cx).map(|c| c.at);
        let mut all: Vec<_> = s.sessions.iter().flat_map(|s| s.agents.iter().map(move |a| (a, s))).filter(|(a, _)| from.is_none_or(|f| a.last_ts >= f)).collect();
        all.sort_by(|(a, _), (b, _)| b.running.cmp(&a.running).then(b.last_ts.total_cmp(&a.last_ts)));
        let running = all.iter().filter(|(a, _)| a.running).count();
        if all.is_empty() {
            let text = from.map_or_else(|| t("app.workers.empty"), |f| tp("app.workers.cleared", &[("since", &since(f))]));
            return (meta(t("app.workers.default")), nothing(text));
        }
        let range = from.map_or_else(|| t("app.workers.range.15"), since);
        let head = tp("app.workers.meta", &[("running", &running.to_string()), ("count", &all.len().to_string()), ("range", &range)]);
        let rows = all.into_iter().take(12).enumerate().map(|(i, (a, s))| {
            let name = if streamer::on() && !TOOLS.contains(&s.name.as_str()) { streamer::project(&s.name) } else { s.name.clone() };
            let kind: Vec<&str> = [a.kind.as_str(), name.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
            let (mut text, mut colors) = (String::new(), Vec::new());
            if let Some(p) = a.pending.first().or(a.last.as_ref()) {
                let label = if streamer::on() { streamer::call(&p.c, &p.l) } else { p.l.clone() };
                text = format!("▸ {}", p.n);
                colors.push((0..text.len(), HighlightStyle::color(cat_color(&p.c))));
                text += &format!(" {} · ", fmt::clip(&label, 50));
            }
            text += &tp("app.workers.l2", &[("tools", &a.tools.to_string()), ("cost", &fmt::usd(a.cost))]);
            if a.errors > 0 {
                let from = text.len() + 1;
                text += &format!(" · {}", tp("app.workers.err", &[("n", &a.errors.to_string())]));
                colors.push((from..text.len(), HighlightStyle::color(c("red"))));
            }
            let line = StyledText::new(text).with_highlights(colors);
            underline(div())
                .id(("worker", i))
                .py(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(ca("accent", 0.07)))
                .on_click(self.open_row(a.sid.clone()))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(one_line(shown("agent", &a.desc)).font_weight(FontWeight::BOLD).text_color(c(if a.running { "hi" } else { "dim" })))
                        .child(div().flex_none().whitespace_nowrap().text_color(c("violet")).text_size(em(0.86)).child(kind.join(" · ")))
                        .child(div().flex_none().ml_auto().text_color(c("accent-soft")).child(if a.running { fmt::clock(now_ms() - a.first_ts) } else { format!("✓ {}", fmt::ago(a.last_ts)) })),
                )
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(line).text_color(c("dim")).text_size(em(0.88)))
                .child(div().mt(px(3.0)).h(px(3.0)).bg(if a.running { ca("violet", 0.55) } else { ca("green", 0.45) }))
        });
        (meta(head), list("workers").children(rows).into_any_element())
    }

    fn call(&self, s: &StateView) -> (AnyElement, AnyElement) {
        let mut need: Vec<_> = s.sessions.iter().filter(|s| s.status == "waiting" || s.status == "idle").collect();
        need.sort_by(|a, b| (a.status != "waiting").cmp(&(b.status != "waiting")).then(a.status_since.total_cmp(&b.status_since)));
        let blocked = need.iter().filter(|s| s.status == "waiting").count();
        let head = if blocked > 0 {
            one_line(tp("app.call.blocked", &[("n", &blocked.to_string())])).text_color(c("warn")).text_size(em(0.86)).into_any_element()
        } else if need.is_empty() {
            meta(t("app.call.none"))
        } else {
            meta(tp("app.call.waiting", &[("n", &need.len().to_string())]))
        };
        if need.is_empty() {
            let live = s.totals.live > 0;
            let why = if live { Some("app.call.quiet.hint".to_owned()) } else { s.totals.live_hint.map(|w| format!("app.call.quiet.why.{w}")) };
            let body = div()
                .px(px(10.0))
                .py(px(12.0))
                .text_color(c("green"))
                .child(t(if live { "app.call.quiet.live" } else { "app.call.quiet.none" }))
                .when_some(why, |d, why| d.child(div().mt(px(3.0)).text_color(c("dim2")).text_size(em(0.86)).child(t(&why))));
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
            let name = if streamer::on() && !TOOLS.contains(&s.name.as_str()) { streamer::project(&s.name) } else { s.name.clone() };
            underline(div())
                .id(("call", i))
                .px(px(4.0))
                .py(px(5.0))
                .cursor_pointer()
                .hover(|s| s.bg(ca("accent", 0.07)))
                .on_click(self.open_row(s.id.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_none()
                                .px(px(5.0))
                                .text_size(em(0.82))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c("ink"))
                                .bg(c(if waits { "warn" } else { "cyan" }))
                                .child(t(if waits { "app.status.waiting" } else { "app.status.idle" })),
                        )
                        .child(one_line(name).flex_1().text_color(c("hi")).font_weight(FontWeight::BOLD))
                        .child(div().flex_none().text_color(c("accent-soft")).child(fmt::clock(crate::hub::Hub::since(s)))),
                )
                .child(one_line(why).text_color(c("dim")).text_size(em(0.88)))
        });
        (head, list("call").children(rows).into_any_element())
    }

    fn spend(&mut self, s: &StateView, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let tabs = div().flex().flex_none().items_center().gap(px(1.0)).children(RANGES.into_iter().enumerate().map(|(i, r)| {
            let on = self.range == r;
            div()
                .id(("range", i))
                .px(px(5.0))
                .text_size(em(0.86))
                .cursor_pointer()
                .map(|d| if on { d.bg(ca("accent", 0.25)).text_color(c("hi")) } else { d.text_color(shape::meta_color().unwrap_or_else(|| c("dim"))).hover(|s| s.text_color(c("hi"))) })
                .relative()
                .children(crate::companion::mark(format!("spend:{r}")))
                .child(if r == "today" { t("app.spend.tab.today") } else { t(&format!("app.spend.tab.{r}")) })
                .on_click(cx.listener(move |this, _, _, cx| this.pick_range(r, cx)))
        }));
        let body = if self.range == "today" { self.spend_today(s, cx) } else { self.spend_before(s, cx) };
        (tabs.into_any_element(), list("spend").child(body).into_any_element())
    }

    fn spend_today(&self, s: &StateView, cx: &App) -> Div {
        let cleared = self.cleared("p-spend", cx);
        let base = cleared.clone().unwrap_or_default();
        let spark = since_spark(s.cost_spark.clone(), cleared.as_ref().map(|c| c.at));
        let cost = (s.totals.cost - base.cost).max(0.0);
        // The burn is the last 15 minutes', without what came before the clearing.
        let burn = if cleared.is_some() { spark.iter().rev().take(15).sum::<f64>() * 4.0 } else { s.totals.cost_per_hour };
        let mut models: Vec<ModelView> = s.by_model.clone();
        if cleared.is_some() {
            for m in &mut models {
                let (calls, out, cost) = base.models.get(&m.model).copied().unwrap_or_default();
                (m.calls, m.tok.out, m.cost) = ((m.calls - calls).max(0), (m.tok.out - out).max(0), (m.cost - cost).max(0.0));
            }
            models.retain(|m| m.calls > 0);
            models.sort_by(|a, b| b.cost.total_cmp(&a.cost));
        }
        let tok = |now: i64, was: i64| fmt::tokens((now - was).max(0) as f64);
        let when = cleared.as_ref().map_or_else(|| t("app.spend.today"), |c| since(c.at));
        let sub = tp("app.spend.sub.today", &[("when", &when), ("out", &tok(s.totals.tok.out, base.out)), ("cr", &tok(s.totals.tok.cr, base.cr)), ("cw", &tok(s.totals.tok.cw, base.cw))]);

        // A row for each AI, always in the same order.
        let mut ais: Vec<(String, i64, i64, f64, bool)> = Vec::new();
        for m in &models {
            let tool = if !m.tool.is_empty() { m.tool.clone() } else if m.priced { "Claude Code".into() } else { "other".into() };
            match ais.iter_mut().find(|a| a.0 == tool) {
                Some(a) => *a = (tool, a.1 + m.calls, a.2 + m.tok.out, a.3 + m.cost, a.4 || m.priced),
                None => ais.push((tool, m.calls, m.tok.out, m.cost, m.priced)),
            }
        }
        ais.sort_by_key(|a| (AI_ORDER.iter().position(|o| *o == a.0).unwrap_or(AI_ORDER.len()), a.0.clone()));
        let rows = ais.into_iter().map(|(tool, calls, out, cost, priced)| {
            let name = if tool == "Claude Code" { "claude".into() } else { tool.to_lowercase() };
            spend_row(
                div().flex().min_w_0().child(div().flex_none().text_color(c("txt")).font_weight(FontWeight::BOLD).child(name)).child(one_line(format!(" · {}", tp("app.spend.calls", &[("count", &calls.to_string())])))),
                tp("app.spend.out", &[("n", &fmt::tokens(out as f64))]),
                if priced { fmt::usd(cost) } else { t("app.spend.noPrice") },
                priced,
            )
        });
        let total: f64 = models.iter().map(|m| m.cost).sum::<f64>().max(1e-9);
        let line = (!models.is_empty()).then(|| {
            models_line(
                models.iter().take(4).map(|m| {
                    let amount = if m.cost > 0.0 { fmt::usd(m.cost) } else { tp("app.spend.out", &[("n", &fmt::tokens(m.tok.out as f64))]) };
                    (m.model.clone(), amount, (m.cost > 0.0).then(|| fmt::percent(m.cost / total, 0)), model_tip(m.calls, m.tok.out))
                }),
                models.len().saturating_sub(4),
            )
        });
        let kv = |key: &str, value: String, color: &str| {
            div().flex().gap(px(4.0)).child(t(key)).child(div().text_color(c(color)).font_weight(FontWeight::BOLD).child(value))
        };
        div()
            .child(big(cost))
            .child(small(sub))
            .child(div().h(px(34.0)).mt(px(2.0)).child(chart::area(spark, c("amber"))))
            .child(div().mt(px(4.0)).children(rows))
            .children(line)
            .child(
                kv_line()
                    .child(kv("app.spend.k.saved", fmt::usd((s.totals.saved - base.saved).max(0.0)), "green"))
                    .child(kv("app.spend.k.burn", tp("app.perHour", &[("usd", &fmt::usd(burn))]), "txt"))
                    .child(kv("app.spend.k.sub", fmt::percent(s.totals.agent_share, 0), "txt"))
                    .child(kv("app.spend.k.avgTurn", fmt::duration(s.totals.avg_turn), "txt")),
            )
    }

    /// The days, weeks or months before, by project.
    fn spend_before(&mut self, s: &StateView, cx: &mut Context<Self>) -> Div {
        // Cleared, for a stream or what nobody else should see: the days before it don't show either.
        if let Some(c) = self.cleared("p-spend", cx) {
            return div().child(big((s.totals.cost - c.cost).max(0.0))).child(small(tp("app.spend.hidden", &[("since", &since(c.at))])));
        }
        self.ask_history(cx);
        let span = t(&format!("app.spend.span.{}", self.range));
        let Some(h) = self.history.as_ref().filter(|h| h["totals"].is_array()) else {
            return div().child(big(0.0)).child(small(tp("app.spend.loading", &[("span", &span)])));
        };
        let numbers = |v: &Value| -> Vec<f64> { v.as_array().into_iter().flatten().filter_map(Value::as_f64).collect() };
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let (totals, total) = (numbers(&h["totals"]), h["total"].as_f64().unwrap_or(0.0));
        let starts: Vec<String> = h["starts"].as_array().into_iter().flatten().map(text).collect();
        let unit = text(&h["unit"]);
        let reading = h["reading"] == true;
        let label = |key: &str| {
            let date = chrono::NaiveDate::parse_from_str(&if key.len() == 7 { format!("{key}-01") } else { key.to_owned() }, "%Y-%m-%d");
            let Ok(d) = date else { return key.to_owned() };
            match unit.as_str() {
                "month" => format!("{} {}", fmt::month(d), d.format("%Y")),
                "week" => tp("app.spend.weekOf", &[("date", &fmt::day(d))]),
                _ => fmt::day(d),
            }
        };
        // The average over the bars since the history starts, not over the empty ones before it.
        let since_day = h["since"].as_str();
        let first = since_day.and_then(|d| starts.iter().rposition(|s| s.as_str() <= d)).unwrap_or(0);
        let each = total / (starts.len() - first).max(1) as f64;
        let unit_name = t(match unit.as_str() {
            "week" => "app.unit.week",
            "month" => "app.unit.month",
            _ => "app.unit.day",
        });
        let empty = Vec::new();
        let projects = h["projects"].as_array().unwrap_or(&empty);
        let color = |i: usize, p: &Value| if p["id"] == "*" { c("dim2") } else { c(["hue0", "hue1", "hue2", "hue3", "hue4", "hue5", "hue6", "hue7", "hue8", "hue9"][i % 10]) };
        let parts = projects.iter().enumerate().map(|(i, p)| (color(i, p), numbers(&p["series"]))).collect();
        let rows = projects.iter().enumerate().map(|(i, p)| {
            let (path, own) = (text(&p["path"]), p["id"] != "*");
            let (name, path) = if streamer::on() && own { (streamer::project(&path), streamer::folder(&path)) } else { (text(&p["label"]), path) };
            let model = text(&p["model"]);
            spend_row(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(px(5.0))
                    .child(div().flex_none().size(px(7.0)).bg(color(i, p)))
                    .child(one_line(name).text_color(c("txt")).font_weight(FontWeight::BOLD))
                    .when(!model.is_empty(), |d| d.child(one_line(format!("· {model}")))),
                fmt::percent(p["share"].as_f64().unwrap_or(0.0), 0),
                fmt::usd(p["cost"].as_f64().unwrap_or(0.0)),
                true,
            )
            .id(("project", i))
            .when(!path.is_empty(), |d| d.tooltip(ui::tip(path)))
        });
        let models = h["models"].as_array().unwrap_or(&empty);
        let line = (!models.is_empty()).then(|| {
            models_line(
                models.iter().take(3).map(|m| {
                    let cost = m["cost"].as_f64().unwrap_or(0.0);
                    (text(&m["model"]), if cost > 0.0 { fmt::usd(cost) } else { t("app.spend.noPrice") }, (cost > 0.0).then(|| fmt::percent(m["share"].as_f64().unwrap_or(0.0), 0)), model_tip(m["calls"].as_i64().unwrap_or(0), m["out"].as_i64().unwrap_or(0)))
                }),
                models.len().saturating_sub(3),
            )
        });
        let top = totals.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, v)| (i, *v));
        let bold = |s: String| div().text_color(c("txt")).font_weight(FontWeight::BOLD).child(s);
        div()
            .child(big(total))
            .child(small(tp("app.spend.sub.hist", &[("span", &span), ("avg", &fmt::usd(each)), ("unit", &unit_name)])))
            .child(div().h(px(34.0)).mt(px(2.0)).child(chart::stacked(parts, &totals)))
            .child(
                div()
                    .mt(px(4.0))
                    .when(projects.is_empty(), |d| d.child(div().text_color(c("dim")).child(t(if reading { "app.spend.reading" } else { "app.spend.none" }))))
                    .children(rows),
            )
            .children(line)
            .child(
                kv_line()
                    .when_some(top.filter(|_| total > 0.0), |d, (i, v)| {
                        d.child(div().flex().gap(px(4.0)).child(t("app.spend.k.busiest")).child(bold(label(&starts[i]))).child(fmt::usd(v)))
                    })
                    .when_some(since_day.and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()), |d, day| {
                        d.child(div().flex().gap(px(4.0)).child(t("app.spend.k.since")).child(bold(fmt::day(day))))
                    })
                    .when(reading, |d| d.child(t("app.spend.reading2"))),
            )
    }
}

fn big(usd: f64) -> Div {
    div().text_color(c("amber")).text_size(em(2.15)).line_height(relative(1.1)).font_weight(FontWeight::BOLD).child(fmt::usd(usd))
}

fn small(text: String) -> Div {
    div().text_color(c("dim")).text_size(em(0.82)).child(text)
}

fn kv_line() -> Div {
    div().flex().flex_wrap().gap_x(px(12.0)).mt(px(4.0)).text_size(em(0.86)).text_color(c("dim"))
}

fn model_tip(calls: i64, out: i64) -> String {
    tp("app.spend.modelTip", &[("calls", &calls.to_string()), ("out", &fmt::tokens(out as f64))])
}

fn spend_row(name: Div, middle: String, cost: String, priced: bool) -> Div {
    div()
        .flex()
        .gap(px(8.0))
        .text_size(em(0.88))
        .text_color(c("dim"))
        .child(name.flex_1())
        .child(div().flex_none().child(middle))
        .child(if priced {
            div().flex_none().text_color(c("accent-soft")).child(cost).into_any_element()
        } else {
            div().id(SharedString::from(cost.clone())).flex_none().tooltip(ui::tip(t("app.spend.noPriceTip"))).child(cost).into_any_element()
        })
}

/// Each model with its amount, its share and what its tooltip says.
fn models_line(models: impl Iterator<Item = (String, String, Option<String>, String)>, more: usize) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(10.0))
        .mt(px(4.0))
        .pt(px(3.0))
        .border_t_1()
        .border_dashed()
        .border_color(ui::hair())
        .text_size(em(0.86))
        .text_color(c("dim"))
        .child(div().text_color(c("accent-soft")).child(t("app.spend.models")))
        .children(models.map(|(name, amount, share, tip)| {
            div().id(SharedString::from(name.clone())).flex().gap(px(4.0)).tooltip(ui::tip(tip)).child(div().text_color(c("txt")).font_weight(FontWeight::BOLD).child(name)).child(amount).children(share)
        }))
        .when(more > 0, |d| d.child(tp("app.spend.more", &[("n", &more.to_string())])))
}

/// A result's few words (200, exit 1) stay in streamer mode; anything longer, an error with a path in it, is made up too.
fn made_meta(m: &str) -> String {
    let short = m.chars().count() <= 16 && m.chars().all(|c| c.is_alphanumeric() || " .:%()#-_".contains(c));
    if short { m.to_owned() } else { shown("meta", m) }
}

fn log_line(hub: &crate::hub::Hub, i: usize, e: &Event) -> AnyElement {
    let real = e.l.clone().unwrap_or_default();
    let (cat, color, text) = match e.k.as_str() {
        "tool" => {
            let cat = match &e.c {
                Some(orbiterm_engine::view::EventC::Cat(c)) => c.as_str(),
                _ => "",
            };
            let label = if streamer::on() { streamer::call(cat, &real) } else { real };
            let name = e.n.clone().unwrap_or_default();
            let text = if label.is_empty() {
                name
            } else if name.starts_with("mcp__") || name == "Bash" {
                label
            } else {
                format!("{name} · {label}")
            };
            (cat_label(cat), cat_color(cat), text)
        }
        "prompt" => (t("app.log.you"), white(), format!("› {}", shown("title", &real))),
        // Another AI's answer is its own, not Claude's.
        "say" => (if e.s.starts_with("ai:") { t("app.log.reply") } else { "claude".into() }, c("txt2"), shown("reply", &real)),
        "sys" => (t("app.log.system"), c("amber"), shown("reply", &real)),
        _ => (t("app.log.status"), c("accent-soft"), real),
    };
    let result = (e.k == "tool").then(|| match e.ok {
        None if now_ms() - e.t > 15.0 * 60_000.0 => ("·".to_owned(), c("dim")),
        None => ("◌".to_owned(), c("accent-soft")),
        Some(ok) => {
            let mut s = if ok { "✓".to_owned() } else { "✗".to_owned() };
            if let Some(d) = e.d {
                s += &format!(" {}", fmt::duration(d));
            }
            if let Some(m) = e.m.as_deref().filter(|m| !m.is_empty()) {
                s += &format!(" · {}", made_meta(m));
            }
            (s, c(if ok { "green" } else { "red" }))
        }
    });
    let ink = if e.err == Some(true) {
        c("red")
    } else {
        match e.k.as_str() {
            "prompt" => white(),
            "say" => c("txt2"),
            "sys" => c("amber"),
            "state" => c("accent-soft"),
            _ => c("txt"),
        }
    };
    let session = e.s.clone();
    div()
        .id(("ln", i))
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(em(1.45))
        .font_family(mono())
        .cursor_pointer()
        .when(e.k == "prompt", |d| d.bg(ca("accent", 0.09)))
        .hover(|s| s.bg(ca("accent", 0.07)))
        .on_click(move |_, window, cx| crate::pages::open_chat(&session, window, cx))
        .child(div().flex_none().w(em(5.2)).text_color(c("dim2")).child(fmt::time(e.t)))
        .child(who(hub, &e.s, e.a.is_some()).flex_none().w(em(7.2)))
        .child(one_line(cat).flex_none().w(em(4.6)).font_weight(FontWeight::BOLD).text_color(color))
        .child(one_line(text).flex_1().text_color(ink).when(e.k == "prompt", |d| d.font_weight(FontWeight::SEMIBOLD)).when(e.k == "say", |d| d.italic()))
        .children(result.map(|(text, color)| one_line(text).flex_none().max_w(relative(0.3)).text_color(color)))
        .into_any_element()
}
