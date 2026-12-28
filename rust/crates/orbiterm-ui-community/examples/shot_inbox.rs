//! Draws the inbox to a PNG without showing a window: `shot_inbox out.png width height [lang] [theme] [select-id] [filter]`.
//! Made-up data only; the server is never called.

use gpui::*;
use orbiterm_base::{i18n, now_ms, themes};
use orbiterm_cloud::feed::{Notification, Notifications, ReleaseNotes};
use orbiterm_ui_community::inbox::{InboxPage, Model, items::Filter};
use serde_json::json;
use std::time::Duration;

fn iso(ms_ago: f64) -> String {
    let t = chrono::DateTime::from_timestamp_millis((now_ms() - ms_ago) as i64).unwrap_or_default();
    t.to_rfc3339()
}

fn main() {
    let mut a = std::env::args().skip(1);
    let out = a.next().expect("shot_inbox out.png width height [lang] [theme] [select] [filter]");
    let w: f32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let lang = a.next().unwrap_or_else(|| "en".into());
    let theme = a.next().unwrap_or_default();
    let select = a.next().filter(|s| s != "-");
    let filter = a.next().unwrap_or_default();
    let empty = filter == "empty";
    i18n::set(&lang);
    if !theme.is_empty() && theme != "-" {
        themes::choose(&theme);
    }
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        let model = Model::global(cx);
        model.update(cx, |m, _| {
            if empty {
                m.notes = Some(Notifications::default());
                return;
            }
            let day = 86_400_000.0;
            m.notes = Some(Notifications {
                unread: 2,
                notifications: vec![
                    Notification { id: 9, title: "Shared env is here".into(), body: "You can now share env files with a friend.\n\nRead more at https://orbiterm.dev/env and tell me what you think, @atalay.".into(), at: iso(3.0 * 60_000.0), read: false, kind: None, params: None },
                    Notification { id: 8, title: "Ada commented".into(), body: "Great profile, love the flame".into(), at: iso(40.0 * 60_000.0), read: false, kind: Some("profile_comment".into()), params: Some(json!({ "by": { "id": "u2", "name": "Ada", "tag": 12 }, "text": "Great profile, love the flame \u{2588}\u{2588}\u{2588}\u{2588}" })) },
                    Notification { id: 7, title: "Lin commented".into(), body: "hi".into(), at: iso(2.0 * 3_600_000.0), read: true, kind: Some("profile_comment".into()), params: Some(json!({ "by": { "id": "u3", "name": "Lin", "tag": 77 }, "text": "see you on the board" })) },
                    Notification { id: 5, title: "Weekend note".into(), body: "Short and sweet.".into(), at: iso(2.0 * day), read: true, kind: None, params: None },
                ],
            });
            m.releases = vec![ReleaseNotes { build: 41, version: "0.29.0".into(), notes: "- Codex: faster transcripts\n- Notes: share a note with a friend\n- Windows: tray menu\n- Fixes: smaller memory use. Thanks to @kerem.\n- Env: ask before opening a file\n".into(), published_at: iso(5.0 * day) }];
            m.voted = vec![("0.29.0".into(), "Codex optimization".into())];
            m.badges = Some(json!({ "featured": null, "badges": [
                { "id": "streak", "name": "Streak", "tier": 2, "tiers": 4, "tiered": true, "earnedAt": iso(5.0 * 3_600_000.0), "rare": 3.2, "how": "Code on 14 days in a row", "unit": "days", "ladder": [604800, 1209600], "top": false },
                { "id": "mac", "name": "Mac", "tier": 1, "tiers": 1, "earnedAt": iso(9.0 * day), "rare": 41, "how": "Use Orbiterm on a Mac" },
            ] }));
            m.levels = vec![json!({ "level": 15, "from": 14, "at": now_ms() - 1.0 * 3_600_000.0 })];
            m.weeks = vec![json!({ "week": "2026-12-14", "place": 2, "total": 340, "seconds": 41_000, "at": now_ms() - 30.0 * 3_600_000.0 })];
            m.feed_on = true;
            m.friends = vec![
                json!({ "id": "f1", "name": "Ada", "tag": 12, "presence": "online", "xp": { "level": 31, "today": 5400 } }),
                json!({ "id": "f2", "name": "Lin", "tag": 77, "presence": "offline", "xp": { "level": 8 } }),
                json!({ "id": "f3", "name": "Sam", "tag": 4, "presence": "online", "xp": { "level": 52 } }),
            ];
            m.feed = vec![
                json!({ "id": "a", "kind": "badge", "at": iso(50.0 * 60_000.0), "who": { "id": "f1", "name": "Ada", "tag": 12 }, "badge": { "id": "mac", "tier": 1, "rare": 41 } }),
                json!({ "id": "b", "kind": "badge", "at": iso(3.0 * 3_600_000.0), "who": { "id": "f3", "name": "Sam", "tag": 4 }, "badge": { "id": "streak", "tier": 3, "rare": 2 } }),
                json!({ "id": "c", "kind": "fire", "at": iso(4.0 * 3_600_000.0), "who": { "id": "f2", "name": "Lin", "tag": 77 }, "tier": 1 }),
                json!({ "id": "d", "kind": "goal", "at": iso(day * 3.0), "hours": 1200 }),
            ];
            m.accepted = vec![json!({ "id": "f2", "name": "Lin", "tag": 77, "at": now_ms() - 26.0 * 3_600_000.0 })];
            m.note_invites = vec![json!({ "id": "n1", "title": "Plan for Q1", "owner": { "id": "f1", "name": "Ada", "tag": 12 }, "members": [{ "name": "Ada", "owner": true }, { "name": "Sam", "invited": true }] })];
            m.env_invites = vec![json!({ "id": "e1", "title": "orbiterm-api", "owner": { "id": "f3", "name": "Sam", "tag": 4 }, "vars": 14, "files": [{ "path": ".env" }, { "path": ".env.production" }], "members": [{ "name": "Sam" }] })];
        });
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let window = cx
            .open_window(options, |window, cx| {
                window.set_rem_size(px(12.5));
                let view = cx.new(|cx| InboxPage::new(window, cx));
                if let Some(id) = &select {
                    view.update(cx, |p, cx| p.show(id, cx));
                }
                match filter.as_str() {
                    "news" => view.update(cx, |p, cx| p.show_filter(Filter::News, cx)),
                    "badges" => view.update(cx, |p, cx| p.show_filter(Filter::Badges, cx)),
                    "friends" => view.update(cx, |p, cx| p.show_filter(Filter::Friends, cx)),
                    _ => {}
                }
                cx.new(|cx| gpui_base::Root::new(view, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            for _ in 0..8 {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
