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
use orbiterm_ui::shape::Hand;
use orbiterm_ui::{hand, party, shape};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

pub const RANGES: [&str; 5] = ["today", "7d", "30d", "12w", "12m"];
pub const CATS: [&str; 9] = ["web", "browser", "read", "search", "edit", "bash", "agent", "mcp", "plan"];
/// The names an AI's session has when it has no other: they are no secret.
const TOOLS: [&str; 9] = ["Claude", "Claude Code", "Codex", "Antigravity", "Gemini", "OpenCode", "Aider", "Cursor", "Copilot"];

/// `.enter`: a row that is new comes in from the left, its ground from the accent to its `own`.
pub(super) fn entering(key: impl Into<SharedString>, own: Hsla, row: impl Styled + IntoElement + 'static) -> AnyElement {
    let come = Animation::new(Duration::from_millis(450)).with_easing(ui::ease::ease_out);
    row.with_animation(key.into(), come, move |row, k| if k < 1.0 { row.relative().left(cpx(-6.0 * (1.0 - k))).opacity(k).bg(ui::mix(ca("accent", 0.2), own, k)) } else { row }).into_any_element()
}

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

/// A panel's own colour, in the two themes that light its title in it.
pub fn tone(id: &str, alert: Option<&str>) -> Hsla {
    let blocks = shape::hand() == Hand::Blocks;
    c(match id {
        _ if alert.is_some() => alert.unwrap_or_default(),
        "p-research" | "p-spend" => if blocks { "cyan" } else { "sky" },
        "p-notes" => if blocks { "green" } else { "lime" },
        "p-files" => "amber",
        "p-log" => if blocks { "violet" } else { "warn" },
        "p-call" => if blocks { "magenta" } else { "violet" },
        "p-map" => if blocks { "magenta" } else { "violet" },
        "p-workers" => "accent",
        _ => if blocks { "violet" } else { "accent" },
    })
}

/// A panel's empty frame, with the theme's marks at its corners. `line`: another colour for it, drawn as a part of its own, as
/// GPUI puts an element's border over the marks in it.
pub fn box_lined(line: Option<Hsla>) -> Div {
    if hand::own() {
        let frame = hand::panel_frame(line.unwrap_or_else(ui::line));
        return div().relative().flex().flex_col().min_w_0().min_h_0().border_1().border_color(transparent_black()).bg(ui::glass()).child(frame);
    }
    div()
        .relative()
        .flex()
        .flex_col()
        .min_w_0()
        .min_h_0()
        .border_1()
        .border_color(if line.is_some() { transparent_black() } else { shape::frame() })
        .bg(ui::glass())
        .children(line.map(|line| div().absolute().inset(px(-1.0)).border_1().border_color(line)))
        .children(shape::corner_marks())
}

/// `alarm 1s`: the ring and the glow round a frame that waits for you come and go once a second.
pub fn alarm() -> impl IntoElement {
    // Over the frame's own line, which is outside of what `inset_0` is.
    let ring = BoxShadow::new(cpx(0.0), cpx(0.0), c("warn")).spread_radius(cpx(1.0));
    let glow = BoxShadow::new(cpx(0.0), cpx(0.0), ca("warn", 0.45)).blur_radius(cpx(20.0));
    div().absolute().inset(px(-1.0)).child(ui::motion::breathing(Duration::from_secs(1), div().size_full().shadow(vec![ring, glow])))
}

/// A panel's name; `n` is its number, for a theme that numbers them.
pub fn tag(text: impl Into<SharedString>, n: Option<usize>) -> Div {
    shape::tag(text, n).h(cpx(19.0))
}

fn meta(text: String) -> AnyElement {
    if hand::own() {
        return one_line(text).into_any_element();
    }
    shape::meta_before(text, cpx(7.0)).into_any_element()
}

fn list(id: &'static str) -> Stateful<Div> {
    div().id(id).size_full().overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::thin()).px(cpx(8.0)).py(cpx(5.0))
}

fn nothing(text: String) -> AnyElement {
    div().px(cpx(10.0)).py(cpx(15.0)).text_color(c("dim2")).child(text).into_any_element()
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

/// The line under a row; Marcus7z's rows have none.
fn underline(d: Div) -> Div {
    if shape::hand() == Hand::Blocks {
        return d;
    }
    d.border_b_1().border_dashed().border_color(ui::hair())
}

/// A row as a box of its own in `color`, where the theme has its rows so.
fn boxed(row: Div, color: Hsla) -> Div {
    if shape::hand() != Hand::Blocks {
        return underline(row);
    }
    row.mb(cpx(5.0)).px(cpx(8.0)).border_1().border_color(color.opacity(0.45)).bg(color.opacity(0.08))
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
            let row = underline(div())
                .id(("research", i))
                .flex()
                .gap(cpx(7.0))
                .py(cpx(4.0))
                .cursor_pointer()
                .text_selectable(true)
                .hover(|s| s.bg(hand::touch(0.07)))
                .on_click(self.open_row(r.s.clone()))
                .child({
                    let (color, kind) = (c(if search { "sky" } else { "blue" }), t(if search { "app.research.search" } else { "app.research.fetch" }));
                    let kind = div().flex_none().self_start().mt(cpx(1.0)).text_size(em(0.8)).font_weight(FontWeight::BOLD).child(hand::bracketed(&kind));
                    if hand::own() { kind.text_color(color) } else { kind.px(cpx(4.0)).text_color(c("ink")).bg(color) }
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child({
                            let (text, ink) = (if search { format!("“{text}”") } else { text }, c(if bad { "red" } else { "hi" }));
                            if pending {
                                // `.rf.pending .q::after`: a sky ring that blinks.
                                ui::motion::blinking(Duration::from_millis(800), 1.0, move |k| ui::runs(vec![(text, ink), ("◌".into(), c("sky").opacity(k))]).into_any_element())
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
                );
            entering(r.id.clone(), ca("accent", 0.0), row)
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
            shape::meta_before(tp("app.files.clash", &[("count", &clash.to_string())]), cpx(7.0)).text_color(c("red")).font_weight(FontWeight::BOLD).into_any_element()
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
                .child(if f.collision { ui::runs(vec![("⚠".into(), c("red")), (name, c("txt"))]).flex_1() } else { one_line(name).flex_1() })
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .relative()
                        .w(relative(0.34))
                        .h(cpx(if hand::own() { 7.0 } else { 6.0 }))
                        .map(|d| match hand::rest_of_bar() {
                            Some(rest) => d.child(rest),
                            None => d.bg(white().opacity(0.05)),
                        })
                        .children([("r", r, "green"), ("w", w, "amber")].map(|(which, n, color)| {
                            let id = SharedString::from(format!("{which}-{}", f.p));
                            ui::motion::toward(id, n as f32 / max, Duration::from_millis(800), move |far| div().h_full().w(relative(far)).bg(c(color)).into_any_element())
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(cpx(2.0))
                        .text_size(em(0.86))
                        .text_color(c("dim"))
                        .child(format!("r{r} w{w}"))
                        .children(editors.into_iter().map(|e| div().size(cpx(5.0)).bg(hub.hue(e)))),
                )
                .map(|row| {
                    if !f.collision {
                        return entering(f.p.clone(), ca("accent", 0.0), row);
                    }
                    // `.fh.collide`: `blink 1s steps(2) 3`, once when it comes.
                    let id = SharedString::from(format!("clash-{}", f.p));
                    row.with_animation(id, Animation::new(Duration::from_secs(3)), |row, k| if k < 1.0 { row.opacity(ui::motion::blink((k * 12.0) as usize, 1.0)) } else { row }).into_any_element()
                })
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
                div().flex().h(cpx(if hand::own() { 10.0 } else { 9.0 })).overflow_hidden().bg(if hand::own() { hand::bone(0.0) } else { white().opacity(0.05) }).children(CATS.map(|cat| {
                    div().h_full().w(relative(if total > 0 { count(cat) as f32 / total as f32 } else { 0.0 })).bg(cat_color(cat))
                })),
            )
            .child(
                div().grid().grid_cols(3).gap_x(cpx(8.0)).gap_y(cpx(2.0)).mt(cpx(6.0)).text_size(em(0.88)).children(CATS.map(|cat| {
                    let (name, n) = (format!("{} ", cat_label(cat)), count(cat).to_string());
                    let bold = HighlightStyle { color: Some(c("txt")), font_weight: Some(FontWeight::BOLD), ..Default::default() };
                    let line = StyledText::new(format!("{name}{n}")).with_highlights([(name.len()..name.len() + n.len(), bold)]);
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(c("dim"))
                        .child(div().flex_none().size(cpx(7.0)).mr(cpx(4.0)).bg(cat_color(cat)))
                        .child(div().flex_none().child(line))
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
            meta(tp("app.call.blocked", &[("n", &blocked.to_string())]))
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
                .py(cpx(17.0))
                .text_color(c("green"))
                .child(t(if live { "app.call.quiet.live" } else { "app.call.quiet.none" }))
                .when_some(why, |d, why| d.child(div().mt(cpx(3.0)).text_color(c("dim2")).text_size(em(1.0 / 1.2)).child(t(&why))));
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
            // In a narrow panel its words go under one another.
            let label = || div().min_w_0().when(hand::own(), |d| d.flex_none().whitespace_nowrap()).px(cpx(5.0)).text_size(em(0.82)).font_weight(FontWeight::BOLD).child(t(if waits { "app.status.waiting" } else { "app.status.idle" }));
            let clock = || div().flex_none().text_color(c("accent-soft")).text_size(em(1.05)).child(fmt::clock(crate::hub::Hub::since(s)));
            let badge = label();
            let color = c(if waits { "warn" } else { "cyan" });
            // `.yc.waiting .b`: it blinks.
            let filled = move |k: f32| match shape::hand() {
                Hand::Characters => badge.px_0().text_color(color).opacity(k).into_any_element(),
                _ => ui::faded(badge, color, shape::badge_ink(), c("panel"), k).into_any_element(),
            };
            let badge = if waits { ui::motion::blinking(Duration::from_millis(900), 1.0, filled).into_any_element() } else { filled(1.0) };
            let row = boxed(div().px(cpx(4.0)), color)
                .id(("call", i))
                .py(cpx(5.0))
                .cursor_pointer()
                .text_selectable(true)
                .hover(|s| s.bg(hand::touch(0.07)))
                .on_click(self.open_row(s.id.clone()))
                .child(div().flex().items_center().gap(cpx(8.0)).child(badge).child(one_line(name).flex_1().text_color(c("hi")).font_weight(FontWeight::BOLD)).child(clock()))
                // The reason begins under the name and ends under the clock: both stand here again, unseen and without a height.
                .child(
                    div()
                        .flex()
                        .gap(cpx(8.0))
                        .text_size(em(1.0))
                        .child(label().when(shape::hand() == Hand::Characters, |d| d.px_0()).h_0().overflow_hidden().invisible())
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .child(div().text_size(em(0.88)).invisible().child("0"))
                                .child(clock().pl(cpx(8.0)).h_0().invisible())
                                .child(one_line(why).absolute().inset_0().text_color(c("dim")).text_size(em(0.88))),
                        ),
                );
            entering(s.id.clone(), ca("accent", 0.0), row)
        });
        (head, list("call").children(rows).into_any_element())
    }
}
