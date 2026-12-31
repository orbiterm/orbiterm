//! What the app is started with: `--new-terminal [folder]` (the folder picker without one), `--open-session <id>` (more than
//! one may be given), `--shortcuts` (the Ring), `--update` (a new build goes in without waiting for the user to be away).
//! `--name=value` works too. Started again while it runs, the second one hands them over and goes.

use crate::hub::Hub;
use crate::window::{self, in_main, quietly};
use crate::server;
use gpui::*;
use orbiterm_base::{paths, proc};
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

/// What the starts after the first hand over, each in a file of its own: two at once don't write over each other's.
fn folder() -> PathBuf {
    paths::data().join("started")
}

fn mine() -> PathBuf {
    folder().join(format!("{}.json", std::process::id()))
}

/// The files handed over, the oldest first.
fn handed() -> Vec<PathBuf> {
    let Ok(all) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut files: Vec<_> = all.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.path())).collect();
    files.sort();
    files.into_iter().map(|f| f.1).collect()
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
    if let Err(e) = std::fs::create_dir_all(folder()).and_then(|()| paths::write_private(&mine(), text.as_bytes())) {
        tracing::warn!("cannot hand the arguments over: {e}");
    }
}

/// The one that runs has read it.
pub fn taken() -> bool {
    !mine().exists()
}

/// This one is the app now: what it had handed over itself goes, and what is left of starts that are over. Another that still
/// waits for an answer keeps its file, `init` reads it.
pub fn forget_old() {
    for file in handed() {
        let pid = file.file_stem().and_then(|p| p.to_str()?.parse::<proc::Pid>().ok());
        if pid.is_none_or(|p| p as u32 == std::process::id() || proc::info(p).is_none()) {
            let _ = std::fs::remove_file(file);
        }
    }
}

pub fn init(cx: &mut App) {
    let own = wishes(std::env::args().skip(1), &std::env::current_dir().unwrap_or_default());
    cx.spawn(async move |cx| {
        if !own.is_empty() {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            carry_out(own, cx).await;
        }
        loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            for file in handed() {
                if crate::quit::going() {
                    return;
                }
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                let _ = std::fs::remove_file(file);
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                let args = v["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_owned));
                let wishes = wishes(args, Path::new(v["cwd"].as_str().unwrap_or_default()));
                // What opens a window of its own leaves the dashboard where it is.
                if !wishes.iter().any(|w| matches!(w, Wish::Terminal(_) | Wish::Session(_))) {
                    cx.update(window::show_main);
                }
                carry_out(wishes, cx).await;
            }
        }
    })
    .detach();
}

/// Right after a start the chats of the last run come first, and the engine has to know the saved ones.
async fn carry_out(wishes: Vec<Wish>, cx: &mut AsyncApp) {
    if wishes.is_empty() {
        return;
    }
    let chats = wishes.iter().any(|w| matches!(w, Wish::Session(_)));
    let ready = |cx: &mut App| {
        let hub = Hub::global(cx).read(cx);
        hub.raw.is_some() && !(chats && hub.chats.items.is_empty())
    };
    for _ in 0..60 {
        if cx.update(ready) {
            break;
        }
        cx.background_executor().timer(Duration::from_millis(500)).await;
    }
    cx.update(|cx| wishes.into_iter().for_each(|w| act(w, cx)));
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
                window::with_main(window, cx, move |w, window, cx| w.start(&dir, None, &orbiterm_model::launch::AccountPick::Rule, window, cx, |_, _, _| {}).detach());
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
