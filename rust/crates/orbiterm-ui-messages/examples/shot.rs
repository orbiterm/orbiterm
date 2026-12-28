//! Draws a screen of the friends and messages to a PNG without showing a window, with made-up people and words:
//! `shot <screen> <theme> <lang> <width> <height> <out.png> [data folder]`. Screens: friends, friends-empty, friends-menu,
//! chat, chat-big, chat-code, chat-old, picker, nick, notice-message, notice-request, notice-friend, notice-nudge, notice-online.

use chrono::{Duration as Span, Local};
use gpui::*;
use orbiterm_ui::{self as ui, c, em, mono};
use orbiterm_ui_messages::chat::ChatPage;
use orbiterm_ui_messages::friends::FriendsPage;
use orbiterm_ui_messages::notice::NoticeStack;
use orbiterm_ui_messages::store::{Messages, Notice, NoticeKind, Sent};
use serde_json::{Value, json};
use std::time::Duration;

fn at(days: i64, hour: u32, minute: u32) -> String {
    let d = Local::now().date_naive() - Span::days(days);
    d.and_hms_opt(hour, minute, 0).unwrap().and_local_timezone(Local).unwrap().to_rfc3339()
}

fn ago(minutes: i64) -> String {
    (Local::now() - Span::minutes(minutes)).to_rfc3339()
}

fn friend(id: &str, name: &str, tag: i64, nick: Option<&str>, presence: &str, level: i64, extra: Value) -> Value {
    let mut f = json!({
        "id": id, "name": name, "tag": tag, "nick": nick, "presence": presence, "afk": false, "unread": 0,
        "xp": { "level": level, "last24": 3 * 3600 + 20 * 60, "days": [0, 3600, 0, 0, 7200, 0, 1800] },
        "attack": { "unseen": 0 }, "nudge": { "unread": 0 },
    });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        f[k] = v;
    }
    f
}

fn snapshot(empty: bool) -> Value {
    let friends = if empty {
        json!([])
    } else {
        json!([
            friend("f1", "kerem", 427, None, "online", 34, json!({ "unread": 2, "last": { "body": "can you look at the splice fix?", "at": ago(4), "mine": false }, "admin": true })),
            friend("f2", "emir", 1, Some("Emir (mac)"), "online", 52, json!({ "nudge": { "unread": 1, "last": { "mine": false, "at": ago(2) } } })),
            friend("f3", "marcus7z", 88, None, "idle", 21, json!({ "afk": true, "last": { "body": "```rust\nfn main() {}\n```", "at": ago(90), "mine": true } })),
            friend("f4", "luna", 3012, None, "dnd", 12, json!({ "attack": { "unseen": 1, "last": { "mine": false, "at": ago(20) } }, "unread": 0 })),
            friend("f5", "ayşe nur", 14, None, "offline", 8, json!({ "xp": { "level": 8, "last24": 0, "days": [0, 0, 0, 0, 0, 1200, 0] }, "last": { "body": "see you tomorrow", "at": ago(1500), "mine": true } })),
            friend("f6", "orhan", 2290, Some("Orhan abi"), "offline", 41, json!({ "xp": { "level": 41, "last24": 0, "days": [0, 0, 0, 0, 0, 0, 0] } })),
            friend("f7", "tolga", 777, None, "online", 3, json!({})),
            friend("f8", "zeynep", 5, None, "offline", 27, json!({ "xp": { "level": 27, "last24": 0, "days": [900, 0, 0, 0, 0, 0, 0] }, "last": { "body": "", "at": ago(4000), "mine": false, "sealed": true } })),
            friend("f9", "bob", 1001, None, "offline", 1, json!({ "xp": { "level": 1, "last24": 0, "days": [] } })),
        ])
    };
    json!({
        "me": { "id": "me", "name": "atalay", "tag": 8049, "status": "online", "nudges": true, "orb": { "nudgePrice": 20000, "balance": 150000 } },
        "friends": friends,
        "incoming": if empty { json!([]) } else { json!([
            { "id": "r1", "at": ago(30), "from": { "id": "u1", "name": "deniz", "tag": 17, "xp": { "level": 19 }, "mutual": { "count": 2, "people": [{ "id": "f1", "name": "kerem", "tag": 427 }, { "id": "f2", "name": "emir", "tag": 1 }] } } },
            { "id": "r2", "at": ago(3000), "from": { "id": "u2", "name": "mert", "tag": 2204, "xp": { "level": 6 }, "mutual": { "count": 0, "people": [] } } },
        ]) },
        "outgoing": if empty { json!([]) } else { json!([{ "id": "r3", "at": ago(180), "to": { "id": "u3", "name": "selin", "tag": 4410, "xp": { "level": 15 } } }]) },
        "now": Local::now().timestamp_millis(),
    })
}

const RUST: &str = "```rust\nfn visible(list: &ListState, ix: usize) -> bool {\n    let top = list.logical_scroll_top();\n    // the header is item 0\n    top.item_ix <= ix && ix < top.item_ix + 8\n}\n```";

fn long_code() -> String {
    let mut s = String::from("```python\n");
    for i in 0..22 {
        s.push_str(&format!("def step_{i}(x):\n    return x * {i} + 1  # {i}\n"));
    }
    s.push_str("```");
    s
}

fn chat_json(big: bool) -> Value {
    let mut m: Vec<Value> = Vec::new();
    let mut id = 1;
    let mut push = |mine: bool, at: String, body: String, reply: Option<Value>| {
        let mut v = json!({ "id": id, "mine": mine, "at": at, "uuid": format!("u{id}"), "body": body });
        if let Some(r) = reply {
            v["reply"] = r;
        }
        m.push(v);
        id += 1;
    };
    if big {
        for i in 0..5000 {
            let day = 40 - (i / 140) as i64;
            let (h, mi) = (9 + (i % 140) / 12, (i % 12) * 5);
            push(i % 3 == 1, at(day, h as u32 % 24, mi as u32), format!("message number {i}: the quick brown fox jumps over the lazy dog"), None);
        }
    } else {
        push(false, at(2, 21, 2), "hey, are you around for the Windows test this weekend?".into(), None);
        push(true, at(2, 21, 3), "yes, saturday morning works".into(), None);
        push(true, at(2, 21, 3), "I'll push the build tonight".into(), None);
        push(false, at(1, 10, 0), "pushed the fix. can you look at `ListState::splice` for me? https://orbiterm.dev/changelog".into(), Some(json!({ "uuid": "u3", "who": "me", "text": "I'll push the build tonight" })));
        push(true, at(1, 10, 6), "looks good to me, merging 🔥".into(), None);
        push(false, at(1, 10, 7), "😂😂".into(), None);
        push(false, at(0, 8, 41), format!("here is the check I use:\n{RUST}\nthe header counts as an item"), None);
        push(true, at(0, 8, 44), "> the header counts as an item\nright, that is why it starts at 1".into(), Some(json!({ "uuid": "u7", "who": "them", "text": "here is the check I use" })));
        push(true, at(0, 8, 46), long_code(), None);
        push(false, ago(40), "are you still there?".into(), None);
        push(false, ago(6), "ping me when the VM is free".into(), None);
        push(false, ago(4), "can you look at the splice fix?".into(), None);
    }
    json!({
        "messages": m, "more": true,
        "attacks": if big { json!([]) } else { json!([{ "id": "a1", "mine": true, "at": at(1, 11, 20) }]) },
        "nudges": if big { json!([]) } else { json!([{ "id": "n1", "mine": false, "at": ago(41) }]) },
    })
}

fn chat_of(v: Value) -> orbiterm_cloud::messages::Chat {
    serde_json::from_value(v).expect("a chat")
}

struct Stage {
    child: AnyView,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(ui::TEXT));
        div()
            .relative()
            .size_full()
            .p(px(8.0))
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .child(div().size_full().rounded(em(0.6)).border_1().border_color(ui::line()).bg(c("panel")).overflow_hidden().child(self.child.clone()))
            .children(ui::layer::layers(window, cx))
            .children(ui::ask::layer(window, cx))
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let screen = args.next().expect("shot <screen> <theme> <lang> <w> <h> <out> [folder]");
    let theme = args.next().unwrap_or_else(|| "atalay".into());
    let lang = args.next().unwrap_or_else(|| "en".into());
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let out = args.next().expect("an output file");
    let folder = args.next().unwrap_or_else(|| "/private/tmp/claude-501/s/659139701286/scratchpad/shot-data".into());
    std::fs::create_dir_all(&folder).expect("the data folder");
    // Nothing of the user's own is touched: the data, the home folder.
    unsafe {
        std::env::set_var("ORBITERM_DATA_DIR", &folder);
        std::env::set_var("HOME", &folder);
    }
    tracing_subscriber::fmt().with_env_filter("warn").init();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        ui::init(cx);
        orbiterm_base::i18n::set(&lang);
        orbiterm_base::themes::preview(&theme);
        let store = Messages::init(cx);
        let empty = screen == "friends-empty";
        store.update(cx, |m, cx| {
            m.apply(snapshot(empty));
            m.loaded = true;
            if screen.starts_with("chat") || screen == "picker" {
                let big = screen == "chat-big";
                let unread = m.friend("f1").map_or(0, |f| f.unread);
                m.fill("f1", chat_of(chat_json(big)), unread, cx);
                if !big {
                    if let Some(c) = m.convs.get_mut("f1") {
                        use orbiterm_ui_messages::store::{Entry, Msg};
                        let now = Local::now().timestamp_millis();
                        let mk = |uuid: &str, body: &str, state: Sent, at: i64| {
                            Entry::Msg(Msg { id: 0, uuid: uuid.into(), mine: true, at, body: body.into(), sealed: false, reply: None, state })
                        };
                        c.entries.push(mk("x1", "this one did not go out", Sent::Failed("offline".into()), now - 120_000));
                        c.entries.push(mk("x2", "and this one is on its way", Sent::Sending, now - 5_000));
                        orbiterm_ui_messages::store::Messages::rebuild(c);
                    }
                }
                m.fill("f2", chat_of(json!({ "messages": [{ "id": 900, "mine": false, "at": ago(10), "uuid": "e1", "body": "welcome to the beta" }], "more": false })), 0, cx);
                m.fill("f3", chat_of(json!({ "messages": [], "more": false })), 0, cx);
                m.tabs = vec!["f1".into(), "f2".into(), "f3".into()];
                m.front = Some("f1".into());
                if let Some(f) = m.convs.get_mut("f2") {
                    f.new_from = None;
                }
            }
        });
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let screen2 = screen.clone();
        let store_for_window = store.clone();
        let mut chat: Option<Entity<ChatPage>> = None;
        let mut picker_window: Option<Entity<FriendsPage>> = None;
        let window = cx
            .open_window(options, |window, cx| {
                let child: AnyView = if screen2.starts_with("friends") || screen2 == "nick" {
                    let page = cx.new(|cx| FriendsPage::new(store_for_window.clone(), window, cx));
                    picker_window = Some(page.clone());
                    page.into()
                } else if screen2.starts_with("notice") {
                    let stack = cx.new(|cx| NoticeStack::new(store_for_window.clone(), window, cx));
                    let n = |kind| Notice { n: 1, kind };
                    let kind = match screen2.as_str() {
                        "notice-request" => NoticeKind::Request { id: "r1".into(), who: orbiterm_ui_messages::data::Person { id: "u1".into(), name: "deniz".into(), tag: 17, level: 19, avatar: None, admin: false } },
                        "notice-friend" => NoticeKind::Friend { friend: "f7".into() },
                        "notice-nudge" => NoticeKind::Nudge { friend: "f2".into(), said: Some(("welcome to the beta".into(), Local::now().timestamp_millis() - 600_000)) },
                        "notice-online" => NoticeKind::Online { friend: "f7".into() },
                        _ => NoticeKind::Message { friend: "f1".into(), body: "can you look at the splice fix? I pushed it a minute ago and the list jumps when older messages load".into(), sealed: false },
                    };
                    stack.update(cx, |s, cx| s.push(n(kind), window, cx));
                    stack.into()
                } else {
                    let page = cx.new(|cx| ChatPage::new(store_for_window.clone(), window, cx));
                    chat = Some(page.clone());
                    page.into()
                };
                let stage = cx.new(|_| Stage { child });
                cx.new(|cx| gpui_base::Root::new(stage, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        let screen3 = screen.clone();
        cx.spawn(async move |cx| {
            let draw = |cx: &mut AsyncApp| {
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            };
            for _ in 0..4 {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                draw(cx);
            }
            // What the screen needs done to it before the picture.
            let _ = window.update(cx, |_, window, cx| match screen3.as_str() {
                "chat-code" => {
                    if let Some(c) = &chat {
                        c.update(cx, |p, cx| {
                            p.reply_to("u5", window, cx);
                            p.set_text("fn main() {\n    println!(\"hi\");\n}", true, window, cx);
                        });
                    }
                }
                "picker" => {
                    if let Some(c) = &chat {
                        c.update(cx, |p, cx| {
                            p.set_text("good morning :fi", false, window, cx);
                            p.open_picker(window, cx);
                        });
                    }
                }
                "chat-old" => {
                    if let Some(c) = &chat {
                        c.update(cx, |p, cx| p.scroll_by(-5, cx));
                    }
                }
                "chat-big" => {
                    if let Some(c) = &chat {
                        c.update(cx, |p, cx| p.scroll_by(-2500, cx));
                    }
                }
                "friends-menu" => {
                    if let Some(p) = &picker_window {
                        p.update(cx, |p, cx| p.show_menu_for("f2", point(px(520.0), px(420.0)), window, cx));
                    }
                }
                "nick" => {
                    orbiterm_ui_messages::parts::nick_dialog(&store, "f2", window, cx);
                }
                _ => {}
            });
            for _ in 0..5 {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                draw(cx);
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
