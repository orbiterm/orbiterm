//! Draws one of the settings screens to a PNG without showing a window:
//! `shot out.png width height screen theme lang [x,y …]` — screen: settings:<pane>, themes, cheatsheet, popover, archive, deleted,
//! update. Each x,y after that is a click made before the picture is taken. Run it with ORBITERM_DATA_DIR, HOME, CLAUDE_CONFIG_DIR
//! and CODEX_HOME set to scratch folders: it makes up its own accounts and limits there.

use gpui::*;
use orbiterm_base::{i18n, themes};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_ui::{ask, c, em, hub::Hub, layer, mono};
use orbiterm_ui_settings as ui;
use std::time::Duration;

struct Stage {
    page: AnyView,
    pop: Option<AnyView>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(orbiterm_ui::TEXT));
        div()
            .relative()
            .size_full()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .child(div().size_full().child(self.page.clone()))
            .children(orbiterm_ui::shape::watermark(window))
            .children(self.pop.clone().map(|p| div().absolute().top(px(40.0)).right(px(60.0)).child(p)))
            .children(layer::layers(window, cx))
            .children(ask::layer(window, cx))
    }
}

/// Two accounts with limits, in the scratch folders.
fn seed() {
    let names: Vec<&str> = Vec::new();
    let work = ClaudeAccounts::create("Work", None, &names);
    let rate = |five: f64, week: f64| {
        let soon = (orbiterm_base::now_ms() / 1000.0 + 7200.0).round();
        serde_json::json!({"rate_limits": {"five_hour": {"used_percentage": five, "resets_at": soon}, "seven_day": {"used_percentage": week, "resets_at": soon + 200000.0}}})
    };
    if let Some(a) = ClaudeAccounts::account(Some("default")) {
        let path = ClaudeAccounts::limits_path(&a);
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(path, rate(35.0, 82.0).to_string());
        ClaudeAccounts::update("default", |a| {
            a.email = "me@example.dev".into();
            a.plan = "Max".into();
        });
    }
    if let Some(a) = work {
        let path = ClaudeAccounts::limits_path(&a);
        let _ = std::fs::write(path, rate(88.0, 40.0).to_string());
        ClaudeAccounts::update(&a.id, |x| {
            x.email = "work@example.dev".into();
            x.plan = "Pro".into();
            x.org_name = "Example Inc".into();
        });
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, w, h, screen, theme, lang, rest @ ..] = &args[..] else { panic!("shot out.png width height screen theme lang [x,y ...]") };
    let (out, screen, theme, lang) = (out.clone(), screen.clone(), theme.clone(), lang.clone());
    let size_ = size(px(w.parse().unwrap_or(1240.0)), px(h.parse().unwrap_or(780.0)));
    let clicks: Vec<(f32, f32)> = rest.iter().filter_map(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))).collect();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        Hub::init(true, cx);
        orbiterm_ui::init(cx);
        ui::init(cx);
        seed();
        i18n::set(&lang);
        themes::choose(&theme);
        let options = WindowOptions {
            show: false,
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(0.0), px(0.0)), size: size_ })),
            ..Default::default()
        };
        let screen2 = screen.clone();
        let window = cx
            .open_window(options, move |window, cx| {
                let mut pop = None;
                let page: AnyView = if let Some(pane) = screen2.strip_prefix("settings:") {
                    let page = cx.new(|cx| ui::SettingsPage::new(window, cx));
                    let pane = pane.to_owned();
                    page.update(cx, |p, cx| p.show_pane(&pane, cx));
                    page.into()
                } else if screen2 == "themes" {
                    cx.new(ui::ThemesPage::new).into()
                } else {
                    cx.new(|_| Blank).into()
                };
                match screen2.as_str() {
                    "cheatsheet" => ui::open_cheatsheet(window, cx),
                    "popover" => pop = Some(ui::accounts_popover(window, cx).into()),
                    "archive" => ui::open_archive(false, window, cx),
                    "deleted" => ui::open_archive(true, window, cx),
                    "update" => ui::open_update(window, cx),
                    _ => {}
                }
                cx.new(|cx| gpui_base::Root::new(cx.new(|_| Stage { page, pop }), window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            for _ in 0..4 {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            for (x, y) in clicks {
                let _ = window.update(cx, |_, window, cx| {
                    let position = point(px(x), px(y));
                    let m = Modifiers::default();
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: m }), cx);
                    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, modifiers: m, click_count: 1, first_mouse: false }), cx);
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, modifiers: m, click_count: 1 }), cx);
                });
                for _ in 0..3 {
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                    let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                }
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

struct Blank;
impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
