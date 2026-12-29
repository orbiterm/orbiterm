//! The worktrees of the terminals: the chip and the button in a terminal's head, the note a second AI gets where another one
//! works, moving a chat to a worktree of its own, and what the worktree sheets ask of the app.

use crate::accounts::{strip, strip_button};
use crate::desk::{self, Desk};
use crate::head::Facts;
use crate::hub::{Hub, HubEvent};
use crate::ui::{self, c, ca, em, icon, icons, layer, menu, mono};
use crate::{accounts, mcp, window};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{proc, t, tp};
use orbiterm_engine::view::SessionBrief;
use orbiterm_git::nudge::{self, Offer};
use orbiterm_git::ship::{ChecksKind, Phase, WorktreeStatus, phase};
use orbiterm_git::ship_state::{ShipEvent, create_keys};
use orbiterm_git::worktrees::{self as trees, Created, WorktreeInfo};
use orbiterm_git::{model_source, ship_state};
use orbiterm_model::accounts::{ClaudeAccounts, DEFAULT_ID};
use orbiterm_model::launch::{self, AccountPick};
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_model::streamer;
use orbiterm_notes::mcp::SHARED;
use orbiterm_term::session;
use orbiterm_ui::announce::{Weight, announce};
use orbiterm_ui_git::{self as git, Moving, NewOptions};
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

/// The linked worktree a folder is in.
fn linked(cwd: &str) -> Option<WorktreeInfo> {
    trees::info(cwd).filter(|i| i.linked)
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

/// The note under a terminal's head.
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
    Some(
        strip(c("accent"), icons::BRANCH, main, if width < 34.0 { String::new() } else { rest }, spoken)
            .child(strip_button("nudge-yes", go, true, Some(help)).on_click(move |_, window, cx| {
                if opened {
                    desk::with(&yes, window, cx, |w, id, window, cx| w.ask_end_opened(id, window, cx));
                } else {
                    move_chat(&yes, window, cx);
                }
            }))
            .child(strip_button("nudge-no", later, false, Some(later_help)).on_click(move |_, _, cx| {
                if !opened {
                    nudge::quiet(&o.top);
                }
                drop_offer(&no, cx);
            }))
            .into_any_element(),
    )
}

// ---------- the head ----------

fn checks(kind: ChecksKind) -> Option<Div> {
    let (face, color) = match kind {
        ChecksKind::Pass => ("✓", c("accent-soft")),
        ChecksKind::Fail => ("✕", c("red")),
        ChecksKind::Run => ("◌", c("amber")),
        _ => return None,
    };
    Some(div().text_color(color).font_weight(FontWeight::BOLD).child(face))
}

/// What follows the branch's name in the chip.
fn tail(s: &WorktreeStatus, deleted: bool, compact: bool) -> Option<Div> {
    let row = div().flex().items_center().gap(em(0.35));
    let word = |text: String, color: Hsla| div().text_color(color).font_weight(FontWeight::SEMIBOLD).child(text);
    let quiet = |key: &str| Some(div().text_color(c("dim")).child(t(key)));
    if deleted {
        return quiet("wtship.chip.deleted");
    }
    let number = s.pr.as_ref().map_or(0, |p| p.number).to_string();
    match (phase(s), &s.pr) {
        (Phase::Gone, _) => quiet("wtship.chip.folderGone"),
        (Phase::Work, Some(pr)) if pr.state == "CLOSED" => Some(word(tp("wtship.chip.closed", &[("number", &number)]), c("txt2"))),
        (Phase::Work, _) if !compact => Some(row.child(div().text_color(c("accent-soft")).child(format!("+{}", s.add))).child(div().text_color(c("red")).child(format!("−{}", s.del)))),
        (Phase::Pr, Some(pr)) if pr.draft => Some(word(tp("wtship.chip.draft", &[("number", &number)]), c("txt2"))),
        (Phase::Pr, Some(pr)) => Some(row.child(word(format!("#{number}"), c("txt2"))).children(checks(pr.checks.kind))),
        (Phase::Merged, _) => Some(row.child(word(t("wtship.chip.merged"), c("txt2"))).children(checks(ChecksKind::Pass))),
        _ => None,
    }
}

/// The chip of a terminal in a linked worktree: its branch and what there is in it. A click shows the changes.
pub fn chip(f: &Facts, compact: bool, _: &mut App) -> Option<AnyElement> {
    let tree = linked(&f.cwd)?;
    let (ship, hidden) = (model_source::ship(), streamer::on());
    let (status, deleted) = (ship.status(&tree.top), ship.is_deleted(&tree.top));
    let branch = status.as_ref().map_or(&tree.branch, |s| &s.branch).clone();
    let words = if deleted { Some(ship_state::deleted_chip(&branch, hidden)) } else { ship.chip(&tree.top, hidden) };
    let gone = deleted || status.as_ref().is_some_and(|s| phase(s) == Phase::Gone);
    let can = !gone && status.as_ref().is_some_and(|s| phase(s) != Phase::Nothing);
    let ink = if gone { c("dim") } else { c("accent-soft") };
    let tail = status.as_ref().and_then(|s| tail(s, deleted, compact));
    let label = words.as_ref().map_or_else(|| tp("wtship.chip.name", &[("branch", &branch)]), |w| w.label.clone());
    Some(
        div()
            .id(ElementId::from(SharedString::from(format!("wt-{}", f.session))))
            .flex()
            .flex_none()
            .items_center()
            .gap(em(0.4))
            .h(em(1.6))
            .px(em(0.45))
            .rounded(px(3.0))
            .border_1()
            .border_color(ink.opacity(0.5))
            .when(!gone, |d| d.bg(ca("accent", 0.06)))
            .font_family(mono())
            .text_size(em(0.85))
            .aria_label(SharedString::from(label))
            .when_some(words.map(|w| w.tip).filter(|t| !t.is_empty()), |d, tip| d.tooltip(ui::tip(tip)))
            .when(can, |d| {
                d.cursor_pointer().hover(|s| s.bg(ca("accent", 0.14))).on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    git::ship_action("changes", &tree.top, window, cx);
                })
            })
            .child(icon(icons::BRANCH, 0.75, ink))
            .when(!compact && f.width > 80.0, |d| d.child(div().text_color(c("txt3")).child(format!("{} ·", t("wtship.chip.worktree")))))
            .child(div().max_w(em(18.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(ink).font_weight(FontWeight::SEMIBOLD).child(if hidden { streamer::fake("branch", &branch) } else { branch }))
            .when_some(tail, |d, t| d.child(div().w(px(1.0)).h(em(0.8)).bg(ink.opacity(0.4))).child(t))
            .into_any_element(),
    )
}

/// The button beside it: the worktree's next step, and ▾ with every one.
pub fn button(f: &Facts, _: &mut App) -> Option<AnyElement> {
    let tree = linked(&f.cwd)?;
    let ship = model_source::ship();
    if ship.is_deleted(&tree.top) {
        return None;
    }
    let face = ship.face(&tree.top, streamer::on(), create_keys())?;
    let busy = ship.busy(&tree.top);
    let (can, soft) = (busy.is_none() && face.enabled, c("accent-soft"));
    let (top, session, asks) = (tree.top.clone(), f.session.clone(), f.session.clone());
    let main = div()
        .id("ship")
        .flex()
        .items_center()
        .h_full()
        .px(em(0.65))
        .text_color(soft)
        .when(!can && busy.is_none(), |d| d.opacity(0.42))
        .when(busy.is_none() && !face.tip.is_empty(), |d| d.tooltip(ui::tip(face.tip.clone())))
        .aria_label(SharedString::from(busy.clone().unwrap_or_else(|| format!("{}. {}", face.label, face.tip))))
        .when(can, |d| {
            let top = tree.top.clone();
            d.cursor_pointer().hover(|s| s.bg(ca("accent", 0.14)).text_color(c("hi"))).on_click(move |_, window, cx| {
                cx.stop_propagation();
                step(face.kind, &top, &asks, window, cx);
            })
        })
        .child(busy.unwrap_or(face.label));
    let place = menu::ButtonPlace::default();
    let under = place.clone();
    let more_label = if streamer::on() { t("wtship.chip.more.label") } else { tp("wtship.chip.more.labelBranch", &[("branch", &tree.branch)]) };
    let more = div()
        .id("ship-more")
        .relative()
        .child(place.mark())
        .flex()
        .items_center()
        .justify_center()
        .h_full()
        .w(em(1.4))
        .border_l_1()
        .border_color(ca("accent", 0.5))
        .cursor_pointer()
        .hover(|s| s.bg(ca("accent", 0.14)))
        .aria_label(SharedString::from(more_label))
        .tooltip(ui::tip(t("wtship.chip.more.tip")))
        .on_click(move |ev, window, cx| {
            cx.stop_propagation();
            // Windows' hangs from the button, the Mac's from the pointer.
            let at = if cfg!(windows) { under.below(px(2.0)) } else { ev.position() + point(px(0.0), px(6.0)) };
            open_menu(&session, &top, at, window, cx);
        })
        .child(icon(icons::CHEVRON_DOWN, 0.65, soft));
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(em(1.8))
            .rounded(em(0.45))
            .overflow_hidden()
            .border_1()
            .border_color(c("accent"))
            .text_size(em(0.88))
            .font_weight(FontWeight::SEMIBOLD)
            .child(main)
            .child(more)
            .into_any_element(),
    )
}

/// A step of a worktree from the head of one of its chats: "Ask … to fix" goes to that chat.
fn step(id: &str, top: &str, session: &str, window: &mut Window, cx: &mut App) {
    let chat = Hub::global(cx).read(cx).brief_in(session).map(|b| b.id.clone());
    git::ship_action_from(id, top, chat.as_deref(), window, cx);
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
        w.start(&dir, args, &account, window, cx);
    });
}

/// A new terminal in a folder whose picker already said who works there: no note says it again.
pub fn start_told(dir: &str, account: Option<&str>, window: &mut Window, cx: &mut App) {
    let account = account.map_or(AccountPick::Rule, |a| AccountPick::Id(a.to_owned()));
    let dir = dir.to_owned();
    window::with_main(window, cx, move |w, window, cx| {
        if let Some(name) = w.start(&dir, None, &account, window, cx) {
            state(cx).told.insert(name);
        }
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
