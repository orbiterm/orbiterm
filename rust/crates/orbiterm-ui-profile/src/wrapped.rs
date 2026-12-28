//! Orbited, the season's story (the year's Wrap): a start card, then one slide for each part of your season, drawn natively from
//! the API's numbers (`GET v1/wrapped`, `orbs::Wrapped.data`). Ports wrapped.js's in-app story; what of the video
//! (`OrbitedVideo`) is left: see the report.
//!
//! The slides' words are today's own (Turkish, written in wrapped.js with no catalog keys): each reads `orbited.slide.<name>`
//! first and keeps today's Turkish text where the catalogs have none yet.

use crate::common::{self, Load};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_cloud::orbs::{self, Wrapped};
use orbiterm_ui::controls::{self, Look};
use orbiterm_ui::{self as ui, c, ca, em, layer, online, pictures};
use serde_json::Value;

/// The card colours of the story (wrapped.js `C`).
const INK: u32 = 0x0c0a12;
const CREAM: u32 = 0xfff4e6;
const AMBER: u32 = 0xff9a1f;
const GOLD: u32 = 0xffd23f;
const EMBER: u32 = 0xff5a1f;
const ICE: u32 = 0x9fd0ff;
const VIOLET: u32 = 0x5b3cf5;
const ROSE: u32 = 0xff6b8b;
const LIME: u32 = 0xc8f25a;
const NIGHT: u32 = 0x0b1030;
const TEAL: u32 = 0x2ee6c5;

/// A text of the story: the catalog's when it has one, else today's Turkish.
fn tx(key: &str, fallback: &str, params: &[(&str, &str)]) -> String {
    let full = format!("orbited.slide.{key}");
    let found = tp(&full, params);
    if found != full {
        return found;
    }
    let mut out = fallback.to_owned();
    for (k, v) in params {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

const MONTHS_TR: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];

fn date_tr(iso: &str) -> String {
    match chrono::NaiveDate::parse_from_str(iso.get(..10).unwrap_or(iso), "%Y-%m-%d") {
        Ok(d) => {
            use chrono::Datelike;
            format!("{} {}", d.day(), MONTHS_TR[d.month0() as usize])
        }
        Err(_) => String::new(),
    }
}

fn big(n: f64) -> String {
    let (div, unit) = if n >= 1e9 {
        (1e9, " milyar")
    } else if n >= 1e6 {
        (1e6, " milyon")
    } else if n >= 1e4 {
        (1e3, " bin")
    } else {
        (1.0, "")
    };
    let v = n / div;
    let text = if (v - v.round()).abs() < 0.05 { format!("{}", v.round() as i64) } else { format!("{v:.1}").replace('.', ",") };
    format!("{text}{unit}")
}

fn grouped(n: f64) -> String {
    i18n::grouped(n.round() as i64)
}

/// One slide: its colours and what it says.
struct Slide {
    id: &'static str,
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
    let hours = common::n(d, "hours");
    let name = common::s(d, "name");
    let active = common::int(d, "activeDays");
    let tokens = common::n(d, "tokens");
    let models = common::list(d, "models");
    let top = d.get("topModel").filter(|m| m.is_object() && !common::s(m, "name").is_empty());
    let weeks = common::list(d, "weeks");
    let attacks = d.get("attacks").cloned().unwrap_or(Value::Null);
    let fired = common::int(&attacks, "fired");
    let received = common::int(&attacks, "received");
    let mut out = Vec::new();

    out.push(Slide {
        id: "intro",
        bg: INK,
        fg: CREAM,
        accent: AMBER,
        kicker: (!name.is_empty()).then(|| name.clone()),
        head: tx("intro.head", "Senin ilk sezonun.", &[]),
        hero: None,
        lines: vec![
            common::opt(d, "joined").map(|j| tx("intro.joined", "{date} geldin.", &[("date", &date_tr(&j))])).unwrap_or_default(),
            if active > 0 { tx("intro.days", "Sezonda {n} gün buradaydın.", &[("n", &active.to_string())]) } else { String::new() },
        ],
        chart: Chart::None,
    });
    out.push(Slide {
        id: "hours",
        bg: AMBER,
        fg: INK,
        accent: INK,
        kicker: Some(tx("hours.kicker", "Bu sezon Orbiterm'de", &[])),
        head: tx("hours.head", "saat çalıştın.", &[]),
        hero: Some(grouped(hours)),
        lines: vec![
            tx("hours.days", "Kesintisiz {n} gün eder.", &[("n", &format!("{:.1}", hours / 24.0).replace('.', ","))]),
            tx("hours.films", "{n} film izleyebilirdin.", &[("n", &grouped(hours / 2.0))]),
        ],
        chart: Chart::Days(common::list(d, "daySeries").iter().map(|v| v.as_f64().unwrap_or(0.0)).collect()),
    });
    let fire_days = common::int(d, "fireDays");
    if fire_days > 0 || common::int(d, "streak") > 0 {
        let best = d.get("bestDay").cloned().unwrap_or(Value::Null);
        out.push(Slide {
            id: "fire",
            bg: coal(),
            fg: CREAM,
            accent: EMBER,
            kicker: None,
            head: tx("fire.head", "Alevli günlerin", &[]),
            hero: Some(fire_days.to_string()),
            lines: vec![
                common::opt(&best, "day").map(|day| tx("fire.best", "En uzun günün: {date} · {h} saat", &[("date", &date_tr(&day)), ("h", &format!("{:.1}", common::n(&best, "hours")).replace('.', ","))])).unwrap_or_default(),
                tx("fire.streak", "En uzun serin: {n} gün üst üste", &[("n", &common::int(d, "streak").to_string())]),
            ],
            chart: Chart::None,
        });
    }
    if let Some(m) = top {
        let share = common::n(m, "share");
        let effort = common::s(d, "topEffort");
        out.push(Slide {
            id: "model",
            bg: VIOLET,
            fg: CREAM,
            accent: GOLD,
            kicker: Some(tx("model.kicker", "Bu sezon en çok hangi modelle çalıştın?", &[])),
            head: common::s(m, "name"),
            hero: Some(format!("{}%", (share * if share <= 1.0 { 100.0 } else { 1.0 }).round() as i64)),
            lines: vec![if effort.is_empty() { String::new() } else { tx("model.effort", "En sevdiğin ayar: {e} effort.", &[("e", &effort)]) }],
            chart: Chart::Models(models.iter().take(4).map(|m| (common::s(m, "name"), common::n(m, "share"))).collect()),
        });
    }
    if tokens > 0.0 {
        out.push(Slide {
            id: "tokens",
            bg: LIME,
            fg: INK,
            accent: INK,
            kicker: Some(tx("tokens.kicker", "Modeller senin için", &[])),
            head: tx("tokens.head", "token düşündü.", &[]),
            hero: Some(big(if common::n(d, "reasoning") > 0.0 { common::n(d, "reasoning") } else { tokens })),
            lines: vec![tx("tokens.total", "Toplamda {n} token yaktın.", &[("n", &big(tokens))]), tx("tokens.novels", "Bu kadar metin {n} roman eder.", &[("n", &grouped(tokens / 120_000.0))])],
            chart: Chart::None,
        });
    }
    if !weeks.is_empty() && d.get("bestPlace").is_some_and(|p| !p.is_null()) {
        let first = common::int(d, "weeksFirst");
        out.push(Slide {
            id: "ranking",
            bg: NIGHT,
            fg: CREAM,
            accent: GOLD,
            kicker: None,
            head: tx("ranking.head", "Sıralama yolculuğun", &[]),
            hero: Some(format!("#{}", common::int(d, "bestPlace"))),
            lines: vec![
                if first > 0 { tx("ranking.first", "{n} hafta birinci oldun.", &[("n", &first.to_string())]) } else { tx("ranking.best", "En iyi haftanın yeri.", &[]) },
                tx("ranking.top", "{n} hafta ilk 10'daydın.", &[("n", &common::int(d, "weeksTop").to_string())]),
            ],
            chart: Chart::Places(weeks.iter().map(|w| w.get("place").and_then(Value::as_f64).or_else(|| w.as_f64()).unwrap_or(0.0)).collect()),
        });
    }
    if fired + received > 0 {
        out.push(Slide {
            id: "attacks",
            bg: ROSE,
            fg: INK,
            accent: INK,
            kicker: None,
            head: tx("attacks.head", "Uzay savaşların", &[]),
            hero: Some(fired.to_string()),
            lines: vec![
                tx("attacks.fired", "{n} atış yaptın, {m} kez vuruldun.", &[("n", &fired.to_string()), ("m", &received.to_string())]),
                tx("attacks.orb", "Savaşa {n} ORB harcadın.", &[("n", &grouped(common::n(&attacks, "orbSpent")))]),
            ],
            chart: Chart::None,
        });
    }
    let hod: Vec<f64> = common::list(d, "hod").iter().map(|v| v.as_f64().unwrap_or(0.0)).collect();
    if hod.len() == 24 {
        let peak = common::int(d, "peakHour").clamp(0, 23) as usize;
        let persona = d.get("persona").cloned().unwrap_or(Value::Null);
        let pbg = match common::s(&persona, "id").as_str() {
            "marathon" => 0xff5a3c,
            "sunset" => 0xff7a59,
            "night" => 0x3b35c9,
            "morning" => GOLD,
            _ => TEAL,
        };
        out.push(Slide {
            id: "persona",
            bg: pbg,
            fg: if pbg == GOLD || pbg == TEAL { INK } else { CREAM },
            accent: if pbg == GOLD || pbg == TEAL { INK } else { CREAM },
            kicker: Some(tx("persona.kicker", "Senin çalışma kişiliğin", &[])),
            head: tx("persona.peak", "En çok saat {h}:00'da çalışıyorsun.", &[("h", &format!("{peak:02}"))]),
            hero: common::opt(&persona, "name").or_else(|| common::opt(&persona, "title")),
            lines: vec![common::opt(&persona, "line").or_else(|| common::opt(&persona, "text")).unwrap_or_default()],
            chart: Chart::Hours(hod, peak),
        });
    }
    let rank = common::s(d, "rank");
    let badges = common::list(d, "badges").len();
    out.push(Slide {
        id: "rank",
        bg: GOLD,
        fg: INK,
        accent: INK,
        kicker: Some(tx("rank.start", "Academy Student olarak başladın.", &[])),
        head: if !rank.is_empty() && rank != "Academy Student" { tx("rank.now", "Şimdi {rank}.", &[("rank", &rank)]) } else { tx("rank.level", "Seviye {n}.", &[("n", &common::int(d, "level").to_string())]) },
        hero: Some(common::int(d, "level").to_string()),
        lines: vec![if badges > 0 { tx("rank.badges", "{n} rozet topladın.", &[("n", &badges.to_string())]) } else { tx("rank.none", "İlk rozetin seni bekliyor.", &[]) }],
        chart: Chart::None,
    });
    out.retain(|s| !s.head.is_empty());
    out
}

fn coal() -> u32 {
    0x170b07
}

// ---------------------------------------------------------------------------------------------------------------------

pub struct WrappedView {
    w: Load<Wrapped>,
    slides: Vec<Slide>,
    /// None: the start card.
    at: Option<usize>,
    focus: FocusHandle,
    /// Nothing is asked of the server.
    seeded: bool,
}

impl WrappedView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let task = online::ask(cx, orbs::wrapped);
        cx.spawn_in(window, async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                this.w = match got {
                    Ok(w) if w.live && w.data.is_some() => {
                        this.slides = cards(w.data.as_ref().unwrap_or(&Value::Null));
                        Load::Ready(w)
                    }
                    Ok(_) => Load::Failed("not_live".into()),
                    Err(e) => Load::Failed(e.code),
                };
                cx.notify();
            });
        })
        .detach();
        WrappedView { w: Load::Loading, slides: Vec::new(), at: None, focus: cx.focus_handle(), seeded: false }
    }

    /// With the numbers given (pictures of one screen); `at`: the slide to show (None: the start card).
    pub fn with_data(w: Wrapped, at: Option<usize>, cx: &mut Context<Self>) -> Self {
        let slides = cards(w.data.as_ref().unwrap_or(&Value::Null));
        WrappedView { w: Load::Ready(w), slides, at, focus: cx.focus_handle(), seeded: true }
    }

    /// How many slides there are.
    pub fn len(&self) -> usize {
        self.slides.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slides.is_empty()
    }

    pub fn go(&mut self, at: Option<usize>, cx: &mut Context<Self>) {
        self.at = at;
        cx.notify();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.slides.is_empty() {
            return;
        }
        self.at = Some(0);
        if let (false, Some(w)) = (self.seeded, self.w.ready()) {
            // Started: from now on it is watched on the account too.
            let (season, version) = (w.season.clone(), w.video.as_ref().map(|v| v.version));
            let task = online::ask(cx, move |c| orbs::mark_watched(c, &season, version));
            cx.spawn(async move |_, _| {
                let _ = task.await;
            })
            .detach();
        }
        cx.notify();
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.slides.len() as isize - 1;
        match self.at {
            None if by > 0 => self.start(cx),
            None => {}
            Some(i) => {
                let n = i as isize + by;
                if n < 0 {
                    self.at = None;
                } else if n > last {
                    layer::close_sheet(window, cx);
                    return;
                } else {
                    self.at = Some(n as usize);
                }
                cx.notify();
            }
        }
    }

    fn start_card(&self, w: &Wrapped, cx: &mut Context<Self>) -> Div {
        let count = self.slides.len();
        let poster = w.video.as_ref().and_then(|v| v.poster_url.clone()).and_then(|u| pictures::picture(&u, 800, cx));
        let minutes = ((count as f64) * 0.12).ceil().max(1.0) as i64;
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(em(1.0))
            .p(em(2.0))
            .bg(rgb(INK))
            .when_some(poster, |d, p| d.child(img(p).absolute().inset_0().size_full().object_fit(ObjectFit::Cover).opacity(0.5)))
            .child(div().text_color(rgb(AMBER)).font_weight(FontWeight::BOLD).text_size(em(0.95)).child("ORBITED"))
            .child(div().text_color(rgb(CREAM)).font_weight(FontWeight::BOLD).text_size(em(2.4)).text_center().child(tp("orbited.card.ready", &[("season", &w.season)])))
            .child(div().text_color(rgb(CREAM)).opacity(0.7).child(tp("orbited.card.sub", &[("count", &count.to_string()), ("min", &minutes.to_string())])))
            .child(controls::button("watch", t("orbited.card.watch"), Look::Main).on_click(cx.listener(|this, _, _, cx| this.start(cx))))
    }

    fn slide(&self, s: &Slide, i: usize) -> Div {
        let (fg, accent): (Hsla, Hsla) = (rgb(s.fg).into(), rgb(s.accent).into());
        let mut body = div().size_full().relative().flex().flex_col().justify_center().gap(em(0.9)).px(em(2.0)).pt(em(3.0)).pb(em(2.0)).bg(rgb(s.bg));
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

impl Focusable for WrappedView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for WrappedView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card_w, card_h) = (em(24.0), em(42.0));
        let inner = match &self.w {
            Load::Loading => div().size_full().flex().items_center().justify_center().bg(rgb(INK)).text_color(rgb(CREAM)).child(t("account.loading")),
            Load::Failed(code) => div().size_full().flex().items_center().justify_center().p(em(2.0)).bg(rgb(INK)).text_color(rgb(CREAM)).text_center().child(if code == "not_live" { t("orbited.card.watch") } else { common::error_text(code) }),
            Load::Ready(w) => match self.at {
                None => self.start_card(&w.clone(), cx),
                Some(i) => match self.slides.get(i) {
                    Some(s) => self.slide(s, i),
                    None => div(),
                },
            },
        };
        let bars = self.at.map(|at| {
            div().absolute().top(em(0.8)).left(em(1.0)).right(em(1.0)).flex().gap(em(0.25)).children((0..self.slides.len()).map(|i| {
                let fg = self.slides.get(at).map_or(0xffffff, |s| s.fg);
                div().flex_1().h(px(3.0)).rounded_full().bg(rgb(fg).opacity(if i <= at { 0.95 } else { 0.25 }))
            }))
        });
        let _ = window;
        let tap = |id: &'static str, by: isize, cx: &mut Context<Self>| div().id(id).absolute().top_0().bottom_0().w(relative(if by < 0 { 0.3 } else { 0.7 })).map(|d| if by < 0 { d.left_0() } else { d.right_0() }).on_click(cx.listener(move |this, _, window, cx| this.step(by, window, cx)));
        // The story is modal: arrows, space and Enter step it, Esc closes it.
        div()
            .id("wrapped")
            .track_focus(&self.focus)
            .key_context("Wrapped")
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
            .border_color(ca("accent", 0.4))
            .shadow_lg()
            .child(inner)
            .children(bars)
            .when(self.at.is_some(), |d| d.child(tap("prev", -1, cx)).child(tap("next", 1, cx)))
            .child(div().absolute().top(em(1.4)).right(em(0.8)).child(ui::icon_button("close", ui::icons::CLOSE, t("common.close")).on_click(|_, window, cx| layer::close_sheet(window, cx))))
    }
}

/// Opens the story in a sheet over the window.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| WrappedView::new(window, cx));
    layer::sheet(view, window, cx);
}

/// The same over numbers that are given.
pub fn open_with(w: Wrapped, at: Option<usize>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| WrappedView::with_data(w, at, cx));
    layer::sheet(view, window, cx);
}
