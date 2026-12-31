//! What is drawn around a terminal: over it the AI's name, state and figures with their buttons (a slim bar in a split), under it
//! what it is doing. Sizes are the points of the Mac app's chat windows (ChatWindow.swift, Panes.swift).

mod bar;
mod figures;
mod foot;
mod signs;
mod title;

pub use bar::bar;
pub use figures::{context, counts};
pub use foot::foot;
pub use title::head;

use crate::hub::Hub;
use crate::ui::{c, hand};
use crate::ui::scope::cpx;
use crate::workspace::Workspace;
use crate::{marks, worktrees};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::folders::tildify;
use orbiterm_base::t;
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::streamer;
use orbiterm_ui_env as env;
use std::time::Duration;

/// How high the head of a terminal window is, and its foot.
pub const HEIGHT: f32 = 62.0;
pub const FOOT: f32 = 26.0;

/// One terminal, as its head and foot tell it.
pub struct Facts {
    pub id: EntityId,
    pub session: String,
    pub title: String,
    /// The folder it is in now, and the one it was opened in.
    pub cwd: String,
    pub opened: String,
    pub brief: Option<SessionBrief>,
    pub focused: bool,
    /// The AI that was asked for and hasn't shown up yet.
    pub starting: Option<&'static str>,
    /// How wide it is drawn, in em: what matters less goes first when there is little room.
    pub width: f32,
    /// Whether its files (env) are open in place of the terminal.
    pub env_open: bool,
    /// It ended and its window stays, saying so.
    pub ended: bool,
}

impl Facts {
    pub fn status(&self) -> &str {
        if self.ended {
            return "ended";
        }
        match &self.brief {
            Some(b) => &b.status,
            None if self.starting.is_some() => "starting",
            None => "terminal",
        }
    }
}

pub fn status_color(status: &str) -> Hsla {
    c(match status {
        "busy" => "accent",
        "idle" | "terminal" => "cyan",
        "waiting" => "warn",
        _ => "ended",
    })
}

/// The words beside the figures.
fn faint() -> Hsla {
    c(if hand::own() { "txt3" } else { "dim" })
}

/// A field for a terminal's name, in the two themes with a hand of their own: it lies over the name.
pub fn name_field(field: Div) -> Div {
    use hand::Looks;
    if hand::own() { field.border_1().border_color(hand::on()).as_field().bg(c("bg")).text_color(c("hi")) } else { field }
}

/// A line round a box, half in and half out of its edge as Swift strokes one.
fn frame(color: Hsla) -> Div {
    if hand::own() {
        return marks::edge(0.0, color);
    }
    div().absolute().inset(cpx(-0.5)).border(cpx(1.0)).border_color(color)
}

fn status_label(status: &str) -> String {
    t(match status {
        "busy" => "system.status.working",
        "idle" => "system.status.yourTurn",
        "waiting" => "system.status.needsYou",
        "starting" => "system.status.starting",
        "terminal" => "system.status.terminal",
        _ => "system.status.ended",
    })
}

/// Whether something in the head counts seconds.
pub fn ticks(f: &Facts) -> bool {
    f.brief.as_ref().is_some_and(|b| matches!(b.status.as_str(), "busy" | "idle" | "waiting") && b.status_since > 0.0)
}

pub const TICK: Duration = Duration::from_secs(1);

type Act = fn(&mut Workspace, EntityId, &mut Window, &mut Context<Workspace>);

fn act(id: EntityId, run: Act, cx: &mut Context<Workspace>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |w, _, window, cx| {
        cx.stop_propagation();
        run(w, id, window, cx);
    })
}

/// The folder it was opened in, or a made-up one.
fn folder(f: &Facts) -> String {
    if streamer::on() { streamer::folder(&f.opened) } else { tildify(&f.opened) }
}

/// The project's name (in a linked worktree the repo's: the chip says which worktree) and the chat's title or the folder, or the
/// made-up ones of the streamer mode.
fn names(f: &Facts) -> (String, String) {
    const TOOLS: [&str; 9] = ["chat", "Claude", "Codex", "Antigravity", "Gemini", "OpenCode", "Aider", "Cursor", "Copilot"];
    let hidden = streamer::on();
    let repo = worktrees::repo(&f.opened);
    let (name, title) = match &f.brief {
        Some(b) => {
            // A name typed for the tab or the pane is not the Mac's window's.
            let title = if cfg!(windows) { &f.title } else { &b.title };
            (repo.unwrap_or_else(|| b.name.clone()), if hidden { streamer::fake("title", title) } else { title.clone() })
        }
        None if f.status() != "terminal" && !cfg!(windows) => (repo.unwrap_or_else(|| "chat".into()), String::new()),
        None => {
            let leaf = || std::path::Path::new(&f.opened).file_name().map_or_else(|| "~".into(), |n| n.to_string_lossy().into_owned());
            (repo.unwrap_or_else(leaf), folder(f))
        }
    };
    (if hidden && !TOOLS.contains(&name.as_str()) { streamer::fake("project", &name) } else { name }, title)
}

/// A button's help with its shortcut: the Mac's text carries its own glyphs; Windows says it in its own words and keys.
fn keyed(key: &str, action: &str) -> String {
    if !cfg!(windows) {
        return t(key);
    }
    let keys = orbiterm_model::shortcuts::Shortcuts::default();
    let label = keys.label(&keys.combo(action));
    let text = t(&format!("{key}.win"));
    if label.is_empty() { text } else { format!("{text} ({label})") }
}

/// What the env button says: closed, whether there is something in the files to look at.
struct EnvFacts {
    unsaved: bool,
    /// Edits not saved, or a friend's change not looked at.
    dot: bool,
}

fn env_facts(f: &Facts, cx: &App) -> EnvFacts {
    let unsaved = env::unsaved(&f.cwd, cx);
    EnvFacts { unsaved, dot: unsaved || env::unseen(&f.cwd, cx) }
}

/// What it waits for, in the user's language.
fn waits_for(f: &Facts) -> Option<String> {
    let what = f.brief.as_ref()?.waiting_for.as_deref()?;
    Some(crate::home::panels::waiting_text(&if streamer::on() { streamer::fake("wait", what) } else { what.to_owned() }))
}

/// The odd seconds: what blinks is faint in the others.
fn dark_second(now: f64) -> bool {
    (now / 1000.0) as i64 % 2 == 0
}

/// The pin: the window keeps above every other app's.
fn pin(_: &mut Workspace, _: EntityId, window: &mut Window, cx: &mut Context<Workspace>) {
    crate::pin::toggle(cx.entity_id(), window, cx);
    cx.notify();
}

/// The last reply of the AI in a terminal, all of it, from its own record. Reads files: off the window's thread.
pub fn last_reply(hub: &Hub, b: &SessionBrief) -> impl FnOnce() -> Option<String> + Send + 'static + use<> {
    let (engine, id, name) = (hub.engine.clone(), b.id.clone(), b.name.clone());
    let chat = b.conv_id.clone().unwrap_or_else(|| b.id.clone());
    move || {
        if !id.starts_with("ai:") {
            return orbiterm_engine::last_reply::text(&chat);
        }
        let path = engine.log_path_of_other(&id)?;
        match name.as_str() {
            "Codex" => orbiterm_notes::mcp::reply::codex(&path),
            "Antigravity" => orbiterm_notes::mcp::reply::agy(&path),
            "Cursor" => orbiterm_notes::mcp::reply::cursor(&path),
            _ => None,
        }
    }
}

/// Windows offers to copy the reply of those three, and to read any AI's.
pub fn copies_reply(b: &SessionBrief) -> bool {
    !cfg!(windows) || !b.id.starts_with("ai:") || matches!(b.name.as_str(), "Codex" | "Antigravity")
}

/// Whether the chat in a terminal is starred in the list.
pub fn starred(b: Option<&SessionBrief>, hub: &Hub) -> bool {
    let stars = hub.chats.favorites();
    b.is_some_and(|b| b.conv_id.as_ref().is_some_and(|c| stars.contains(c)) || stars.contains(&b.id))
}
