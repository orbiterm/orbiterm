//! What the menus' items can do right now, as the Mac's `validateMenuItem` and Windows' `syncShipMenu` say it: the pull request,
//! merge and delete of the worktree in front, Open in a Worktree, Move Tab to New Window, Merge All Windows, Claude Account.
//! The menus are made again only when this changes.

use crate::desk::Desk;
use crate::hub::Hub;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_git::model_source;
use orbiterm_git::nudge;
use orbiterm_git::ship_state::create_keys;
use orbiterm_git::worktrees as trees;
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::streamer;

#[derive(Clone, PartialEq, Default)]
pub struct State {
    pub create: bool,
    pub merge: bool,
    pub delete: bool,
    /// "Merge into develop…", with the branch it goes into when it is known.
    pub merge_title: String,
    pub to_worktree: bool,
    pub tab_out: bool,
    pub merge_all: bool,
    /// Only with two or more Claude accounts.
    pub accounts: bool,
}

pub fn now(cx: &mut App) -> State {
    let multiple = ClaudeAccounts::multiple();
    let mut state = State { merge_title: t("menu.mergeInto"), accounts: multiple, ..Default::default() };
    let desk = Desk::global(cx);
    state.merge_all = desk.read(cx).workspaces().len() > 1;
    let Some(workspace) = desk.read(cx).front(cx) else { return state };
    let w = workspace.read(cx);
    state.tab_out = w.tabs.len() > 1 && w.tabs.get(w.active).is_some_and(|t| t.page.is_none());
    let Some(session) = w.front().map(|p| p.view.read(cx).session().clone()) else { return state };
    let brief = Hub::global(cx).read(cx).brief_in(&session.name()).cloned();
    let cwd = brief.as_ref().map(|b| b.cwd.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| session.current_dir().to_string_lossy().into_owned());
    // Open in a Worktree: for the AI chat in front, in a git folder.
    state.to_worktree = brief.as_ref().is_some_and(|b| b.status != "ended" && nudge::ai_of(&b.name, b.id.starts_with("ai:")).is_some()) && trees::info(&cwd).is_some();
    let Some(tree) = trees::info(&cwd).filter(|i| i.linked) else { return state };
    let ship = model_source::ship();
    if ship.is_deleted(&tree.top) {
        return state;
    }
    if let Some(s) = ship.status(&tree.top) {
        let base = if streamer::on() { streamer::fake("branch", &s.base) } else { s.base.clone() };
        state.merge_title = tp("menu.mergeIntoNamed", &[("branch", &base)]);
    }
    if ship.busy(&tree.top).is_none() {
        let on = |id: &str, items: &[orbiterm_git::ship_state::ShipItem]| items.iter().find(|i| i.id == id).is_some_and(|i| i.enabled);
        let items = ship.items(&tree.top, streamer::on(), create_keys());
        (state.create, state.merge, state.delete) = (on("create", &items), on("merge", &items), on("delete", &items));
    }
    state
}
