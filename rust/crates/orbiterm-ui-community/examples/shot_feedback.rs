//! Draws the feedback and restrictions windows to a PNG without showing them:
//! `shot_feedback out.png scenario [theme] [lang] [width] [height] [port]`, with made-up files and a made-up server on 127.0.0.1.

use gpui::*;
use orbiterm_ui::{self as ui, c, layer, online::Online};
use orbiterm_ui_community::feedback::{self, FeedbackWindow};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

struct Stage;

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().bg(c("bg")).text_color(c("txt")).font_family(ui::mono()).text_size(ui::em(1.0)).child(div().p(px(20.0)).text_color(c("dim")).child("Orbiterm")).children(layer::layers(window, cx))
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("shot_feedback out.png scenario");
    let scenario = args.next().unwrap_or_else(|| "compose".into());
    let theme = args.next().unwrap_or_else(|| "hk416".into());
    let lang = args.next().unwrap_or_else(|| "en".into());
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let port: u16 = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let files = PathBuf::from(std::env::var("FILES").expect("FILES"));
    tracing_subscriber::fmt().with_env_filter("warn").init();
    orbiterm_base::i18n::set(&lang);
    orbiterm_base::themes::choose(&theme);
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        ui::init(cx);
        if port != 0 {
            let about = orbiterm_cloud::client::About::new("0.40.0", 40);
            // ATALAY_API_URL names the made-up server (a build with debug assertions takes it).
            let base = orbiterm_cloud::client::api_url();
            assert!(base.as_str().starts_with("http://127.0.0.1:"), "not a local server");
            let client = orbiterm_cloud::Client::with(base, about, orbiterm_cloud::client::Signer::with_key("k", b"s"), orbiterm_cloud::client::AccessKey::none());
            client.set_token(Some("test-token"));
            let (cloud, news) = orbiterm_cloud::Cloud::with_client(client, Arc::new(orbiterm_cloud::cloud::PlainHost));
            Online::init(cloud, news, cx);
        }
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let scenario2 = scenario.clone();
        let mut win: Option<Entity<FeedbackWindow>> = None;
        let window = cx
            .open_window(options, |window, cx| {
                window.set_rem_size(px(ui::TEXT));
                let stage = cx.new(|_| Stage);
                match scenario2.as_str() {
                    "restrict" | "restrict-empty" => {
                        feedback::restrictions::refresh(cx);
                        feedback::restrictions::open(window, cx);
                    }
                    _ => win = Some(feedback::open(window, cx)),
                }
                cx.new(|cx| gpui_base::Root::new(stage, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            let f = |n: &str| files.join(n);
            let long = "very-long-file-name-of-a-screen-recording-frame-19.31.40.png";
            let all4 = vec![f("Screenshot 2026-12-29 at 19.30.12.png"), f("shot2.png"), f("clip.mp4"), f(long)];
            let clock = cx.background_executor().clone();
            let step = |ms: u64| clock.timer(Duration::from_millis(ms));
            let text = "The map drops frames when I split a terminal while a chat is working.\nIt only happens after a few hours.";
            if let Some(win) = win.clone() {
                step(100).await;
                let sc = scenario.clone();
                let _ = window.update(cx, |_, window, cx| {
                    win.update(cx, |this, cx| match sc.as_str() {
                        "files" => {
                            this.shot_text(text, window, cx);
                            this.shot_add(vec![f("Screenshot 2026-12-29 at 19.30.12.png"), f("shot2.png"), f("clip.mp4"), f("clip2.mp4"), f("notes.txt"), f("shot2 copy.png")], window, cx);
                        }
                        "full" | "ql" | "drag" | "send" | "banned" => {
                            this.shot_text(if sc == "banned" { "BANNED test" } else { text }, window, cx);
                            this.shot_add(all4.clone(), window, cx);
                        }
                        "long" => this.shot_text(&"word ".repeat(790), window, cx),
                        _ => {}
                    });
                });
                step(700).await;
                let sc = scenario.clone();
                let _ = window.update(cx, |_, window, cx| {
                    win.update(cx, |this, cx| match sc.as_str() {
                                                "drag" => this.shot_drag(&ExternalPaths(smallvec::smallvec![f("shot2.png")]), true, cx),
                        "send" | "banned" => this.shot_send(window, cx),
                        _ => {}
                    });
                    if sc == "ql" {
                        feedback::shot_view(&win, 1, window, cx);
                    }
                });
            }
            let wait = if scenario == "send" { 900 } else { 1000 };
            for _ in 0..(wait / 100) {
                step(100).await;
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
