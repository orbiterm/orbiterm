//! Draws the moderation page to a PNG without showing it:
//! `shot_moderation out.png width height theme lang scene [step…]`, the scenes `off`, `on`, `loading`, `other`, `empty`, `nolog`;
//! the steps `c:x,y` (a click), `h:x,y` (a press held for 1.3 s), `t:text` (type into the focused field), `k:key`, `w:ms`.

use gpui::*;
use orbiterm_base::{i18n, now_ms, themes};
use orbiterm_cloud::client::{About, Client};
use orbiterm_cloud::cloud::{Cloud, PlainHost};
use orbiterm_ui::online::Online;
use orbiterm_ui_community::moderation::{Mode, ModerationPage};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct Root {
    page: Entity<ModerationPage>,
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .bg(orbiterm_ui::c("bg"))
            .text_color(orbiterm_ui::c("txt"))
            .font_family(orbiterm_ui::mono())
            .text_size(rems(1.0))
            .child(self.page.clone())
            .children(orbiterm_ui::layer::layers(window, cx))
            .children(orbiterm_ui::ask::layer(window, cx))
    }
}

fn profile(scene: &str) -> Value {
    let now = now_ms();
    let h = 3_600_000.0;
    let mut p = json!({
        "id": "9f5e2c1a-0000-4000-8000-000000000001", "name": "nova", "tag": 427, "admin": false, "presence": "online",
        "adminView": {
            "presence": "online",
            "rockets7d": { "fired": 12, "taken": 3 },
            "curbs": {
                "slow": { "kind": "slow", "endsAt": now + 21.0 * h, "createdAt": now - 3.0 * h, "reason": "Rocket spam to the same friend", "cooldownMin": 30 },
                "ban": { "kind": "ban", "endsAt": now + 4.5 * 24.0 * h, "createdAt": now - 2.5 * 24.0 * h, "reason": "Suspected cheating", "cooldownMin": null }
            },
            "log": [
                { "at": chrono::Utc::now().to_rfc3339(), "action": "attack_slow", "note": "Rocket spam to the same friend", "detail": { "minutes": 1440, "cooldownMin": 30 }, "by": { "name": "root" } },
                { "at": chrono::DateTime::from_timestamp_millis((now - 26.0 * h) as i64).unwrap().to_rfc3339(), "action": "attack_ban", "note": "Suspected cheating", "detail": { "minutes": 10080 }, "by": { "name": "atalay" } },
                { "at": chrono::DateTime::from_timestamp_millis((now - 5.0 * 24.0 * h) as i64).unwrap().to_rfc3339(), "action": "attack_lift", "detail": { "kind": "shield" }, "by": { "name": "atalay" } },
                { "at": chrono::DateTime::from_timestamp_millis((now - 9.0 * 24.0 * h) as i64).unwrap().to_rfc3339(), "action": "attack_shield", "detail": { "minutes": 1440 }, "by": { "name": "mod-with-a-long-name" } }
            ]
        }
    });
    match scene {
        "other" => {
            p["admin"] = json!(true);
            p["adminView"]["adminShield"] = json!(true);
            p["adminView"]["curbs"] = json!({});
            p["adminView"]["log"] = json!([{ "at": chrono::Utc::now().to_rfc3339(), "action": "admin_shield", "detail": { "on": true }, "by": { "name": "nova" } }]);
        }
        "empty" => {
            p["adminView"]["curbs"] = json!({});
            p["adminView"]["log"] = json!([]);
            p["adminView"]["presence"] = json!("invisible");
        }
        "noview" => {
            p.as_object_mut().unwrap().remove("adminView");
        }
        _ => {}
    }
    p
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("shot_moderation out.png width height theme lang scene [steps]");
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let theme = args.next().unwrap_or_else(|| "atalay".into());
    let lang = args.next().unwrap_or_else(|| "en".into());
    let scene = args.next().unwrap_or_else(|| "on".into());
    let steps: Vec<String> = args.collect();
    tracing_subscriber::fmt().with_env_filter("warn").init();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        themes::preview(&theme);
        i18n::set(&lang);
        // The line to a fake server of ours on this computer, never the real one.
        let (cloud, news) = Cloud::with_client(Client::new(About::new("dev", 0)), Arc::new(PlainHost));
        cloud.client().set_token(Some("scratch-token"));
        Online::init(cloud, news, cx);
        let mode = Mode::global(cx);
        if scene != "off" {
            mode.update(cx, |m, cx| m.turn_on(cx));
        }
        let me = json!({ "me": { "admin": true, "adminShield": scene == "shield-on", "name": "root" } });
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let window = cx
            .open_window(options, |window, cx| {
                window.set_rem_size(px(orbiterm_ui::TEXT));
                let prof = profile(&scene);
                let id = "9f5e2c1a-0000-4000-8000-000000000001";
                let page = cx.new(|cx| ModerationPage::with(id, prof, me, window, cx));
                let view = cx.new(|_| Root { page });
                cx.new(|cx| gpui_base::Root::new(view, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            let tick = async |cx: &mut AsyncApp, ms: u64| {
                let n = (ms / 50).max(1);
                for _ in 0..n {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                }
            };
            tick(cx, 600).await;
            for step in &steps {
                let (kind, rest) = step.split_once(':').unwrap_or((step, ""));
                let at = |s: &str| {
                    let (x, y) = s.split_once(',').unwrap_or(("0", "0"));
                    point(px(x.parse().unwrap_or(0.0)), px(y.parse().unwrap_or(0.0)))
                };
                match kind {
                    "c" | "h" => {
                        let p = at(rest);
                        let _ = window.update(cx, |_, window, cx| {
                            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: p, pressed_button: None, modifiers: Modifiers::default() }), cx);
                            window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count: 1, first_mouse: false }), cx);
                        });
                        tick(cx, if kind == "h" { 1400 } else { 100 }).await;
                        let _ = window.update(cx, |_, window, cx| {
                            window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count: 1 }), cx);
                        });
                        tick(cx, 300).await;
                    }
                    "t" => {
                        for ch in rest.chars() {
                            let _ = window.update(cx, |_, window, cx| {
                                window.dispatch_keystroke(Keystroke { modifiers: Modifiers::default(), key: ch.to_string(), key_char: Some(ch.to_string()), unshifted_key: None, option_side: None }, cx);
                            });
                        }
                        tick(cx, 100).await;
                    }
                    "k" => {
                        let _ = window.update(cx, |_, window, cx| {
                            window.dispatch_keystroke(Keystroke { modifiers: Modifiers::default(), key: rest.to_owned(), key_char: None, unshifted_key: None, option_side: None }, cx);
                        });
                        tick(cx, 150).await;
                    }
                    "w" => tick(cx, rest.parse().unwrap_or(300)).await,
                    _ => {}
                }
            }
            tick(cx, 400).await;
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
