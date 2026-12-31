//! The season's numbers as plain slides, for a Windows without WebView2: there the story itself (`story`) can't play.

use crate::common;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_ui::controls::{self, Look};
use orbiterm_ui::hand;
use orbiterm_ui::{self as ui, em, layer};
use serde_json::Value;

/// The story's colours (wrapped.js `C`).
const INK: u32 = 0x0c0a12;
const CREAM: u32 = 0xfff4e6;
const AMBER: u32 = 0xff9a1f;
const GOLD: u32 = 0xffd23f;
const EMBER: u32 = 0xff5a1f;
const VIOLET: u32 = 0x5b3cf5;
const ROSE: u32 = 0xff6b8b;
const LIME: u32 = 0xc8f25a;
const NIGHT: u32 = 0x0b1030;
const TEAL: u32 = 0x2ee6c5;

fn say(key: &str, params: &[(&str, &str)]) -> String {
    tp(&format!("orbited.slide.{key}"), params)
}

/// One digit after the point, as the language writes it.
fn dec(n: f64) -> String {
    let text = format!("{n:.1}");
    if common::lang() == "tr" { text.replace('.', ",") } else { text }
}

fn whole(n: f64) -> String {
    i18n::grouped(n.round() as i64)
}

/// One slide: its colours and what it says.
struct Slide {
    bg: u32,
    fg: u32,
    accent: u32,
    kicker: Option<String>,
    head: String,
    /// The big number or word.
    hero: Option<String>,
    lines: Vec<String>,
    chart: Chart,
}

enum Chart {
    None,
    /// Share of the day for each hour (24).
    Hours(Vec<f64>, usize),
    /// Hours worked in each of the last days.
    Days(Vec<f64>),
    /// Place on the board for each week; lower is better.
    Places(Vec<f64>),
    /// Share of each model, name and 0 to 1.
    Models(Vec<(String, f64)>),
}

fn cards(d: &Value) -> Vec<Slide> {
    let mut out = vec![intro(d), hours(d)];
    out.extend([fire(d), model(d), tokens(d), ranking(d), attacks(d), persona(d)].into_iter().flatten());
    out.push(rank(d));
    out.retain(|s| !s.head.is_empty());
    out
}

fn numbers(d: &Value, key: &str) -> Vec<f64> {
    common::list(d, key).iter().map(|v| v.as_f64().unwrap_or(0.0)).collect()
}

fn intro(d: &Value) -> Slide {
    let name = common::s(d, "name");
    let active = common::int(d, "activeDays");
    Slide {
        bg: INK,
        fg: CREAM,
        accent: AMBER,
        kicker: (!name.is_empty()).then_some(name),
        head: say("intro.head", &[]),
        hero: None,
        lines: vec![
            common::opt(d, "joined").map(|j| say("intro.joined", &[("date", &common::date_of(&j))])).unwrap_or_default(),
            if active > 0 { say("intro.days", &[("n", &active.to_string())]) } else { String::new() },
        ],
        chart: Chart::None,
    }
}

fn hours(d: &Value) -> Slide {
    let hours = common::n(d, "hours");
    Slide {
        bg: AMBER,
        fg: INK,
        accent: INK,
        kicker: Some(say("hours.kicker", &[])),
        head: say("hours.head", &[]),
        hero: Some(whole(hours)),
        lines: vec![say("hours.days", &[("n", &dec(hours / 24.0))]), say("hours.films", &[("n", &whole(hours / 2.0))])],
        chart: Chart::Days(numbers(d, "daySeries")),
    }
}

/// The days on fire and the longest streak.
fn fire(d: &Value) -> Option<Slide> {
    let (days, streak) = (common::int(d, "fireDays"), common::int(d, "streak"));
    if days <= 0 && streak <= 0 {
        return None;
    }
    let best = d.get("bestDay").cloned().unwrap_or(Value::Null);
    Some(Slide {
        bg: 0x170b07,
        fg: CREAM,
        accent: EMBER,
        kicker: None,
        head: say("fire.head", &[]),
        hero: Some(days.to_string()),
        lines: vec![
            common::opt(&best, "day").map(|day| say("fire.best", &[("date", &common::date_of(&day)), ("h", &dec(common::n(&best, "hours")))])).unwrap_or_default(),
            say("fire.streak", &[("n", &streak.to_string())]),
        ],
        chart: Chart::None,
    })
}

/// The model used most, beside the next ones.
fn model(d: &Value) -> Option<Slide> {
    let top = d.get("topModel").filter(|m| m.is_object() && !common::s(m, "name").is_empty())?;
    let share = common::n(top, "share");
    let effort = common::s(d, "topEffort");
    Some(Slide {
        bg: VIOLET,
        fg: CREAM,
        accent: GOLD,
        kicker: Some(say("model.kicker", &[])),
        head: common::s(top, "name"),
        hero: Some(format!("{}%", (share * if share <= 1.0 { 100.0 } else { 1.0 }).round() as i64)),
        lines: vec![if effort.is_empty() { String::new() } else { say("model.effort", &[("e", &effort)]) }],
        chart: Chart::Models(common::list(d, "models").iter().take(4).map(|m| (common::s(m, "name"), common::n(m, "share"))).collect()),
    })
}

fn tokens(d: &Value) -> Option<Slide> {
    let (tokens, reasoning) = (common::n(d, "tokens"), common::n(d, "reasoning"));
    (tokens > 0.0).then(|| Slide {
        bg: LIME,
        fg: INK,
        accent: INK,
        kicker: Some(say("tokens.kicker", &[])),
        head: say("tokens.head", &[]),
        hero: Some(common::tokens(if reasoning > 0.0 { reasoning } else { tokens })),
        lines: vec![say("tokens.total", &[("n", &common::tokens(tokens))]), say("tokens.novels", &[("n", &whole(tokens / 120_000.0))])],
        chart: Chart::None,
    })
}

fn ranking(d: &Value) -> Option<Slide> {
    let weeks = common::list(d, "weeks");
    if weeks.is_empty() || d.get("bestPlace").is_none_or(Value::is_null) {
        return None;
    }
    let first = common::int(d, "weeksFirst");
    Some(Slide {
        bg: NIGHT,
        fg: CREAM,
        accent: GOLD,
        kicker: None,
        head: say("ranking.head", &[]),
        hero: Some(format!("#{}", common::int(d, "bestPlace"))),
        lines: vec![
            if first > 0 { say("ranking.first", &[("n", &first.to_string())]) } else { say("ranking.best", &[]) },
            say("ranking.top", &[("n", &common::int(d, "weeksTop10").to_string())]),
        ],
        chart: Chart::Places(weeks.iter().map(|w| w.get("place").and_then(Value::as_f64).or_else(|| w.as_f64()).unwrap_or(0.0)).collect()),
    })
}

fn attacks(d: &Value) -> Option<Slide> {
    let all = d.get("attacks")?;
    let (fired, received) = (common::int(all, "fired"), common::int(all, "received"));
    (fired + received > 0).then(|| Slide {
        bg: ROSE,
        fg: INK,
        accent: INK,
        kicker: None,
        head: say("attacks.head", &[]),
        hero: Some(fired.to_string()),
        lines: vec![
            say("attacks.fired", &[("n", &fired.to_string()), ("m", &received.to_string())]),
            say("attacks.orb", &[("n", &whole(common::n(all, "orbSpent")))]),
        ],
        chart: Chart::None,
    })
}

/// When in the day the work falls, and what that makes of you.
fn persona(d: &Value) -> Option<Slide> {
    let hours = numbers(d, "hod");
    if hours.len() != 24 {
        return None;
    }
    let peak = common::int(d, "peakHour").clamp(0, 23) as usize;
    let persona = d.get("persona").cloned().unwrap_or(Value::Null);
    let bg = match common::s(&persona, "id").as_str() {
        "marathon" => 0xff5a3c,
        "sunset" => 0xff7a59,
        "night" => 0x3b35c9,
        "morning" => GOLD,
        _ => TEAL,
    };
    let on = if bg == GOLD || bg == TEAL { INK } else { CREAM };
    Some(Slide {
        bg,
        fg: on,
        accent: on,
        kicker: Some(say("persona.kicker", &[])),
        head: say("persona.peak", &[("h", &format!("{peak:02}"))]),
        hero: common::opt(&persona, "name").or_else(|| common::opt(&persona, "title")),
        lines: vec![common::opt(&persona, "line").or_else(|| common::opt(&persona, "text")).unwrap_or_default()],
        chart: Chart::Hours(hours, peak),
    })
}

fn rank(d: &Value) -> Slide {
    let (rank, level) = (common::s(d, "rank"), common::int(d, "level").to_string());
    let badges = common::list(d, "badges").len();
    Slide {
        bg: GOLD,
        fg: INK,
        accent: INK,
        kicker: Some(say("rank.start", &[])),
        head: if !rank.is_empty() && rank != "Academy Student" { say("rank.now", &[("rank", &rank)]) } else { say("rank.level", &[("n", &level)]) },
        hero: Some(level),
        lines: vec![if badges > 0 { say("rank.badges", &[("n", &badges.to_string())]) } else { say("rank.none", &[]) }],
        chart: Chart::None,
    }
}

pub struct Slides {
    season: String,
    slides: Vec<Slide>,
    /// None: the start card.
    at: Option<usize>,
    focus: FocusHandle,
}

/// Opens the slides over the window.
pub fn open(season: String, data: &Value, window: &mut Window, cx: &mut App) {
    let slides = cards(data);
    let view = cx.new(|cx| Slides { season, slides, at: None, focus: cx.focus_handle() });
    layer::sheet(view, window, cx);
}

impl Slides {
    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.at = match self.at {
            None if by > 0 => {
                crate::wrapped::watched(cx);
                Some(0)
            }
            Some(i) if by > 0 && i + 1 == self.slides.len() => return layer::close_sheet(window, cx),
            at => at.and_then(|i| i.checked_add_signed(by)),
        };
        cx.notify();
    }

    fn start_card(&self, cx: &mut Context<Self>) -> Div {
        let (count, min) = (self.slides.len().to_string(), (self.slides.len() / 8 + 1).to_string());
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(em(1.0))
            .p(em(2.0))
            .rounded(em(1.0))
            .bg(hand::over_page(rgb(INK).into()))
            .child(div().text_color(rgb(AMBER)).font_weight(FontWeight::BOLD).text_size(em(0.95)).child("ORBITED"))
            .child(div().text_color(rgb(CREAM)).font_weight(FontWeight::BOLD).text_size(em(2.4)).text_center().child(tp("orbited.card.ready", &[("season", &self.season)])))
            .child(div().text_color(rgb(CREAM)).opacity(0.7).child(tp("orbited.card.sub", &[("count", &count), ("min", &min)])))
            .child(controls::button("watch", t("orbited.card.watch"), Look::Main).on_click(cx.listener(|this, _, window, cx| this.step(1, window, cx))))
    }

    fn slide(&self, s: &Slide, i: usize) -> Div {
        let (fg, accent): (Hsla, Hsla) = (rgb(s.fg).into(), rgb(s.accent).into());
        let mut body = div().size_full().relative().flex().flex_col().justify_center().gap(em(0.9)).px(em(2.0)).pt(em(3.0)).pb(em(2.0)).rounded(em(1.0)).bg(rgb(s.bg));
        if let Some(k) = &s.kicker {
            body = body.child(div().text_color(fg).opacity(0.8).font_weight(FontWeight::SEMIBOLD).text_size(em(1.15)).child(k.clone()));
        }
        if let Some(hero) = &s.hero {
            body = body.child(div().text_color(accent).font_weight(FontWeight::EXTRA_BOLD).text_size(em(if hero.chars().count() > 8 { 3.4 } else { 4.8 })).line_height(relative(1.0)).child(hero.clone()));
        }
        body = body.child(div().text_color(fg).font_weight(FontWeight::EXTRA_BOLD).text_size(em(if s.hero.is_some() { 1.8 } else { 2.9 })).line_height(relative(1.05)).child(s.head.clone()));
        body = body.children(s.lines.iter().filter(|l| !l.is_empty()).map(|l| div().text_color(fg).font_weight(FontWeight::SEMIBOLD).text_size(em(1.1)).opacity(0.9).child(l.clone())));
        body = body.child(self.chart(&s.chart, fg, accent));
        body.child(div().absolute().bottom(em(1.0)).left(em(2.0)).text_color(fg).opacity(0.4).text_size(em(0.8)).child(format!("orbiterm.dev · {}/{}", i + 1, self.slides.len())))
    }

    fn chart(&self, chart: &Chart, fg: Hsla, accent: Hsla) -> Div {
        match chart {
            Chart::None => div(),
            Chart::Hours(v, peak) => {
                let top = v.iter().copied().fold(1e-9, f64::max);
                div().flex().items_end().gap(em(0.15)).h(em(5.0)).mt(em(1.0)).children(v.iter().enumerate().map(|(h, x)| div().flex_1().h(relative((x / top).clamp(0.04, 1.0) as f32)).rounded_t(px(2.0)).bg(if h == *peak { accent } else { fg.opacity(0.35) })))
            }
            Chart::Days(v) if !v.is_empty() => {
                let top = v.iter().copied().fold(1e-9, f64::max);
                let take = v.len().min(60);
                let tail = &v[v.len() - take..];
                div().flex().items_end().gap(px(1.0)).h(em(4.0)).mt(em(1.0)).children(tail.iter().map(|x| div().flex_1().h(relative((x / top).clamp(0.03, 1.0) as f32)).bg(accent.opacity(if *x > 0.0 { 0.9 } else { 0.2 }))))
            }
            Chart::Places(v) if !v.is_empty() => {
                let worst = v.iter().copied().fold(1.0, f64::max);
                div().flex().items_end().gap(em(0.2)).h(em(5.0)).mt(em(1.0)).children(v.iter().map(|p| div().flex_1().h(relative((1.0 - (p - 1.0) / worst.max(2.0)).clamp(0.08, 1.0) as f32)).rounded_t(px(2.0)).bg(if *p <= 3.0 { accent } else { fg.opacity(0.4) })))
            }
            Chart::Models(v) => div().flex().flex_col().gap(em(0.35)).mt(em(1.0)).children(v.iter().map(|(name, share)| {
                let frac = if *share <= 1.0 { *share } else { *share / 100.0 };
                div()
                    .flex()
                    .items_center()
                    .gap(em(0.6))
                    .child(div().w(em(9.0)).flex_none().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(em(0.9)).text_color(fg).child(name.clone()))
                    .child(div().flex_1().h(em(0.5)).rounded_full().bg(fg.opacity(0.18)).child(div().h_full().w(relative(frac.clamp(0.0, 1.0) as f32)).rounded_full().bg(accent)))
            })),
            _ => div(),
        }
    }
}

impl Focusable for Slides {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Slides {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card_w, card_h) = (em(24.0), em(42.0));
        let inner = match self.at.and_then(|i| Some((self.slides.get(i)?, i))) {
            Some((s, i)) => self.slide(s, i),
            None => self.start_card(cx),
        };
        let bars = self.at.map(|at| {
            div().absolute().top(em(0.8)).left(em(1.0)).right(em(1.0)).flex().gap(em(0.25)).children((0..self.slides.len()).map(|i| {
                let fg = self.slides.get(at).map_or(0xffffff, |s| s.fg);
                // How far: whole where it has been, dots where it hasn't.
                let (fg, seen) = (Hsla::from(rgb(fg)), i <= at);
                let part = div().flex_1().h(px(hand::either(3.0, 6.0))).rounded_full();
                if hand::own() && !seen { part.bg(checkerboard(fg, 1.0)) } else { part.bg(fg.opacity(if seen { 0.95 } else { 0.25 })) }
            }))
        });
        let tap = |id: &'static str, by: isize, cx: &mut Context<Self>| div().id(id).absolute().top_0().bottom_0().w(relative(if by < 0 { 0.3 } else { 0.7 })).map(|d| if by < 0 { d.left_0() } else { d.right_0() }).on_click(cx.listener(move |this, _, window, cx| this.step(by, window, cx)));
        // The story is modal: arrows, space and Enter step it, Esc closes it.
        div()
            .id("slides")
            .text_selectable(false)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                match ev.keystroke.key.as_str() {
                    "right" | "space" | "enter" | "down" => this.step(1, window, cx),
                    "left" | "up" => this.step(-1, window, cx),
                    "escape" => layer::close_sheet(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .relative()
            .w(card_w)
            .h(card_h)
            .overflow_hidden()
            .rounded(em(1.0))
            .border_1()
            .border_color(hand::rim(0.4))
            .shadow_lg()
            .font_family(common::sans())
            .child(inner)
            .children(bars)
            .when(self.at.is_some(), |d| d.child(tap("prev", -1, cx)).child(tap("next", 1, cx)))
            .child(div().absolute().top(em(1.4)).right(em(0.8)).child(ui::icon_button("close", ui::icons::CLOSE, t("common.close")).on_click(|_, window, cx| layer::close_sheet(window, cx))))
    }
}
