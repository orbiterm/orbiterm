//! Draws one of the moments to PNGs without showing a window: `shot <what> <ms,ms,...> <theme> <lang> <w> <h> <out> [data folder]`
//! writes `<out>-<ms>.png` for each moment, played from its start in real time. `what` is a name `Moments::demo` knows, or
//! `none`; the corner's cards sit in the screen's corner over a made-up app. Less motion: `CALM=1`.

use gpui::*;
use orbiterm_ui::{self as ui, c, em};
use orbiterm_ui_moments::{Alarm, Corner, Screen, attack::Show, init};
use serde_json::json;
use std::time::{Duration, Instant};

struct Stage {
    kind: &'static str,
    corner: Entity<Corner>,
    screen: Entity<Screen>,
    alarm: Entity<Alarm>,
    show: Entity<Show>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(ui::TEXT));
        let base = div().size_full().relative().bg(c("bg")).text_color(c("txt")).font_family(orbiterm_ui_moments::sans()).text_size(em(1.0));
        // A few lines of an app under it, so see-through windows read as such.
        let app = (0..26).fold(div().absolute().inset_0().p(em(2.0)).flex().flex_col().gap(em(0.6)), |d, i| d.child(div().h(em(1.2)).w(relative(0.25 + 0.6 * ((i * 37 % 100) as f32 / 100.0))).bg(c("accent").opacity(0.08))));
        let size = orbiterm_ui_moments::alarm::SIZE;
        let top: AnyElement = match self.kind {
            "screen" => div().absolute().inset_0().child(self.screen.clone()).into_any_element(),
            "attack" => div().absolute().inset_0().child(self.show.clone()).into_any_element(),
            "alarm" => div().absolute().inset_0().flex().items_center().justify_center().child(div().w(em(size.0)).h(em(size.1)).child(self.alarm.clone())).into_any_element(),
            _ => div().absolute().right(em(1.0)).bottom(em(1.0)).child(self.corner.clone()).into_any_element(),
        };
        base.child(app).child(top)
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let what = args.next().expect("shot <what> <ms,...> <theme> <lang> <w> <h> <out> [folder]");
    let moments_at: Vec<u64> = args.next().unwrap_or_default().split(',').filter_map(|s| s.parse().ok()).collect();
    let theme = args.next().unwrap_or_else(|| "atalay".into());
    let lang = args.next().unwrap_or_else(|| "en".into());
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let out = args.next().expect("an output file");
    let folder = args.next().unwrap_or_else(|| std::env::temp_dir().join("orbiterm-shot").display().to_string());
    std::fs::create_dir_all(&folder).expect("the data folder");
    unsafe {
        std::env::set_var("ORBITERM_DATA_DIR", &folder);
        std::env::set_var("HOME", &folder);
    }
    tracing_subscriber::fmt().with_env_filter("warn").init();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        ui::init(cx);
        orbiterm_ui_moments::set_silent(true);
        orbiterm_base::i18n::set(&lang);
        assert!(orbiterm_base::themes::preview(&theme), "no theme {theme}");
        if std::env::var_os("CALM").is_some() {
            cx.set_reduce_motion(true);
        }
        let moments = init(cx);
        let kind = match what.as_str() {
            "levelup" | "rankup" | "reveal" | "reveal-grand" | "flames" | "flames-hot" => "screen",
            "lock" | "lost" | "show" | "danger" | "plate" => "attack",
            "alarm" | "alarm-many" => "alarm",
            _ => "corner",
        };
        moments.update(cx, |m, cx| {
            m.set_snapshot(
                &json!({ "me": { "id": "me", "name": "atalay", "tag": 8049, "status": "online", "attacks": true }, "friends": [
                    { "id": "f1", "name": "kerem", "tag": 427, "presence": "online", "admin": true, "attack": {}, "last": { "body": "can you look at the splice fix?", "at": orbiterm_base::now_ms() - 240_000.0, "mine": false } },
                    { "id": "f2", "name": "emir", "tag": 1, "presence": "online", "attack": {} } ] }),
                cx,
            );
            m.demo(&what, 0, cx);
        });
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let window = cx
            .open_window(options, |window, cx| {
                let stage = cx.new(|cx| Stage {
                    kind,
                    corner: cx.new(|cx| Corner::new(moments.clone(), cx)),
                    screen: cx.new(|cx| Screen::new(moments.clone(), cx)),
                    alarm: cx.new(|cx| Alarm::new(moments.clone(), cx)),
                    show: cx.new(|cx| Show::new(moments.clone(), cx)),
                });
                cx.new(|cx| gpui_base::Root::new(stage, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        let start = Instant::now();
        cx.spawn(async move |cx| {
            let (mut frames, mut cost, mut worst) = (0u32, Duration::ZERO, Duration::ZERO);
            let mut pictures = Vec::new();
            for at in moments_at {
                while start.elapsed().as_millis() < at as u128 {
                    let t = Instant::now();
                    let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                    let t = t.elapsed();
                    (frames, cost, worst) = (frames + 1, cost + t, worst.max(t));
                    // The system stretches the timers of a program without windows; a sleeping thread it leaves alone.
                    cx.background_executor().spawn(async move { std::thread::sleep(Duration::from_millis(16).saturating_sub(t)) }).await;
                }
                let _ = window.update(cx, |_, window, cx| {
                    window.draw(cx).clear(cx);
                    match window.render_to_image() {
                        Ok(image) => pictures.push((at, start.elapsed().as_millis(), image)),
                        Err(e) => eprintln!("no picture: {e}"),
                    }
                });
            }
            for (at, real, image) in pictures {
                println!("{at}: at {real} ms");
                image.save(format!("{out}-{at}.png")).expect("the picture");
            }
            println!("{frames} frames, {:.2} ms each, worst {:.1} ms", cost.as_secs_f32() * 1000.0 / frames.max(1) as f32, worst.as_secs_f32() * 1000.0);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
