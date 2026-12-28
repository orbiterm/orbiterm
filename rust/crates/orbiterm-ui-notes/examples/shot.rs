//! Draws the notes to a PNG without showing a window: `shot out.png theme lang width height scene`.
//! Scenes: board, note, slash, type (typing into the note), select, secret, menu. Use a scratch ORBITERM_DATA_DIR.

use gpui::*;
use orbiterm_notes::document::Block;
use orbiterm_ui_notes as notes;
use std::time::{Duration, Instant};

fn main() {
    let mut a = std::env::args().skip(1);
    let out = a.next().expect("shot out.png theme lang width height scene");
    let theme = a.next().unwrap_or_else(|| "orbiterm".into());
    let lang = a.next().unwrap_or_else(|| "en".into());
    let w: f32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let scene = a.next().unwrap_or_else(|| "note".into());
    tracing_subscriber::fmt().with_env_filter("warn").init();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        orbiterm_base::i18n::set(&lang);
        orbiterm_base::themes::preview(&theme);
        let Some(n) = notes::init(cx) else { panic!("notes did not open") };
        let lib = n.read(cx).lib.clone();
        let t0 = Instant::now();
        let id = seed(&lib, &scene);
        eprintln!("seeded in {:?}", t0.elapsed());
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let board = scene == "board" || scene == "menu";
        let mut keep = None;
        let window = cx
            .open_window(options, |window, cx| {
                let view: AnyView = if board {
                    let b = cx.new(|cx| notes::board::NotesBoard::new(window, cx));
                    b.into()
                } else {
                    let p = cx.new(|cx| notes::NotePanel::new(Some(id.clone()), window, cx));
                    keep = Some(p.clone());
                    p.into()
                };
                cx.new(|cx| gpui_base::Root::new(view, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        let panel = keep;
        cx.spawn(async move |cx| {
            let frame = |cx: &mut AsyncApp| {
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            };
            for _ in 0..8 {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                frame(cx);
            }
            if let Some(p) = &panel {
                let ed = cx.update(|cx| p.read(cx).editor().cloned());
                if let Some(ed) = ed {
                    let _ = window.update(cx, |_, window, cx| ed.update(cx, |e, cx| e.focus(window, cx)));
                    frame(cx);
                    let keys: Vec<&str> = match scene.as_str() {
                        "slash" => vec!["enter", "/", "h", "e"],
                        "type" => {
                            let t0 = Instant::now();
                            let mut v = vec!["end"];
                            for c in "hello wor".chars() {
                                v.push(Box::leak(c.to_string().into_boxed_str()));
                            }
                            let _ = t0;
                            v
                        }
                        "select" => vec!["cmd-a"],
                        "secret" => vec!["down", "down"],
                        _ => vec![],
                    };
                    let keys = if scene == "big" { let mut v = vec!["down"; 40]; for _ in 0..150 { v.extend(["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]); } v } else { keys };
                    let mut worst = Duration::ZERO;
                    let mut total = Duration::ZERO;
                    let mut n = 0;
                    for k in keys {
                        let t0 = Instant::now();
                        let _ = window.update(cx, |_, window, cx| {
                            window.dispatch_keystroke(Keystroke::parse(k).expect("key"), cx);
                            window.draw(cx).clear(cx);
                        });
                        if scene == "big" && n < 3 && k.len() > 1 { eprintln!("key {k}: {:?}", t0.elapsed()); }
                        if scene == "big" && k.len() == 1 {
                            let d = t0.elapsed();
                            worst = worst.max(d);
                            total += d;
                            n += 1;
                        }
                    }
                    if n > 0 {
                        eprintln!("typing: avg {:?} worst {:?} over {n} keys", total / n, worst);
                    }
                }
            }
            for _ in 0..3 {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                frame(cx);
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| {
                notes::close(cx);
                cx.quit()
            });
        })
        .detach();
    });
}

/// Scratch notes: a page with every block, a secret, a link; and a few others for the board.
fn seed(lib: &std::sync::Arc<orbiterm_notes::library::Library>, scene: &str) -> String {
    let id = lib.new_note(None);
    let kinds: [(&str, &str); 14] = [
        ("h1", "Launch checklist"),
        ("p", "Plain text with a [link](https://orbiterm.dev) and the key sk-live-4f9a8c2b71d0e5 hidden."),
        ("h2", "Before shipping"),
        ("todo", "Check the release notes"),
        ("todo", "Sign the build"),
        ("bullet", "A bullet item"),
        ("num", "First numbered"),
        ("num", "Second numbered"),
        ("quote", "Quote: ship small, ship often."),
        ("code", "cargo build --release\nls -la"),
        ("divider", ""),
        ("h3", "Later"),
        ("p", "Some more text to finish the page."),
        ("p", ""),
    ];
    let kinds: Vec<(String, String)> = if scene == "big" {
        (0..5000).map(|i| ("p".to_owned(), format!("Line number {i} with some words to fill the row of the note a bit more."))).collect()
    } else {
        kinds.iter().map(|(k, t)| ((*k).to_owned(), (*t).to_owned())).collect()
    };
    let blocks: Vec<Block> = kinds.iter().map(|(k, t)| Block::new(k, t)).collect();
    lib.with_doc(&id, |d| {
        let ids = d.list();
        d.insert(ids.last().map(|b| b.id.as_str()), &blocks);
        for b in ids {
            d.remove(&[b.id]);
        }
    });
    if scene == "board" || scene == "menu" {
        for (name, text) in [("Ideas", "first idea\nsecond"), ("Shopping", "milk\neggs"), ("Empty", "")] {
            let nid = lib.new_note(None);
            lib.with_doc(&nid, |d| {
                let ids = d.list();
                if let Some(f) = ids.first() {
                    d.text_replace(&f.id, 0, 0, &format!("{name}\n{text}").replace('\n', " "));
                }
            });
        }
    }
    id
}
