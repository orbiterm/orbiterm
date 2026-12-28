//! Draws the main window to a PNG without showing it: `shot out.png seconds [command…]`, one tab for each command (a line
//! of the shell). It has no Dock icon and never comes to the front.

use gpui::*;
use orbiterm_app::{init, window::MainWindow, window_options};
use orbiterm_term::session::Launch;
use std::time::Duration;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("shot out.png seconds [command…]");
    let seconds: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let commands: Vec<String> = args.collect();
    tracing_subscriber::fmt().with_env_filter("warn").init();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        init(true, cx);
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(1240.0), px(780.0)) };
        let options = WindowOptions { show: false, focus: false, ..window_options(bounds) };
        let mut main = None;
        let window = cx
            .open_window(options, |window, cx| {
                let view = cx.new(|cx| MainWindow::new(window, cx));
                view.read(cx).workspace.clone().update(cx, |w, cx| {
                    for command in &commands {
                        let command = (!command.is_empty()).then(|| command.split(' ').map(str::to_owned).collect());
                        w.open(Launch { cwd: std::env::current_dir().unwrap(), command, account_dir: None }, false, window, cx);
                    }
                });
                main = Some(view.clone());
                cx.new(|cx| gpui_base::Root::new(view, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            let steps = (seconds * 10.0) as usize;
            for _ in 0..steps {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            orbiterm_term::session::end_all();
            cx.update(|cx| cx.quit());
        })
        .detach();
        drop(main);
    });
}
