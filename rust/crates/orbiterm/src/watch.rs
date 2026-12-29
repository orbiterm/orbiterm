//! Tells the user what the chats are up to: a ping when one waits or is done, and while the app is behind other windows, that
//! a chat waits for them.

use crate::home::panels::{session_shown, waiting_text};
use crate::{desk::Desk, native, window};
use crate::hub::{Hub, HubEvent};
use crate::ui::announce::{Weight, announce};
use crate::ui::online::Online;
use crate::ui::sound;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_engine::view::{SessionBrief, SessionView};
use orbiterm_model::streamer;
use orbiterm_ui_messages::notice::Wait;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub enum WatchEvent {
    /// A chat waits for the user, who is somewhere else.
    Wait(Wait),
    /// It doesn't any more, or the user came to the app.
    Over(String),
}

#[derive(Default)]
pub struct Watch {
    /// Each session's status and prompts, as last seen.
    seen: HashMap<String, (String, i64)>,
    /// What each waiting chat waits for.
    waits: HashMap<String, String>,
    /// Chats with a card in the corner.
    shown: HashSet<String>,
    /// The first state only says what already was so at launch.
    primed: bool,
    here: bool,
    /// Each live chat's status as last seen, to call the user when one needs them or is done.
    called: HashMap<String, String>,
}

struct Global_(Entity<Watch>);
impl Global for Global_ {}
impl EventEmitter<WatchEvent> for Watch {}

/// The installed app runs beside this one and says all of it already.
fn beside(cx: &App) -> bool {
    Online::global(cx).is_some_and(|o| o.read(cx).state.beside)
}

pub fn init(cx: &mut App) {
    let hub = Hub::global(cx);
    let watch = cx.new(|cx| {
        cx.subscribe(&hub, |this: &mut Watch, hub, event: &HubEvent, cx| {
            if matches!(event, HubEvent::State) {
                this.pings(&hub, cx);
                this.waits(&hub, cx);
                this.attention(&hub, cx);
            }
        })
        .detach();
        Watch { here: true, ..Default::default() }
    });
    cx.set_global(Global_(watch));
}

/// How many chats need the user, on the Dock's icon. Windows has it on the dashboard's taskbar button, and on the terminals' own while
/// the dashboard is closed.
pub fn number(cx: &mut App) {
    let n = Hub::global(cx).read(cx).chats.briefs.values().filter(|b| b.live && b.status == "waiting").count();
    let main = cfg!(target_os = "macos") || window::shown(cx);
    if let Some(w) = window::main_window(cx) {
        let _ = w.update(cx, |_, w, _| native::badge(Some(w), if main { n } else { 0 }));
    }
    if cfg!(windows) {
        for (w, _) in Desk::global(cx).read(cx).terminal_windows() {
            let _ = w.update(cx, |_, w, _| native::badge(Some(w), if main { 0 } else { n }));
        }
    }
}

impl Watch {
    pub fn global(cx: &App) -> Entity<Watch> {
        cx.global::<Global_>().0.clone()
    }

    /// The app came to the front, or went behind other windows.
    /// Whether that is news.
    pub fn set_here(&mut self, here: bool, cx: &mut Context<Self>) -> bool {
        let changed = std::mem::replace(&mut self.here, here) != here;
        if here {
            for id in std::mem::take(&mut self.shown) {
                cx.emit(WatchEvent::Over(id));
            }
            if changed {
                for w in cx.windows() {
                    let _ = w.update(cx, |_, window, _| native::stop_attending(Some(window)));
                }
            }
        }
        changed
    }

    fn pings(&mut self, hub: &Entity<Hub>, cx: &App) {
        let Some(state) = hub.read(cx).raw.clone() else { return };
        let mut ping = None;
        let mut now = HashMap::with_capacity(state.sessions.len());
        for s in &state.sessions {
            if let Some((before, prompts)) = self.seen.get(&s.id) {
                if *before != s.status {
                    match s.status.as_str() {
                        "waiting" => ping = Some("waiting"),
                        "idle" if before == "busy" || before == "waiting" => ping = ping.or(Some("done")),
                        _ => {}
                    }
                } else if s.status == "idle" && s.prompts > *prompts {
                    // A turn so quick that it began and ended between two states.
                    ping = ping.or(Some("done"));
                }
            }
            now.insert(s.id.clone(), (s.status.clone(), s.prompts));
        }
        let turned = |s: &&SessionView| s.status == "waiting" && self.seen.get(&s.id).is_some_and(|(before, _)| before != "waiting");
        for s in state.sessions.iter().filter(turned).filter(|_| !beside(cx)) {
            announce(needs_you(s), Weight::Soon, cx);
        }
        self.seen = now;
        if let Some(kind) = ping.filter(|_| !beside(cx)) {
            sound::ping(kind);
        }
    }

    /// The number of chats that need the user on the Dock's icon or the taskbar button, and one call (the icon jumps once, the button
    /// flashes) when a chat starts to wait or finishes in one of the app's terminals while the app is behind other windows.
    fn attention(&mut self, hub: &Entity<Hub>, cx: &mut Context<Self>) {
        let briefs: Vec<SessionBrief> = hub.read(cx).chats.briefs.values().filter(|b| b.live).cloned().collect();
        let first = briefs.iter().find(|b| {
            self.called.get(&b.id).is_some_and(|before| *before != b.status) && (b.status == "waiting" || (b.status == "idle" && b.host.as_deref() == Some("app")))
        });
        let call = first.filter(|_| !self.here).cloned();
        self.called = briefs.iter().map(|b| (b.id.clone(), b.status.clone())).collect();
        number(cx);
        let Some(b) = call else { return };
        // The flashing button is the chat's own window's, else the dashboard's.
        let own = b.tab.as_deref().and_then(|name| crate::desk::window_of(name, cx)).or(window::main_window(cx));
        if let Some(w) = own {
            let _ = w.update(cx, |_, window, _| native::attend(Some(window)));
        }
    }

    fn waits(&mut self, hub: &Entity<Hub>, cx: &mut Context<Self>) {
        let briefs: Vec<SessionBrief> = hub.read(cx).chats.briefs.values().filter(|b| b.live && b.status == "waiting").cloned().collect();
        let now: HashMap<String, String> = briefs.iter().map(|b| (b.id.clone(), b.waiting_for.clone().unwrap_or_default())).collect();
        self.shown.retain(|id| {
            let still = now.contains_key(id);
            if !still {
                cx.emit(WatchEvent::Over(id.clone()));
            }
            still
        });
        if self.primed && !self.here && !beside(cx) {
            for b in &briefs {
                let what = &now[&b.id];
                // The same wait is told once; another question in the same chat is a new one.
                if self.waits.get(&b.id).is_some_and(|before| before.is_empty() || what.is_empty() || before == what) {
                    continue;
                }
                cx.emit(WatchEvent::Wait(notice(b)));
                self.shown.insert(b.id.clone());
            }
        }
        self.waits = now;
        self.primed = true;
    }
}

/// What a screen reader says of a chat that starts to wait.
fn needs_you(s: &SessionView) -> String {
    let made_up = streamer::on();
    let name = session_shown(&s.name);
    match s.waiting_for.as_deref().filter(|w| !w.is_empty()) {
        Some(ask) => tp("chats.needsYou.ask", &[("name", &name), ("ask", &waiting_text(&if made_up { streamer::fake("wait", ask) } else { ask.to_owned() }))]),
        None => tp("chats.needsYou", &[("name", &name)]),
    }
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Streamer mode shows the made-up names the dashboard does.
fn notice(b: &SessionBrief) -> Wait {
    let made_up = streamer::on();
    let folder = if made_up { streamer::project(&b.cwd) } else { Path::new(&b.cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() };
    let name = if made_up && !b.title.is_empty() { streamer::fake("title", &b.title) } else { b.title.clone() };
    let tool = if b.id.starts_with("ai:") { format!("{} · ", b.name) } else { String::new() };
    let what = b.waiting_for.as_deref().filter(|w| !w.is_empty()).map(|w| waiting_text(&if made_up { streamer::fake("wait", w) } else { w.to_owned() }));
    Wait {
        sid: b.id.clone(),
        title: clip(if name.is_empty() { &folder } else { &name }, 80),
        folder: format!("{tool}{folder}"),
        what: clip(&what.unwrap_or_else(|| t("notify.waiting.approval")), 200),
    }
}
