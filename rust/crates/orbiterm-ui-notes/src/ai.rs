//! What AI may do with the notes: the board's chip, the card under it and the questions before it gets more.

use crate::aibar::clock;
use crate::host::host;
use crate::pop::{parted, tip_at};
use crate::state::{self, NotesEvent};
use crate::trust::mach;
use crate::{c, ca, glyph, pt, window};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_notes::ai::{self, Mode, TOOLS};
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::menu::ButtonPlace;
use orbiterm_ui::{ask, ease, motion, shape};
use std::cell::Cell;
use std::time::{Duration, Instant};

const MODES: [Mode; 3] = [Mode::Off, Mode::Read, Mode::Write];

fn apply(to: Mode, cx: &mut App) {
    ai::set_mode(to);
    if let Some(h) = host(cx) {
        h.ai_changed(cx);
    }
    if let Some(n) = state::global(cx) {
        n.update(cx, |n, cx| {
            // What an AI asked for, it has now.
            if n.asked.as_ref().is_some_and(|(_, need, _)| if need == "read" { to != Mode::Off } else { to == Mode::Write }) {
                n.asked = None;
            }
            cx.emit(NotesEvent::Board);
        });
    }
}

enum Answer {
    Done,
    /// A question was asked a moment ago.
    Wait,
    No,
}

thread_local!(static ASKED: Cell<Option<Instant>> = const { Cell::new(None) });

/// Less goes at once; more asks first, with Cancel on Return, and not more often than every ten seconds.
fn change(to: Mode, window: &mut Window, cx: &mut App, done: impl FnOnce(Answer, &mut Window, &mut App) + 'static) {
    let rank = |m: Mode| MODES.iter().position(|x| *x == m);
    if rank(to) <= rank(ai::mode()) {
        apply(to, cx);
        return done(Answer::Done, window, cx);
    }
    if ASKED.get().is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
        return done(Answer::Wait, window, cx);
    }
    let text = |part: &str| t(&format!("notewin.ai.{}.{part}", to.name()));
    let look = if to == Mode::Write { ask::Look::Warning } else { ask::Look::Info };
    ask::system(look).ask(text("title"), text("text"), vec![(t("common.cancel"), ask::Kind::Plain), (text("ok"), ask::Kind::Plain)], window, cx, move |answer, window, cx| {
        ASKED.set(Some(Instant::now()));
        let yes = answer == Some(1);
        if yes {
            apply(to, cx);
        }
        done(if yes { Answer::Done } else { Answer::No }, window, cx);
    });
}

/// Which place of `notes.ai.*` says the level.
fn word(group: &str, m: Mode) -> String {
    if m == Mode::Off && matches!(group, "seg" | "pill") { t("common.off") } else { t(&format!("notes.ai.{group}.{}", m.name())) }
}

/// The board's button. `open`: its card is there.
pub(crate) fn chip(open: bool, cx: &App) -> Stateful<Div> {
    let m = ai::mode();
    let asked = state::global(cx).and_then(|n| n.read(cx).asked.clone()).filter(|_| !open);
    let label = tp("notes.ai.chip.aria", &[("state", &word("long", m))]);
    let (label, tip) = match &asked {
        Some((by, _, at)) => (format!("{label}. {}", tp("notes.ai.asked.read", &[("by", by)])), tp("notes.ai.chip.tipAsked", &[("by", by), ("time", &clock(*at))])),
        None => (label, t("notes.ai.chip.tip")),
    };
    let (edge, ground, ink) = match m {
        _ if open => (c("accent"), ca("accent", 0.24), c("hi")),
        Mode::Off => (crate::line(), transparent_black(), c("dim")),
        Mode::Read => (ca("accent", 0.55), ca("accent", 0.1), c("accent-soft")),
        Mode::Write => (c("accent"), ca("accent", 0.18), c("hi")),
    };
    let place = ButtonPlace::default();
    let own = hand::own();
    let (edge, ground, ink) = match m {
        _ if !own => (edge, ground, ink),
        Mode::Off => (transparent_black(), transparent_black(), c("txt2")),
        Mode::Read => (transparent_black(), transparent_black(), c("sky")),
        Mode::Write => (transparent_black(), transparent_black(), c("accent")),
    };
    div()
        .id("notes-ai")
        .relative()
        .child(place.mark())
        .flex()
        .flex_none()
        .items_center()
        .gap(pt(6.0))
        .h(pt(24.0))
        .pl(pt(8.0))
        .pr(pt(10.0))
        .border_1()
        .border_color(edge)
        .bg(ground)
        .text_color(ink)
        .when(own, |d| if open { d.as_chosen() } else { d.as_key() }.font_weight(FontWeight::BOLD))
        .whitespace_nowrap()
        .cursor(shape::pointer())
        .transition(motion::ms(200).calm())
        .hover(move |s| {
            if own {
                return if open { s } else { s.as_key_over() };
            }
            let s = s.border_color(c("accent")).text_color(c("hi"));
            if open { s } else { s.shadow(crate::glow(0.35)) }
        })
        .role(Role::Button)
        .aria_label(label)
        .aria_expanded(open)
        .tooltip(tip_at(place, tip))
        .child(glyph::sign(glyph::GEAR, if own { 16.0 } else { 14.0 }).when(m == Mode::Write && !own, |d| d.text_color(c("accent"))))
        .child(word("chip", m))
        .when(asked.is_some(), |d| {
            // An AI asked and was refused: one quiet dot.
            if own {
                return d.child(div().absolute().top(pt(-3.0)).right(pt(-3.0)).size(pt(7.0)).bg(c("warn")));
            }
            let around = vec![BoxShadow::new(px(0.0), px(0.0), c("panel")).spread_radius(pt(2.0)), BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.8)).blur_radius(pt(8.0))];
            d.child(div().absolute().top(pt(-5.0)).right(pt(-5.0)).size(pt(8.0)).rounded_full().bg(c("accent")).shadow(around))
        })
}

/// The card under the chip.
pub(crate) struct AiCard {
    focus: FocusHandle,
    say: String,
    /// The answer clicked, while the question is up.
    picked: Option<Mode>,
    /// The answer the arrows are on.
    at: Mode,
    /// The lit answer slides from the one before.
    slid: Option<(Mode, Instant)>,
    connecting: bool,
    desk_at: Option<Instant>,
    tools: Vec<&'static str>,
    hidden: usize,
}

impl EventEmitter<DismissEvent> for AiCard {}

impl Focusable for AiCard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AiCard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        AiCard {
            focus: cx.focus_handle(),
            say: String::new(),
            picked: None,
            at: ai::mode(),
            slid: None,
            connecting: false,
            desk_at: None,
            tools: TOOLS.iter().filter(|t| t.present()).map(|t| t.title()).collect(),
            hidden: state::library(cx).map_or(0, |l| l.hidden_count()),
        }
    }

    fn pick(&mut self, to: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if to == ai::mode() || self.picked.is_some() {
            return;
        }
        let was = ai::mode();
        self.picked = Some(to);
        self.say.clear();
        cx.notify();
        // A change that takes long says so after a moment.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let _ = this.update(cx, |card, cx| {
                if card.picked.is_some() && card.say.is_empty() {
                    card.say = t("notes.ai.moment");
                    cx.notify();
                }
            });
        })
        .detach();
        let this = cx.weak_entity();
        // (Out of this update: an answer that needs no question comes back at once.)
        window.defer(cx, move |window, cx| {
            change(to, window, cx, move |answer, _, cx| {
                let _ = this.update(cx, |card, cx| {
                    card.picked = None;
                    card.at = ai::mode();
                    if card.at != was {
                        card.slid = Some((was, Instant::now()));
                    }
                    card.say = match answer {
                        Answer::Done => word("say", to),
                        Answer::Wait => t("notes.ai.wait"),
                        Answer::No => String::new(),
                    };
                    cx.notify();
                });
            });
        });
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = host(cx).filter(|_| !self.connecting) else { return };
        self.connecting = true;
        self.say.clear();
        cx.notify();
        let asked = h.connect_desktop(window, cx);
        cx.spawn(async move |this, cx| {
            let got = asked.await;
            let _ = this.update(cx, |card, cx| {
                card.connecting = false;
                card.say = match got {
                    Ok(()) => {
                        card.desk_at = Some(Instant::now());
                        t("notes.desk.isConnected")
                    }
                    Err(why) => why,
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn away(&self, run: impl Fn(&mut Window, &mut App) + 'static, cx: &mut Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |_, _, window, cx| {
            cx.emit(DismissEvent);
            run(window, cx);
        })
    }

    fn desktop(&self, cx: &mut Context<Self>) -> Option<Div> {
        let h = host(cx)?;
        let d = h.desktop(cx);
        let mut right = None;
        let sub = match d {
            None => small(t("notes.desk.looking")),
            Some(d) if !d.found && !d.connected => small(mach("notes.desk.notOn")),
            Some(d) if d.connected => {
                right = Some(pill(if d.access { ai::mode() } else { Mode::Off }).into_any_element());
                let fresh = self.desk_at.is_some_and(|t| t.elapsed() < Duration::from_secs(600));
                let after = if !d.access { Some(t("notes.desk.accessOff")) } else { fresh.then(|| mach("notes.desk.reopen")) };
                let line = small(String::new()).flex().flex_wrap().gap_x(pt(4.0)).child(t("notes.desk.connected")).children(after.map(|a| format!("· {a}")));
                if d.access && fresh {
                    line
                } else {
                    let manage = self.away(move |window, cx| h.open_settings("claude", window, cx), cx);
                    line.child("·").child(link("desk-manage", t("notes.desk.manage")).on_click(manage))
                }
            }
            Some(d) => {
                let label = t(if self.connecting { "notes.desk.connecting" } else if d.access { "notes.desk.connect" } else { "notes.desk.connectDots" });
                right = Some(
                    div()
                        .id("desk-connect")
                        .flex()
                        .items_center()
                        .h(pt(26.0))
                        .px(pt(12.0))
                        .rounded(pt(5.0))
                        .border_1()
                        .border_color(c("accent"))
                        .bg(hand::wash(0.08))
                        .text_color(c("accent-soft"))
                        .text_size(pt(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .when(hand::own(), |b| b.border_color(transparent_black()).text_color(c("accent")).as_key())
                        .map(|b| if self.connecting { b.opacity(0.55) } else { b.cursor(shape::pointer()).hover(|s| if hand::own() { s.as_key_over() } else { s.bg(c("accent")).text_color(c("ink")) }).on_click(cx.listener(|card, _, window, cx| card.connect(window, cx))) })
                        .child(label)
                        .into_any_element(),
                );
                small(t(if d.access { "notes.desk.adds" } else { "notes.desk.alsoChats" }))
            }
        };
        let out = d.is_some_and(|d| !d.found && !d.connected);
        Some(parted(row(glyph::DESK, "Claude Desktop".into(), sub, right).when(out, |d| d.opacity(0.6))))
    }
}

fn pill(m: Mode) -> Div {
    if hand::own() {
        return div().flex_none().text_size(pt(11.0)).font_weight(FontWeight::BOLD).text_color(c(["txt3", "sky", "accent"][m as usize])).child(word("pill", m));
    }
    let p = div().flex().flex_none().items_center().h(pt(20.0)).px(pt(8.0)).rounded(pt(10.0)).border_1().text_size(pt(11.0)).font_weight(FontWeight::BOLD).child(word("pill", m));
    match m {
        Mode::Off => p.border_color(crate::line()).text_color(c("dim")),
        Mode::Read => p.border_color(transparent_black()).bg(hand::wash(0.16)).text_color(c("accent-soft")),
        Mode::Write => p.border_color(transparent_black()).bg(c("accent")).text_color(c("ink")),
    }
}

fn link(id: &'static str, label: String) -> Stateful<Div> {
    if hand::own() {
        return div().id(id).flex_none().text_color(c("sky")).cursor(shape::pointer()).hover(|s| s.text_color(hand::on())).role(Role::Button).aria_label(label.clone()).child(label);
    }
    div().id(id).flex_none().text_color(c("accent-soft")).cursor(shape::pointer()).hover(|s| s.text_color(c("hi")).underline()).role(Role::Button).aria_label(label.clone()).child(label)
}

/// Who can use the notes: an icon, a name with a line under it, and what they may do.
fn row(sign: char, name: String, sub: Div, right: Option<AnyElement>) -> Div {
    let icon = div().flex().flex_none().items_center().justify_center();
    let icon = if hand::own() {
        icon.text_color(c("sky")).child(glyph::sign(sign, 16.0))
    } else {
        icon.size(pt(32.0)).rounded(pt(8.0)).border_1().border_color(ca("accent", 0.25)).bg(ca("accent", 0.1)).text_color(c("accent-soft")).child(glyph::sign(sign, 15.0))
    };
    div()
        .flex()
        .items_center()
        .gap(pt(10.0))
        .py(pt(6.0))
        .child(icon)
        .child(div().flex_1().min_w_0().child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child(name)).child(sub))
        .children(right)
}

/// Small print.
fn small(s: String) -> Div {
    div().text_size(pt(12.0)).line_height(relative(1.35)).text_color(c("txt3")).child(s)
}

/// The title of a part of the card.
fn head(key: &str) -> Div {
    let (color, wide) = if hand::own() { ("amber", 0.04) } else { ("txt3", 0.12) };
    parted(div().mt(pt(14.0)).mb(pt(4.0)).pt(pt(12.0))).text_size(pt(11.0)).line_height(pt(11.0)).font_weight(FontWeight::BOLD).font_family(orbiterm_ui::mono()).text_color(c(color)).child(shape::spaced(&shape::upper(&t(key)), wide))
}

/// An AI asked for more than it may have.
fn asked_for((by, need, at): (String, String, f64)) -> Div {
    let need = if need == "read" { ("read", "pickRead") } else { ("write", "pickWrite") };
    div()
        .flex()
        .gap(pt(8.0))
        .mt(pt(10.0))
        .px(pt(10.0))
        .py(pt(8.0))
        .border_1()
        .border_color(hand::either(ca("accent", 0.35), c("warn")))
        .rounded(pt(6.0))
        .bg(hand::either(ca("accent", 0.12), transparent_black()))
        .child(div().w(pt(16.0)).flex_none().text_color(c(hand::either("accent", "warn"))).child(glyph::sign(glyph::SPARKLE, 14.0).line_height(pt(20.0))))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(tp(&format!("notes.ai.asked.{}", need.0), &[("by", &by)])))
                .child(small(tp(&format!("notes.ai.asked.{}", need.1), &[("time", &clock(at))])).line_height(relative(1.4))),
        )
}

/// The sign before a line of the list, in a column of its own.
fn mark(sign: char, size: f32, color: &'static str) -> Div {
    div().flex_none().w(pt(16.0)).text_color(c(color)).child(glyph::sign(sign, size).line_height(pt(18.0)))
}

/// What an AI may do with the notes now, and what it may not.
fn abilities(m: Mode) -> [Stateful<Div>; 4] {
    let allowed = |need: Mode| if need == Mode::Read { m != Mode::Off } else { m == Mode::Write };
    [("read", Mode::Read), ("edit", Mode::Write), ("create", Mode::Write), ("pin", Mode::Write)].map(|(what, need)| {
        let yes = allowed(need);
        let text = t(&format!("notes.ai.can.{what}"));
        div()
            .id(what)
            .role(Role::ListItem)
            .aria_label(format!("{text}{}", t(if yes { "notes.ai.can.allowed" } else { "notes.ai.can.notAllowed" })))
            .flex()
            .gap(pt(8.0))
            .py(pt(2.5))
            .text_color(c(if yes { "txt" } else { hand::either("dim", "txt3") }))
            .transition(motion::ms(200).calm())
            .child(mark(if yes { glyph::TICK } else { glyph::DASH }, hand::either(14.0, 16.0), if yes { "accent" } else { hand::either("faint", "txt3") }))
            .child(div().flex_1().min_w_0().child(text))
    })
}

/// How a note is hidden from them, with the picture of the button for it among the words.
fn how_to_hide() -> Div {
    let how = tp("notes.ai.hide.how", &[("icon", "\u{1}")]);
    let (before, after) = how.split_once('\u{1}').unwrap_or((&how, ""));
    let key = div().flex().flex_none().items_center().justify_center().size(pt(18.0)).mx(pt(2.0)).mt(pt(3.0)).border_1().border_color(crate::line()).rounded(pt(4.0)).text_color(c("hi")).when(hand::own(), |d| d.border_color(transparent_black()).text_color(c("txt")).as_key()).child(glyph::sign(glyph::EYE, 12.0));
    // (Words of their own, so the line breaks where it must and the key stays among them.)
    let words = |s: &str| s.split_whitespace().map(|w| div().mr(pt(4.0)).child(w.to_owned())).collect::<Vec<_>>();
    div().flex().flex_wrap().items_start().children(words(before)).child(key.mr(pt(5.5))).children(words(after))
}

/// A light that runs under the answer clicked, while the question is up.
fn waiting() -> AnyElement {
    if hand::own() {
        let line = div().absolute().left(relative(0.2)).right(relative(0.2)).bottom(pt(3.0)).h(px(1.0));
        return line.with_animation("ai-wait", Animation::new(Duration::from_secs(1)).repeat().with_max_fps(4.0), |d, t| if t < 0.5 { d.bg(c("amber")) } else { d }).into_any_element();
    }
    let line = div().absolute().left(relative(0.2)).right(relative(0.2)).bottom(pt(2.0)).h(pt(2.0)).rounded(pt(1.0)).overflow_hidden();
    line.with_animation("ai-wait", Animation::new(Duration::from_secs(1)).repeat().with_max_fps(30.0), |d, k| {
        let half = |from: f32, a: Hsla, b: Hsla| div().absolute().top_0().bottom_0().left(relative(from)).w(relative(0.5)).bg(linear_gradient(90.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0)));
        let (no, lit, at) = (ca("accent-soft", 0.0), c("accent-soft"), k * 2.0 - 1.0);
        d.child(half(at, no, lit)).child(half(at + 0.5, lit, no))
    })
    .into_any_element()
}

/// How the room is shared between the three answers: a third each, more for one whose words need it (they do in Turkish).
fn shares(window: &Window) -> [f32; 3] {
    let room = pt(360.0).min(window.viewport_size().width - pt(16.0)) - pt(40.0);
    let needs = MODES.map(|m| {
        let text = SharedString::from(word("seg", m));
        let run = TextRun { len: text.len(), font: Font { weight: FontWeight::SEMIBOLD, ..font(shape::sans()) }, color: c("ink"), background_color: None, underline: None, strikethrough: None };
        (window.text_system().shape_line(text, pt(12.5), &[run], None).width() + pt(8.0)) / room
    });
    let wide = |n: &f32| *n > 1.0 / 3.0;
    let (taken, others) = (needs.iter().filter(|n| wide(n)).sum::<f32>(), needs.iter().filter(|n| !wide(n)).count());
    needs.map(|n| if wide(&n) { n } else { (1.0 - taken) / others as f32 })
}

impl AiCard {
    /// The lit ground under the answer given, which slides there from the one before.
    fn thumb(&self, m: Mode, shares: [f32; 3]) -> AnyElement {
        const SLIDE: Duration = Duration::from_millis(300);
        let place = move |m: Mode| {
            let i = MODES.iter().position(|x| *x == m).unwrap_or(0);
            (shares[..i].iter().sum::<f32>(), shares[i])
        };
        let lit = div().absolute().top_0().bottom_0().left(relative(place(m).0)).w(relative(place(m).1)).rounded(pt(5.0)).bg(c("accent")).shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.45)).blur_radius(pt(12.0))]);
        match self.slid.filter(|(_, since)| since.elapsed() < SLIDE) {
            Some((was, _)) => lit
                .with_animation(("ai-thumb", was as usize * MODES.len() + m as usize), Animation::new(SLIDE).with_easing(ease::spring), move |d, k| {
                    let ((x, w), (to, wide)) = (place(was), place(m));
                    d.left(relative(x + (to - x) * k)).w(relative(w + (wide - w) * k))
                })
                .into_any_element(),
            None => lit.into_any_element(),
        }
    }

    /// The three answers beside each other.
    fn answers(&self, m: Mode, shares: [f32; 3], focused: bool, cx: &mut Context<Self>) -> [Stateful<Div>; 3] {
        std::array::from_fn(|i| {
            let to = MODES[i];
            let on = to == m;
            let label = word("seg", to);
            div()
                .id(to.name())
                .flex()
                .flex_none()
                .w(relative(shares[i]))
                .items_center()
                .justify_center()
                .h_full()
                .rounded(pt(5.0))
                .text_size(pt(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .cursor(shape::pointer())
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .relative()
                .transition(motion::ms(200).only(&[Fading::Text]))
                .map(|d| match (on, hand::own()) {
                    (true, true) => d.as_chosen(),
                    (false, true) => d.text_color(c("txt2")).hover(|s| s.text_color(hand::on())),
                    (true, false) => d.text_color(c("ink")),
                    (false, false) => d.text_color(c("txt3")).hover(|s| s.text_color(c("hi"))),
                })
                .when(self.picked == Some(to), |d| d.child(waiting()))
                .when(focused && self.at == to, |d| d.shadow(vec![BoxShadow::new(px(0.0), px(0.0), hand::either(c("hi"), hand::on())).spread_radius(pt(hand::either(1.5, 1.0))).inset()]))
                .on_click(cx.listener(move |card, _, window, cx| card.pick(to, window, cx)))
                .child(label)
        })
    }

    /// The last thing an AI did, which opens its note.
    fn last(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let l = state::library(cx)?;
        let a = l.last_ai_note()?;
        let key = match a.kind.as_str() {
            "create" => "notes.ai.last.create",
            "pin" => "notes.ai.last.pin",
            _ => "notes.ai.last.edit",
        };
        let text = tp(key, &[("by", &a.by), ("name", &l.name_of(&a.id)?), ("time", &clock(a.at))]);
        let id = a.id;
        Some(
            div()
                .id("ai-last")
                .flex()
                .flex_grow(1.0)
                .flex_shrink(1.0)
                .flex_basis(pt(224.0))
                .min_w_0()
                .gap(pt(4.0))
                .cursor(shape::pointer())
                .role(Role::Button)
                .aria_label(text.clone())
                .text_color(c("txt3"))
                .hover(|s| s.text_color(hand::either(c("hi"), hand::on())))
                .on_click(self.away(move |_, cx| window::show(&id, cx), cx))
                .child(div().flex_none().text_color(c(hand::either("accent", "amber"))).child(glyph::sign(glyph::SPARKLE, hand::either(12.0, 16.0)).line_height(relative(1.4))))
                .child(div().flex_1().min_w_0().child(text)),
        )
    }
}

impl Render for AiCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = ai::mode();
        let asked = state::global(cx).and_then(|n| n.read(cx).asked.clone());
        let focused = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let shares = shares(window);
        let secrets = format!("{}{}", t("notes.ai.secrets"), if m == Mode::Write { format!(" {}", t("notes.ai.undoAll")) } else { String::new() });
        let tools = if self.tools.is_empty() { mach("notes.ai.tools.none") } else { crate::and_list(&self.tools) };
        let hidden = if self.hidden > 0 { tp("notes.ai.hidden_count", &[("count", &self.hidden.to_string())]) } else { t("notes.ai.hidden_none") };
        let (answers, last) = (self.answers(m, shares, focused, cx), self.last(cx));
        let privacy = host(cx).map(|h| link("ai-privacy", t("notes.ai.privacy")).ml_auto().on_click(self.away(move |window, cx| h.open_settings("privacy", window, cx), cx)));
        let desktop = self.desktop(cx);

        let light = vec![BoxShadow::new(px(0.0), pt(16.0), black().opacity(0.6)).blur_radius(pt(44.0)), BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.18)).blur_radius(pt(22.0))];
        div()
            .id("notes-ai-card")
            .occlude()
            .track_focus(&self.focus)
            .key_context("NotesAi")
            .role(Role::Dialog)
            .aria_label(t("notes.ai.title"))
            .on_key_down(cx.listener(|card, ev: &KeyDownEvent, window, cx| {
                let i = MODES.iter().position(|m| *m == card.at).unwrap_or(0);
                match ev.keystroke.key.as_str() {
                    "left" => card.at = MODES[i.saturating_sub(1)],
                    "right" => card.at = MODES[(i + 1).min(2)],
                    "home" => card.at = MODES[0],
                    "end" => card.at = MODES[2],
                    "enter" | "space" => card.pick(card.at, window, cx),
                    "escape" => cx.emit(DismissEvent),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down_out(cx.listener(|card, _, _, cx| {
                // (The question over the window is answered with a press too.)
                if card.picked.is_none() && !card.connecting {
                    cx.emit(DismissEvent);
                }
            }))
            .flex()
            .flex_col()
            .w_full()
            .max_h(relative(1.0))
            .overflow_y_scroll()
            .scroll_bar(orbiterm_ui::scroll::slim())
            .px(pt(16.0))
            .pt(pt(14.0))
            .pb(pt(12.0))
            .rounded(pt(10.0))
            .border_1()
            .border_color(hand::rim(0.45))
            .bg(crate::pop::ground())
            .shadow(light)
            .as_float()
            .text_size(pt(hand::either(13.0, 12.0)))
            .line_height(relative(1.4))
            .text_color(c("txt"))
            .font_family(shape::sans())
            .font_weight(FontWeight::NORMAL)
            .whitespace_normal()
            .child(div().text_size(pt(hand::either(15.0, 13.0))).line_height(relative(1.3)).font_weight(FontWeight(650.0)).text_color(hand::heading(c("hi"))).child(t("notes.ai.title")))
            .children(asked.map(asked_for))
            .child(div().mt(pt(12.0)).mb(pt(7.0)).text_color(c("txt2")).child(t("notes.ai.question")))
            .child(
                div().flex_none().h(pt(28.0)).p(pt(hand::either(2.0, 0.0))).border_1().border_color(hand::rim(0.45)).rounded(pt(7.0)).as_field().child(div().relative().flex().size_full().children((!hand::own()).then(|| self.thumb(m, shares))).children(answers)),
            )
            .when(!self.say.is_empty(), |d| d.child(div().id("ai-say").role(Role::Status).aria_label(self.say.clone()).mt(pt(6.0)).min_h(pt(16.0)).text_size(pt(12.0)).text_color(c(hand::either("accent-soft", "amber"))).child(self.say.clone())))
            .child(
                div()
                    .mt(pt(10.0))
                    .child(div().id("ai-can").role(Role::List).aria_label(t("notes.ai.canNow")).children(abilities(m)))
                    .child(
                        div()
                            .flex()
                            .gap(pt(8.0))
                            .mt(pt(4.0))
                            .py(pt(2.5))
                            .child(mark(glyph::PADLOCK, 13.0, "txt3"))
                            .child(small(secrets).line_height(relative(1.4)).flex_1().min_w_0()),
                    ),
            )
            .child(head("notes.ai.who"))
            .child(row(glyph::TERMINAL, t("notes.ai.terminals"), small(tools), Some(pill(m).into_any_element())))
            .children(desktop)
            .child(head("notes.ai.hide.title"))
            .child(how_to_hide())
            .child(small(format!("{} {hidden}", t("notes.ai.hide.rule"))).line_height(relative(1.4)).mt(pt(2.0)))
            .when(last.is_some() || privacy.is_some(), |d| {
                d.child(parted(div().flex().flex_wrap().items_center().gap_x(pt(12.0)).gap_y(pt(6.0)).mt(pt(12.0)).pt(pt(10.0))).text_size(pt(12.0)).children(last).children(privacy))
            })
            .with_animation("notes-ai-in", Animation::new(Duration::from_millis(180)).with_easing(crate::pop::out), |d, k| d.opacity(k))
            .backdrop(16.0, 1.4, pt(10.0))
    }
}

// ---------- the first word about it ----------

const HINT: &str = "notes.aiHint";

/// The card that tells about AI and notes is no longer needed.
pub(crate) fn hint_done() {
    if hint().get("done").is_none() {
        orbiterm_base::prefs::set(HINT, serde_json::json!({ "done": true }));
    }
}

fn hint() -> serde_json::Map<String, serde_json::Value> {
    orbiterm_base::prefs::get(HINT).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// Whether to show it now: until it is answered, on three days at most. Counts today.
pub(crate) fn hint_today() -> bool {
    let was = hint();
    if was.contains_key("done") {
        return false;
    }
    let mut days: Vec<serde_json::Value> = was.get("days").and_then(|d| d.as_array().cloned()).unwrap_or_default();
    let today = serde_json::Value::from(orbiterm_ui::fmt::date(now_ms()));
    if !days.contains(&today) {
        if days.len() >= 3 {
            hint_done();
            return false;
        }
        days.push(today);
        orbiterm_base::prefs::set(HINT, serde_json::json!({ "days": days }));
    }
    true
}

pub(crate) fn hint_card(narrow: bool, yes: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, no: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    let words = div()
        .min_w_0()
        .font_family(shape::sans())
        .child(div().text_size(pt(13.0)).line_height(relative(1.3)).font_weight(FontWeight(650.0)).text_color(c(hand::either("hi", "amber"))).child(t("notes.ai.hint.title")))
        .child(div().mt(pt(2.0)).text_size(pt(12.0)).line_height(relative(1.45)).text_color(c("txt2")).child(t("notes.ai.hint.body")));
    let later = div()
        .id("ai-hint-no")
        .flex()
        .items_center()
        .h(pt(24.0))
        .px(pt(6.0))
        .text_color(c("txt3"))
        .cursor(shape::pointer())
        .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.text_color(c("hi")).underline() })
        .role(Role::Button)
        .aria_label(t("notes.ai.hint.no"))
        .on_click(no)
        .child(t("notes.ai.hint.no"));
    let answers = div().flex().flex_none().items_center().gap(pt(8.0)).child(crate::topbtn("ai-hint-yes", t("notes.ai.hint.yes"), true).h(pt(24.0)).on_click(yes)).child(later);
    div()
        .id("notes-ai-hint")
        .role(Role::Note)
        .aria_label(t("notes.ai.hint.title"))
        .flex()
        .flex_none()
        .gap(pt(12.0))
        .px(pt(12.0))
        .py(pt(10.0))
        .border_1()
        .border_color(hand::either(ca("accent", 0.35), crate::hair()))
        .rounded(pt(6.0))
        .when(!hand::own(), |d| d.bg(linear_gradient(100.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.02), 0.78))))
        .child(orb())
        .map(|d| {
            // In a narrow page the answers go under the words.
            if narrow {
                d.items_start().child(words.flex_1().child(answers.mt(pt(12.0))))
            } else {
                d.items_center().child(words.flex_1()).child(answers)
            }
        })
        .with_animation("notes-ai-hint-in", Animation::new(Duration::from_millis(220)).with_easing(crate::pop::out), |d, k| d.relative().top(pt(-4.0 * (1.0 - k))).opacity(k))
        .into_any_element()
}

/// The glowing ball the hint's sparkle is in.
fn orb() -> Div {
    if hand::own() {
        return div().flex_none().text_color(c("amber")).child(glyph::sign(glyph::SPARKLE_FULL, 24.0));
    }
    let stop = |at: &str, color: Hsla, a: f32| {
        let c = color.to_rgb();
        format!(r#"<stop offset="{at}" stop-color="rgb({},{},{})" stop-opacity="{a}"/>"#, (c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8)
    };
    // (css reaches to the farthest corner: 27.63 px from the middle, which is at 50 % 42 %.)
    let ball = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108" viewBox="0 0 36 36"><defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="18" cy="15.12" r="27.63">{}{}{}</radialGradient></defs><circle cx="18" cy="18" r="18" fill="url(#g)"/></svg>"##,
        stop("0", c("accent-soft"), 0.95),
        stop(".42", c("accent"), 0.62),
        stop(".72", c("accent"), 0.0),
    );
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(36.0))
        .text_color(c("ink"))
        .child(img(std::sync::Arc::new(Image::from_bytes(ImageFormat::Svg, ball.into_bytes()))).absolute().inset_0().size_full())
        .child(glyph::sign(glyph::SPARKLE_FULL, 16.0).relative())
}
