//! The corner's notices of the chats the user isn't looking at: one that needs them, which stays until the chat moves on or they look
//! at it, and one that finished its turn, which also leaves by itself. "Looking": the app is in front and the chat's terminal is on the
//! screen, not just listed on the dashboard.

use super::{Global_, Watch, WatchEvent};
use crate::home::panels::waiting_text;
use crate::hub::Hub;
use crate::ui::online::Online;
use crate::{accounts, desk, outside};
use gpui::*;
use orbiterm_base::{prefs, t};
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::streamer;
use orbiterm_term::session;
use orbiterm_ui_messages::notice::Wait;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

/// Settings > Chats: the notice of a chat that finished. The one of a chat that needs the user has no switch.
const FINISHED: &str = "notifyDone";
/// A chat has finished once it was idle this long: a queued prompt, or a hook that goes on with the turn, comes at once.
const SETTLE: Duration = Duration::from_millis(1500);

/// A live chat at the engine's last news. A finish is busy or waiting turned idle in the same process: a chat moving to another Claude
/// account starts a new one, and `/clear` a new session.
struct Seen {
    status: String,
    pid: Option<i32>,
    /// Its status came from its records. Of a Codex or Antigravity chat whose log isn't found yet, or one with no prompt yet, it is a
    /// guess: turned idle once the log is found, it finished nothing.
    solid: bool,
}

pub(super) struct Notices {
    seen: HashMap<String, Seen>,
    /// What each waiting chat waits for.
    waits: HashMap<String, String>,
    /// The chats with a notice in the corner: those that wait, and those that finished.
    waiting: HashSet<String>,
    finished: HashSet<String>,
    /// The finishes that wait out a short idle.
    settling: HashMap<String, Task<()>>,
    /// The first state only says what already was so at launch; when that was (ms).
    primed: bool,
    since: f64,
    rechecking: bool,
}

impl Default for Notices {
    fn default() -> Self {
        Notices {
            seen: HashMap::new(),
            waits: HashMap::new(),
            waiting: HashSet::new(),
            finished: HashSet::new(),
            settling: HashMap::new(),
            primed: false,
            since: orbiterm_base::now_ms(),
            rechecking: false,
        }
    }
}

/// The user can see something else now: the notices of the chats they look at go. A window that comes to the front says so many times
/// at once, so it is looked at once, after them.
pub fn recheck(cx: &mut App) {
    let Some(watch) = cx.try_global::<Global_>().map(|g| g.0.clone()) else { return };
    let ask = watch.update(cx, |w, _| {
        let n = &mut w.notices;
        !(n.waiting.is_empty() && n.finished.is_empty()) && !std::mem::replace(&mut n.rechecking, true)
    });
    if ask {
        cx.defer(move |cx| watch.update(cx, |w, cx| w.look_again(cx)));
    }
}

/// The switch in Settings: off, what is in the corner goes, and what was about to come doesn't.
pub fn switched(cx: &mut App) {
    if !prefs::bool(FINISHED, true) {
        Watch::global(cx).update(cx, |w, cx| {
            w.notices.settling.clear();
            for id in std::mem::take(&mut w.notices.finished) {
                cx.emit(WatchEvent::DoneOver(id));
            }
        });
    }
}

impl Watch {
    /// The engine's news: which chats finished, which wait, and which don't any more.
    pub(super) fn tell(&mut self, hub: &Entity<Hub>, cx: &mut Context<Self>) {
        let live: Vec<SessionBrief> = hub.read(cx).chats.briefs.values().filter(|b| b.live).cloned().collect();
        for b in &live {
            match self.notices.seen.get(&b.id).filter(|was| self.notices.primed && was.pid == b.pid) {
                Some(was) if b.status == "idle" => {
                    // A new Codex chat's short first turn may be over before its log is found: the log says that it began here.
                    let told = was.solid || (!b.guessed && b.turn_here);
                    if told && (was.status == "busy" || was.status == "waiting") {
                        self.settle(b, cx);
                    }
                }
                _ => self.goes_on(&b.id, cx),
            }
        }
        let now = live.iter().map(|b| (b.id.clone(), Seen { status: b.status.clone(), pid: b.pid, solid: !b.guessed && !b.fresh })).collect();
        let before = std::mem::replace(&mut self.notices.seen, now);
        for id in before.keys().filter(|id| !live.iter().any(|b| b.id == **id)) {
            self.goes_on(id, cx);
        }
        self.waits(&live, &before, cx);
        self.notices.primed = true;
    }

    fn waits(&mut self, live: &[SessionBrief], before: &HashMap<String, Seen>, cx: &mut Context<Self>) {
        let waiting = || live.iter().filter(|b| b.status == "waiting");
        let now: HashMap<String, String> = waiting().map(|b| (b.id.clone(), b.waiting_for.clone().unwrap_or_default())).collect();
        self.notices.waiting.retain(|id| {
            let still = now.contains_key(id);
            if !still {
                cx.emit(WatchEvent::Over(id.clone()));
            }
            still
        });
        if self.notices.primed && !Online::beside(cx) {
            for b in waiting() {
                let what = &now[&b.id];
                // The same wait is told once; another question in the same chat is a new one.
                let same = self.notices.waits.get(&b.id).is_some_and(|before| before.is_empty() || what.is_empty() || before == what);
                // Older than the app and only found now: it was waiting already.
                let late = !before.contains_key(&b.id) && b.began > 0.0 && b.began < self.notices.since;
                if same || late || self.looking(b, false, cx) {
                    continue;
                }
                self.goes_on(&b.id, cx);
                // With the app in front its own ping says it.
                cx.emit(WatchEvent::Wait(Wait { quiet: self.here, ..notice(b) }));
                self.notices.waiting.insert(b.id.clone());
            }
        }
        self.notices.waits = now;
    }

    /// Idle again: told only if it still is after a moment, in the same process, and the user isn't looking. Not either if they watched
    /// it finish and looked away right after.
    fn settle(&mut self, b: &SessionBrief, cx: &mut Context<Self>) {
        let n = &self.notices;
        if n.settling.contains_key(&b.id) || n.finished.contains(&b.id) || !prefs::bool(FINISHED, true) || Online::beside(cx) || self.looking(b, true, cx) {
            return;
        }
        let (id, pid) = (b.id.clone(), b.pid);
        let settled = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |w, cx| w.settled(&id, pid, cx));
        });
        self.notices.settling.insert(b.id.clone(), settled);
    }

    fn settled(&mut self, id: &str, pid: Option<i32>, cx: &mut Context<Self>) {
        if let Some(own) = self.notices.settling.remove(id) {
            own.detach();
        }
        let Some(b) = Hub::global(cx).read(cx).chats.briefs.get(id).filter(|b| b.live && b.status == "idle" && b.pid == pid).cloned() else { return };
        if !accounts::switching(&b, cx) && !self.looking(&b, true, cx) {
            self.notices.finished.insert(b.id.clone());
            cx.emit(WatchEvent::Done(notice(&b)));
        }
    }

    /// It works again, waits or is gone: it isn't a chat that finished.
    fn goes_on(&mut self, id: &str, cx: &mut Context<Self>) {
        self.notices.settling.remove(id);
        if self.notices.finished.remove(id) {
            cx.emit(WatchEvent::DoneOver(id.to_owned()));
        }
    }

    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.notices.rechecking = false;
        let hub = Hub::global(cx);
        let looked = |w: &Self, ids: &HashSet<String>, finished: bool, cx: &mut Context<Self>| -> Vec<String> {
            let briefs: Vec<SessionBrief> = ids.iter().filter_map(|id| hub.read(cx).chats.briefs.get(id).cloned()).collect();
            briefs.into_iter().filter(|b| w.looking(b, finished, cx)).map(|b| b.id).collect()
        };
        for id in looked(self, &self.notices.waiting, false, cx) {
            self.notices.waiting.remove(&id);
            cx.emit(WatchEvent::Over(id));
        }
        for id in looked(self, &self.notices.finished, true, cx) {
            self.goes_on(&id, cx);
        }
    }

    /// Whether the user looks at this chat: at its terminal in one of our windows. In another app's terminal (`finished`: of a chat that
    /// needs them it is told all the same) it is that app being in front.
    fn looking(&self, b: &SessionBrief, finished: bool, cx: &mut Context<Self>) -> bool {
        let Some(pid) = b.pid else { return false };
        match b.tab.clone().or_else(|| session::hosting(pid).map(|s| s.name().to_owned())) {
            Some(terminal) => desk::in_view(&terminal, self.here, cx),
            None => finished && outside::in_front(pid),
        }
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
    let tool = if b.id.starts_with("ai:") { format!("{} \u{b7} ", b.name) } else { String::new() };
    let what = b.waiting_for.as_deref().filter(|w| !w.is_empty()).map(|w| waiting_text(&if made_up { streamer::fake("wait", w) } else { w.to_owned() }));
    Wait {
        sid: b.id.clone(),
        title: clip(if name.is_empty() { &folder } else { &name }, 80),
        folder: format!("{tool}{folder}"),
        what: clip(&what.unwrap_or_else(|| t("notify.waiting.approval")), 200),
        quiet: false,
    }
}
