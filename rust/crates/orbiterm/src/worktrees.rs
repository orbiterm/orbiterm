//! The worktrees of the terminals: the chip and the button in a terminal's head (chip.rs), the note a second AI gets where another
//! one works, moving a chat to a worktree of its own, and what the worktree sheets ask of the app.

mod chip;

pub use chip::{button, chip};

use crate::desk::{self, Desk};
use crate::hub::{Hub, HubEvent};
use crate::ui::{ease, layer, menu};
use crate::{accounts, headnote, mcp, window};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{proc, t, tp};
use orbiterm_engine::view::SessionBrief;
use orbiterm_git::nudge::{self, Offer};
use orbiterm_git::ship_state::{ShipEvent, create_keys};
use orbiterm_git::worktrees::{self as trees, Created, WorktreeInfo};
use orbiterm_git::model_source;
use orbiterm_model::accounts::{ClaudeAccounts, DEFAULT_ID};
use orbiterm_model::launch::{self, AccountPick};
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_model::streamer;
use orbiterm_notes::mcp::SHARED;
use orbiterm_term::session;
use orbiterm_ui::announce::{Weight, announce};
use orbiterm_ui_git::{self as git, Asked, Moving, NewOptions};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

#[derive(Default)]
struct Worktrees {
    /// The note under a terminal's head, by its session's name.
    offers: HashMap<String, Offer>,
    /// The chats that were looked at once: a note comes when a chat starts or not at all.
    seen: HashSet<String>,
    /// Terminals whose folder picker said who works there already.
    told: HashSet<String>,
    /// Each chat's status as last seen.
    was: HashMap<String, String>,
}
impl Global for Worktrees {}

fn state(cx: &mut App) -> &mut Worktrees {
    cx.default_global()
}

pub fn init(cx: &mut App) {
    git::set_host(Rc::new(ForGit), cx);
    let hub = Hub::global(cx);
    cx.subscribe(&hub, |_, event: &HubEvent, cx| {
        if matches!(event, HubEvent::State) {
            cx.defer(refresh);
        }
    })
    .detach();
    if let Some(events) = model_source::events() {
        cx.spawn(async move |cx| {
            while let Ok(event) = events.recv().await {
                cx.update(|cx| {
                    // Checks finishing is said once: the colour isn't the only sign.
                    if let ShipEvent::Announce(text) = &event {
                        announce(text.as_str(), Weight::Next, cx);
                    }
                    git::on_ship_event(&event, cx);
                    accounts::draw_again(cx);
                    crate::keys::sync(cx);
                });
            }
        })
        .detach();
    }
}

/// An AI's name as the notes and the sheets say it.
pub fn ai_name(b: &SessionBrief) -> &str {
    if b.id.starts_with("ai:") { &b.name } else { "Claude" }
}

fn ai_of(b: &SessionBrief) -> Option<&'static str> {
    nudge::ai_of(&b.name, b.id.starts_with("ai:"))
}

fn live(b: &&SessionBrief) -> bool {
    b.live && b.status != "ended"
}

/// The linked worktree a folder is in, or was in until it was deleted from here.
fn linked(cwd: &str) -> Option<WorktreeInfo> {
    trees::info(cwd).filter(|i| i.linked).or_else(|| model_source::ship().deleted_with(cwd))
}

/// The repo's name, for a folder in a linked worktree.
pub fn repo(cwd: &str) -> Option<String> {
    Some(trees::home(&linked(cwd)?.main).0)
}

/// The app's terminals: the session's name, the folder it is in, the AI in it.
fn terminals(cx: &mut App) -> Vec<(String, String, Option<SessionBrief>)> {
    let all = Desk::global(cx).read(cx).workspaces();
    let mut out = Vec::new();
    for w in all {
        let w = w.read(cx);
        for p in w.panes.iter().chain(&w.parked) {
            let s = p.view.read(cx).session();
            let cwd = p.brief.as_ref().map(|b| b.cwd.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| s.current_dir().to_string_lossy().into_owned());
            out.push((s.name(), cwd, p.brief.clone()));
        }
    }
    out
}

/// After each news of the engine: what a worktree's files may have become, and the notes.
pub fn refresh(cx: &mut App) {
    let terminals = terminals(cx);
    orbiterm_ui_env::set_folders(terminals.iter().map(|(_, cwd, _)| cwd.clone()).collect(), cx);
    look(cx);
    let briefs: Vec<SessionBrief> = Hub::global(cx).read(cx).chats.briefs.values().filter(live).cloned().collect();
    // An AI's turn ended: its worktree is read again at once.
    let was = std::mem::take(&mut state(cx).was);
    for b in briefs.iter().filter(|b| b.status != "busy" && was.get(&b.id).is_some_and(|s| s == "busy")) {
        if let Some(i) = linked(&b.cwd) {
            model_source::ship().refresh(&i.top, false, true);
        }
    }
    state(cx).was = briefs.iter().map(|b| (b.id.clone(), b.status.clone())).collect();
    let names: HashSet<&String> = terminals.iter().map(|t| &t.0).collect();
    let s = state(cx);
    s.told.retain(|n| names.contains(n));
    let before = s.offers.clone();
    let mut offers = HashMap::new();
    let all: Vec<nudge::Live> = if terminals.is_empty() { Vec::new() } else { briefs.iter().map(as_live).collect() };
    for (name, _, brief) in &terminals {
        if let Some(offer) = review(name, brief.as_ref(), before.get(name), &all, cx) {
            offers.insert(name.clone(), offer);
        }
    }
    if offers != before {
        for (name, o) in &offers {
            if before.get(name).is_none_or(|b| b.sid != o.sid) {
                announce(spoken(o), Weight::Next, cx);
            }
        }
        state(cx).offers = offers;
        accounts::draw_again(cx);
    }
}

fn as_live(b: &SessionBrief) -> nudge::Live {
    let tree = b.pid.map(|p| proc::descendants(p, 8).into_iter().chain([p]).collect()).unwrap_or_default();
    nudge::Live { id: b.id.clone(), name: ai_name(b).into(), cwd: b.cwd.clone(), pid: b.pid, tree, ended: false }
}

/// Which worktrees are on the screen: only those are looked at again and again.
pub fn look(cx: &mut App) {
    let here = cx.active_window().is_some();
    let mut tops = HashSet::new();
    if here {
        for w in Desk::global(cx).read(cx).workspaces() {
            let w = w.read(cx);
            for id in w.tabs.get(w.active).map(|t| t.panes()).unwrap_or_default() {
                if let Some(p) = w.pane(id) {
                    let cwd = p.view.read(cx).session().current_dir();
                    tops.extend(linked(&cwd.to_string_lossy()).map(|i| i.top));
                }
            }
        }
    }
    model_source::on_screen(here && window::shown(cx), tops);
}

/// Whether the chat got a prompt already: it is too late to move it then.
fn used(name: &str, b: &SessionBrief) -> bool {
    if !b.fresh || SHARED.sent_ago(&b.id).is_some() {
        return true;
    }
    let typed = session::named(name).map_or(0.0, |s| s.typed_at());
    typed > 0.0 && b.pid.and_then(proc::info).is_none_or(|i| typed * 1000.0 >= i.started as f64)
}

/// The note of one terminal: it comes, stays or goes.
fn review(name: &str, brief: Option<&SessionBrief>, shown: Option<&Offer>, all: &[nudge::Live], cx: &mut App) -> Option<Offer> {
    let b = brief.filter(live)?;
    // "Opened in the … worktree" stays until its chat ends or the user sends it away.
    if let Some(o) = shown.filter(|o| o.opened_in.is_some()) {
        return (o.sid == b.id).then(|| o.clone());
    }
    let (ai, tree) = (ai_of(b)?, trees::info(&b.cwd)?);
    let command = session::named(name)?.launch().command;
    if !nudge::enabled() || launch::resuming(command.as_deref()).is_some() {
        return None;
    }
    let me = all.iter().find(|l| l.id == b.id)?;
    let new = state(cx).seen.insert(b.id.clone());
    if used(name, b) || shown.is_none() && (!new || state(cx).told.contains(name) || nudge::is_quiet(&tree.top)) {
        return None;
    }
    let rest = nudge::others(me, &tree.top, all);
    (!rest.is_empty()).then(|| nudge::offer(me, ai, &tree.top, &rest, streamer::on()))
}

/// What a screen reader says when the note comes.
fn spoken(o: &Offer) -> String {
    match &o.opened_in {
        Some(branch) => tp("chat.nudge.opened", &[("name", branch)]),
        None => {
            let (main, rest) = o.line();
            format!("{main} {rest}{}", t("chat.nudge.menuHint"))
        }
    }
}

fn drop_offer(name: &str, cx: &mut App) {
    state(cx).offers.remove(name);
    accounts::draw_again(cx);
}

/// The note under a terminal's head. `width`: of the window, in points.
pub fn note(name: &str, width: f32, cx: &mut App) -> Option<AnyElement> {
    let o = cx.try_global::<Worktrees>()?.offers.get(name)?.clone();
    let (main, rest) = match &o.opened_in {
        Some(branch) => (tp("chat.nudge.opened", &[("name", branch)]), t("chat.nudge.stillRunning")),
        None => o.line(),
    };
    let spoken = format!("{main} {rest}");
    let opened = o.opened_in.is_some();
    let (yes, no) = (name.to_owned(), name.to_owned());
    let words = if opened { ["chat.nudge.closeChat", "chat.nudge.helpClose", "chat.nudge.dismiss"] } else { ["chat.nudge.open", "chat.nudge.helpOpen", "chat.nudge.notNow"] }.map(t);
    let [go, help, later] = words;
    let later_help = if opened { t("chat.nudge.helpDismiss") } else { tp("chat.nudge.helpNotNow", &[("folder", &o.folder)]) };
    let line = headnote::line(headnote::Kind::Nudge, main, &rest, spoken, width)
        .child(headnote::go("nudge-yes", go, Some(help), None).on_click(move |_, window, cx| {
            if opened {
                desk::with(&yes, window, cx, |w, id, window, cx| w.ask_end_opened(id, window, cx));
            } else {
                move_chat(&yes, window, cx);
            }
        }))
        .child(headnote::quiet("nudge-no", later, Some(later_help)).on_click(move |_, _, cx| {
            if !opened {
                nudge::quiet(&o.top);
            }
            drop_offer(&no, cx);
        }));
    Some(line.with_animation("nudge-in", Animation::new(Duration::from_millis(150)).with_easing(ease::ease_out), |d, k| d.opacity(k)).into_any_element())
}

/// A step of a worktree from the head of one of its chats: "Ask … to fix" goes to that chat.
fn step(id: &str, top: &str, session: &str, window: &mut Window, cx: &mut App) {
    let chat = Hub::global(cx).read(cx).brief_in(session).map(|b| b.id.clone());
    git::ship_action_from(id, top, Some(Asked { session: session.to_owned(), chat }), window, cx);
}

fn open_menu(session: &str, top: &str, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let mut items = Vec::new();
    // On Windows the user can give it other keys.
    let own = Shortcuts::new(Platform::current());
    let keys = if cfg!(windows) { own.label(&own.combo("createPR")) } else { create_keys().to_owned() };
    for i in model_source::ship().items(top, streamer::on(), &keys) {
        if i.after {
            items.push(menu::Item::Separator);
        }
        let (top, from) = (top.to_owned(), session.to_owned());
        let item = menu::Item::new(i.title, move |window, cx| step(i.id, &top, &from, window, cx));
        items.push(item.keys(i.key.unwrap_or_default()).why(i.tip.unwrap_or_default()).only_if(i.enabled));
    }
    desk::with(session, window, cx, |w, _, window, cx| w.show_menu(items, at, window, cx));
}

// ---------- the sheets ----------

/// Starts an AI (or only a shell) in a folder, in the main window.
pub fn start_in(dir: &str, ai: Option<&str>, account: Option<&str>, window: &mut Window, cx: &mut App) {
    let args = match ai {
        None | Some("terminal") => None,
        Some(ai) => launch::new_chat_args(ai),
    };
    let account = account.map_or(AccountPick::Rule, |a| AccountPick::Id(a.to_owned()));
    let dir = dir.to_owned();
    window::with_main(window, cx, move |w, window, cx| {
        w.start(&dir, args, &account, window, cx, |_, _, _| {}).detach();
    });
}

/// A new terminal in a folder whose picker already said who works there: no note says it again.
pub fn start_told(dir: &str, account: Option<&str>, window: &mut Window, cx: &mut App) {
    let account = account.map_or(AccountPick::Rule, |a| AccountPick::Id(a.to_owned()));
    let dir = dir.to_owned();
    window::with_main(window, cx, move |w, window, cx| {
        w.start(&dir, None, &account, window, cx, |name, _, cx| _ = state(cx).told.insert(name.to_owned())).detach();
    });
}

/// The name sheet for a new worktree of the repo a folder is in.
pub fn new_worktree(dir: &str, account: Option<&str>, window: &mut Window, cx: &mut App) {
    let options = NewOptions { dir: dir.to_owned(), ai: None, account: account.map(str::to_owned), moving: None, back: orbiterm_ui_overlay::picker_open(window, cx) };
    let opened = |made: &Created, ai: &str, account: Option<&str>, window: &mut Window, cx: &mut App| {
        orbiterm_ui_overlay::close_picker(window, cx);
        // Leaving the sheet's account as it was is no pick of one; another is.
        if let Some(a) = account.filter(|a| ClaudeAccounts::for_new_terminal(Some(&made.open)).id != **a) {
            ClaudeAccounts::picked(a, Some(&made.open));
        }
        start_in(&made.open, Some(ai), account, window, cx);
    };
    git::new_worktree(options, Rc::new(opened), window, cx);
}

/// The sheet for moving a chat to a worktree: a new one starts there, this one stays and says so.
fn move_chat(name: &str, window: &mut Window, cx: &mut App) {
    let Some(b) = Hub::global(cx).read(cx).brief_in(name).cloned() else { return };
    let (Some(ai), Some(tree)) = (ai_of(&b), trees::info(&b.cwd)) else { return };
    let own = (ai == "claude" && ClaudeAccounts::multiple()).then(|| if b.account.is_empty() { DEFAULT_ID.to_owned() } else { b.account.clone() });
    let folder = std::path::Path::new(&tree.top).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let moving = Moving { session: name.to_owned(), sid: b.id.clone(), tool: ai_name(&b).to_owned(), folder };
    let options = NewOptions { dir: b.cwd.clone(), ai: Some(ai.to_owned()), account: own.clone(), moving: Some(moving), back: false };
    let name = name.to_owned();
    let opened = move |made: &Created, picked: &str, account: Option<&str>, window: &mut Window, cx: &mut App| {
        if let Some(a) = account.filter(|a| own.as_deref() != Some(*a)) {
            ClaudeAccounts::picked(a, Some(&made.open));
        }
        start_in(&made.open, Some(picked), account, window, cx);
        let i = trees::info(&made.open);
        let offer = Offer {
            sid: b.id.clone(),
            tool: ai_name(&b).to_owned(),
            folder: String::new(),
            top: i.as_ref().map_or_else(|| made.open.clone(), |i| i.top.clone()),
            dir: b.cwd.clone(),
            ai: ai.to_owned(),
            others: Vec::new(),
            opened_in: Some(i.map_or_else(|| made.branch.clone(), |i| i.branch)),
        };
        let again = state(cx).offers.get(&name).is_some_and(|o| o.sid == offer.sid);
        if !again {
            announce(spoken(&offer), Weight::Next, cx);
        }
        state(cx).offers.insert(name.clone(), offer);
        accounts::draw_again(cx);
    };
    git::new_worktree(options, Rc::new(opened), window, cx);
}

fn front(cx: &mut App) -> Option<(String, String)> {
    let w = Desk::global(cx).read(cx).front(cx)?;
    let s = w.read(cx).front()?.view.read(cx).session().clone();
    let cwd = Hub::global(cx).read(cx).brief_in(&s.name()).map(|b| b.cwd.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| s.current_dir().to_string_lossy().into_owned());
    Some((s.name(), cwd))
}

/// Chat > New Worktree…: of the repo the terminal in front is in; without one, a folder is picked first.
pub fn new_of_front(window: &mut Window, cx: &mut App) {
    match front(cx).filter(|(_, cwd)| trees::info(cwd).is_some()) {
        Some((_, cwd)) => new_worktree(&cwd, None, window, cx),
        None => orbiterm_ui_overlay::open_picker(orbiterm_ui_overlay::Options { worktree: true }, window, cx),
    }
}

/// Chat > Open in a Worktree….
pub fn move_front(window: &mut Window, cx: &mut App) {
    if let Some((name, _)) = front(cx) {
        move_chat(&name, window, cx);
    }
}

/// Chat > Create Pull Request…, Merge…, Delete…: for the worktree of the terminal in front.
pub fn ship_front(id: &'static str, window: &mut Window, cx: &mut App) {
    match front(cx).and_then(|(name, cwd)| Some((name, linked(&cwd)?))) {
        Some((name, i)) => step(id, &i.top, &name, window, cx),
        None => layer::toast(t("wtship.err.notWorktree"), cx),
    }
}

struct ForGit;

/// Whether a folder is in the worktree `top`, or in one inside it, which goes with it.
fn under(cwd: &str, top: &str) -> bool {
    let at = trees::info(cwd).map_or_else(|| cwd.to_owned(), |i| i.top);
    std::path::Path::new(&at).starts_with(top)
}

impl git::Host for ForGit {
    fn live(&self, top: &str, cx: &mut App) -> Vec<git::Live> {
        let briefs: Vec<SessionBrief> = Hub::global(cx).read(cx).chats.briefs.values().filter(live).cloned().collect();
        let all: Vec<nudge::Live> = briefs.iter().map(as_live).collect();
        // One that runs under another's process (Claude's own `codex exec`) is part of that chat.
        let part = |b: &SessionBrief| b.pid.is_some_and(|p| all.iter().any(|o| o.id != b.id && o.tree.contains(&p)));
        let chats = briefs.iter().filter(|b| !b.cwd.is_empty() && under(&b.cwd, top) && !part(b)).map(|b| git::Live {
            id: b.id.clone(),
            name: ai_name(b).to_owned(),
            chat: true,
            status: b.status.clone(),
            in_app: b.pid.and_then(session::hosting).is_some(),
        });
        let mut out: Vec<git::Live> = chats.collect();
        for (name, cwd, brief) in terminals(cx) {
            if brief.is_none() && under(&cwd, top) && session::named(&name).is_some_and(|s| !s.finished()) {
                out.push(git::Live { id: name, name: "terminal".into(), chat: false, status: "idle".into(), in_app: true });
            }
        }
        out
    }

    fn end_sessions(&self, top: &str, cx: &mut App) -> Task<bool> {
        let top = top.to_owned();
        let names: Vec<String> = terminals(cx).into_iter().filter(|(_, cwd, _)| under(cwd, &top)).map(|t| t.0).collect();
        let main = window::main_window(cx);
        cx.spawn(async move |cx| {
            cx.update(|cx| {
                if let Some(main) = main {
                    let _ = main.update(cx, |_, window, cx| {
                        for name in &names {
                            desk::with(name, window, cx, |w, id, window, cx| w.end_deleted(id, &top, window, cx));
                        }
                    });
                }
            });
            for _ in 0..50 {
                let left = cx.update(|cx| ForGit.live(&top, cx).into_iter().any(|l| l.chat || l.in_app));
                if !left && names.iter().all(|n| session::named(n).is_none_or(|s| s.finished())) {
                    return true;
                }
                cx.background_executor().timer(Duration::from_millis(100)).await;
            }
            false
        })
    }

    fn ai(&self, top: &str, prefer: Option<&str>, cx: &mut App) -> Option<git::ShipAi> {
        let hub = Hub::global(cx).read(cx);
        let mine = |b: &&SessionBrief| live(b) && ai_of(b).is_some() && (prefer == Some(b.id.as_str()) || trees::info(&b.cwd).is_some_and(|i| i.top == top));
        let b = hub.chats.briefs.values().filter(mine).max_by(|a, b| (prefer == Some(a.id.as_str())).cmp(&(prefer == Some(b.id.as_str()))).then(a.status_since.total_cmp(&b.status_since)))?;
        Some(git::ShipAi { name: ai_name(b).to_owned(), sid: b.id.clone(), kind: ai_of(b)?.to_owned() })
    }

    fn title(&self, top: &str, cx: &mut App) -> Option<String> {
        let hub = Hub::global(cx).read(cx);
        let mine = hub.chats.briefs.values().filter(|b| !b.title.is_empty() && trees::info(&b.cwd).is_some_and(|i| i.top == top));
        mine.max_by(|a, b| a.status_since.total_cmp(&b.status_since)).map(|b| b.title.clone())
    }

    fn ask_ai(&self, sid: &str, text: &str, cx: &mut App) -> Task<Result<(), String>> {
        mcp::ask_chat(sid, text, cx)
    }

    fn show_chat(&self, sid: &str, window: &mut Window, cx: &mut App) {
        orbiterm_ui::pages::open_chat(sid, window, cx);
    }

    fn place(&self, session: &str, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
        let here = Desk::try_global(cx)?.read(cx).in_window(window.window_handle())?;
        let here = here.read(cx);
        here.by_session(session, cx).map(|_| here.under_head())
    }

    fn picker(&self, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
        orbiterm_ui_overlay::picker_under(window, cx)
    }

    fn deleted(&self, top: &str, branch: &str, sha: &str, kept: bool, cx: &mut App) {
        let hidden = streamer::on();
        let branch = if hidden { streamer::fake("branch", branch) } else { branch.to_owned() };
        let key = format!("dialog.wtDeleted.{}{}", if kept { "kept" } else { "was" }, if cfg!(windows) { ".win" } else { "" });
        let line = tp(&key, &[("branch", &branch), ("sha", if hidden { "…" } else { sha })]);
        for w in Desk::global(cx).read(cx).workspaces() {
            w.update(cx, |w, cx| w.note_deleted(top, &line, cx));
        }
        let top = top.to_owned();
        state(cx).offers.retain(|_, o| o.top != top);
        look(cx);
    }
}

/// The worktree jobs that a quit waits for.
pub fn busy() -> bool {
    model_source::ship().running()
}
