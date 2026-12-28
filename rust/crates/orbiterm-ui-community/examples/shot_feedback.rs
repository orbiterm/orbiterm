//! Draws the feedback and restrictions windows to a PNG without showing them:
//! `shot_feedback out.png scenario [theme] [lang] [width] [height]`, with the files in `FILES` and the acts of `stage`.
//! scenarios: compose, files, full, long, drag, restrict.

use gpui::*;
use orbiterm_ui_community::feedback;
use std::path::PathBuf;
use std::time::Duration;

mod stage;

struct Empty;
impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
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
    let files = PathBuf::from(std::env::var("FILES").unwrap_or_default());
    orbiterm_base::i18n::set(&lang);
    orbiterm_base::themes::choose(&theme);
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        stage::server(cx);
        stage::show(out, w, h, cx, |window, cx| {
            if scenario == "restrict" {
                feedback::restrictions::refresh(cx);
                feedback::restrictions::open(window, cx);
                return cx.new(|_| Empty);
            }
            let win = feedback::open(window, cx);
            let f = |names: &[&str]| names.iter().map(|n| files.join(n)).collect::<Vec<_>>();
            win.update(cx, |this, cx| {
                match scenario.as_str() {
                    "files" => this.shot_add(f(&["Screenshot 2026-12-29 at 19.30.12.png", "shot2.png", "clip.mp4", "clip2.mp4", "notes.txt", "shot2 copy.png"]), cx),
                    "full" => this.shot_add(f(&["Screenshot 2026-12-29 at 19.30.12.png", "shot2.png", "clip.mp4", "very-long-file-name-of-a-screen-recording-frame-19.31.40.png"]), cx),
                    _ => {}
                }
                let text = "The map drops frames when I split a terminal while a chat is working.\nIt only happens after a few hours.";
                match scenario.as_str() {
                    "compose" => {}
                    "long" => this.shot_text(&"word ".repeat(790), window, cx),
                    _ => this.shot_text(text, window, cx),
                }
            });
            if scenario == "drag" {
                let paths = ExternalPaths(f(&["shot2.png"]).into());
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    win.update(cx, |this, cx| this.shot_drag(&paths, true, cx));
                })
                .detach();
            }
            cx.new(|_| Empty)
        });
    });
}
