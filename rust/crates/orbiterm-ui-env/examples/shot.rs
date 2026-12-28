//! Draws one of the env screens to a PNG without showing a window, with a made-up server and made-up files:
//! `shot out.png width height screen theme lang [step ...]` - screen: editor, picker, empty, offer, hub, hub-empty, invite, sheet,
//! side. A step is `x,y` (a click), `r:x,y` (the right button), `k:key` (a key, "cmd-s"), `t:text` (typing), `w:ms` (a
//! wait), `s:on` / `s:off` (the streamer mode) or `x:what` (the server: `Fake::happen`).
//! Run it with ORBITERM_DATA_DIR, HOME and SHOT_DIR set to scratch folders.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, themes};
use orbiterm_env::types::EnvInitial;
use orbiterm_env::{ApiReply, EnvClient};
use orbiterm_ui::pages::{self, Frame, Handle};
use orbiterm_ui::{ask, c, em, layer, mono};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

const SHOP: &str = "11111111-1111-4111-8111-111111111111";
const DESIGN: &str = "22222222-2222-4222-8222-222222222222";
const MOBILE: &str = "33333333-3333-4333-8333-333333333333";

/// The page the main window would show in a tab.
type Front = Rc<RefCell<Option<Handle>>>;

struct Tabs(Front);

impl Frame for Tabs {
    fn show_page(&self, key: &str, _: &mut Window, _: &mut App) -> bool {
        self.0.borrow().as_ref().is_some_and(|p| p.key == key)
    }
    fn open_page(&self, page: Handle, window: &mut Window, cx: &mut App) {
        let focus = page.focus(cx);
        *self.0.borrow_mut() = Some(page);
        window.focus(&focus, cx);
    }
    fn drop_page(&self, _: &str, _: &mut Window, _: &mut App) {
        self.0.borrow_mut().take();
    }
    fn front_page(&self, _: &App) -> Option<SharedString> {
        self.0.borrow().as_ref().map(|p| p.key.clone())
    }
    fn open_chat(&self, _: &str, _: &mut Window, _: &mut App) {}
    fn open_terminal(&self, cwd: &Path, _: Option<Vec<String>>, _: &mut Window, _: &mut App) {
        println!("terminal in {}", cwd.display());
    }
    fn front_dir(&self, _: &App) -> PathBuf {
        dir()
    }
    fn open_file(&self, _: &Path, _: &mut Window, _: &mut App) {}
}

struct Stage {
    front: Front,
    /// The env view over a terminal, when that is what is drawn.
    editor: Option<Entity<orbiterm_ui_env::EnvEditor>>,
    side: bool,
    _side: Subscription,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(orbiterm_ui::TEXT));
        let page = self.front.borrow().as_ref().map(|p| p.view.clone());
        let side = if self.side { orbiterm_ui_env::side_row(cx) } else { None };
        div()
            .relative()
            .size_full()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .children(page.map(|p| div().size_full().child(p)))
            .children(self.editor.clone().map(|p| div().size_full().child(p)))
            .children(side.map(|s| div().w(em(24.0)).p(em(1.0)).child(s)))
            .children(orbiterm_ui::shape::watermark(window))
            .children(layer::layers(window, cx))
            .children(ask::layer(window, cx))
    }
}

fn person(id: &str, name: &str, tag: i64) -> Value {
    json!({"id": id, "name": name, "tag": tag})
}

/// `path, name, value, version, by`; without a value it is deleted. The version is its number in the share too.
type Var = (&'static str, &'static str, Option<&'static str>, i64, &'static str);

/// The server's side: three shares (one linked here, one of a friend, one invite), friends and a log. Every value is made up.
struct Fake {
    shop: Mutex<Vec<Var>>,
    shares: Mutex<Vec<Value>>,
    /// How it answers a new share, a member and an accept: "slow", "fail", "offline", or as it should.
    way: Mutex<&'static str>,
}

impl Fake {
    fn new() -> Fake {
        let at = |id: &str, title: &str, owner: Value| json!({"id": id, "title": title, "remotes": [format!("github.com/example/{title}")], "owner": owner});
        let with = |mut a: Value, b: Value| {
            a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
            a
        };
        let (me, ada, linus) = (person("u-me", "Mira Tester", 1201), person("u-ada", "Ada Byron", 42), person("u-lin", "Linus Berg", 7));
        let shares = vec![
            with(at(SHOP, "shop-api", me.clone()), json!({"members": [with(me.clone(), json!({"owner": true})), ada, with(linus.clone(), json!({"admin": true})), with(person("u-gra", "Grace Hale", 88), json!({"invited": true}))],
                "files": [{"path": ".env", "addedBy": "u-me"}, {"path": "apps/web/.env.local", "addedBy": "u-ada"}], "vars": 6, "seq": 6, "updatedAt": "2026-12-28T10:00:00Z"})),
            with(at(DESIGN, "design-system", ada.clone()), json!({"members": [with(ada.clone(), json!({"owner": true})), me], "files": [{"path": ".env", "addedBy": "u-ada"}], "vars": 2, "seq": 2, "updatedAt": "2026-12-27T09:00:00Z"})),
            with(at(MOBILE, "mobile-app", linus.clone()), json!({"members": [with(linus.clone(), json!({"owner": true})), with(person("u-me", "Mira Tester", 1201), json!({"invited": true}))],
                "files": [{"path": ".env", "addedBy": "u-lin"}, {"path": "ios/.env.production", "addedBy": "u-lin"}], "vars": 5, "seq": 5, "updatedAt": "2026-12-28T11:00:00Z", "pending": true, "invitedBy": linus})),
        ];
        let shop = vec![
            (".env", "API_URL", Some("https://api.example.dev"), 1, "u-me"),
            (".env", "DEMO_TOKEN", Some("demo-0000-aaaa"), 2, "u-ada"),
            (".env", "PORT", Some("8080"), 3, "u-me"),
            ("apps/web/.env.local", "NEXT_PUBLIC_URL", Some("https://shop.example.dev"), 4, "u-ada"),
            ("apps/web/.env.local", "SESSION_KEY", Some("demo-1111-bbbb"), 5, "u-ada"),
            ("apps/web/.env.local", "NODE_OPTIONS", Some("--max-old-space-size=2048"), 6, "u-lin"),
        ];
        Fake { shop: Mutex::new(shop), shares: Mutex::new(shares), way: Mutex::new("") }
    }

    /// Something happens on the server: "change", "conflict", "danger" and "delete" in shop-api, or a way to answer.
    fn happen(&self, what: &str) {
        let mut shop = self.shop.lock();
        let next = shop.len() as i64 + 1;
        match what {
            "change" => shop.push((".env", "PORT", Some("9090"), next, "u-ada")),
            // The same name changed here meanwhile.
            "conflict" => {
                shop.push((".env", "DEMO_TOKEN", Some("demo-0000-cccc"), next, "u-ada"));
                let file = dir().join("shop-api/.env");
                let text = std::fs::read_to_string(&file).unwrap().replace("demo-0000-aaaa", "demo-0000-mine");
                std::fs::write(file, text).unwrap();
            }
            "danger" => shop.push((".env", "LD_PRELOAD", Some("/tmp/demo.so"), next, "u-lin")),
            "delete" => shop.push((".env", "API_URL", None, next, "u-lin")),
            "slow" => *self.way.lock() = "slow",
            "fail" => *self.way.lock() = "fail",
            "offline" => *self.way.lock() = "offline",
            _ => *self.way.lock() = "",
        }
        let seq = shop.len();
        self.shares.lock()[0]["seq"] = json!(seq);
    }

    /// A call the user made waits, fails, or never arrives.
    fn answer(&self, json: Value) -> ApiReply {
        let way = *self.way.lock();
        match way {
            "slow" => std::thread::sleep(Duration::from_secs(20)),
            "fail" => return ApiReply { status: 500, json: json!({"error": "server"}) },
            "offline" => return ApiReply::offline(),
            _ => {}
        }
        ApiReply { status: 200, json }
    }
}

impl EnvClient for Fake {
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> ApiReply {
        let since: i64 = path.split_once("since=").and_then(|(_, n)| n.parse().ok()).unwrap_or(0);
        let path = path.split('?').next().unwrap_or(path);
        let friend = |id: &str, name: &str, tag| person(id, name, tag);
        let var = |path: &str, name: &str, value: Option<&str>, version: i64, by: &str| {
            json!({"path": path, "name": name, "value": value, "version": version, "seq": version, "enabled": true, "deleted": value.is_none(), "undo": value.is_none() || (name == "DEMO_TOKEN" && version == 2), "by": by, "at": "2026-12-28T10:00:00Z"})
        };
        let fixed = |seq: i64, files: Value, vars: Vec<Value>| json!({"seq": seq, "files": files, "vars": vars});
        let json = match (method, path) {
            ("GET", "v1/social") => json!({"me": friend("u-me", "Mira Tester", 1201), "friends": [friend("u-ada", "Ada Byron", 42), friend("u-lin", "Linus Berg", 7), friend("u-gra", "Grace Hale", 88),
                friend("0b17b07b-0b17-4b07-8b17-0b17b07b0b17", "Orbit Bot", 1), friend("u-zed", "Zed Quill", 310), friend("u-kim", "Kim Arda", 505)]}),
            ("GET", "v1/account") => json!({"signedIn": true}),
            ("GET", "v1/env/shares") => json!({"shares": if std::env::var("SHOT_EMPTY").is_ok() { Vec::new() } else { self.shares.lock().clone() }}),
            ("GET", p) if p.ends_with("/changes") && p.contains(SHOP) => {
                let shop = self.shop.lock();
                fixed(shop.len() as i64, self.shares.lock()[0]["files"].clone(), shop.iter().filter(|v| v.3 > since).map(|v| var(v.0, v.1, v.2, v.3, v.4)).collect())
            }
            ("GET", p) if p.ends_with("/changes") && p.contains(DESIGN) => {
                fixed(2, json!([{"path": ".env", "addedBy": "u-ada"}]), vec![var(".env", "FIGMA_FILE", Some("demo-file-key"), 1, "u-ada"), var(".env", "TOKENS_URL", Some("https://tokens.example.dev"), 2, "u-ada")])
            }
            ("GET", p) if p.ends_with("/changes") => fixed(5, self.shares.lock()[2]["files"].clone(), vec![
                var(".env", "SITE_URL", Some("https://mobile.example.dev"), 1, "u-lin"), var(".env", "DEMO_ID", Some("demo-3333"), 2, "u-lin"), var(".env", "ANALYTICS_ID", Some("demo-2222"), 3, "u-lin"),
                var(".env", "NODE_OPTIONS", Some("--inspect"), 4, "u-lin"), var("ios/.env.production", "SITE_URL", Some("https://mobile.example.com"), 5, "u-lin")]),
            ("GET", p) if p.ends_with("/log") => log(),
            ("POST", p) if p.ends_with("/changes") => {
                let shop = self.shop.lock();
                let results: Vec<Value> = body.and_then(|b| b["changes"].as_array()).into_iter().flatten().map(|_| json!({"status": "applied", "version": shop.len()})).collect();
                json!({"seq": shop.len(), "results": results})
            }
            ("POST", p) if p.ends_with("/restore") => {
                let mut shop = self.shop.lock();
                let next = shop.len() as i64 + 1;
                if let Some(v) = body.and_then(|b| shop.iter().find(|v| b["path"] == v.0 && b["name"] == v.1).copied()) {
                    shop.push((v.0, v.1, Some("demo-0000-9999"), next, "u-me"));
                }
                json!({"seq": next, "result": {"status": "applied", "value": "demo-0000-9999", "version": next, "enabled": true}})
            }
            ("POST", p) if p.ends_with("/accept") => {
                let mut share = self.shares.lock()[2].clone();
                share["pending"] = json!(false);
                share["members"][1]["invited"] = json!(false);
                self.shares.lock()[2] = share.clone();
                return self.answer(json!({"share": share}));
            }
            ("POST", "v1/env/shares") => {
                let body = body.cloned().unwrap_or_default();
                let mut share = self.shares.lock()[0].clone();
                share["id"] = json!("44444444-4444-4444-8444-444444444444");
                share["title"] = body["title"].clone();
                share["files"] = json!([{"path": ".env", "addedBy": "u-me"}]);
                return self.answer(json!({"share": share}));
            }
            (method, p) if p.contains("/members") || p.contains("/admins/") => {
                let reply = self.answer(json!({}));
                if reply.status == 200 && p.contains(SHOP) {
                    let mut shares = self.shares.lock();
                    let members = shares[0]["members"].as_array_mut().expect("a list");
                    let who = p.rsplit('/').next().unwrap_or_default();
                    let body = body.cloned().unwrap_or_default();
                    match method {
                        "DELETE" => members.retain(|m| m["id"] != who),
                        _ if p.contains("/admins/") => members.iter_mut().filter(|m| m["id"] == who).for_each(|m| m["admin"] = body["admin"].clone()),
                        _ => members.push(json!({"id": body["id"], "name": "New Friend", "tag": 1, "invited": true})),
                    }
                }
                return reply;
            }
            ("DELETE", _) => return self.answer(json!({})),
            _ => json!({}),
        };
        ApiReply { status: 200, json }
    }

    fn host_key(&self) -> String {
        "shot.local".into()
    }

    fn open_folders(&self) -> Vec<String> {
        vec![dir().join("shop-api").to_string_lossy().into_owned()]
    }

    fn recent_folders(&self, _: usize) -> Vec<String> {
        ["shop-api", "blog", "lab"].iter().map(|n| dir().join(n).to_string_lossy().into_owned()).collect()
    }

    fn own_name(&self) -> (Option<String>, Option<i64>) {
        (Some("Mira Tester".into()), Some(1201))
    }
}

fn log() -> Value {
    let (me, ada, linus) = (person("u-me", "Mira Tester", 1201), person("u-ada", "Ada Byron", 42), person("u-lin", "Linus Berg", 7));
    json!({"more": true, "entries": [
        {"id": "9", "at": "2026-12-28T10:12:00Z", "kind": "var_changed", "actor": ada, "path": ".env", "name": "DEMO_TOKEN", "old": "demo-0000-9999", "new": "demo-0000-aaaa"},
        {"id": "8", "at": "2026-12-28T09:30:00Z", "kind": "var_added", "actor": linus, "path": "apps/web/.env.local", "name": "NODE_OPTIONS", "new": "--max-old-space-size=2048"},
        {"id": "7", "at": "2026-12-28T09:05:00Z", "kind": "joined", "actor": linus},
        {"id": "6", "at": "2026-12-27T17:40:00Z", "kind": "var_changed", "actor": me, "path": ".env", "name": "PORT"},
        {"id": "5", "at": "2026-12-27T17:20:00Z", "kind": "admin_on", "actor": me, "target": linus},
        {"id": "4", "at": "2026-12-27T16:00:00Z", "kind": "invited", "actor": me, "target": person("u-gra", "Grace Hale", 88)},
        {"id": "3", "at": "2026-12-27T15:50:00Z", "kind": "file_added", "actor": ada, "path": "apps/web/.env.local", "count": 3},
        {"id": "2", "at": "2026-12-20T12:00:00Z", "kind": "joined", "actor": ada},
        {"id": "1", "at": "2026-12-20T11:00:00Z", "kind": "created", "actor": me, "count": 6}]})
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("SHOT_DIR").expect("SHOT_DIR"))
}

/// Made-up projects: values here are not real.
fn seed() {
    let d = dir();
    let put = |p: &str, text: &str| {
        let path = d.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    put("shop-api/.env", "# demo values\nAPI_URL=https://api.example.dev\nDEMO_TOKEN=demo-0000-aaaa\nPORT=8080\n#DEBUG=1\n");
    put("shop-api/apps/web/.env.local", "NEXT_PUBLIC_URL=https://shop.example.dev\nSESSION_KEY=demo-1111-bbbb\nNODE_OPTIONS=--max-old-space-size=2048\n");
    put("shop-api/.env.example", "API_URL=\nDEMO_TOKEN=\n");
    put("shop-copy/.env", "API_URL=http://localhost:3000\nPORT=8080\nMY_OWN=1\n");
    put("blog/.env", "SITE_URL=https://blog.example.dev\nANALYTICS_ID=demo-2222\n");
    put("blog/.env.production", "SITE_URL=https://blog.example.com\n");
    std::fs::create_dir_all(d.join("lab")).unwrap();
    // Repositories by their address only: that is how a share finds its folder.
    for (name, address) in [("shop-api", "shop-api"), ("shop-copy", "shop-api"), ("blog", "mobile-app")] {
        put(&format!("{name}/.git/HEAD"), "ref: refs/heads/main\n");
        put(&format!("{name}/.git/config"), &format!("[core]\n\trepositoryformatversion = 0\n\tbare = false\n[remote \"origin\"]\n\turl = https://github.com/example/{address}.git\n"));
        std::fs::create_dir_all(d.join(name).join(".git/objects")).unwrap();
        std::fs::create_dir_all(d.join(name).join(".git/refs/heads")).unwrap();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, w, h, screen, theme, lang, steps @ ..] = &args[..] else { panic!("shot out.png width height screen theme lang [step ...]") };
    let (out, screen, theme, lang, steps) = (out.clone(), screen.clone(), theme.clone(), lang.clone(), steps.to_vec());
    let size_ = size(px(w.parse().unwrap_or(1240.0)), px(h.parse().unwrap_or(780.0)));
    seed();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        i18n::set(&lang);
        themes::choose(&theme);
        let fake = Arc::new(Fake::new());
        orbiterm_ui_env::init_with(fake.clone(), Arc::default(), cx);
        let front = Front::default();
        pages::set_frame(Rc::new(Tabs(front.clone())), cx);
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(0.0), px(0.0)), size: size_ })), ..Default::default() };
        let which = screen.clone();
        let window = cx
            .open_window(options, move |window, cx| {
                let folder = |n: &str| dir().join(n).to_string_lossy().into_owned();
                let editor = match which.as_str() {
                    "editor" => Some("shop-api/apps/web"),
                    "offer" => Some("shop-copy"),
                    "picker" => Some("shop-api"),
                    "empty" => Some("lab"),
                    _ => None,
                };
                let editor = editor.map(|n| orbiterm_ui_env::editor(&folder(n), "t1", window, cx));
                if let Some(e) = &editor {
                    window.focus(&e.focus_handle(cx), cx);
                }
                match which.as_str() {
                    "hub" | "hub-empty" | "invite" => orbiterm_ui_env::open_hub(window, cx),
                    "sheet" => orbiterm_ui_env::open_share_sheet(&folder("blog"), window, cx),
                    _ => {}
                }
                let side = orbiterm_ui_env::side_feed(cx);
                let stage = cx.new(|cx: &mut Context<Stage>| Stage { front, editor, side: which == "side", _side: cx.observe(&side, |_, _, cx| cx.notify()) });
                cx.new(|cx| gpui_base::Root::new(stage, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            let draw = |cx: &mut AsyncApp, n: usize, ms: u64| {
                let cx = cx.clone();
                async move {
                    for _ in 0..n {
                        cx.background_executor().timer(Duration::from_millis(ms)).await;
                        let _ = window.update(&mut cx.clone(), |_, window, cx| window.draw(cx).clear(cx));
                    }
                }
            };
            // The made-up server answers: wait for the shares, then link the first one to its folder here.
            for _ in 0..40 {
                draw(cx, 1, 100).await;
                if cx.update(|cx| orbiterm_ui_env::sync(cx).shares().len()) > 0 || std::env::var("SHOT_EMPTY").is_ok() {
                    break;
                }
            }
            let root = dir().join("shop-api").to_string_lossy().into_owned();
            if screen != "invite" {
                cx.update(|cx| orbiterm_ui_env::sync(cx).link(SHOP, &root, EnvInitial::default(), false));
            }
            if screen == "invite" {
                let _ = window.update(cx, |_, window, cx| orbiterm_ui_env::invite(MOBILE, true, window, cx));
            }
            draw(cx, 12, 150).await;
            for step in steps {
                if let Some(ms) = step.strip_prefix("w:") {
                    draw(cx, (ms.parse::<u64>().unwrap_or(300) / 150).max(1) as usize, 150).await;
                } else if let Some(on) = step.strip_prefix("s:") {
                    cx.update(|cx| orbiterm_ui_env::streamer_changed(on == "on", cx));
                    draw(cx, 3, 150).await;
                } else if let Some(what) = step.strip_prefix("x:") {
                    fake.happen(what);
                    let seq = fake.shop.lock().len();
                    cx.update(|cx| orbiterm_ui_env::sync(cx).handle_live(&json!({"type": "env.changed", "id": SHOP, "seq": seq}).to_string()));
                    draw(cx, 12, 150).await;
                } else if let Some(key) = step.strip_prefix("k:") {
                    let key: &'static str = Box::leak(key.to_owned().into_boxed_str());
                    let _ = window.update(cx, |_, window, cx| window.dispatch_keystroke(Keystroke::parse(key).expect("key"), cx));
                    draw(cx, 3, 150).await;
                } else if let Some(text) = step.strip_prefix("t:") {
                    for ch in text.chars() {
                        let _ = window.update(cx, |_, window, cx| {
                            let name: &'static str = Box::leak(ch.to_string().into_boxed_str());
                            let mut k = Keystroke::parse(name).expect("key");
                            k.key_char = Some(ch.to_string());
                            window.dispatch_keystroke(k, cx)
                        });
                    }
                    draw(cx, 3, 150).await;
                } else {
                    let (button, at) = step.strip_prefix("r:").map_or((MouseButton::Left, step.as_str()), |at| (MouseButton::Right, at));
                    let (x, y) = at.split_once(',').expect("a step");
                    let position = point(px(x.parse().expect("x")), px(y.parse().expect("y")));
                    let _ = window.update(cx, |_, window, cx| {
                        let modifiers = Modifiers::default();
                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
                        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }), cx);
                        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }), cx);
                    });
                    draw(cx, 4, 150).await;
                }
            }
            draw(cx, 4, 150).await;
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
