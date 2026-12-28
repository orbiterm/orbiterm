//! Draws the main window to a PNG without showing it: `shot out.png seconds [command…]`, one tab for each command (a line
//! of the shell). It has no Dock icon and never comes to the front. `SPLIT=1` puts the commands into one tab side by side;
//! `SAMPLE=1` shows made-up figures of an AI in the terminals.

use gpui::*;
use orbiterm_app::{init, window::MainWindow, window_options};
use orbiterm_engine::view::SessionBrief;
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
                        let launch = Launch { cwd: std::env::current_dir().unwrap(), command, account_dir: None };
                        if std::env::var_os("SPLIT").is_some() && !w.panes.is_empty() {
                            w.split_with(launch, Axis::Horizontal, window, cx);
                        } else {
                            w.open(launch, false, window, cx);
                        }
                    }
                });
                main = Some(view.clone());
                cx.new(|cx| gpui_base::Root::new(view, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        let shown = main.as_ref().unwrap().read(cx).workspace.clone();
        cx.spawn(async move |cx| {
            let steps = (seconds * 10.0) as usize;
            for _ in 0..steps {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            if std::env::var_os("SAMPLE").is_some() {
                let _ = window.update(cx, |_, window, cx| {
                    shown.update(cx, |w, cx| {
                        for (i, id) in w.panes.iter().map(|p| p.view.entity_id()).collect::<Vec<_>>().into_iter().enumerate() {
                            w.set_brief(id, Some(sample(i)), cx);
                        }
                    });
                    window.draw(cx).clear(cx);
                });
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

fn sample(i: usize) -> SessionBrief {
    let now = orbiterm_base::now_ms();
    SessionBrief {
        id: format!("sample-{i}"),
        name: "orbiterm".into(),
        title: "Kotayı ölçen kodu düzelt".into(),
        status: ["busy", "waiting", "idle"][i % 3].into(),
        waiting_for: (i % 3 == 1).then(|| "approval: Bash".into()),
        live: true,
        model: "opus-5.5".into(),
        effort: "high".into(),
        ctx: 128_400,
        ctx_max: 200_000.0,
        cost: 4.32,
        tools: 57,
        web: 3,
        errors: 1,
        status_since: now - 83_000.0,
        spark: vec![0, 2, 5, 3, 0, 1, 7, 9, 4, 2, 0, 3],
        action_name: if i == 0 { "Bash".into() } else { String::new() },
        action_cat: "bash".into(),
        action_label: "cargo check --workspace".into(),
        action_since: now - 12_000.0,
        ..Default::default()
    }
}
