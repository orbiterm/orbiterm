//! The staging builds' test strips above the leaderboard (fire-test.js and social-test.js): the flames of the cards, a friend's
//! line in the feed, the goal's moment, a head to head, an attack on yourself. Hidden, and the board as users see it, until
//! Option-Shift-T (Alt-Shift-T on Windows) shows them; the same keys hide them again. A release build has none of it.

use crate::common::{self as cm, u};
use crate::leaderboard::Leaderboard;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_cloud::client::STAGING;
use orbiterm_ui::online;
use orbiterm_ui::shape::{pointer, spaced};
use orbiterm_ui::{c, ca, layer};
use orbiterm_ui_messages::store::Messages;
use orbiterm_ui_moments::Moments;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const SHOWN: &str = "staging-tests";
static GOAL: AtomicBool = AtomicBool::new(false);

/// The strips are on show.
pub fn shown() -> bool {
    STAGING && prefs::string(SHOWN).as_deref() == Some("1")
}

/// Once, at the start: the keys that show and hide the strips, from any page.
pub fn init(cx: &mut App) {
    if !STAGING {
        return;
    }
    cx.observe_keystrokes(|ev, _, cx| {
        let k = &ev.keystroke;
        if k.modifiers.alt && k.modifiers.shift && !k.modifiers.control && !k.modifiers.platform && k.key == "t" {
            prefs::set(SHOWN, if shown() { "0" } else { "1" });
            crate::leaderboard::redraw(cx);
        }
    })
    .detach();
}

fn saved(file: &str, field: &str, default: &str) -> String {
    prefs::get(file).and_then(|v| v.get(field).and_then(Value::as_str).map(str::to_owned)).unwrap_or_else(|| default.into())
}

fn keep(file: &str, field: &str, value: &str) {
    prefs::set(file, json!({ field: value }));
}

/// A head to head made up (social-test.js h2hDemo): a friend's page and card show it in place of the server's.
pub fn h2h_demo() -> bool {
    shown() && saved("social-test", "h2h", "real") == "demo"
}

/// The made-up head to head.
pub fn h2h_data() -> Value {
    json!({ "you": 3, "them": 1, "week": { "you": 1270, "them": 850 } })
}

/// The goal's moment is asked for now (the strip's PLAY), until the board is read again.
pub fn goal_now() -> bool {
    shown() && GOAL.load(Ordering::Relaxed)
}

pub fn goal_set(on: bool) {
    GOAL.store(on, Ordering::Relaxed);
}

/// The flame tier a card shows: the server's, unless the strip makes them up. `i`: the card's place in its list, first = 0.
pub fn tier(real: i64, i: i64) -> i64 {
    if !shown() {
        return real;
    }
    match saved("fire-test", "cards", "real").as_str() {
        "mix" => [2, 1, 0][i.rem_euclid(3) as usize],
        "all1" => 1,
        "all2" => 2,
        _ => real,
    }
}

type Label = &'static str;

/// One choice of a strip: `strip` is the file its pick is kept in (none: a plain button).
fn seg(cx: &mut Context<Leaderboard>, key: Label, items: &[(Label, Label, bool)]) -> Div {
    div().flex().flex_none().overflow_hidden().rounded(u(6.0)).border_1().border_color(ca("accent", 0.45)).children(items.iter().map(|&(val, label, on)| {
        div()
            .id(SharedString::from(format!("st-{key}-{val}")))
            .flex()
            .items_center()
            .justify_center()
            .h(u(26.0))
            .px(u(12.0))
            .cursor(pointer())
            .font_weight(FontWeight::BOLD)
            .text_color(if on { c("ink") } else { c("dim") })
            .when(on, |d| d.bg(c("accent")))
            .when(!on, |d| d.hover(|s| s.text_color(c("hi")).bg(ca("accent", 0.16))))
            .child(spaced(label, 0.12, u(11.0)))
            .on_click(cx.listener(move |_, _, _, cx| {
                act(key, val, cx);
                cx.notify();
            }))
    }))
}

fn row(title: Label, dotted: bool, groups: Vec<(Label, Div)>) -> Div {
    let _ = dotted;
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(u(8.0))
        .px(u(8.0))
        .py(u(6.0))
        .rounded(u(6.0))
        .border_1()
        .border_dashed()
        .border_color(ca("accent", 0.45))
        .text_color(c("dim"))
        .text_size(u(11.0))
        .line_height(relative(1.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(div().text_color(c("accent")).child(spaced(title, 0.06, u(11.0))))
        .children(groups.into_iter().flat_map(|(name, buttons)| [div().child(name), buttons]))
}

/// The strips above the board: the fire test's, then the social test's.
pub fn strips(cx: &mut Context<Leaderboard>) -> Option<Div> {
    if !shown() {
        return None;
    }
    let cards = saved("fire-test", "cards", "real");
    let h2h = saved("social-test", "h2h", "real");
    let fire = row("FIRE TEST · staging", false, vec![
        ("cards", seg(cx, "cards", &[("real", "REAL", cards == "real"), ("mix", "MIX", cards == "mix"), ("all1", "ALL 1", cards == "all1"), ("all2", "ALL 2", cards == "all2")])),
        ("edges", seg(cx, "edges", &[("1", "▶ 1", false), ("2", "▶ 2", false)])),
    ]);
    let social = row("SOCIAL TEST · staging", true, vec![
        ("feed", seg(cx, "feed", &[("badge", "BADGE", false), ("top", "#1", false), ("goal", "GOAL", false), ("fire", "FIRE", false), ("fire2", "HOTTEST", false), ("fires", "7 ON FIRE", false), ("all", "×6", false)])),
        ("goal", seg(cx, "goal", &[("play", "▶ PLAY", false)])),
        ("head to head", seg(cx, "h2h", &[("real", "REAL", h2h == "real"), ("demo", "DEMO", h2h == "demo")])),
        ("attack", seg(cx, "attack", &[("preview", "👁 PREVIEW ATTACK", false), ("me", "🚀 ATTACK ME", false), ("reset", "↺ RESET ATTACK LIMITS", false)])),
        ("nudge", seg(cx, "nudge", &[("reset", "↺ RESET NUDGE", false)])),
    ]);
    Some(div().flex().flex_none().flex_col().gap(u(6.0)).px(crate::common::r(1.0)).pt(crate::common::r(0.75)).font_family(cm::sans()).child(fire).child(social))
}

fn say(text: impl Into<SharedString>, cx: &mut App) {
    layer::toast(text, cx);
}

/// A click on a button of a strip: true when the board is to be drawn again.
fn act(key: &str, val: &'static str, cx: &mut Context<Leaderboard>) -> bool {
    match key {
        "cards" => {
            keep("fire-test", "cards", val);
            true
        }
        "edges" => {
            let n: i64 = val.parse().unwrap_or(1);
            let ask = online::ask(cx, move |client| client.post::<Value>("v1/leaderboard/fire-test", &json!({ "fire": n })));
            cx.spawn(async move |_, _| drop(ask.await)).detach();
            false
        }
        "feed" => {
            let (on, dnd) = Messages::global(cx).map_or((true, false), |m| {
                let m = m.read(cx);
                (m.raw()["me"]["prefs"]["feed"].as_bool().unwrap_or(true), m.dnd())
            });
            if !on || dnd {
                say(if !on { "test: announcements are off (Settings › General)" } else { "test: do not disturb hides the feed" }, cx);
                return false;
            }
            let kinds: Vec<&'static str> = if val == "all" { vec!["badge", "top", "fire", "fire2", "fires", "goal"] } else { vec![val] };
            let many = kinds.len();
            let ask = online::ask(cx, move |client| {
                let mut last = Err(orbiterm_cloud::client::ApiError::offline());
                for kind in kinds {
                    last = client.post::<Value>("v1/leaderboard/dev/feed", &json!({ "kind": kind }));
                }
                last
            });
            cx.spawn(async move |_, cx| {
                let text = match ask.await {
                    Ok(_) if many > 1 => format!("{many} test lines sent · see the top left"),
                    Ok(_) => "test line sent · see the top left".to_owned(),
                    Err(e) => format!("test: {}", e.code),
                };
                cx.update(|cx| say(text, cx));
            })
            .detach();
            false
        }
        "attack" => {
            match val {
                "preview" => {
                    if let Some(m) = Moments::global(cx) {
                        m.update(cx, |m, cx| m.preview_attack(cx));
                    }
                }
                "me" => {
                    say("🚀 test attack on its way · watch your screen", cx);
                    let dnd = Messages::global(cx).is_some_and(|m| m.read(cx).dnd());
                    cx.spawn(async move |_, cx| {
                        cx.background_executor().timer(Duration::from_millis(700)).await;
                        let ask = cx.update(|cx| online::ask(cx, |client| client.post::<Value>("v1/friends/dev/attack", &json!({}))));
                        let text = match ask.await {
                            Err(e) => Some(format!("test: {}", e.code)),
                            Ok(r) if r["fired"].as_bool() != Some(true) => Some(match r["why"].as_str() {
                                Some("off") => "test: spaceship attacks are off (Settings › Privacy)".to_owned(),
                                why => format!("test: {}", why.unwrap_or("not fired")),
                            }),
                            Ok(_) if dnd => Some("test: on do not disturb, so it is let go".to_owned()),
                            Ok(_) => None,
                        };
                        if let Some(text) = text {
                            cx.update(|cx| say(text, cx));
                        }
                    })
                    .detach();
                }
                _ => reset("v1/friends/attack/reset", cx, |r| {
                    let n = |k: &str| r[k].as_i64().unwrap_or(0);
                    format!("attack limits reset · {} attacks, {} cooldowns, shields and revenge cleared", n("attacksCleared"), n("cooldownsCleared"))
                }),
            }
            false
        }
        "nudge" => {
            reset("v1/friends/nudge/reset", cx, |_| "nudge reset · limits cleared".to_owned());
            false
        }
        "goal" => {
            goal_set(true);
            cx.defer(crate::leaderboard::Leaderboard::play_goal);
            true
        }
        _ => {
            keep("social-test", "h2h", val);
            true
        }
    }
}

/// A route that clears the limits you are in, then the friends list is asked again so each button has the state the API now has.
fn reset(path: &'static str, cx: &mut Context<Leaderboard>, said: impl FnOnce(&Value) -> String + 'static) {
    let ask = online::ask(cx, move |client| client.post::<Value>(path, &json!({})));
    cx.spawn(async move |_, cx| {
        let text = match ask.await {
            Ok(r) if r["reset"].as_bool() == Some(true) => {
                cx.update(|cx| {
                    if let Some(m) = Messages::global(cx) {
                        m.update(cx, |m, cx| m.load(cx));
                    }
                });
                said(&r)
            }
            Ok(r) => format!("test: {}", r["error"].as_str().unwrap_or("reset failed")),
            Err(e) => format!("test: {}", e.code),
        };
        cx.update(|cx| say(text, cx));
    })
    .detach();
}
