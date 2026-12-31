//! The pane of a helper: an AI that another one gave work to, opened beside its chat (`orbiterm_notes::helpers`).

use super::closed::Shut;
use super::tree::{Node, Side};
use super::{Pane, Tab, Workspace, WorkspaceEvent};
use crate::mcp;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_term::session::Launch;

/// What each of two terminals side by side keeps at least, and each of two over one another, in cells.
const WIDE: u16 = 40;
const HIGH: u16 = 10;

impl Workspace {
    /// The first helper opens to the right of its giver, the next ones below the first (`after`: the giver's helpers that are open,
    /// oldest first), so the giver keeps its half. The user should see it at work: where two sides are too narrow it opens below the
    /// giver, and only with no room there either, or with the giver alone over the others, in a new tab at the end that isn't picked.
    /// The keyboard, the terminal in front and the window in front stay what they are, also when the giver's window is closed.
    pub fn open_helper(&mut self, giver: EntityId, after: &[String], launch: Launch, from: String, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        let alone = self.tabs.iter().any(|t| t.maximized && t.panes().contains(&giver));
        let beside = self.tree_of(giver).map(|root| root.ids()).filter(|_| !alone).and_then(|here| self.helper_place(giver, after, &here, cx));
        let near = beside.map_or(giver, |(at, _)| at);
        let size = self.any_pane(near)?.view.read(cx).session().size();
        let new = self.start_in(launch, "", size, beside.map(|(_, side)| side.axis()), window, cx)?;
        self.pane_mut(new)?.helper_of = Some(from);
        // Its giver waits among the closed ones: so does it.
        if let Some(out_of) = self.parked.iter().find(|p| p.view.entity_id() == giver).map(|p| p.out_of)
            && let Some(pane) = self.panes.pop_if(|p| p.view.entity_id() == new)
        {
            self.parked.push(Pane { out_of, ..pane });
        }
        match beside {
            Some((at, side)) => {
                if let Some(root) = self.tree_of(giver) {
                    let _ = root.join(at, side, Node::Leaf(new));
                    // The helpers share their column evenly.
                    if at != giver {
                        root.even(new);
                    }
                }
            }
            None if self.pane(new).is_some() => self.insert_tab(self.tabs.len(), Tab::terminal(new)),
            None => {
                let window = self.shut.iter_mut().find_map(|(_, s)| if let Shut::Window(f) = s { f.tab_of(giver).is_some().then_some(f) } else { None });
                window.into_iter().for_each(|f| f.tabs.push((Node::Leaf(new), new)));
            }
        }
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
        Some(new)
    }

    /// Beside which terminal of its tab (`here`) it goes, and on which side. None: there is no room.
    fn helper_place(&self, giver: EntityId, after: &[String], here: &[EntityId], cx: &App) -> Option<(EntityId, Side)> {
        let last = after.iter().rev().filter_map(|name| self.by_session(name, cx)).find(|id| here.contains(id));
        let (cols, rows) = self.any_pane(last.unwrap_or(giver))?.view.read(cx).session().size();
        let high = (rows.saturating_sub(1) / 2 >= HIGH).then_some(Side::Down);
        match last {
            Some(last) => Some((last, high?)),
            None if cols.saturating_sub(1) / 2 >= WIDE => Some((giver, Side::Right)),
            None => Some((giver, high?)),
        }
    }

    /// The terminals of the tab this one is in, here or in a window that was closed with it.
    fn tree_of(&mut self, id: EntityId) -> Option<&mut Node> {
        let closed = self.shut.iter_mut().filter_map(|(_, s)| if let Shut::Window(f) = s { Some(f) } else { None });
        let closed = closed.flat_map(|f| f.tabs.iter_mut().map(|(root, _)| root));
        self.tabs.iter_mut().map(|t| &mut t.root).chain(closed).find(|root| root.ids().contains(&id))
    }

    /// Who gave the AI in it its work, before its name. That is no part of the name, which the user can edit.
    pub(super) fn with_giver(pane: &Pane, name: String) -> String {
        match &pane.helper_of {
            Some(ai) => format!("{} \u{b7} {name}", tp("chat.helper.from", &[("ai", ai)])),
            None => name,
        }
    }

    /// What a question before these terminals end says more: the chats they opened to give them work end too.
    pub(super) fn helpers_stop(&self, ids: &[EntityId], cx: &App) -> String {
        let names: Vec<String> = ids.iter().filter_map(|id| Some(self.any_pane(*id)?.view.read(cx).session().name())).collect();
        match mcp::helpers().map_or(0, |h| h.dependents(&names).len()) {
            0 => String::new(),
            1 => format!("\n\n{}", t("chat.helperStops")),
            n => format!("\n\n{}", tp("chat.helpersStop", &[("n", &n.to_string())])),
        }
    }

    /// Its work is over or its giver is gone: the terminal goes with what runs in it. Env edits over it that aren't saved keep its place.
    pub fn end_helper(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        match self.pane(id).filter(|_| self.env_dirty(id, cx)) {
            Some(pane) => pane.view.read(cx).session().end(),
            None => self.close(id, window, cx),
        }
    }
}
