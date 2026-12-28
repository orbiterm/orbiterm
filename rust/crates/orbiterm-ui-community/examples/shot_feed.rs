//! Draws the feed's lines and the head to head card to a PNG without showing a window:
//! `shot_feed out.png theme lang width height scene` (scene 1 or 2), made-up data, nothing from the server.

use gpui::*;
use orbiterm_ui::{self as ui, c, em};
use orbiterm_ui_community::feed::line::Line;
use orbiterm_ui_community::feed::{KillFeed, Person, Rivalry};
use serde_json::json;
use std::collections::HashMap;
use std::time::Duration;

struct Scene {
    feed: Entity<KillFeed>,
    h2h: Entity<Rivalry>,
}

impl Render for Scene {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(ui::mono())
            .child(div().absolute().top(px(52.0)).left(px(72.0)).right(px(72.0)).bottom(px(20.0)).child(ui::panel("PROFILE", "head to head")).child(div().absolute().top(px(150.0)).left(px(24.0)).w(px(640.0)).child(self.h2h.clone())))
            .child(div().absolute().top(px(64.0)).left(px(72.0)).child(self.feed.clone()))
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("shot_feed out.png theme lang width height scene");
    let theme = args.next().unwrap_or_default();
    let lang = args.next().unwrap_or_else(|| "en".into());
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let scene: u8 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        ui::init(cx);
        orbiterm_base::themes::preview(&theme);
        orbiterm_base::i18n::set(&lang);
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let window = cx
            .open_window(options, |window, cx| {
                window.set_rem_size(px(12.5));
                let feed = cx.new(KillFeed::new);
                let lines = if scene == 1 {
                    json!([
                        {"id":"1","kind":"badge","who":{"id":"a","name":"Mira"},"badge":{"id":"tenure","name":"Veteran","tier":3,"tiered":true,"rare":4.2}},
                        {"id":"2","kind":"top","who":{"id":"b","name":"kahramanX"}},
                        {"id":"3","kind":"goal","hours":1240},
                        {"id":"4","kind":"fire","tier":2,"who":{"id":"c","name":"Owen Watts"}}
                    ])
                } else {
                    json!([
                        {"id":"5","kind":"top","mine":true,"who":{"id":"me","name":"You"}},
                        {"id":"6","kind":"fires","n":12},
                        {"id":"7","kind":"fire","tier":1,"who":{"id":"d","name":"Emir"}},
                        {"id":"8","kind":"badge","who":{"id":"e","name":"atalay","admin":true},"badge":{"id":"merge-shark","name":"Merge Shark","tier":1,"tiered":false,"rare":0.8}}
                    ])
                };
                feed.update(cx, |f, cx| {
                    f.set_nicks(HashMap::from([("a".to_owned(), "Mira ✦".to_owned())]), cx);
                    for l in lines.as_array().unwrap() {
                        f.show_now(Line::from_json(l).unwrap(), cx);
                    }
                });
                let friend = Person { id: "a".into(), name: "Mira".into(), level: 34, avatar: None };
                let me = Person { id: "me".into(), name: "atalay".into(), level: 21, avatar: None };
                let h2h = cx.new(|_| Rivalry::with_data(friend, me, json!({"you": 3, "them": 1, "week": {"you": 1270, "them": 850}})));
                cx.new(|_| Scene { feed, h2h })
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            for _ in 0..12 {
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
