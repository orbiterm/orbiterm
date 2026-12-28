//! Pictures of the profile page with made-up data: `shot_profile out_prefix w h`.
//! Shots: own, friend, stranger (hidden), loading, own + edit panel, own + how-XP open.
#[path = "harness/mod.rs"]
mod harness;

use gpui::*;
use orbiterm_cloud::account::AccountInfo;
use orbiterm_ui_profile::profile::{Opts, ProfilePage};
use serde_json::{Value, json};

fn weeks() -> Vec<i64> {
    (0..70).map(|i| if i % 7 > 4 { 0 } else { 1200 + ((i * 977) % 15000) as i64 }).collect()
}

fn data(rel: &str, hidden: bool) -> Value {
    json!({
        "id": "u1", "name": "owen watts", "tag": 8049, "level": 14, "totalXp": 18420, "fire": if rel == "self" { 2 } else { 1 },
        "relation": rel, "hidden": hidden, "joined": "2026-09-02T09:00:00Z", "friendsSince": "2026-11-01T09:00:00Z",
        "presence": "online", "theme": "orbit", "mascot": 2,
        "xp": { "level": 14, "xp": 18420, "from": 17000, "to": 20000, "goal": 3 },
        "board": { "week": { "pos": 3, "total": 120, "score": 940 }, "all": { "pos": 12, "total": 300, "score": 18420 } },
        "strip": { "today": 5400, "week": 72000, "goal": 3, "streak": 9, "bonus": 2, "total": 1200000, "xp": 940 },
        "days": { "start": "2026-10-05", "end": "2026-12-28", "seconds": weeks() },
        "records": { "streak": 21, "bestWeek": { "seconds": 140000, "start": "2026-11-09" } },
        "weekdays": [8000, 12000, 9000, 15000, 11000, 2000, 1000],
        "tools": [{ "tool": "claude", "seconds": 90000 }, { "tool": "codex", "seconds": 30000 }, { "tool": "agy", "seconds": 8000 }],
        "tokens": { "week": { "tokens": 4200000, "cache_read": 3000000, "reasoning": 100000 }, "all": { "tokens": 90000000 }, "tools": [] },
        "links": { "github": "https://github.com/owen", "x": "https://x.com/owen" },
    })
}

fn account() -> AccountInfo {
    serde_json::from_value(json!({ "id": "a1", "name": "owen watts", "tag": 8049, "signedIn": true, "github": "owen", "methods": { "profile": true },
        "links": { "github": "https://github.com/owen" } }))
    .unwrap_or_default()
}

fn list() -> Vec<Value> {
    ["u0", "u1", "u2", "u3"].iter().map(|i| json!({ "id": i, "name": format!("name {i}") })).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prefix = args.get(1).cloned().unwrap_or_else(|| "profile".into());
    let w: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let mode = args.get(4).cloned().unwrap_or_else(|| "self".into());
    let slot: std::rc::Rc<std::cell::RefCell<Option<Entity<ProfilePage>>>> = Default::default();
    let s2 = slot.clone();
    let m2 = mode.clone();
    let build = move |window: &mut Window, cx: &mut App| -> AnyView {
        let web = Some(json!({ "profile": true, "badges": true, "path": "/u/owen-watts" }));
        let opts = Opts { from: Some("board".into()), list: list(), ..Default::default() };
        let page = cx.new(|cx| match m2.as_str() {
            "friend" | "menu" | "nick" | "step" => ProfilePage::with_data("u1", data("friend", false), None, None, opts, window, cx),
            "stranger" | "loading" | "failed" => ProfilePage::with_data("u2", data("none", true), None, None, opts, window, cx),
            "requested" => ProfilePage::with_data("u2", data("requested", true), None, None, opts, window, cx),
            _ => ProfilePage::with_data("me", data("self", false), Some(account()), web, opts, window, cx),
        });
        *s2.borrow_mut() = Some(page.clone());
        page.into()
    };
    let demo = mode.clone();
    let step: Box<dyn FnOnce(&mut Window, &mut App)> = Box::new(move |window, cx| {
        if let Some(page) = slot.borrow().clone() {
            page.update(cx, |p, cx| p.demo(&demo, window, cx));
        }
    });
    harness::run(w, h, build, vec![(format!("{prefix}-{mode}.png"), Some(step))]);
}
