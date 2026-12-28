//! Draws a view to PNG files without showing a window (see UI.md). Used by the examples of this crate through
//! `#[path = "harness/mod.rs"] mod harness;`.
//!
//! `run(w, h, build, steps)`: `build` makes the view; each step may act on the window (click, type, call a handler), then the
//! picture is saved under its name. Environment: `THEME` (theme id), `LANG_CODE` (`en`, `tr`), `ORBITERM_DATA_DIR` and `HOME`
//! must point into the scratchpad.

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{c, em, mono};
use std::time::Duration;

pub type Step = Box<dyn FnOnce(&mut Window, &mut App)>;

struct Stage(AnyView);

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(orbiterm_ui::TEXT));
        let layers = orbiterm_ui::layer::layers(window, cx);
        let question = orbiterm_ui::ask::layer(window, cx);
        div()
            .relative()
            .size_full()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .child(self.0.clone())
            .children(layers)
            .children(question)
    }
}

pub fn run(w: f32, h: f32, build: impl FnOnce(&mut Window, &mut App) -> AnyView + 'static, steps: Vec<(String, Option<Step>)>) {
    tracing_subscriber::fmt().with_env_filter("warn").init();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        if let Ok(lang) = std::env::var("LANG_CODE") {
            orbiterm_base::i18n::set(&lang);
        }
        if let Ok(theme) = std::env::var("THEME") {
            orbiterm_base::themes::choose(&theme);
        }
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let window = cx
            .open_window(options, |window, cx| {
                let view = build(window, cx);
                let stage = cx.new(|_| Stage(view));
                cx.new(|cx| gpui_base::Root::new(stage, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            let settle = async |cx: &mut AsyncApp| {
                for _ in 0..6 {
                    cx.background_executor().timer(Duration::from_millis(120)).await;
                    let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                }
            };
            settle(cx).await;
            for (out, step) in steps {
                if let Some(step) = step {
                    let _ = window.update(cx, |_, window, cx| step(window, cx));
                    settle(cx).await;
                }
                let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
                image.save(&out).expect("png");
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
