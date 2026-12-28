//! Draws the friends and messages screens to pictures without showing a window, against a made-up server on 127.0.0.1 that
//! this program is itself: `shot_messages <friends|chat|notice|banner|all> <theme> <lang> <width> <height> <folder> [acts.txt]`.
//!
//! The acts are played one after another, a line each: `click x y`, `twice x y`, `right x y`, `move x y`, `drag x y x2 y2`,
//! `scroll x y lines`, `key cmd-enter`, `type words`, `compose text` (an input method's unfinished text), `commit text`,
//! `live {json}` (the live line), `server ok|down|refuse|slow`, `open id`, `wait`-notice `waits sid title`, `over sid`, `wait ms`,
//! `idle ms` (counts what is told to draw), `window start|close|kill|aside|back|name` (the chat's own window), `asked` (what the server was asked since), `tabs`, `lines id`, `shot name`.
//! The clipboard is the user's: run it in a sandbox without `com.apple.pasteboard.1`, a click on a "copy" writes there.

use chrono::{Duration as Span, Local};
use gpui::prelude::*;
use gpui::*;
use orbiterm_cloud::client::{About, AccessKey, Client, Signer};
use orbiterm_cloud::cloud::{Cloud, PlainHost};
use orbiterm_ui::{self as ui, c, em, mono, online::Online};
use orbiterm_ui_messages::banner::RequestBanner;
use orbiterm_ui_messages::chat_window;
use orbiterm_ui_messages::chat::ChatPage;
use orbiterm_ui_messages::friends::FriendsPage;
use orbiterm_ui_messages::notice::{NoticeEvent, NoticeStack, Wait};
use orbiterm_ui_messages::store::{Messages, MessagesEvent};
use orbiterm_ui_messages::{Hooks, MyBadges, set_hooks, set_player};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn ago(minutes: i64) -> String {
    (Local::now() - Span::minutes(minutes)).to_rfc3339()
}

// ----- the made-up server -----

struct Server {
    mode: String,
    social: Value,
    chats: HashMap<String, Vec<Value>>,
    asked: Vec<String>,
}

fn friend(id: &str, name: &str, tag: i64, nick: Option<&str>, presence: &str, level: i64, extra: Value) -> Value {
    let mut f = json!({
        "id": id, "name": name, "tag": tag, "nick": nick, "presence": presence, "afk": false, "unread": 0,
        "xp": { "level": level, "last24": 12000, "total": 90000, "week": 5, "days": [0, 3600, 0, 0, 7200, 0, 1800] },
        "attack": { "unseen": 0 }, "nudge": { "unread": 0 },
    });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        f[k] = v;
    }
    f
}

const RUST: &str = "```rust\nfn visible(list: &ListState, ix: usize) -> bool {\n    let top = list.logical_scroll_top();\n    // the header is item 0\n    top.item_ix <= ix && ix < top.item_ix + 8\n}\n```";

fn server() -> Server {
    let mut friends = vec![
        friend("f1", "kerem", 427, None, "online", 34, json!({ "unread": 2, "last": { "body": "can you look at the splice fix?", "at": ago(4), "mine": false }, "admin": true, "badge": { "id": "flame", "tier": 3 } })),
        friend("f2", "emir", 1, Some("Emir (mac)"), "online", 52, json!({ "nudge": { "unread": 1, "last": { "mine": false, "at": ago(2) } } })),
        friend("f3", "marcus7z", 88, None, "idle", 21, json!({ "afk": true, "last": { "body": "```rust\nfn main() {}\n```", "at": ago(90), "mine": true } })),
        friend("f4", "luna", 3012, None, "dnd", 12, json!({ "attack": { "unseen": 1, "last": { "mine": false, "at": ago(20) } } })),
        friend("f5", "ayse nur", 14, None, "offline", 8, json!({ "xp": { "level": 8, "last24": 0, "days": [0, 0, 0, 0, 0, 1200, 0] }, "last": { "body": "see you tomorrow", "at": ago(1500), "mine": true } })),
        friend("f6", "orhan_with_a_long_name", 2290, Some("Orhan abi, the one from the evening stream"), "offline", 41, json!({ "xp": { "level": 41, "last24": 0, "days": [0, 0, 0, 0, 0, 1, 0] } })),
        friend("f7", "tolga", 777, None, "online", 3, json!({ "xp": { "level": 3, "fire": 1, "last24": 20000, "days": [] } })),
        friend("f8", "zeynep", 5, None, "offline", 27, json!({ "xp": { "level": 27, "last24": 0, "days": [900, 0, 0, 0, 0, 0, 0] }, "last": { "body": "", "at": ago(4000), "mine": false, "sealed": true } })),
        friend("f9", "bob", 1001, None, "invisible", 1, json!({ "xp": Value::Null })),
        friend("f10", "sude", 64, None, "online", 77, json!({ "xp": { "level": 77, "fire": 2, "last24": 40000, "days": [] } })),
    ];
    for i in 0..14 {
        friends.push(friend(&format!("g{i}"), &format!("guest{i}"), 100 + i, None, "offline", 5 + i, json!({})));
    }
    let mut said: Vec<Value> = Vec::new();
    let mut say = |mine: bool, minutes: i64, body: &str, reply: Option<Value>| {
        let id = said.len() as i64 + 1;
        let mut m = json!({ "id": id, "uuid": format!("u{id}"), "mine": mine, "at": ago(minutes), "body": body });
        if let Some(r) = reply {
            m["reply"] = r;
        }
        said.push(m);
    };
    for i in 0..220 {
        say(i % 3 == 1, 60_000 - i * 40, &format!("older message {i}: the quick brown fox jumps over the lazy dog"), None);
    }
    say(false, 3000, "hey, are you around for the Windows test this weekend?", None);
    say(true, 2999, "yes, saturday morning works", None);
    say(true, 2999, "I'll push the build tonight", None);
    say(false, 1500, "pushed the fix. can you look at `ListState::splice` for me? https://orbiterm.dev/changelog", Some(json!({ "uuid": "u223", "who": "me", "text": "I'll push the build tonight" })));
    say(true, 1490, "looks good to me, merging 🔥", None);
    say(false, 1488, "😂😂", None);
    say(false, 180, &format!("here is the check I use:\n{RUST}\nthe header counts as an item"), None);
    say(true, 170, "> the header counts as an item\nright, that is why it starts at 1", Some(json!({ "uuid": "u12", "who": "them", "text": "older message 11" })));
    let long: String = (0..22).map(|i| format!("def step_{i}(x):\n    return x * {i} + 1  # {i}\n")).collect();
    say(true, 168, &format!("```python\n{long}```"), None);
    say(false, 6, "ping me when the VM is free", None);
    say(false, 4, "can you look at the splice fix?", None);
    let chats = HashMap::from([("f1".to_owned(), said), ("f2".to_owned(), vec![json!({ "id": 9000, "uuid": "e1", "mine": false, "at": ago(10), "body": "welcome to the beta" })])]);
    let social = json!({
        "me": { "id": "me", "name": "owen watts", "tag": 8049, "status": "online", "nudges": true, "orb": { "nudgePrice": 20000, "balance": 150000 } },
        "friends": friends,
        "incoming": [
            { "id": "r1", "at": ago(30), "from": { "id": "u1", "name": "deniz", "tag": 17, "level": 19, "mutual": { "count": 2, "people": [{ "id": "f1", "name": "kerem", "tag": 427 }, { "id": "f2", "name": "emir", "tag": 1 }] } } },
            { "id": "r2", "at": ago(3000), "from": { "id": "u2", "name": "mert", "tag": 2204, "level": 6, "mutual": { "count": 0, "people": [] } } },
        ],
        "outgoing": [{ "id": "r3", "at": ago(180), "to": { "id": "u3", "name": "selin", "tag": 4410, "level": 15 } }],
        "now": Local::now().timestamp_millis(),
    });
    Server { mode: "ok".into(), social, chats, asked: Vec::new() }
}

fn answer(s: &mut Server, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    let parts: Vec<&str> = route.trim_start_matches('/').split('/').skip(1).collect();
    match (method, parts.as_slice()) {
        ("GET", ["social"]) => (200, s.social.clone()),
        ("GET", ["account"]) => (200, json!({ "account": { "id": "me", "signed_in": false } })),
        ("GET", ["messages", id]) => {
            let before = query.strip_prefix("before=").and_then(|b| b.parse::<i64>().ok()).unwrap_or(i64::MAX);
            let all: Vec<Value> = s.chats.get(*id).into_iter().flatten().filter(|m| m["id"].as_i64() < Some(before)).cloned().collect();
            let from = all.len().saturating_sub(50);
            let extra = *id == "f1" && before == i64::MAX;
            let attacks = if extra { json!([{ "id": "a1", "mine": true, "at": ago(1400) }]) } else { json!([]) };
            let nudges = if extra { json!([{ "id": "n1", "mine": false, "at": ago(41) }]) } else { json!([]) };
            (200, json!({ "messages": all[from..], "more": from > 0, "attacks": attacks, "nudges": nudges }))
        }
        ("POST", ["messages"]) => {
            let list = s.chats.entry(body["to"].as_str().unwrap_or("").to_owned()).or_default();
            if let Some(there) = list.iter().find(|m| m["uuid"] == body["uuid"]) {
                return (200, json!({ "message": there }));
            }
            let id = 10_000 + list.len() as i64;
            let mut m = json!({ "id": id, "uuid": body["uuid"], "mine": true, "at": ago(0), "body": body["body"] });
            if body["reply"].is_object() {
                m["reply"] = json!({ "uuid": body["reply"]["uuid"], "who": if body["reply"]["mine"] == json!(true) { "me" } else { "them" }, "text": body["reply"]["text"] });
            }
            list.push(m.clone());
            (200, json!({ "message": m }))
        }
        ("POST", ["friends", "requests"]) => match body["handle"].as_str().unwrap_or("") {
            "nobody#1" => (404, json!({ "error": "not_found" })),
            h => {
                let (name, tag) = h.split_once('#').unwrap_or((h, "0"));
                let r = json!({ "id": format!("s-{name}"), "at": ago(0), "to": { "id": format!("p-{name}"), "name": name, "tag": tag.parse::<i64>().unwrap_or(0), "level": 4 } });
                s.social["outgoing"].as_array_mut().unwrap().insert(0, r.clone());
                (200, json!({ "request": r }))
            }
        },
        ("POST", ["friends", "requests", id, "accept"]) => {
            let list = s.social["incoming"].as_array_mut().unwrap();
            let Some(i) = list.iter().position(|r| r["id"] == json!(id)) else { return (404, json!({ "error": "not_found" })) };
            let who = list.remove(i)["from"].clone();
            let f = friend(who["id"].as_str().unwrap(), who["name"].as_str().unwrap(), who["tag"].as_i64().unwrap(), None, "online", who["level"].as_i64().unwrap_or(1), json!({}));
            s.social["friends"].as_array_mut().unwrap().push(f.clone());
            (200, json!({ "friend": f }))
        }
        ("DELETE", ["friends", "requests", id]) => {
            for k in ["incoming", "outgoing"] {
                s.social[k].as_array_mut().unwrap().retain(|r| r["id"] != json!(id));
            }
            (200, json!({}))
        }
        ("DELETE", ["friends", id]) => {
            s.social["friends"].as_array_mut().unwrap().retain(|r| r["id"] != json!(id));
            (200, json!({}))
        }
        ("PUT", ["friends", _, "nickname"]) => (200, json!({ "nick": body["nick"] })),
        ("POST", ["friends", id, "nudge"]) => (200, json!({ "sent": true, "now": Local::now().timestamp_millis(), "nudge": { "id": format!("n-{}", s.asked.len()), "with": id, "mine": true, "at": ago(0) }, "readyAt": Local::now().timestamp_millis() + 60_000, "why": "wait" })),
        _ => (200, json!({})),
    }
}

fn serve(mut stream: TcpStream, server: &Mutex<Server>) -> Option<()> {
    let mut read = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    read.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let (method, path) = (words.next()?.to_owned(), words.next()?.to_owned());
    let mut length = 0;
    loop {
        let mut head = String::new();
        read.read_line(&mut head).ok()?;
        if head.trim().is_empty() {
            break;
        }
        if let Some(n) = head.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    read.read_exact(&mut body).ok()?;
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let mode = {
        let mut s = server.lock().unwrap();
        let said = if body.is_null() { String::new() } else { format!(" {body}") };
        s.asked.push(format!("{method} {path}{said}").chars().take(170).collect());
        s.mode.clone()
    };
    let (status, out) = match mode.as_str() {
        "down" => return None,
        "refuse" => (403, json!({ "error": "not_friends" })),
        m => {
            if m == "slow" {
                std::thread::sleep(Duration::from_millis(1500));
            }
            answer(&mut server.lock().unwrap(), &method, &path, &body)
        }
    };
    let out = out.to_string();
    write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).ok()
}

// ----- the window -----

struct Stage(Vec<AnyView>);

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(ui::TEXT));
        div()
            .relative()
            .size_full()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .children(self.0.iter().enumerate().map(|(i, v)| if i == 0 { div().size_full().child(v.clone()) } else { div().absolute().right(px(12.0)).bottom(px(12.0)).flex().justify_end().child(v.clone()) }))
            .children(ui::layer::layers(window, cx))
            .children(ui::ask::layer(window, cx))
    }
}

struct Blank;
impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

struct Banner(Entity<RequestBanner>);
impl Render for Banner {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().relative().size_full().pt(px(64.0)).child(self.0.clone())
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut next = |or: &str| args.next().unwrap_or_else(|| or.into());
    let (screen, theme, lang) = (next("friends"), next("atalay"), next("en"));
    let (w, h): (f32, f32) = (next("1240").parse().expect("a width"), next("780").parse().expect("a height"));
    let folder = next(".");
    let acts = args.next().map(|f| std::fs::read_to_string(f).expect("the acts")).unwrap_or_default();
    let data = format!("{folder}/data-{}", std::process::id());
    std::fs::create_dir_all(&data).expect("the data folder");
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}/", listener.local_addr().expect("a port"));
    // Nothing of the user's own is touched: the data, the home folder.
    unsafe {
        std::env::set_var("ORBITERM_DATA_DIR", &data);
        std::env::set_var("HOME", &data);
        std::env::set_var("ORBITERM_HIDDEN", "1");
    }
    tracing_subscriber::fmt().with_env_filter("warn").init();
    let made_up = Arc::new(Mutex::new(server()));
    let on_line = made_up.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let s = on_line.clone();
            std::thread::spawn(move || serve(stream, &s));
        }
    });
    set_player(|name| println!("sound {name}"));
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        ui::init(cx);
        orbiterm_base::i18n::set(&lang);
        orbiterm_base::themes::preview(&theme);
        let client = Client::with(address.parse().expect("an address"), About::new("0.40.0", 40), Signer::with_key("k", b"s"), AccessKey::none());
        client.set_token(Some("test-token"));
        let (cloud, news) = Cloud::with_client(client, Arc::new(PlainHost));
        Online::init(cloud, news, cx);
        Online::global(cx).expect("just made").update(cx, |o, _| {
            o.state.registered = Some(true);
            o.state.xp = serde_json::from_value(json!({ "level": 34, "rank": "", "xp": 5200, "from": 5000, "to": 6000, "today": 8100, "rested": 0, "week": 0, "goal": 0, "streak": 3, "bonus": 0, "total": 900000, "show": true })).ok();
        });
        let chip = |s: String| div().px(em(0.3)).bg(c("cyan")).text_color(c("ink")).child(s).into_any_element();
        let hooks = Hooks {
            badge: Some(Rc::new(move |_, tier, side, _| div().size(em(side)).rounded_full().bg(c("cyan")).child(tier.to_string()).into_any_element())),
            badge_name: Some(Rc::new(|_, _| "Night Owl".into())),
            badges: Some(Rc::new(|_| Some(MyBadges { earned: 12, shown: Some(("flame".into(), 2)), medal: false }))),
            tongues: Some(Rc::new(|fire, _| div().absolute().bottom_0().left_0().right_0().h(em(1.0)).bg(if fire > 1 { c("cyan") } else { c("accent") }).opacity(0.3).into_any_element())),
            fire_back: Some(Rc::new(move |_, _| Some(chip("fire back".into())))),
            ..Default::default()
        };
        set_hooks(hooks, cx);
        let store = Messages::init(cx);
        store.update(cx, |m, cx| m.load(cx));
        cx.subscribe(&store, |_, ev: &MessagesEvent, _| match ev {
            MessagesEvent::Open(id) => println!("event open {id}"),
            MessagesEvent::Profile(id) => println!("event profile {id}"),
            MessagesEvent::Shake(id) => println!("event shake {id}"),
            MessagesEvent::Notice(_) => println!("event notice"),
            _ => {}
        })
        .detach();
        let told = Rc::new(Cell::new(0));
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let (mut chat, mut notices) = (None, None);
        let window: AnyWindowHandle = cx
            .open_window(options, |window, cx| {
                let main: AnyView = match screen.as_str() {
                    "friends" => cx.new(|cx| FriendsPage::new(store.clone(), window, cx)).into(),
                    "banner" => {
                        let banner = cx.new(|cx| RequestBanner::new(store.clone(), cx));
                        cx.new(|_| Banner(banner)).into()
                    }
                    "chat" => {
                        let page = cx.new(|cx| ChatPage::in_window(store.clone(), window, cx));
                        let t = told.clone();
                        cx.observe(&page, move |_, _| t.set(t.get() + 1)).detach();
                        chat = Some(page.clone());
                        page.into()
                    }
                    _ => cx.new(|_| Blank).into(),
                };
                let stack = cx.new(|cx| NoticeStack::new(store.clone(), window, cx));
                cx.subscribe(&stack, |_, ev: &NoticeEvent, _| match ev {
                    NoticeEvent::Open(id) => println!("notice open {id}"),
                    NoticeEvent::Chat(id) => println!("notice chat {id}"),
                    NoticeEvent::Empty => println!("notice empty"),
                })
                .detach();
                let t = told.clone();
                cx.observe(&stack, move |_, _| t.set(t.get() + 1)).detach();
                notices = Some(stack.clone());
                let stage = cx.new(|_| Stage(vec![main, stack.into()]));
                cx.new(|cx| gpui_base::Root::new(stage, window, cx))
            })
            .expect("window")
            .into();
        let t = told.clone();
        cx.observe(&store, move |_, _| t.set(t.get() + 1)).detach();
        let notices = notices.expect("just made");
        cx.spawn(async move |cx| {
            wait(900, window, cx).await;
            let tr = |cx: &mut AsyncApp, ev: PlatformInput| _ = window.update(cx, |_, window, cx| window.dispatch_event(ev, cx));
            for act in acts.lines().map(str::trim).filter(|a| !a.is_empty() && !a.starts_with('#')) {
                let (what, rest) = act.split_once(' ').unwrap_or((act, ""));
                println!("> {act}");
                let n: Vec<f32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect();
                let at = |i: usize| point(px(n[i]), px(n[i + 1]));
                let mouse = |cx: &mut AsyncApp, button, clicks: usize| {
                    tr(cx, PlatformInput::MouseMove(MouseMoveEvent { position: at(0), ..Default::default() }));
                    for click_count in 1..=clicks {
                        tr(cx, PlatformInput::MouseDown(MouseDownEvent { button, position: at(0), click_count, ..Default::default() }));
                        tr(cx, PlatformInput::MouseUp(MouseUpEvent { button, position: at(0), click_count, ..Default::default() }));
                    }
                };
                match what {
                    "click" => mouse(cx, MouseButton::Left, 1),
                    "twice" => mouse(cx, MouseButton::Left, 2),
                    "right" => mouse(cx, MouseButton::Right, 1),
                    "move" => tr(cx, PlatformInput::MouseMove(MouseMoveEvent { position: at(0), ..Default::default() })),
                    "drag" => {
                        tr(cx, PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at(0), click_count: 1, ..Default::default() }));
                        for i in 1..=4 {
                            let k = i as f32 / 4.0;
                            tr(cx, PlatformInput::MouseMove(MouseMoveEvent { position: at(0) + (at(2) - at(0)) * k, pressed_button: Some(MouseButton::Left), ..Default::default() }));
                            wait(50, window, cx).await;
                        }
                        tr(cx, PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at(2), click_count: 1, ..Default::default() }));
                    }
                    "scroll" => tr(cx, PlatformInput::Scroll(ScrollEvent { position: at(0), delta: ScrollDelta::Lines(point(0.0, n[2])), ..Default::default() })),
                    "key" => key(rest, window, cx),
                    "type" => rest.chars().for_each(|c| key(&if c == ' ' { "space".to_owned() } else { c.to_string() }, window, cx)),
                    "compose" | "commit" => {
                        if let Some(page) = &chat {
                            let _ = window.update(cx, |_, window, cx| {
                                page.read(cx).input().clone().update(cx, |i, cx| if what == "compose" { i.replace_and_mark_text_in_range(None, rest, None, window, cx) } else { i.replace_text_in_range(None, rest, window, cx) })
                            });
                        }
                    }
                    "live" => {
                        let ev: Value = serde_json::from_str(&rest.replace("NOW", &ago(0))).expect("an event");
                        store.update(cx, |m, cx| m.live(&ev, cx));
                    }
                    "server" => made_up.lock().unwrap().mode = rest.into(),
                    "open" => store.update(cx, |m, cx| _ = m.open(Some(rest).filter(|r| !r.is_empty()), cx)),
                    "seen" => store.update(cx, |m, cx| m.set_seen(rest == "yes", cx)),
                    "waits" => {
                        let (sid, title) = rest.split_once(' ').unwrap_or((rest, ""));
                        let w = Wait { sid: sid.into(), title: title.into(), folder: "Claude · orbiterm-api".into(), what: "approval: rm -rf node_modules && pnpm install --frozen-lockfile, then run the whole build again and tell me what changed since the last time it passed on this machine and on the other one".into() };
                        let _ = window.update(cx, |_, window, cx| notices.update(cx, |s, cx| s.wait(w, window, cx)));
                    }
                    "over" => _ = window.update(cx, |_, window, cx| notices.update(cx, |s, cx| s.wait_over(rest, window, cx))),
                    "wait" => wait(n[0] as u64, window, cx).await,
                    "idle" => {
                        told.set(0);
                        cx.background_executor().timer(Duration::from_millis(n[0] as u64)).await;
                        println!("told to draw {} times in {} ms", told.get(), n[0]);
                    }
                    // The chat's own window, never shown: `window start|close|aside|back`, or its picture under this name.
                    "window" => match rest {
                        "start" => cx.update(|cx| _ = chat_window::start(cx)),
                        "close" => cx.update(|cx| {
                            if let Some(w) = chat_window::start(cx).read(cx).handle() {
                                println!("  closed {}", chat_window::close_tab(w, cx));
                            }
                        }),
                        "kill" => {
                            if let Some(w) = cx.update(|cx| chat_window::start(cx).read(cx).handle()) {
                                let _ = w.update(cx, |_, window, _| window.remove_window());
                            }
                        }
                        "aside" | "back" => cx.update(|cx| chat_window::step_aside(rest == "aside", cx)),
                        name => match cx.update(|cx| chat_window::start(cx).read(cx).handle()) {
                            Some(w) => {
                                wait(500, w, cx).await;
                                println!("  {:?}", w.update(cx, |_, window, _| (window.bounds().size, window.is_window_active(), window.window_title())));
                                save(&format!("{folder}/{name}.png"), w, cx);
                            }
                            None => println!("  no window"),
                        },
                    },
                    "asked" => made_up.lock().unwrap().asked.drain(..).for_each(|a| println!("  {a}")),
                    "tabs" => println!("  {}", store.read_with(cx, |m, _| format!("tabs {:?} front {:?} unread {}", m.tabs, m.front, m.unread()))),
                    "lines" => println!("  {}", store.read_with(cx, |m, _| m.convs.get(rest).map(|c| c.entries.iter().rev().take(6).map(|e| e.msg().map_or(e.key(), |m| format!("{}:{:?}:{}", m.id, m.state, m.body.chars().take(30).collect::<String>()))).collect::<Vec<_>>().join(" | ")).unwrap_or_default())),
                    "shot" => save(&format!("{folder}/{rest}.png"), window, cx),
                    _ => panic!("no such act: {act}"),
                }
                wait(100, window, cx).await;
            }
            save(&format!("{folder}/last.png"), window, cx);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

async fn wait(ms: u64, window: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..ms.div_ceil(50) {
        cx.background_executor().timer(Duration::from_millis(50)).await;
        let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
    }
}

fn key(name: &str, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let stroke = Keystroke::parse(name.to_owned().leak()).expect("a key");
    let _ = window.update(cx, |_, window, cx| window.dispatch_keystroke(stroke, cx));
}

fn save(out: &str, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
    image.save(out).expect("png");
}
