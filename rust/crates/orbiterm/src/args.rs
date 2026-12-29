//! What the app is started with: `--new-terminal [folder]` (the folder picker without one), `--open-session <id>` (more than
//! one may be given), `--shortcuts` (the Ring), `--update` (a new build goes in without waiting for the user to be away).
//! `--name=value` works too. Started again while it runs, the second one hands them over and goes.

use crate::hub::Hub;
use crate::window::{self, in_main, quietly};
use crate::server;
use gpui::*;
use orbiterm_base::paths;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

enum Wish {
    Picker,
    Terminal(PathBuf),
    Session(String),
    Shortcuts,
    Update,
}

fn handed() -> PathBuf {
    paths::data().join("started.json")
}

fn wishes(args: impl Iterator<Item = String>, cwd: &Path) -> Vec<Wish> {
    let mut list = Vec::new();
    for a in args {
        match a.split_once('=').filter(|(name, _)| ["--new-terminal", "--open-session"].contains(name)) {
            Some((name, value)) => list.extend([name.to_owned(), value.to_owned()]),
            None => list.push(a),
        }
    }
    let mut out = Vec::new();
    let mut at = list.into_iter().peekable();
    while let Some(a) = at.next() {
        let mut value = || at.next_if(|v| !v.starts_with("--"));
        match a.as_str() {
            "--new-terminal" => out.push(value().map_or(Wish::Picker, |v| Wish::Terminal(cwd.join(v)))),
            "--open-session" => out.extend(value().filter(|id| !id.is_empty() && id.len() <= 200).map(Wish::Session)),
            "--shortcuts" => out.push(Wish::Shortcuts),
            "--update" => out.push(Wish::Update),
            _ => {}
        }
    }
    out
}

/// The app runs already: it gets what this one was started with, and with nothing its main window comes to the front.
pub fn hand_over() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().unwrap_or_default();
    let text = json!({ "args": args, "cwd": cwd }).to_string();
    if let Err(e) = paths::write_private(&handed(), text.as_bytes()) {
        tracing::warn!("cannot hand the arguments over: {e}");
    }
}

/// The one that runs has read it.
pub fn taken() -> bool {
    !handed().exists()
}

pub fn init(cx: &mut App) {
    let _ = std::fs::remove_file(handed());
    let own = wishes(std::env::args().skip(1), &std::env::current_dir().unwrap_or_default());
    let chats = own.iter().any(|w| matches!(w, Wish::Session(_)));
    cx.spawn(async move |cx| {
        if !own.is_empty() {
            // The chats of the last run come first, and the engine has to know the saved ones.
            for _ in 0..60 {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let ready = |cx: &mut App| {
                    let hub = Hub::global(cx).read(cx);
                    hub.raw.is_some() && !(chats && hub.chats.items.is_empty())
                };
                if cx.update(ready) {
                    break;
                }
            }
            cx.update(|cx| own.into_iter().for_each(|w| act(w, cx)));
        }
        loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            if crate::quit::going() {
                return;
            }
            let Ok(text) = std::fs::read_to_string(handed()) else { continue };
            let _ = std::fs::remove_file(handed());
            let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
            let args = v["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_owned));
            let wishes = wishes(args, Path::new(v["cwd"].as_str().unwrap_or_default()));
            cx.update(|cx| {
                // What opens a window of its own leaves the dashboard where it is.
                if !wishes.iter().any(|w| matches!(w, Wish::Terminal(_) | Wish::Session(_))) {
                    window::show_main(cx);
                }
                wishes.into_iter().for_each(|w| act(w, cx));
            });
        }
    })
    .detach();
}

fn act(wish: Wish, cx: &mut App) {
    match wish {
        Wish::Picker => in_main(cx, |window, cx| orbiterm_ui_overlay::open_picker(Default::default(), window, cx)),
        Wish::Terminal(dir) => {
            // A folder of this computer, never a network share: merely looking one up hands its host the user's Windows password hash.
            let dir = dir.to_string_lossy().into_owned();
            if cfg!(windows) && dir.starts_with(['\\', '/']) {
                return;
            }
            quietly(cx, move |window, cx| {
                window::with_main(window, cx, move |w, window, cx| _ = w.start(&dir, None, &orbiterm_model::launch::AccountPick::Rule, window, cx));
            });
        }
        Wish::Session(id) => quietly(cx, move |window, cx| crate::pages::open_chat(&id, window, cx)),
        Wish::Shortcuts => in_main(cx, |window, cx| {
            let view = window.viewport_size();
            orbiterm_ui_overlay::open_ring(point(view.width / 2.0, view.height / 2.0), window, cx);
        }),
        Wish::Update => {
            if let Some(cloud) = server::cloud(cx) {
                cloud.update_at_once();
            }
        }
    }
}
