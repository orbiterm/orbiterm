//! Draws one of the settings screens to a PNG without showing a window:
//! `shot out.png width height screen theme lang [act …]`, where screen is settings:<pane>, themes, cheatsheet, popover, archive,
//! deleted, update or updating. An act is done before the picture is taken: `x,y` clicks there, `key:cmd-t` presses keys, `type:abc`
//! types, `scroll:-300` scrolls in the middle. Run it with ORBITERM_DATA_DIR, HOME, CLAUDE_CONFIG_DIR and CODEX_HOME set to scratch
//! folders: it makes up its own accounts, limits and server there, and asks nobody anything.

use gpui::*;
use orbiterm_base::{i18n, themes};
use orbiterm_cloud::client::{About, AccessKey, Client, Signer};
use orbiterm_cloud::cloud::{Cloud, PlainHost, Updating};
use orbiterm_cloud::updates::Release;
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::trash::{self, TrashedChat};
use orbiterm_ui::{ask, c, em, hub::Hub, layer, mono, online::Online};
use orbiterm_ui_settings as ui;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

struct Stage {
    page: AnyView,
    pop: Option<AnyView>,
    /// Shows the theme's top bar ground over the page (BAR=1).
    bar: bool,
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
            .children((self.bar).then(|| div().absolute().top_0().left_0().right_0().h(px(46.0)).children(orbiterm_ui::shape::top_ground(false))))
            .children(self.pop.clone().map(|p| div().absolute().top(px(40.0)).right(px(60.0)).child(p)))
            .children(layer::layers(window, cx))
            .children(ask::layer(window, cx))
    }
}

/// Discord is there, Viktoria's model is here or not (MASCOT=ready).
struct Made;
impl ui::Host for Made {
    fn discord(&self) -> Option<bool> {
        Some(true)
    }
    fn mascot_asset(&self, _: &App) -> Option<ui::MascotAsset> {
        Some(match std::env::var("MASCOT").as_deref() {
            Ok("ready") => ui::MascotAsset::Ready,
            Ok("loading") => ui::MascotAsset::Downloading { got: 12_000_000, total: 35_000_000 },
            _ => ui::MascotAsset::Missing,
        })
    }
}

/// A server that is never asked, with a new version on offer; `API=http://127.0.0.1:<port>` is a made-up one that is, signed in.
fn server(updating: bool, cx: &mut App) {
    let api = std::env::var("API").ok().filter(|a| !a.is_empty());
    let base = api.clone().unwrap_or("http://127.0.0.1:9".into());
    assert!(base.starts_with("http://127.0.0.1:"), "not a local server");
    let client = Client::with(base.parse().expect("url"), About::new("0.40.0", 40), Signer::with_key("k", b"s"), AccessKey::none());
    if api.is_some() {
        client.set_token(Some("test-token"));
    }
    let (cloud, news) = Cloud::with_client(client, Arc::new(PlainHost));
    Online::init(cloud, news, cx);
    let Some(online) = Online::global(cx) else { return };
    online.update(cx, |o, _| {
        o.state.checked_at = Some(orbiterm_base::now_ms() - 180_000.0);
        o.state.update = Some(Release {
            build: 41,
            version: "0.41.0".into(),
            notes: "- Notes: pictures open larger (https://orbiterm.dev/notes).\n- Themes: two new ones, thanks to @marcus7z (Mac)\n- Windows: the tray icon is sharp again\n- Fixes in the chats list".into(),
            ..Default::default()
        });
        if updating {
            o.state.updating = Some(Updating::Downloading("0.41.0".into()));
            o.state.update_progress = Some(0.42);
        }
    });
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

/// Three deleted chats in two folders, in the scratch folder.
fn trashed() {
    let day = 86_400_000.0;
    let chats = [("a", "Make the login page faster", "/tmp/shop", "claude", 0.0), ("b", "A name so long that it has to end in dots before it reaches the buttons on the right of its row", "/tmp/shop", "codex", 12.0), ("c", "Fix the build", "/tmp/a-folder", "cursor", 29.0)];
    let all = chats.map(|(id, title, cwd, tool, days)| {
        let at = orbiterm_base::now_ms() - days * day;
        (id.to_owned(), TrashedChat { id: id.into(), title: title.into(), cwd: cwd.into(), tool: tool.into(), path: format!("{cwd}/{id}.jsonl"), at })
    });
    trash::save(&all.into_iter().collect());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, w, h, screen, theme, lang, rest @ ..] = &args[..] else { panic!("shot out.png width height screen theme lang [x,y ...]") };
    let (out, screen, theme, lang) = (out.clone(), screen.clone(), theme.clone(), lang.clone());
    let size_ = size(px(w.parse().unwrap_or(1240.0)), px(h.parse().unwrap_or(780.0)));
    // Kept to the end: a key's name must be.
    let acts: Vec<&'static str> = rest.iter().map(|a| &*a.clone().leak()).collect();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        trashed();
        Hub::init(true, cx);
        orbiterm_ui::init(cx);
        ui::init(cx);
        ui::set_host(Rc::new(Made), cx);
        server(screen == "updating", cx);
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
                    page.update(cx, |p, cx| p.show_pane(&pane, window, cx));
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
                    "update" | "updating" => ui::open_update(window, cx),
                    _ => {}
                }
                cx.new(|cx| gpui_base::Root::new(cx.new(|_| Stage { page, pop, bar: std::env::var_os("BAR").is_some() }), window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            for _ in 0..4 {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            for act in acts {
                let _ = window.update(cx, |_, window, cx| {
                    let m = Modifiers::default();
                    if let Some(keys) = act.strip_prefix("key:") {
                        if let Ok(keystroke) = Keystroke::parse(keys) {
                            window.dispatch_keystroke(keystroke, cx);
                        }
                    } else if let Some(text) = act.strip_prefix("type:") {
                        for l in text.chars() {
                            let l = l.to_string();
                            let key = Keystroke { modifiers: m, key: l.clone(), key_char: Some(l), ..Default::default() };
                            window.dispatch_keystroke(key, cx);
                        }
                    } else if let Some(by) = act.strip_prefix("scroll:") {
                        let position = point(size_.width / 2.0, size_.height / 2.0);
                        let delta = ScrollDelta::Pixels(point(px(0.0), px(by.parse().unwrap_or(0.0))));
                        window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position, delta, ..Default::default() }), cx);
                    } else if let Some((x, y)) = act.split_once(',') {
                        let position = point(px(x.parse().unwrap_or(0.0)), px(y.parse().unwrap_or(0.0)));
                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: m }), cx);
                        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, modifiers: m, click_count: 1, first_mouse: false }), cx);
                        // A link in a text listens for the release once it has drawn the press.
                        window.draw(cx).clear(cx);
                        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, modifiers: m, click_count: 1 }), cx);
                    }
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
