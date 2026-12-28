//! Draws the leaderboard, the ORB chip and popover and the level chip to PNG files with made-up data:
//! `shot_board <out-dir> <width> <height>` (THEME=<id>, LANG_CODE=en|tr).

#![allow(clippy::needless_range_loop)]
#[path = "harness/mod.rs"]
mod harness;

use chrono::{Datelike, Local};
use gpui::prelude::*;
use gpui::*;
use orbiterm_cloud::orbs::Orb;
use orbiterm_cloud::xp::Xp;
use orbiterm_ui_profile::leaderboard::Leaderboard;
use orbiterm_ui_profile::level::{LevelChip, Me};
use orbiterm_ui_profile::orb::OrbChip;
use serde_json::{Value, json};

struct Switch {
    views: Vec<AnyView>,
    at: usize,
}

impl Render for Switch {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.views[self.at].clone())
    }
}

const NAMES: [&str; 16] = ["owen watts", "Mira", "kahraman", "ByteWitch", "Atlas", "lune", "Dr. Pipe", "sleepyfox", "Orbit", "Zed", "nova", "quark", "Tomás", "ayşe", "Yuki", "Faruk"];

fn today() -> chrono::NaiveDate {
    Local::now().date_naive()
}

fn board(mode: &str, friends: bool) -> Value {
    let day = today();
    let monday = (day - chrono::Duration::days(day.weekday().num_days_from_monday() as i64)).format("%Y-%m-%d").to_string();
    let ends = day.format("%Y-%m-%d").to_string();
    let _tokens = mode == "tokens";
    let n = if friends { 5 } else { 16 };
    let me_at = if friends { 3 } else { 14 };
    let mut rows = Vec::new();
    for i in 0..n {
        let pos = i + 1;
        let level = (58 - i as i64 * 3).max(1);
        let secs = (26_000 - i as i64 * 1_300).max(600);
        let days: Vec<Value> = (0..7).map(|d| json!(((secs / 5) as f64 * (0.4 + ((d * 7 + i) % 5) as f64 * 0.3)) as i64)).collect();
        let anon = i == 6;
        rows.push(json!({
            "pos": pos, "id": if anon { String::new() } else { format!("u{i}") }, "name": NAMES[i], "tag": 100 + i * 37, "level": level,
            "xp": 300_000 - i as i64 * 17_000, "week": 2400 - i as i64 * 130, "tokens": 90_000_000i64 - i as i64 * 5_300_000,
            "days": days, "daysEnd": ends, "active": 900_000 - i as i64 * 20_000, "fire": if i < 2 { 2 - i as i64 } else if i == 4 || i == me_at - 1 { 1 } else { 0 },
            "friend": i % 3 == 1, "me": pos == me_at, "anon": false, "working": i % 4 == 0,
            "top": { "tool": "claude", "model": "opus-4" }, "prev": pos as i64 + 2,
        }));
    }
    let me = rows[me_at - 1].clone();
    json!({
        "by": "week", "friends": friends, "total": if friends { 5 } else { 3412 }, "rows": rows, "around": [], "me": me, "working": 47,
        "weeks": { "first": "2026-10-26", "current": monday }, "week": monday,
        "community": {
            "seconds": 5_400_000, "days": [610_000, 880_000, 760_000, 0, 0, 0, 0], "people": 2_841, "goal": 9_000_000, "lastWeekSoFar": 4_800_000,
            "tokens": 3_400_000_000i64, "tools": { "claude": 2_100_000_000i64, "codex": 900_000_000i64, "antigravity": 300_000_000i64, "cursor": 100_000_000i64 },
            "byTool": { "claude": [300_000_000, 400_000_000, 350_000_000, 0, 0, 0, 0], "codex": [100_000_000, 200_000_000, 150_000_000, 0, 0, 0, 0] }
        },
        "mine": { "tools": { "claude": [2_000_000, 5_000_000, 3_000_000, 0, 0, 0, 0], "codex": [500_000, 0, 1_500_000, 0, 0, 0, 0] } },
        "options": [ { "tool": "claude", "model": "opus-4", "effort": "high" }, { "tool": "claude", "model": "sonnet-5", "effort": "medium" } ],
    })
}

fn weeks() -> Value {
    let day = today();
    let monday = day - chrono::Duration::days(day.weekday().num_days_from_monday() as i64);
    let weeks: Vec<Value> = (0..9)
        .rev()
        .map(|k| {
            let w = (monday - chrono::Duration::weeks(k)).format("%Y-%m-%d").to_string();
            json!({ "week": w, "score": 2000 + (k * 300) % 1700, "place": if k == 0 { 14 } else { (k % 6) + 1 }, "final": k > 0, "everyone": 3_600_000 + k * 400_000, "seconds": 70_000 + k * 9_000 })
        })
        .collect();
    json!({ "first": weeks[0]["week"], "current": monday.format("%Y-%m-%d").to_string(), "weeks": weeks })
}

fn limits() -> Vec<Value> {
    let in_hours = |h: f64| orbiterm_base::now_ms() + h * 3_600_000.0;
    vec![
        json!({ "id": "claude", "name": "claude", "tool": "Claude Code", "week": { "pct": 62.0, "resetsAt": in_hours(50.0) } }),
        json!({ "id": "codex", "name": "codex", "tool": "Codex", "week": { "pct": 91.0, "resetsAt": in_hours(10.0) } }),
        json!({ "id": "cursor", "name": "cursor", "tool": "Cursor", "week": { "pct": 20.0, "resetsAt": in_hours(100.0) } }),
    ]
}

#[allow(clippy::needless_range_loop)]
fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("out dir");
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let tag = std::env::var("TAG").unwrap_or_default();
    let dir2 = dir.clone();
    let sw: std::rc::Rc<std::cell::RefCell<Option<Entity<Switch>>>> = Default::default();
    let sw2 = sw.clone();
    let build = move |_: &mut Window, cx: &mut App| -> AnyView {
        let views: Vec<AnyView> = vec![
            cx.new(|cx| Leaderboard::seed(board("xp", false), Some(weeks()), limits(), cx)).into(),
            cx.new(|cx| {
                let mut l = Leaderboard::seed(board("tokens", false), Some(weeks()), limits(), cx);
                l.set_metric_for_seed(true);
                l
            })
            .into(),
            cx.new(|cx| {
                let mut l = Leaderboard::seed(board("xp", false), Some(weeks()), limits(), cx);
                l.set_all_for_seed(true);
                l
            })
            .into(),
            cx.new(|cx| Leaderboard::seed(board("xp", true), Some(weeks()), limits(), cx)).into(),
            cx.new(|cx| Leaderboard::seed_state("loading", cx)).into(),
            cx.new(|cx| Leaderboard::seed_state("offline", cx)).into(),
            cx.new(|cx| Leaderboard::seed_state("rate_limited", cx)).into(),
            cx.new(|cx| Leaderboard::seed(json!({ "rows": [], "around": [], "me": null, "total": 0, "working": 0 }), None, vec![], cx)).into(),
            cx.new(Chips::new).into(),
        ];
        let s = cx.new(|_| Switch { views, at: 0 });
        *sw2.borrow_mut() = Some(s.clone());
        s.into()
    };
    let pick = |i: usize| -> harness::Step {
        let sw = sw.clone();
        Box::new(move |window, cx| {
            if let Some(s) = sw.borrow().clone() {
                s.update(cx, |s, cx| {
                    s.at = i;
                    cx.notify();
                });
            }
            window.refresh();
        })
    };
    let f = |n: &str| format!("{dir2}/{n}{tag}.png");
    let steps = vec![
        (f("week"), None),
        (f("tokens"), Some(pick(1))),
        (f("alltime"), Some(pick(2))),
        (f("friends"), Some(pick(3))),
        (f("loading"), Some(pick(4))),
        (f("offline"), Some(pick(5))),
        (f("error"), Some(pick(6))),
        (f("empty"), Some(pick(7))),
        (f("chips"), Some(pick(8))),
    ];
    let _ = dir;
    harness::run(w, h, build, steps);
}

/// The two chips and the open popover on a bar-like strip.
struct Chips {
    level: Entity<LevelChip>,
    orb: Entity<OrbChip>,
}

impl Chips {
    fn new(cx: &mut Context<Self>) -> Self {
        let xp = Xp { level: 23, rank: "chunin".into(), xp: 52_300, from: 48_000, to: Some(60_000), today: 5_400, ..Default::default() };
        let me = Me { name: "owen watts".into(), tag: Some(8049), xp: Some(xp), status: "online".into(), avatar: None, reachable: true };
        let orb = Orb {
            balance: Some(1_234_567),
            rate_per_hour: Some(4200),
            daily_cap_min: Some(180),
            earned_today_seconds: Some(5400),
            earned_today: Some(31_500),
            attack_price: Some(10_000),
            shield_min: Some(30),
            hits_per_day_max: Some(3),
            ..Default::default()
        };
        let level = cx.new(|_| LevelChip::seed(me));
        let orb = cx.new(|cx| {
            let mut o = OrbChip::seed(orb, cx);
            o.set_open(true, cx);
            o
        });
        Chips { level, orb }
    }
}

impl Render for Chips {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p(px(16.0))
            .flex()
            .items_center()
            .gap(px(16.0))
            .child(self.level.clone())
            .child(self.orb.clone())
    }
}
