//! Pictures of the badges, the GitHub calendar and the comments with made-up data: `shot_parts out_prefix w h [mode]`.
//! Modes: `all` (default), `menu` (the report menu), `viewall` (the sheet), `delete` (the question), `leave` (a link's question),
//! `badgemenu`, `tooltip`, `medal`, `guest`, `theirs`, `closed`.
#[path = "harness/mod.rs"]
mod harness;

use chrono::{Datelike, Duration, NaiveDate};
use gpui::prelude::*;
use gpui::*;
use orbiterm_cloud::comments::Page;
use orbiterm_ui::{c, em};
use orbiterm_ui_profile::{badges, comments::{self, Comments}, ghcal::{self, GhCal}};
use serde_json::{Value, json};

struct Parts {
    show: Entity<badges::Showcase>,
    inv: Entity<badges::Inventory>,
    gh: Entity<GhCal>,
    cm: Entity<Comments>,
    scroll: ScrollHandle,
}

impl Render for Parts {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("parts").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(
            div().mx_auto().max_w(em(78.0)).p(em(2.0)).flex().flex_col().gap(em(1.2)).child(div().w(em(28.0)).child(self.show.clone())).child(self.inv.clone()).child(self.gh.clone()).child(self.cm.clone()),
        )
    }
}

fn badge(id: &str, tier: i64, rare: f64, tiered: bool, top: bool, how: &str) -> Value {
    json!({ "id": id, "tier": tier, "tiers": if tiered { 4 } else { 1 }, "tiered": tiered, "top": top, "rare": rare, "how": how, "earnedAt": "2026-10-02T09:00:00Z",
        "progress": if tier == 0 { json!({ "value": 62, "next": 100, "unit": "h" }) } else { Value::Null } })
}

fn badges_data(mode: &str) -> Value {
    let mut list = vec![
        badge("claude", 3, 12.0, true, false, "Hours of work with Claude"),
        badge("codex", 2, 6.5, true, false, "Hours of work with Codex"),
        badge("week", 4, 3.2, true, true, "Weeks with the goal reached"),
        badge("streak", 1, 40.0, true, false, "Weeks in a row"),
        badge("fire", 2, 8.0, true, false, "Days on fire"),
        badge("hours", 3, 14.0, true, false, "Active hours"),
        badge("founder", 1, 0.4, false, true, "You're #4 of the first 1,000"),
        badge("mac", 1, 55.0, false, true, "Used on a Mac"),
        badge("polyglot", 1, 9.0, false, true, "Used in two languages"),
        badge("tenure", 2, 21.0, true, false, "Time with Orbiterm"),
        badge("idea", 1, 4.0, true, false, "An idea made it onto the roadmap"),
        badge("season-2026-3", 3, 7.0, true, false, "Season medal"),
        badge("service-2026", 2, 1.0, true, false, "Service Medal"),
        badge("gemini", 0, 30.0, true, false, "Hours with Gemini"),
    ];
    if mode == "medal" {
        list.retain(|b| b["id"] != "service-2026");
    }
    json!({ "signedIn": mode != "guest", "featured": "founder", "badges": list, "prestige": { "can": mode == "medal" } })
}

#[allow(clippy::too_many_arguments)]
fn comment(id: i64, name: &str, body: &str, mine: bool, can_delete: bool, can_report: bool, pending: bool, admin: bool, at: &str) -> Value {
    json!({ "id": id, "body": body, "at": at, "by": { "id": format!("u{id}"), "name": name, "tag": 400 + id, "admin": admin }, "mine": mine, "canDelete": can_delete, "canReport": can_report, "pending": pending })
}

fn page(mode: &str) -> Page {
    let now = chrono::Utc::now();
    let ago = |m: i64| (now - Duration::minutes(m)).to_rfc3339();
    let long = (0..6).map(|i| comment(20 + i, "Mira", &format!("older {i}"), false, false, true, false, false, &ago(60 * 24 * (3 + i)))).collect::<Vec<_>>();
    let mut comments = vec![
        comment(1, "Kerem", "[b]Great[/b] profile! See [url=https://orbiterm.dev]the site[/url] or https://example.com/a.", false, true, true, false, true, &ago(3)),
        comment(2, "Emir", "[h2]Heading[/h2]\nSecret: [spoiler]the answer is 42[/spoiler] and [i]italic[/i], [u]underlined[/u], [strike]struck[/strike] 🔥", false, false, true, false, false, &ago(95)),
        comment(3, "Ayşe", "Waiting for review…", true, true, false, true, false, &ago(5)),
        comment(4, "Faruk Çelik", "[hr]\nLine one\nLine two with a very long unbroken text aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", false, false, true, false, false, "2025-06-02T00:21:00Z"),
        comment(5, "Mira", "Nice! 👏", false, false, true, false, false, &ago(60 * 24 * 4)),
        comment(6, "Tolga", "Unclosed [b]bold and [i]nested", false, false, true, false, false, &ago(60 * 24 * 9)),
    ];
    comments.extend(long);
    serde_json::from_value(json!({
        "comments": comments.iter().take(6).collect::<Vec<_>>(), "total": 26, "page": 1, "setting": "everyone",
        "canPost": mode != "closed", "why": if mode == "closed" { json!("friends_only") } else { Value::Null }, "hidden": false
    }))
    .unwrap_or_default()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("shot_parts out_prefix w h [mode]");
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let mode = args.next().unwrap_or_else(|| "all".into());
    let m2 = mode.clone();
    let slot: std::rc::Rc<std::cell::RefCell<Option<Entity<Parts>>>> = Default::default();
    let slot2 = slot.clone();
    let build = move |window: &mut Window, cx: &mut App| -> AnyView {
        let mode = m2.clone();
        let is_self = mode != "theirs";
        badges::store(cx).update(cx, |s, cx| s.ingest(if is_self { "me" } else { "other" }, badges_data(&mode), cx));
        comments::prefs(cx).update(cx, |p, _| p.seed("everyone", true, vec![json!({ "id": "x", "name": "Blocked Bob", "tag": 7 })]));
        let from = chrono::Local::now().date_naive() - Duration::days(364) - Duration::days(chrono::Local::now().date_naive().weekday().num_days_from_sunday() as i64);
        let cal = ghcal::made_up(from, 364 + chrono::Local::now().date_naive().weekday().num_days_from_sunday() as usize + 1, 7);
        let owner = if is_self { "me" } else { "other" };
        let pg = page(&mode);
        let parts = cx.new(|cx| Parts {
            show: cx.new(|cx| badges::Showcase::new(owner, is_self, cx)),
            inv: cx.new(|cx| badges::Inventory::new(owner, is_self, cx)),
            gh: cx.new(|cx| GhCal::with_data(owner, Some(json!({ "login": "octocat", "on": mode != "theirs" && mode != "off" })), is_self, &cal, cx)),
            cm: cx.new(|cx| Comments::with_data("u0", is_self, false, "Atalay", pg, window, cx)),
            scroll: ScrollHandle::new(),
        });
        *slot2.borrow_mut() = Some(parts.clone());
        let _ = (c("bg"), NaiveDate::MIN);
        parts.into()
    };
    let mut steps: Vec<(String, Option<harness::Step>)> = vec![(format!("{out}-top.png"), None)];
    let get = move || slot.borrow().clone();
    let scroll_to_bottom = {
        let get = get.clone();
        move |window: &mut Window, cx: &mut App| {
            if let Some(p) = get() {
                p.update(cx, |p, _| p.scroll.set_offset(point(px(0.0), px(-5000.0))));
            }
            window.refresh();
        }
    };
    steps.push((format!("{out}-bottom.png"), Some(Box::new(scroll_to_bottom.clone()))));
    match mode.as_str() {
        "menu" | "viewall" | "delete" | "leave" => {
            let m3 = mode.clone();
            let g = get.clone();
            steps.push((
                format!("{out}-{mode}.png"),
                Some(Box::new(move |window, cx| {
                    let Some(p) = g() else { return };
                    let cm = p.read(cx).cm.clone();
                    let sample: orbiterm_cloud::comments::Comment = serde_json::from_value(comment(1, "Kerem", "x", false, true, true, false, false, "2026-12-01T10:00:00Z")).unwrap_or_default();
                    cm.update(cx, |c, cx| match m3.as_str() {
                        "menu" => c.flag_menu(sample, point(px(500.0), px(300.0)), window, cx),
                        "viewall" => c.open_all(window, cx),
                        "delete" => c.delete(sample, window, cx),
                        _ => c.leave("https://example.com/a-long/path?with=query".into(), window, cx),
                    });
                })),
            ));
        }
        _ => {}
    }
    harness::run(w, h, build, steps);
}
