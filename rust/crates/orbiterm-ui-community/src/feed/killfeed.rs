//! The feed's lines at the corner (community.js "the feed", feed-draw.js, feed.css). Up to 4 stack, the newest at the bottom;
//! each slides in, stays 5 seconds, dissolves and the lines under it close the gap; what comes meanwhile waits, 2 seconds
//! apart. Nothing shows or waits when the feed is off or on do not disturb. Clicks go through it and it never takes focus.
//!
//! It is drawn in a window of its own over whatever app is in front (FeedPanel.swift), which is there only while `busy`. With
//! another app in front the lines on it go on ageing and dissolving; new ones wait. It sleeps until the next has to come or go.

use super::line::{Line, Mark, Part};
use crate::common::{error_text, list, read_font};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, prefs, t};
use orbiterm_ui::glow::{Glow, glow};
use orbiterm_ui::hand;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::person::{self, admin_mark};
use orbiterm_ui::{self as ui, c, layer};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

/// Lines on screen at once.
pub const MAX: usize = 4;
/// Between two lines coming in.
pub const GAP: f64 = 2000.0;
/// How long one stays.
pub const LIFE: f64 = 5000.0;
/// Its dissolve, and the gap closing (feed-draw.js).
const FADE: u64 = 650;
const CLOSE: u64 = 220;
/// Lines waiting at most; past that the oldest go.
const WAITING: usize = 20;
/// The line back after a start or a sleep: what came in the last 10 minutes.
const CATCH_UP: f64 = 10.0 * 60_000.0;
const SEEN: usize = 300;
/// Where the last played line's time is kept (community.js `kf-at`).
const PLAYED_AT: &str = "feedPlayedAt";
const LINE_H: f32 = 26.0;
const LINE_GAP: f32 = 4.0;

/// A size of feed.css, in pixels at the app's usual text size.
fn u(n: f32) -> Rems {
    ui::em(n / ui::TEXT)
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Live,
    /// Dissolving.
    Out,
    /// The gap closing.
    Closing,
}

struct Shown {
    seq: usize,
    line: Line,
    age: f64,
    phase: Phase,
}

pub struct KillFeed {
    shown: Vec<Shown>,
    queue: Vec<Line>,
    seen: HashSet<String>,
    seen_order: VecDeque<String>,
    last_in: f64,
    next: usize,
    /// Until when the lines' ages are counted.
    aged_to: f64,
    /// The app is the front one: only then a new line comes in.
    front: bool,
    /// Settings → Privacy's switch (`social.feed`).
    enabled: bool,
    /// Do not disturb.
    dnd: bool,
    /// The nicknames you gave friends, by their ids.
    nicks: HashMap<String, String>,
    ticker: Option<Task<()>>,
    catching: Option<Task<()>>,
    /// The switch is being saved.
    saving: bool,
    _online: Option<Subscription>,
}

impl KillFeed {
    /// The feed of this program: it listens to the live line when there is one.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let online = Online::global(cx).map(|o| {
            cx.subscribe(&o, |this, _, event: &OnlineEvent, cx| {
                if let OnlineEvent::Live(v) = event {
                    this.live(v, cx);
                }
            })
        });
        KillFeed {
            shown: Vec::new(),
            queue: Vec::new(),
            seen: HashSet::new(),
            seen_order: VecDeque::new(),
            last_in: 0.0,
            next: 0,
            aged_to: 0.0,
            front: true,
            enabled: true,
            dnd: false,
            nicks: HashMap::new(),
            ticker: None,
            catching: None,
            saving: false,
            _online: online,
        }
    }

    fn quiet(&self) -> bool {
        !self.enabled || self.dnd
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Something is drawn or about to be: the feed's window is there only then.
    pub fn busy(&self) -> bool {
        !self.shown.is_empty() || (self.front && !self.queue.is_empty())
    }

    /// The most its window needs, in em: four lines and their dissolve.
    pub fn size() -> (f32, f32) {
        (560.0 / ui::TEXT, 190.0 / ui::TEXT)
    }

    /// Whether the app is the front one.
    pub fn set_front(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.front != on {
            self.front = on;
            self.tick(cx);
            cx.notify();
        }
    }

    /// The switch's state as the account says it (the friends snapshot's `me.prefs.feed`).
    pub fn set_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        self.enabled = on;
        if self.quiet() {
            self.clear(cx);
        }
        cx.notify();
    }

    /// Do not disturb (the presence): nothing shows and nothing waits.
    pub fn set_dnd(&mut self, on: bool, cx: &mut Context<Self>) {
        self.dnd = on;
        if self.quiet() {
            self.clear(cx);
        }
    }

    /// The nicknames you gave your friends, by their ids.
    pub fn set_nicks(&mut self, nicks: HashMap<String, String>, cx: &mut Context<Self>) {
        self.nicks = nicks;
        cx.notify();
    }

    /// Settings → Privacy: turns the feed on or off for the account (`PUT v1/settings`), says so, and follows the answer.
    pub fn choose(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        cx.notify();
        let ask = online::ask(cx, move |c| c.put::<Value>("v1/settings", &json!({ "set": { "social.feed": on } })));
        cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match r {
                    Ok(_) => {
                        this.set_enabled(on, cx);
                        layer::toast(t(if on { "community.feed.on" } else { "community.feed.off" }), cx);
                    }
                    Err(e) if e.is_offline() => layer::toast_error(t("common.error.offline"), cx),
                    Err(e) => layer::toast_error(error_text(&e.code), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A live event: a new line, the line reopened, your switch changed on another of your computers.
    pub fn live(&mut self, ev: &Value, cx: &mut Context<Self>) {
        match ev.get("type").and_then(Value::as_str) {
            Some("feed") => {
                if let Some(line) = ev.get("line").and_then(Line::from_json) {
                    self.arrive(line, cx);
                }
            }
            // A moment later, so everyone's app doesn't ask in the same second.
            Some("hello") => {
                let wait = 400 + (now_ms() as u64 % 1600);
                self.catching = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(wait)).await;
                    let _ = this.update(cx, |this, cx| this.catch_up(cx));
                }));
            }
            Some("settings") => {
                if let Some(v) = ev.get("set").and_then(|s| s.get("social.feed")) {
                    self.set_enabled(*v != Value::Bool(false), cx);
                }
            }
            _ => {}
        }
    }

    /// The line (re)opened: the last 10 minutes' lines not played yet, oldest first.
    fn catch_up(&mut self, cx: &mut Context<Self>) {
        if self.quiet() {
            return;
        }
        let ask = online::ask(cx, |c| c.get::<Value>("v1/leaderboard/feed"));
        self.catching = Some(cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |this, cx| {
                let Ok(v) = r else { return };
                let since = (now_ms() - CATCH_UP).max(prefs::number(PLAYED_AT).unwrap_or(0.0));
                let mut lines: Vec<Line> = list(&v, "lines").iter().filter_map(Line::from_json).filter(|l| crate::common::iso_ms(&l.at).is_some_and(|ms| ms > since)).collect();
                lines.reverse();
                for l in lines {
                    this.arrive(l, cx);
                }
                prefs::set(PLAYED_AT, now_ms());
            });
        }));
    }

    /// A line comes: it plays now or waits its turn.
    pub fn arrive(&mut self, line: Line, cx: &mut Context<Self>) {
        if self.quiet() || self.seen.contains(&line.id) {
            return;
        }
        self.seen.insert(line.id.clone());
        self.seen_order.push_back(line.id.clone());
        if self.seen_order.len() > SEEN
            && let Some(old) = self.seen_order.pop_front()
        {
            self.seen.remove(&old);
        }
        let was = self.busy();
        // Today's newer count of flames takes the waiting one's place.
        if line.kind == super::line::Kind::Fires {
            self.queue.retain(|l| l.kind != super::line::Kind::Fires);
        }
        self.queue.push(line);
        if self.queue.len() > WAITING {
            self.queue.remove(0);
        }
        self.tick(cx);
        if self.busy() != was {
            cx.notify();
        }
    }

    /// The time since the last look goes by, then a sleep until the next line has to come or go.
    fn tick(&mut self, cx: &mut Context<Self>) {
        self.ticker = None;
        let now = now_ms();
        self.advance(now - self.aged_to, cx);
        self.aged_to = now;
        let live = || self.shown.iter().filter(|s| s.phase == Phase::Live);
        let goes = live().map(|s| LIFE - s.age);
        let comes = (self.front && !self.queue.is_empty() && live().count() < MAX).then_some(GAP - (now - self.last_in));
        let Some(wait) = goes.chain(comes).min_by(f64::total_cmp) else { return };
        self.ticker = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait.max(0.0) as u64 + 5)).await;
            let _ = this.update(cx, |this, cx| this.tick(cx));
        }));
    }

    /// Time goes by: the lines age, the ones that are old dissolve, the next one comes in when it is its turn.
    pub fn advance(&mut self, dt: f64, cx: &mut Context<Self>) {
        if self.quiet() {
            return self.clear(cx);
        }
        let mut old = Vec::new();
        for s in self.shown.iter_mut().filter(|s| s.phase == Phase::Live) {
            s.age += dt;
            if s.age >= LIFE {
                s.phase = Phase::Out;
                old.push(s.seq);
            }
        }
        for seq in old {
            self.dissolve(seq, cx);
        }
        let now = now_ms();
        let live = self.shown.iter().filter(|s| s.phase == Phase::Live).count();
        if self.front && !self.queue.is_empty() && now - self.last_in >= GAP && live < MAX {
            let line = self.queue.remove(0);
            self.next += 1;
            self.last_in = now;
            // Played: a restart a minute later doesn't play it again.
            if !line.dev {
                prefs::set(PLAYED_AT, now);
            }
            self.shown.push(Shown { seq: self.next, line, age: 0.0, phase: Phase::Live });
            cx.notify();
        }
    }

    /// Fades out with a little blur, then the lines under it close the gap.
    fn dissolve(&mut self, seq: usize, cx: &mut Context<Self>) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(FADE)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(s) = this.shown.iter_mut().find(|s| s.seq == seq) {
                    s.phase = Phase::Closing;
                }
                cx.notify();
            });
            cx.background_executor().timer(Duration::from_millis(CLOSE)).await;
            let _ = this.update(cx, |this, cx| {
                this.shown.retain(|s| s.seq != seq);
                cx.notify();
            });
        })
        .detach();
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.queue.clear();
        self.shown.clear();
        self.ticker = None;
        cx.notify();
    }

    fn line(&self, s: &Shown) -> impl IntoElement + use<> {
        let nicks = self.nicks.clone();
        let parts = s.line.parts(&|id| nicks.get(id).cloned());
        let (kind, mark) = (s.line.kind, s.line.mark());
        let amber = matches!(kind, super::line::Kind::Badge | super::line::Kind::Top);
        let own = hand::own();
        let edge = if own { c(match kind {
            super::line::Kind::Badge | super::line::Kind::Top => "amber",
            super::line::Kind::Fire | super::line::Kind::Fires => "warn",
            super::line::Kind::Goal => "green",
        }) } else { c("accent") };
        let shade = rgba(0x0604029e);
        let mark_el = match mark {
            _ if own => {
                let (ink, said) = match mark {
                    Mark::Hottest => (c("sky"), div().child("5").child(ui::glyphs::sign("emoji-flame", "🔥", 12.0))),
                    Mark::Text("🔥") => (edge, div().child(ui::glyphs::sign("emoji-flame", "🔥", 16.0))),
                    Mark::Text(m) => (edge, div().child(m)),
                };
                said.relative().flex().flex_none().items_center().justify_center().w(u(24.0)).text_color(ink).text_size(u(12.0)).font_weight(FontWeight::BOLD).into_any_element()
            }
            Mark::Hottest => div()
                .flex()
                .flex_none()
                .items_center()
                .px(u(4.0))
                .h(u(14.0))
                .border_1()
                .border_color(rgba(0x96c8fff2))
                .rounded(u(3.0))
                .bg(rgba(0x040a24d1))
                .text_color(c("accent-soft"))
                .text_size(u(10.0))
                .font_weight(FontWeight::EXTRA_BOLD)
                .child("5🔥")
                .into_any_element(),
            Mark::Text(m) => div()
                .flex()
                .flex_none()
                .justify_center()
                .w(u(18.0))
                .text_color(if amber { c("amber") } else { c("accent-soft") })
                .text_size(u(if matches!(kind, super::line::Kind::Badge | super::line::Kind::Goal) { 13.0 } else { 12.0 }))
                .font_weight(FontWeight::EXTRA_BOLD)
                .child(shaded(m))
                .into_any_element(),
        };
        // The sentence as one text that shortens at its end; the root# plate of an admin's name splits it.
        let words = parts.split_inclusive(|p| p.admin).enumerate().map(|(i, run)| words(i, run)).collect::<Vec<_>>();
        let a11y: String = parts.iter().map(|p| p.text.as_str()).collect();
        let seq = s.seq;
        let el = div()
            .id(("feed-line", seq))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(8.0))
            .max_w(u(520.0))
            .h(u(LINE_H))
            .mb(u(LINE_GAP))
            .pl(u(8.0))
            .pr(u(30.0))
            .border_l_2()
            .border_color(edge)
            .overflow_hidden()
            .text_color(white())
            .text_size(u(13.0))
            .whitespace_nowrap()
            .role(Role::ListItem)
            .aria_label(a11y)
            // The band: solid, and fading out over its last 26 px.
            .map(|d| {
                if own {
                    // Printed on its own ground, a double line before it.
                    let second = hand::characters().then(|| div().absolute().left(px(1.0)).top_0().bottom_0().w(px(1.0)).bg(edge));
                    return d.border_l_1().pr(u(12.0)).text_color(c("txt")).text_size(u(12.0)).bg(c("bg").opacity(0.93)).children(second);
                }
                d.child(div().absolute().top_0().bottom_0().left_0().right(u(26.0)).bg(shade))
                    .child(div().absolute().top_0().bottom_0().right_0().w(u(26.0)).bg(linear_gradient(90.0, linear_color_stop(shade, 0.0), linear_color_stop(shade.opacity(0.0), 1.0))))
            })
            .child(mark_el)
            .child(div().relative().flex().items_center().min_w_0().overflow_hidden().children(words));
        match s.phase {
            Phase::Live => el
                .with_animation(("feed-in", seq), Animation::new(Duration::from_millis(240)).with_easing(ease_out_quint()), |el, d| el.opacity(d).ml(u(-14.0 * (1.0 - d))))
                .into_any_element(),
            Phase::Out => el
                .with_animation(("feed-out", seq), Animation::new(Duration::from_millis(FADE)).with_easing(quadratic), |el, d| el.opacity(1.0 - d).ml(u(-6.0 * d)))
                .into_any_element(),
            Phase::Closing => el
                .opacity(0.0)
                .with_animation(("feed-close", seq), Animation::new(Duration::from_millis(CLOSE)), |el, d| el.h(u(LINE_H * (1.0 - d))).mb(u(LINE_GAP * (1.0 - d))))
                .into_any_element(),
        }
    }
}

/// The line's words can stand over anything.
fn shaded(text: impl Into<SharedString>) -> Glow {
    glow(text, 2.0, black().opacity(0.9)).down(1.0).and(6.0, black().opacity(0.55))
}

/// A stretch of the sentence, with the root# plate after it where the API said the person is an admin.
fn words(i: usize, run: &[Part]) -> Div {
    let (mut text, mut bold) = (String::new(), Vec::new());
    for p in run {
        let from = text.len();
        text.push_str(&p.text);
        if p.bold {
            bold.push(from..text.len());
        }
    }
    let plate = run.last().is_some_and(|p| p.admin);
    let text = if hand::own() {
        let ink = HighlightStyle { color: Some(c("sky")), font_weight: Some(FontWeight::BOLD), ..Default::default() };
        div().id(("feed-words", i)).min_w_0().truncate().child(StyledText::new(text).with_highlights(bold.into_iter().map(|at| (at, ink))))
    } else {
        div().id(("feed-words", i)).flex().min_w_0().font_weight(FontWeight::MEDIUM).child(shaded(text).bold(bold).shortens())
    };
    div().flex().items_center().map(|d| if plate { d.flex_none() } else { d.min_w_0() }).child(text).when(plate, |d| d.child(admin_mark(person::Mark::Small)))
}

impl Render for KillFeed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Only the lines: no frame, nothing that takes a click.
        div()
            .id("kill-feed")
            .text_selectable(false)
            .flex()
            .flex_col()
            .items_start()
            .max_w(u(520.0))
            .font_family(read_font())
            .role(Role::Log)
            .aria_label(t("community.feed.label"))
            .children(self.shown.iter().map(|s| self.line(s)))
    }
}
