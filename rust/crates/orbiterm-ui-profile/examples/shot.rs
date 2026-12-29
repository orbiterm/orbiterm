//! Pictures of this crate's screens in a hidden window, against a made-up server on this computer.
//!
//! `shot <out.png> <width> <height> <screen> [argument]`; screens: `profile <id|me>`, `edit`, `comments`, `board`, `chips`,
//! `pane`, `sheet`, `menu`, `share`, `wrap`, `privacy`. Environment: `THEME`, `LANG_CODE`, `ATALAY_API_URL=http://127.0.0.1:<port>`,
//! `HOME` and `ORBITERM_DATA_DIR` in the scratchpad, and `ACTS`, played before the picture, split by `;`: `click x y`,
//! `move x y`, `drag x y x2 y2`, `drop x y file`, `scroll x y lines`, `key cmd-enter`, `type words`, `wait ms`, `live {json}`, `shot file.png`,
//! `idle ms` (prints how often the window was drawn in that time by itself).

use gpui::prelude::*;
use gpui::*;
use orbiterm_cloud::client::{About, AccessKey, Client, Signer, api_url};
use orbiterm_cloud::cloud::{Cloud, Link, PlainHost};
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::pages::{self, Frame, Handle};
use orbiterm_ui::{ask, c, em, layer, mono};
use orbiterm_ui_messages::store::Messages;
use orbiterm_ui_moments::Moments;
use orbiterm_ui_profile::level::{Clicked, LevelChip};
use orbiterm_ui_profile::{account, leaderboard, mine, orb::OrbChip, profile, sharecard, wrapped};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

type Tabs = Rc<RefCell<Vec<Handle>>>;

/// The main window as far as a page needs it: its tabs, the last one in front.
struct Main(Tabs);

impl Frame for Main {
    fn show_page(&self, key: &str, _: &mut Window, _: &mut App) -> bool {
        let mut tabs = self.0.borrow_mut();
        let Some(at) = tabs.iter().position(|h| h.key.as_ref() == key) else { return false };
        let tab = tabs.remove(at);
        tabs.push(tab);
        true
    }
    fn open_page(&self, handle: Handle, window: &mut Window, cx: &mut App) {
        let focus = handle.focus(cx);
        self.0.borrow_mut().push(handle);
        window.focus(&focus, cx);
        window.refresh();
    }
    fn drop_page(&self, key: &str, window: &mut Window, _: &mut App) {
        self.0.borrow_mut().retain(|h| h.key.as_ref() != key);
        window.refresh();
    }
    fn front_page(&self, _: &App) -> Option<SharedString> {
        self.0.borrow().last().map(|h| h.key.clone())
    }
    fn open_chat(&self, id: &str, _: &mut Window, _: &mut App) {
        println!("chat {id}");
    }
    fn open_terminal(&self, _: &Path, _: Option<Vec<String>>, _: &mut Window, _: &mut App) {}
    fn front_dir(&self, _: &App) -> PathBuf {
        std::env::temp_dir()
    }
    fn open_file(&self, _: &Path, _: &mut Window, _: &mut App) {}
}

struct Stage {
    tabs: Tabs,
    view: Option<AnyView>,
    drawn: Rc<Cell<u32>>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(orbiterm_ui::TEXT));
        self.drawn.set(self.drawn.get() + 1);
        let page = self.tabs.borrow().last().map(|h| h.view.clone()).or(self.view.clone());
        div().relative().size_full().bg(c("bg")).text_color(c("txt")).text_size(em(1.0)).font_family(mono()).children(page).children(layer::layers(window, cx)).children(ask::layer(window, cx))
    }
}

/// The top bar's left corner, with the account menu as the app opens it.
struct Bar {
    level: Entity<LevelChip>,
    orb: Entity<OrbChip>,
    menu: Option<(Entity<account::AccountMenu>, Vec<Subscription>)>,
}

impl Bar {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let level = cx.new(LevelChip::new);
        cx.subscribe_in(&level, window, |this, _, ev: &Clicked, window, cx| {
            if this.menu.take().is_none() {
                let Some(a) = mine::mine(cx).read(cx).account.clone() else { return println!("no account yet") };
                let menu = account::account_menu(a, account::MenuOptions { status: Some("online".into()), sync: Some(true) }, ev.at, window, cx);
                let subs = vec![
                    cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
                        this.menu = None;
                        cx.notify();
                    }),
                    cx.subscribe(&menu, |_, _, ev: &account::MenuEvent, _| match ev {
                        account::MenuEvent::Settings => println!("menu: settings"),
                        account::MenuEvent::Sync(on) => println!("menu: sync {on}"),
                        account::MenuEvent::Email => println!("menu: email"),
                        account::MenuEvent::Status(s) => println!("menu: status {s}"),
                    }),
                ];
                this.menu = Some((menu, subs));
            }
            cx.notify();
        })
        .detach();
        Bar { level, orb: cx.new(OrbChip::new), menu: None }
    }
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p(px(16.0)).flex().items_center().gap(px(10.0)).bg(c("panel")).child(self.level.clone()).child(self.orb.clone()).children(self.menu.as_ref().map(|m| m.0.clone()))
    }
}

/// Last week's card as the inbox holds it.
struct Week(String);

impl Render for Week {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().p(px(24.0)).child(sharecard::week_card(&self.0, window, cx))
    }
}

fn server(cx: &mut App) {
    let base = api_url();
    assert!(base.as_str().starts_with("http://127.0.0.1:"), "not a local server");
    let client = Client::with(base, About::new("0.40.0", 40), Signer::with_key("k", b"s"), AccessKey::none());
    client.set_token(Some("test-token"));
    let (cloud, news) = Cloud::with_client(client, Arc::new(PlainHost));
    Online::init(cloud, news, cx);
    let xp = serde_json::json!({ "level": 14, "rank": "chunin", "xp": 22000, "from": 20280, "to": 23520, "today": 9000, "week": 3, "goal": 3, "streak": 9, "bonus": 2, "total": 1200000, "show": true, "board": true });
    if let Some(online) = Online::global(cx) {
        online.update(cx, |o, _| {
            o.state.registered = Some(true);
            o.state.link = if std::env::var("OFFLINE").is_ok() { Link::Unreachable } else { Link::Online };
            o.state.orb = serde_json::from_value(serde_json::json!({ "balance": 1284567, "ratePerHour": 1000, "dailyCapMin": 480, "earnedTodaySeconds": 9000, "earnedToday": 2500, "attackPrice": 423200, "nudgePrice": 20000, "shieldMin": 30, "hitsPerDayMax": 3 })).ok();
            o.state.working = Some(12);
            o.state.hacker_name = Some(std::env::var("NAME").unwrap_or("owen watts".into()));
            o.state.tag = Some(8049);
            o.state.xp = serde_json::from_value(xp).ok();
        });
    }
}

fn main() {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).with_writer(std::io::stdout).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, d: f32| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let (out, w, h) = (args[0].clone(), number(1, 1240.0), number(2, 780.0));
    let (screen, extra) = (args.get(3).cloned().unwrap_or_default(), args.get(4).cloned().unwrap_or_default());
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        orbiterm_ui::sound::set_quiet(true);
        if let Ok(lang) = std::env::var("LANG_CODE") {
            orbiterm_base::i18n::set(&lang);
        }
        if let Ok(theme) = std::env::var("THEME") {
            orbiterm_base::themes::choose(&theme);
        }
        orbiterm_ui::hub::Hub::init(true, cx);
        orbiterm_ui_profile::init(cx);
        server(cx);
        profile::on_message(|id, _, _| println!("message {id}"), cx);
        account::set_sync(|on, _| println!("sync {on}"), cx);
        let messages = Messages::init(cx);
        let moments = orbiterm_ui_moments::init(cx);
        cx.observe(&messages, move |m, cx| {
            let raw = m.read(cx).raw().clone();
            moments.update(cx, |k: &mut Moments, cx| k.set_snapshot(&raw, cx));
        })
        .detach();
        messages.update(cx, |m, cx| m.load(cx));
        let tabs = Tabs::default();
        pages::set_frame(Rc::new(Main(tabs.clone())), cx);
        let drawn = Rc::new(Cell::new(0));
        let count = drawn.clone();
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let window: AnyWindowHandle = cx
            .open_window(options, |window, cx| {
                let view = match screen.as_str() {
                    "chips" => Some(cx.new(|cx| Bar::new(window, cx)).into()),
                    "week" => Some(cx.new(|_| Week(extra.clone())).into()),
                    "entry" => Some(cx.new(Entries::new).into()),
                    "pane" => Some(cx.new(|cx| account::AccountPane::new(window, cx)).into()),
                    _ => None,
                };
                let stage = cx.new(|_| Stage { tabs, view, drawn });
                cx.new(|cx| gpui_base::Root::new(stage, window, cx))
            })
            .expect("window")
            .into();
        cx.spawn(async move |cx| {
            wait(400, window, cx).await;
            let _ = window.update(cx, |_, window, cx| match screen.as_str() {
                "profile" => {
                    let list = (1..8).map(|i| serde_json::json!({ "id": format!("00000000-0000-4000-8000-{i:012}"), "name": format!("name {i}") })).collect();
                    profile::open_with(&extra, profile::Opts { from: Some("board".into()), list, ..Default::default() }, window, cx)
                }
                "edit" => profile::open_with("me", profile::Opts { edit: true, ..Default::default() }, window, cx),
                "comments" => profile::open_comments(window, cx),
                "board" => leaderboard::open(window, cx),
                "sheet" => account::open_sheet(window, cx),
                "share" => sharecard::open(window, cx),
                "wrap" => wrapped::open(window, cx),
                "slides" => {
                    let data = std::fs::read(&extra).expect("the season's numbers");
                    orbiterm_ui_profile::slides::open("2026".into(), &serde_json::from_slice(&data).expect("json"), window, cx)
                }
                "privacy" => orbiterm_ui_settings::open_settings(Some("privacy"), window, cx),
                _ => {}
            });
            wait(900, window, cx).await;
            for act in std::env::var("ACTS").unwrap_or_default().split(';').map(str::trim).filter(|a| !a.is_empty()) {
                let (what, rest) = act.split_once(' ').unwrap_or((act, ""));
                let n: Vec<f32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect();
                let at = |i: usize| point(px(n[i]), px(n[i + 1]));
                let left = MouseButton::Left;
                let moved = |p: Point<Pixels>, held: bool| PlatformInput::MouseMove(MouseMoveEvent { position: p, pressed_button: held.then_some(left), ..Default::default() });
                let down = |p| PlatformInput::MouseDown(MouseDownEvent { button: left, position: p, click_count: 1, ..Default::default() });
                let up = |p| PlatformInput::MouseUp(MouseUpEvent { button: left, position: p, click_count: 1, ..Default::default() });
                match what {
                    "click" => [moved(at(0), false), down(at(0)), up(at(0))].into_iter().for_each(|e| send(e, window, cx)),
                    "move" => send(moved(at(0), false), window, cx),
                    "drag" => {
                        [moved(at(0), false), down(at(0))].into_iter().for_each(|e| send(e, window, cx));
                        wait(100, window, cx).await;
                        send(moved(at(2), true), window, cx);
                        wait(100, window, cx).await;
                        send(up(at(2)), window, cx);
                    }
                    "drop" => {
                        let file = rest.splitn(3, ' ').nth(2).expect("a file").into();
                        send(PlatformInput::FileDrop(FileDropEvent::Entered { position: at(0), paths: ExternalPaths(vec![file].into()) }), window, cx);
                        send(PlatformInput::FileDrop(FileDropEvent::Submit { position: at(0) }), window, cx);
                    }
                    "scroll" => send(PlatformInput::Scroll(ScrollEvent { position: at(0), delta: ScrollDelta::Lines(point(0.0, n[2])), ..Default::default() }), window, cx),
                    "key" => key(rest, window, cx),
                    "type" => rest.chars().for_each(|ch| key(&if ch == ' ' { "space".to_owned() } else { ch.to_string() }, window, cx)),
                    "wait" => wait(n[0] as u64, window, cx).await,
                    "live" => {
                        let ev: serde_json::Value = serde_json::from_str(rest).expect("json");
                        cx.update(|cx| {
                            Online::global(cx).unwrap().update(cx, |o, cx| {
                                if let Some(orb) = o.state.orb.as_mut().filter(|_| ev["type"] == "orb") {
                                    orb.balance = ev["orb"]["balance"].as_i64();
                                    cx.emit(OnlineEvent::State);
                                }
                                cx.emit(OnlineEvent::Live(ev));
                            })
                        });
                    }
                    // The AIs' weekly limits, as a list.
                    "limits" => cx.update(|cx| {
                        orbiterm_ui::hub::Hub::global(cx).update(cx, |h, cx| {
                            if let Some(state) = h.state.as_mut() {
                                Arc::make_mut(state).limits_by_ai = serde_json::from_str(rest).expect("json");
                                cx.notify();
                            }
                        })
                    }),
                    "idle" => {
                        let before = count.get();
                        cx.background_executor().timer(Duration::from_millis(n[0] as u64)).await;
                        println!("drawn {} times in {} ms", count.get() - before, n[0]);
                    }
                    "shot" => save(rest, window, cx),
                    _ => panic!("no such act: {act}"),
                }
                wait(150, window, cx).await;
            }
            save(&out, window, cx);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The season's card in columns of three widths, and its icon.
struct Entries(Vec<(f32, Entity<wrapped::EntryCard>)>, Entity<wrapped::EntryIcon>);

impl Entries {
    fn new(cx: &mut Context<Self>) -> Self {
        Entries([330.0, 250.0, 640.0].map(|w| (w, cx.new(wrapped::EntryCard::new))).to_vec(), cx.new(wrapped::EntryIcon::new))
    }
}

impl Render for Entries {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let cards = self.0.iter().map(|(w, card)| div().w(px(*w)).child(card.clone()));
        div().size_full().flex().gap(px(24.0)).child(div().w(px(48.0)).h_full().flex().justify_center().pt(px(300.0)).bg(orbiterm_ui::c("panel")).child(self.1.clone())).child(div().flex().flex_col().gap(px(24.0)).pt(px(24.0)).children(cards))
    }
}

async fn wait(ms: u64, window: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..ms.div_ceil(50) {
        cx.background_executor().timer(Duration::from_millis(50)).await;
        let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
    }
}

fn send(event: PlatformInput, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = window.update(cx, |_, window, cx| window.dispatch_event(event, cx));
}

fn key(name: &str, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let stroke = Keystroke::parse(name.to_owned().leak()).expect("key");
    let _ = window.update(cx, |_, window, cx| {
        window.dispatch_keystroke(stroke.clone(), cx);
        window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: stroke }), cx);
    });
}

fn save(out: &str, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
    image.save(out).expect("png");
}
