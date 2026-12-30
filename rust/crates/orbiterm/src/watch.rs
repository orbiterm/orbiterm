//! Tells the user what the chats are up to: a ping when one waits or is done, the Dock's icon or the taskbar button while the app is
//! behind other windows, and a notice in the screen's corner for a chat they aren't looking at (`notices`).

mod notices;

pub use notices::{recheck, switched};

use crate::desk::{Desk, DeskEvent};
use crate::home::panels::{session_shown, waiting_text};
use crate::hub::{Hub, HubEvent};
use crate::ui::announce::{Weight, announce};
use crate::ui::online::Online;
use crate::ui::sound;
use crate::{native, outside, window};
use gpui::*;
use orbiterm_base::tp;
use orbiterm_engine::view::{SessionBrief, SessionView};
use orbiterm_model::streamer;
use orbiterm_ui_messages::notice::Wait;
use std::collections::HashMap;

pub enum WatchEvent {
    /// A chat waits for the user, who isn't looking at it.
    Wait(Wait),
    /// It doesn't any more, or they are looking now.
    Over(String),
    /// A chat finished its turn while the user wasn't looking.
    Done(Wait),
    /// It goes on or ended, or they are looking now.
    DoneOver(String),
}

#[derive(Default)]
pub struct Watch {
    /// Each session's status and prompts, as last seen.
    seen: HashMap<String, (String, i64)>,
    notices: notices::Notices,
    here: bool,
    /// Each live chat's status as last seen, to call the user when one needs them or is done.
    called: HashMap<String, String>,
}

struct Global_(Entity<Watch>);
impl Global for Global_ {}
impl EventEmitter<WatchEvent> for Watch {}

pub fn init(cx: &mut App) {
    let hub = Hub::global(cx);
    let watch = cx.new(|cx| {
        cx.subscribe(&hub, |this: &mut Watch, hub, event: &HubEvent, cx| {
            if matches!(event, HubEvent::State) {
                this.pings(&hub, cx);
                this.tell(&hub, cx);
                this.attention(&hub, cx);
            }
        })
        .detach();
        Watch { here: true, ..Default::default() }
    });
    cx.set_global(Global_(watch));
    // Another tab, terminal or app in front: the user may be looking at a chat that has a notice.
    let desk = Desk::global(cx);
    cx.subscribe(&desk, |_, event: &DeskEvent, cx| {
        if matches!(event, DeskEvent::Changed) {
            recheck(cx);
        }
    })
    .detach();
    let (tx, fronts) = async_channel::bounded(1);
    outside::watch_front(tx);
    cx.spawn(async move |cx| {
        while fronts.recv().await.is_ok() {
            cx.update(recheck);
        }
    })
    .detach();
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
        if here && changed {
            for w in cx.windows() {
                let _ = w.update(cx, |_, window, _| native::stop_attending(Some(window)));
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
        for s in state.sessions.iter().filter(turned).filter(|_| !Online::beside(cx)) {
            announce(needs_you(s), Weight::Soon, cx);
        }
        self.seen = now;
        if let Some(kind) = ping.filter(|_| !Online::beside(cx)) {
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
