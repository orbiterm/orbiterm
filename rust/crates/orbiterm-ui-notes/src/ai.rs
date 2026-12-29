//! What AI may do with the notes: the board's chip, the card under it and the questions before it gets more.

use crate::aibar::clock;
use crate::host::host;
use crate::state::{self, NotesEvent};
use crate::trust::{mach, popover};
use crate::{c, ca, glyph, pt, window};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, now_ms, t, tp};
use orbiterm_notes::ai::{self, Mode, TOOLS};
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::{ask, icons, shape};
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

/// "A", "A and B", "A, B, and C".
fn and_list(items: &[&str]) -> String {
    let and = if i18n::lang() == "tr" { "ve" } else { "and" };
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [a, b] => format!("{a} {and} {b}"),
        [rest @ .., last] => format!("{}{} {and} {last}", rest.join(", "), if i18n::lang() == "tr" { "" } else { "," }),
    }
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
    div()
        .id("notes-ai")
        .relative()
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
        .whitespace_nowrap()
        .cursor(shape::pointer())
        .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
        .role(Role::Button)
        .aria_label(label)
        .aria_expanded(open)
        .tooltip(orbiterm_ui::tip(tip))
        .child(crate::panel::svg_icon(glyph::SPARK, 14.0, if m == Mode::Write { c("accent") } else { ink }))
        .child(word("chip", m))
        .when(asked.is_some(), |d| d.child(div().absolute().top(pt(-4.0)).right(pt(-4.0)).size(pt(8.0)).rounded_full().bg(c("accent")).border(px(1.0)).border_color(c("panel"))))
}

/// The card under the chip.
pub(crate) struct AiCard {
    focus: FocusHandle,
    say: String,
    /// The answer clicked, while the question is up.
    picked: Option<Mode>,
    /// The answer the arrows are on.
    at: Mode,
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
        let small = |s: String| div().text_size(pt(12.0)).line_height(pt(16.0)).text_color(c("txt3")).child(s);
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
                        .bg(ca("accent", 0.08))
                        .text_color(c("accent-soft"))
                        .text_size(pt(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .map(|b| if self.connecting { b.opacity(0.55) } else { b.cursor(shape::pointer()).hover(|s| s.bg(c("accent")).text_color(c("ink"))).on_click(cx.listener(|card, _, window, cx| card.connect(window, cx))) })
                        .child(label)
                        .into_any_element(),
                );
                small(t(if d.access { "notes.desk.adds" } else { "notes.desk.alsoChats" }))
            }
        };
        let out = d.is_some_and(|d| !d.found && !d.connected);
        Some(row(glyph::DESK, "Claude Desktop".into(), sub, right).when(out, |d| d.opacity(0.6)).border_t_1().border_color(crate::hair()))
    }
}

fn pill(m: Mode) -> Div {
    let p = div().flex().flex_none().items_center().h(pt(20.0)).px(pt(8.0)).rounded(pt(10.0)).border_1().text_size(pt(11.0)).font_weight(FontWeight::BOLD).child(word("pill", m));
    match m {
        Mode::Off => p.border_color(crate::line()).text_color(c("dim")),
        Mode::Read => p.border_color(transparent_black()).bg(ca("accent", 0.16)).text_color(c("accent-soft")),
        Mode::Write => p.border_color(transparent_black()).bg(c("accent")).text_color(c("ink")),
    }
}

fn link(id: &'static str, label: String) -> Stateful<Div> {
    div().id(id).flex_none().text_color(c("accent-soft")).cursor(shape::pointer()).hover(|s| s.text_color(c("hi")).underline()).role(Role::Button).aria_label(label.clone()).child(label)
}

/// Who can use the notes: an icon, a name with a line under it, and what they may do.
fn row(svg: &'static str, name: String, sub: Div, right: Option<AnyElement>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(pt(10.0))
        .py(pt(6.0))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(pt(32.0))
                .rounded(pt(8.0))
                .border_1()
                .border_color(ca("accent", 0.25))
                .bg(ca("accent", 0.1))
                .child(crate::panel::svg_icon(svg, 15.0, c("accent-soft"))),
        )
        .child(div().flex_1().min_w_0().child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(name)).child(sub))
        .children(right)
}

impl Render for AiCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = ai::mode();
        let lib = state::library(cx);
        let asked = state::global(cx).and_then(|n| n.read(cx).asked.clone());
        let focused = self.focus.is_focused(window);
        let allowed = |need: Mode| if need == Mode::Read { m != Mode::Off } else { m == Mode::Write };
        let small = |s: String| div().text_size(pt(12.0)).line_height(pt(16.0)).text_color(c("txt3")).child(s);
        let icon = crate::panel::svg_icon;
        let head = |key: &str| div().mt(pt(14.0)).mb(pt(4.0)).pt(pt(12.0)).border_t_1().border_color(crate::hair()).text_size(pt(11.0)).line_height(pt(13.0)).font_weight(FontWeight::BOLD).font_family(orbiterm_ui::mono()).text_color(c("txt3")).child(shape::upper(&t(key)));

        let banner = asked.map(|(by, need, at)| {
            let need = if need == "read" { ("read", "pickRead") } else { ("write", "pickWrite") };
            div()
                .flex()
                .gap(pt(8.0))
                .mt(pt(10.0))
                .px(pt(10.0))
                .py(pt(8.0))
                .border_1()
                .border_color(ca("accent", 0.35))
                .rounded(pt(6.0))
                .bg(ca("accent", 0.12))
                .child(icon(glyph::SPARK, 14.0, c("accent")).mt(pt(3.0)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(tp(&format!("notes.ai.asked.{}", need.0), &[("by", &by)])))
                        .child(small(tp(&format!("notes.ai.asked.{}", need.1), &[("time", &clock(at))]))),
                )
        });

        let answers = MODES.map(|to| {
            let on = to == m;
            let label = word("seg", to);
            div()
                .id(to.name())
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .px(pt(4.0))
                .h_full()
                .rounded(pt(5.0))
                .text_size(pt(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .cursor(shape::pointer())
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .map(|d| if on { d.bg(c("accent")).text_color(c("ink")) } else { d.text_color(c("txt3")).hover(|s| s.text_color(c("hi"))) })
                .when(self.picked == Some(to), |d| d.opacity(0.6))
                .when(focused && self.at == to, |d| d.border_1().border_color(c("hi")))
                .on_click(cx.listener(move |card, _, window, cx| card.pick(to, window, cx)))
                .child(label)
        });

        let can = [("read", Mode::Read), ("edit", Mode::Write), ("create", Mode::Write), ("pin", Mode::Write)].map(|(what, need)| {
            let yes = allowed(need);
            let text = t(&format!("notes.ai.can.{what}"));
            div()
                .id(what)
                .role(Role::ListItem)
                .aria_label(format!("{text}{}", t(if yes { "notes.ai.can.allowed" } else { "notes.ai.can.notAllowed" })))
                .flex()
                .items_center()
                .gap(pt(8.0))
                .py(pt(2.5))
                .text_color(c(if yes { "txt" } else { "dim" }))
                .child(div().flex().justify_center().w(pt(16.0)).child(if yes { icon(glyph::CHECK, 12.0, c("accent")).into_any_element() } else { div().w(pt(8.0)).h(px(1.0)).bg(c("faint")).into_any_element() }))
                .child(text)
        });
        let secrets = format!("{}{}", t("notes.ai.secrets"), if m == Mode::Write { format!(" {}", t("notes.ai.undoAll")) } else { String::new() });
        let tools = if self.tools.is_empty() { mach("notes.ai.tools.none") } else { and_list(&self.tools) };

        let how = tp("notes.ai.hide.how", &[("icon", "\u{1}")]);
        let (before, after) = how.split_once('\u{1}').unwrap_or((&how, ""));
        let key = div().flex().flex_none().items_center().justify_center().size(pt(18.0)).mx(pt(2.0)).border_1().border_color(crate::line()).rounded(pt(4.0)).child(icon(glyph::EYE, 12.0, c("hi")));
        // (Words of their own, so the line breaks where it must and the key stays among them.)
        let words = |s: &str| s.split_whitespace().map(|w| div().mr(pt(4.0)).child(w.to_owned())).collect::<Vec<_>>();
        let hidden = if self.hidden > 0 { tp("notes.ai.hidden_count", &[("count", &self.hidden.to_string())]) } else { t("notes.ai.hidden_none") };

        let last = lib.and_then(|l| {
            let a = l.last_ai_note()?;
            let key = match a.kind.as_str() {
                "create" => "notes.ai.last.create",
                "pin" => "notes.ai.last.pin",
                _ => "notes.ai.last.edit",
            };
            let text = tp(key, &[("by", &a.by), ("name", &l.name_of(&a.id)?), ("time", &clock(a.at))]);
            Some((a.id, text))
        });
        let last = last.map(|(id, text)| {
            div()
                .id("ai-last")
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(pt(4.0))
                .cursor(shape::pointer())
                .role(Role::Button)
                .aria_label(text.clone())
                .text_color(c("txt3"))
                .hover(|s| s.text_color(c("hi")))
                .on_click(self.away(move |_, cx| window::show(&id, cx), cx))
                .child(icon(glyph::SPARK, 12.0, c("accent")))
                .child(orbiterm_ui::one_line(text))
        });
        let privacy = host(cx).map(|h| link("ai-privacy", t("notes.ai.privacy")).ml_auto().on_click(self.away(move |window, cx| h.open_settings("privacy", window, cx), cx)));
        let desktop = self.desktop(cx);

        popover()
            .id("notes-ai-card")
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
            .w(pt(360.0))
            .max_h(relative(0.92))
            .overflow_y_scroll()
            .px(pt(16.0))
            .pt(pt(14.0))
            .pb(pt(12.0))
            .rounded(pt(10.0))
            .border_color(ca("accent", 0.45))
            .text_size(pt(13.0))
            .line_height(pt(18.0))
            .text_color(c("txt"))
            .font_family(orbiterm_ui::shape::sans())
            .child(div().text_size(pt(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(t("notes.ai.title")))
            .children(banner)
            .child(div().mt(pt(12.0)).mb(pt(7.0)).text_color(c("txt2")).child(t("notes.ai.question")))
            .child(div().flex().h(pt(28.0)).p(px(2.0)).border_1().border_color(ca("accent", 0.45)).rounded(pt(7.0)).children(answers))
            .when(!self.say.is_empty(), |d| d.child(div().id("ai-say").role(Role::Status).aria_label(self.say.clone()).mt(pt(6.0)).text_size(pt(12.0)).text_color(c("accent-soft")).child(self.say.clone())))
            .child(
                div()
                    .mt(pt(10.0))
                    .child(div().id("ai-can").role(Role::List).aria_label(t("notes.ai.canNow")).children(can))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(pt(8.0))
                            .mt(pt(4.0))
                            .child(div().flex().flex_none().justify_center().w(pt(16.0)).child(icon(glyph::LOCK, 13.0, c("txt3"))))
                            .child(small(secrets).min_w_0()),
                    ),
            )
            .child(head("notes.ai.who"))
            .child(row(icons::TERMINAL, t("notes.ai.terminals"), small(tools), Some(pill(m).into_any_element())))
            .children(desktop)
            .child(head("notes.ai.hide.title"))
            .child(div().flex().flex_wrap().items_center().mt(pt(4.0)).children(words(before)).child(key.mr(pt(6.0))).children(words(after)))
            .child(small(format!("{} {hidden}", t("notes.ai.hide.rule"))).mt(pt(2.0)))
            .when(last.is_some() || privacy.is_some(), |d| {
                d.child(div().flex().items_center().gap(pt(12.0)).mt(pt(12.0)).pt(pt(10.0)).border_t_1().border_color(crate::hair()).text_size(pt(12.0)).children(last).children(privacy))
            })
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

pub(crate) fn hint_card(yes: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, no: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id("notes-ai-hint")
        .role(Role::Note)
        .aria_label(t("notes.ai.hint.title"))
        .flex()
        .flex_none()
        .items_center()
        .gap(pt(12.0))
        .px(pt(12.0))
        .py(pt(10.0))
        .border_1()
        .border_color(ca("accent", 0.35))
        .rounded(pt(6.0))
        .bg(linear_gradient(100.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.04), 0.55)))
        .child(div().flex().flex_none().items_center().justify_center().size(pt(36.0)).rounded_full().bg(ca("accent", 0.7)).child(crate::panel::svg_icon(glyph::SPARK, 16.0, c("ink"))))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family(orbiterm_ui::shape::sans())
                .child(div().text_size(pt(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(t("notes.ai.hint.title")))
                .child(div().mt(pt(2.0)).text_size(pt(12.0)).line_height(pt(17.4)).text_color(c("txt2")).child(t("notes.ai.hint.body"))),
        )
        .child(orbiterm_ui::controls::button("ai-hint-yes", t("notes.ai.hint.yes"), orbiterm_ui::controls::Look::Main).on_click(yes))
        .child(
            div()
                .id("ai-hint-no")
                .px(pt(6.0))
                .text_color(c("txt3"))
                .cursor(shape::pointer())
                .hover(|s| s.text_color(c("hi")).underline())
                .role(Role::Button)
                .aria_label(t("notes.ai.hint.no"))
                .on_click(no)
                .child(t("notes.ai.hint.no")),
        )
}
