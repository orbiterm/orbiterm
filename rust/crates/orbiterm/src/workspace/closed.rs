//! What is closed and still runs: terminals closed with ⌘W, windows closed with all in them, and the way back.

use super::{HOME, Pane, Tab, Workspace, WorkspaceEvent};
use super::moving::Cargo;
use super::tree::Node;
use crate::outside;
use crate::desk::{self, Spot};
use std::cell::Cell;
use gpui::prelude::*;
use gpui::*;

/// What ⇧⌘T brings back, with the place it had.
pub(super) enum Shut {
    /// A terminal: its tab's tree and the tab's number.
    Pane { id: EntityId, root: Node, tab: usize },
    Window(Folded),
}

/// A window that isn't on the screen.
#[derive(Default)]
pub struct Folded {
    /// Its tabs, each with the terminal that was in front, and the tab that was in front.
    pub(super) tabs: Vec<(Node, EntityId)>,
    pub(super) front: usize,
    /// The terminal it was opened for.
    pub(super) own: Option<EntityId>,
    /// What the terminals closed out of it know it by (0: it gets one when it opens).
    pub(super) number: u64,
    /// Where it was; none of its own yet: where a new one goes.
    pub place: Option<WindowBounds>,
    pub pinned: bool,
    /// What had been closed in it, which comes back into it.
    pub(super) shut: Vec<(u64, Shut)>,
}

/// What a window is opened with: its tabs and what had been closed in it, with the terminals of both.
pub struct Contents {
    pub folded: Folded,
    panes: Vec<Pane>,
}

impl From<Cargo> for Contents {
    fn from(c: Cargo) -> Contents {
        let (own, number) = c.own.map_or((None, 0), |(id, number)| (Some(id), number));
        Contents { folded: Folded { tabs: vec![(c.root, c.active)], own, number, ..Default::default() }, panes: c.panes }
    }
}

/// The next number of a window, or of something closed: they come back the last first, whichever window it was in.
pub(super) fn next_number() -> u64 {
    thread_local!(static LAST: Cell<u64> = const { Cell::new(0) });
    LAST.set(LAST.get() + 1);
    LAST.get()
}

impl Shut {
    fn terminals(&self) -> Vec<EntityId> {
        match self {
            Shut::Pane { id, .. } => vec![*id],
            Shut::Window(f) => f.terminals(),
        }
    }
}

impl Folded {
    /// All of its terminals, the ones closed in it too.
    fn terminals(&self) -> Vec<EntityId> {
        self.shut.iter().flat_map(|(_, s)| s.terminals()).chain(self.tabs.iter().flat_map(|t| t.0.ids())).collect()
    }

    fn tab_of(&self, id: EntityId) -> Option<usize> {
        self.tabs.iter().position(|(root, _)| root.ids().contains(&id))
    }

    /// Lets go of the terminals that are none of these.
    fn keep_only(&mut self, here: &[EntityId]) {
        let (was_front, mut at) = (self.front, 0);
        self.tabs.retain_mut(|(root, active)| {
            let ids = root.ids();
            let stay: Vec<EntityId> = ids.iter().copied().filter(|id| here.contains(id)).collect();
            if !stay.is_empty() {
                ids.iter().filter(|id| !stay.contains(id)).for_each(|gone| _ = root.remove(*gone));
                *active = if stay.contains(active) { *active } else { stay[0] };
            } else if at < was_front {
                self.front -= 1;
            }
            at += 1;
            !stay.is_empty()
        });
        self.shut.retain(|(_, s)| s.terminals().iter().any(|id| here.contains(id)));
        self.front = self.front.min(self.tabs.len().saturating_sub(1));
    }
}

impl Workspace {
    /// ⌘W: a terminal goes off the screen and what runs in it goes on, until it is opened again or ended. The last one takes the
    /// window with it; on the Mac the one the window was opened for does, whatever else is in it.
    pub fn park(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dashboard && (self.panes.len() < 2 || (cfg!(target_os = "macos") && self.own == Some(id))) {
            return desk::close_window(window, cx);
        }
        let place = self.tabs.iter().position(|t| t.panes().contains(&id)).map(|tab| Shut::Pane { id, root: self.tabs[tab].root.clone(), tab });
        if let Some(mut pane) = self.take_off(id, window, cx) {
            // It stood there ended, for its note: nothing of it goes on.
            if pane.view.read(cx).session().finished() {
                return outside::copy_gone(id, false, cx);
            }
            pane.view.clone().update(cx, |v, _| v.blur());
            pane.out_of = Some(self.number);
            self.parked.push(pane);
            self.remember(next_number(), place);
        }
    }

    fn remember(&mut self, at: u64, shut: Option<Shut>) {
        self.shut.extend(shut.map(|s| (at, s)));
        let waits: Vec<EntityId> = self.parked.iter().map(|p| p.view.entity_id()).collect();
        self.shut.retain(|(_, s)| s.terminals().iter().any(|id| waits.contains(id)));
    }

    /// When what was closed last here was closed, if it still waits. What an earlier run left isn't counted.
    pub fn last_shut(&self) -> Option<u64> {
        let waits = |s: &Shut| s.terminals().iter().any(|id| self.parked.iter().any(|p| p.view.entity_id() == *id));
        self.shut.iter().filter(|(at, s)| *at > 0 && waits(s)).map(|(at, _)| *at).max()
    }

    /// ⇧⌘T: what was closed at `last` comes back where it was.
    pub fn undo_close(&mut self, last: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.shut.iter().rposition(|(at, _)| *at == last) else { return };
        match self.shut.remove(at).1 {
            // Its window is gone.
            Shut::Pane { id, .. } if self.apart() => self.reopen(id, cx),
            Shut::Pane { id, root, tab } => self.unpark_at(id, root, tab, window, cx),
            Shut::Window(folded) if self.docked => self.unfold_here(folded, window, cx),
            Shut::Window(folded) => self.unfold(folded, cx),
        }
    }

    /// A closed window's tabs come back as tabs of this one, as far as they still wait here.
    pub(super) fn unfold_here(&mut self, folded: Folded, window: &mut Window, cx: &mut Context<Self>) {
        let (before, front) = (self.tabs.len(), folded.front);
        for (root, active) in folded.tabs {
            let ids: Vec<EntityId> = root.ids().into_iter().filter(|id| self.bring_back(*id)).collect();
            if ids.len() == root.ids().len() {
                self.insert_tab(self.tabs.len(), Tab { root, active, maximized: false, page: None });
            } else {
                ids.into_iter().for_each(|id| self.insert_tab(self.tabs.len(), Tab::terminal(id)));
            }
        }
        if self.tabs.len() > before {
            self.select((before + front).min(self.tabs.len() - 1), window, cx);
        }
        cx.emit(WorkspaceEvent::Changed);
    }

    /// What another window had, or what was closed, becomes tabs of this one: the layout keeps the terminals here.
    pub fn join(&mut self, contents: Contents, window: &mut Window, cx: &mut Context<Self>) {
        let Contents { mut folded, panes } = contents;
        for p in panes {
            self.take_in(p, window, cx);
        }
        self.shut.append(&mut folded.shut);
        self.shut.sort_by_key(|(at, _)| *at);
        self.unfold_here(folded, window, cx);
    }

    /// A window that was closed opens again with all that was in it, as far as it still runs.
    fn unfold(&mut self, mut folded: Folded, cx: &mut Context<Self>) {
        let ids = folded.terminals();
        let (panes, stay): (Vec<Pane>, Vec<Pane>) = std::mem::take(&mut self.parked).into_iter().partition(|p| ids.contains(&p.view.entity_id()));
        self.parked = stay;
        folded.keep_only(&panes.iter().map(|p| p.view.entity_id()).collect::<Vec<_>>());
        cx.emit(WorkspaceEvent::Changed);
        // The dashboard may be in the middle of an update.
        cx.defer(|cx| {
            folded.place = folded.place.map(|p| desk::brought_home(p, cx));
            desk::open(Contents { folded, panes }, cx);
        });
    }

    /// Back into its split when the rest of it is as it was left, else beside its old neighbour, else as the tab it was.
    fn unpark_at(&mut self, id: EntityId, root: Node, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.bring_back(id) {
            return;
        }
        let mut rest = root.ids();
        rest.retain(|other| *other != id);
        let near = root.beside(id);
        let same = |t: &Tab| {
            let now = t.panes();
            !rest.is_empty() && now.len() == rest.len() && rest.iter().all(|r| now.contains(r))
        };
        let back = if let Some(t) = self.tabs.iter_mut().find(|t| same(t)) {
            (t.root, t.maximized) = (root, false);
            true
        } else if let Some((near, side)) = near
            && let Some(t) = self.tabs.iter_mut().find(|t| t.panes().contains(&near))
        {
            t.maximized = false;
            t.root.join(near, side, Node::Leaf(id)).is_ok()
        } else {
            false
        };
        if !back {
            let first = usize::from(self.tabs.first().is_some_and(|t| t.page.as_ref().is_some_and(|p| p.key == HOME)));
            self.insert_tab(tab.clamp(first, self.tabs.len()), Tab::terminal(id));
        }
        self.focus_pane(id, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    /// Whether a window was opened for this terminal: this one, or one that was closed with it.
    pub fn is_own(&self, id: EntityId) -> bool {
        self.own == Some(id) || self.shut.iter().any(|(_, s)| matches!(s, Shut::Window(f) if f.own == Some(id)))
    }

    /// The terminals of each tab of the window this one is in, or was closed with, and the number that window has.
    pub(super) fn tabs_with(&self, id: EntityId) -> (Vec<Vec<EntityId>>, u64) {
        if !self.apart() {
            return (self.tabs.iter().filter(|t| t.page.is_none()).map(Tab::panes).collect(), self.number);
        }
        let closed = self.shut.iter().find_map(|(_, s)| if let Shut::Window(f) = s { f.tab_of(id).map(|_| f) } else { None });
        closed.map_or_else(Default::default, |f| (f.tabs.iter().map(|(root, _)| root.ids()).collect(), f.number))
    }

    /// The ones that were closed out of the window with this number and wait here.
    pub(super) fn waiting(&self, number: u64, cx: &App) -> Vec<EntityId> {
        self.parked.iter().filter(|p| p.out_of == Some(number) && !p.view.read(cx).session().finished()).map(|p| p.view.entity_id()).collect()
    }

    /// Ends those of them that still wait here.
    pub fn end_waiting(&mut self, ids: &[EntityId], number: u64, window: &mut Window, cx: &mut Context<Self>) {
        for id in self.waiting(number, cx).into_iter().filter(|id| ids.contains(id)) {
            self.close(id, window, cx);
        }
    }

    /// Out of the closed ones: nothing takes it along any more.
    fn bring_back(&mut self, id: EntityId) -> bool {
        let Some(at) = self.parked.iter().position(|p| p.view.entity_id() == id) else { return false };
        let pane = self.parked.remove(at);
        self.panes.push(Pane { out_of: None, ..pane });
        true
    }

    /// A terminal closed with ⌘W comes back, in a tab of its own.
    pub fn unpark(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.bring_back(id) {
            return;
        }
        self.insert_tab(self.tabs.len(), Tab::terminal(id));
        self.select(self.tabs.len() - 1, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    /// A terminal that waits in the dashboard's comes back in a window: the one it was closed with, itself in front, else a new one.
    pub(super) fn reopen(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let with = |s: &(u64, Shut)| matches!(&s.1, Shut::Window(f) if f.tab_of(id).is_some());
        let mut folded = match self.shut.iter().rposition(with).map(|at| self.shut.remove(at).1) {
            Some(Shut::Window(folded)) => folded,
            _ => Folded { tabs: vec![(Node::Leaf(id), id)], ..Default::default() },
        };
        if let Some(tab) = folded.tab_of(id) {
            (folded.front, folded.tabs[tab].1) = (tab, id);
        }
        self.unfold(folded, cx);
    }

    /// All of a window that closes, to bring it back with. What has ended in it goes.
    pub fn fold(&mut self, place: Option<WindowBounds>, pinned: bool, cx: &mut App) -> Contents {
        (self.reader, self.rename) = (None, None);
        let front = self.tabs.iter().take(self.active).filter(|t| t.page.is_none()).count();
        let tabs = std::mem::take(&mut self.tabs).into_iter().filter(|t| t.page.is_none()).map(|t| (t.root, t.active)).collect();
        let mut folded = Folded { tabs, front, own: self.own, number: self.number, place, pinned, shut: std::mem::take(&mut self.shut) };
        let mut panes = Vec::new();
        for pane in std::mem::take(&mut self.panes).into_iter().chain(std::mem::take(&mut self.parked)) {
            if pane.ending || pane.view.read(cx).session().finished() {
                outside::copy_gone(pane.view.entity_id(), false, cx);
            } else {
                panes.push(pane);
            }
        }
        folded.keep_only(&panes.iter().map(|p| p.view.entity_id()).collect::<Vec<_>>());
        Contents { folded, panes }
    }

    /// The terminals of a closed window wait here, running, as those closed with ⌘W do.
    pub fn keep(&mut self, contents: Contents, window: &mut Window, cx: &mut Context<Self>) {
        let Contents { mut folded, panes } = contents;
        for p in panes {
            self.take_in(p, window, cx);
        }
        // Without a terminal of its own left, what was closed in it before waits by itself.
        if folded.tabs.is_empty() {
            self.shut.append(&mut folded.shut);
            self.shut.sort_by_key(|(at, _)| *at);
        } else {
            self.remember(next_number(), Some(Shut::Window(folded)));
        }
        cx.emit(WorkspaceEvent::Changed);
    }

    /// Off the screen, among the closed ones.
    fn take_in(&mut self, mut p: Pane, window: &mut Window, cx: &mut Context<Self>) {
        p._events = cx.subscribe_in(&p.view, window, Self::on_terminal);
        p.view.clone().update(cx, |v, _| v.blur());
        p.env = None;
        self.parked.push(p);
    }

    /// A new window gets what it is opened with.
    pub fn unpack(&mut self, contents: Contents, window: &mut Window, cx: &mut Context<Self>) {
        let Contents { folded, mut panes } = contents;
        let front = folded.front;
        for (root, active) in folded.tabs {
            let ids = root.ids();
            let (own, rest) = panes.into_iter().partition(|p| ids.contains(&p.view.entity_id()));
            panes = rest;
            self.load(Cargo { root, active, panes: own, own: None }, Spot::Tab(None), window, cx);
        }
        for p in panes {
            self.take_in(p, window, cx);
        }
        self.shut = folded.shut;
        self.own = folded.own.filter(|id| self.pane(*id).is_some()).or(self.own);
        if folded.number > 0 {
            self.number = folded.number;
        }
        self.select(front, window, cx);
    }

    /// What was closed here and still runs, a window as one: its name, and the session it comes back with.
    pub fn closed(&self, cx: &App) -> Vec<(String, String)> {
        let mut left: Vec<&Pane> = self.parked.iter().collect();
        let mut out = Vec::new();
        for (_, shut) in &self.shut {
            let Shut::Window(Folded { tabs, front, .. }) = shut else { continue };
            let ids: Vec<EntityId> = tabs.get(*front).map(|t| t.1).into_iter().chain(tabs.iter().flat_map(|t| t.0.ids())).collect();
            out.extend(ids.iter().find_map(|id| left.iter().find(|p| p.view.entity_id() == *id)).copied());
            left.retain(|p| !ids.contains(&p.view.entity_id()));
        }
        out.into_iter().chain(left).map(|p| (self.window_name(p, cx), p.view.read(cx).session().name())).collect()
    }
}
