//! Draws the moderation console to a PNG without showing it:
//! `shot_moderation out.png width height theme lang scene`, the scenes `off`, `on`, `loading`, `shield-on`,
//! `other`, `empty`, `noview`; the acts of `stage`.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, now_ms, themes};
use orbiterm_ui_community::moderation::{Console, Mode, OwnShield, mode_switch};
use serde_json::{Value, json};

mod stage;

struct Card {
    mode: Entity<Mode>,
    console: Entity<Console>,
    own: Entity<OwnShield>,
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.mode.read(cx).on;
        let switch = div().flex().justify_end().child(mode_switch(&self.mode, cx));
        div().flex().flex_col().gap(px(14.0)).p(px(20.0)).child(switch).when(on, |d| d.child(self.console.clone())).child(div().w(px(320.0)).child(self.own.clone()))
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
    let out = args.next().expect("shot_moderation out.png width height theme lang scene");
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let theme = args.next().unwrap_or_else(|| "atalay".into());
    let lang = args.next().unwrap_or_else(|| "en".into());
    let scene = args.next().unwrap_or_else(|| "on".into());
    tracing_subscriber::fmt().with_env_filter("warn").init();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        themes::preview(&theme);
        i18n::set(&lang);
        stage::server(cx);
        let mode = Mode::global(cx);
        if scene != "off" {
            mode.update(cx, |m, cx| m.turn_on(cx));
        }
        stage::show(out, w, h, cx, |window, cx| {
            let prof = (scene != "loading").then(|| profile(&scene));
            let console = cx.new(|cx| Console::new("9f5e2c1a-0000-4000-8000-000000000001", "nova", 427, prof, window, cx));
            cx.new(|cx| {
                cx.observe(&mode, |_, _, cx| cx.notify()).detach();
                Card { mode, console, own: cx.new(|_| OwnShield::new(scene == "shield-on")) }
            })
        });
    });
}
