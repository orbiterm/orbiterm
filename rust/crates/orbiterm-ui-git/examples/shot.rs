//! Draws the Source Control page to a PNG without showing a window: `shot out.png seconds [dir…]`, the dirs standing in for
//! open terminals. `DIFF=repo-relative-path` opens that file's diff, `THEME`, `LANG` as the app reads them.

use gpui::*;
use orbiterm_ui_git as git;
use std::time::Duration;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("shot out.png seconds [dir…]");
    let seconds: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let dirs: Vec<String> = args.collect();
    tracing_subscriber::fmt().with_env_filter("warn").init();
    let (w, h) = std::env::var("SIZE").ok().and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().unwrap_or(1240.0), b.parse().unwrap_or(780.0)))).unwrap_or((1240.0, 780.0));
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::hub::Hub::init(true, cx);
        orbiterm_ui::init(cx);
        git::init(cx);
        git::data::pin_dirs(dirs.clone());
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let mut page = None;
        let window = cx
            .open_window(options, |window, cx| {
                let view = cx.new(|cx| git::scm::SourceControl::new("git", window, cx));
                page = Some(view.clone());
                cx.new(|cx| gpui_base::Root::new(view, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        let page = page.unwrap();
        cx.spawn(async move |cx| {
            let steps = (seconds * 10.0) as usize;
            for i in 0..steps {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if i == steps / 3 {
                    if let Ok(path) = std::env::var("DIFF") {
                        let (root, file) = path.split_once('|').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
                        let staged = std::env::var_os("STAGED").is_some();
                        let _ = cx.update_entity(&page, |p, cx| p.open_diff(git::diffpane::Spec { root, path: file, staged, commit: String::new(), parent: None, status: "M".into() }, cx));
                    }
                }
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
