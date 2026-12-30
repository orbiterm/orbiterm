//! Tabs and terminals on their way: into another tab, a split, another window or one of their own.

use super::{HOME, Pane, Tab, Workspace, WorkspaceEvent, ghost};
use super::closed::{Contents, next_number};
use super::tree::{Node, Side};
use crate::desk::{self, Desk, Spot};
use gpui::prelude::*;
use gpui::*;

/// Where a tab, a terminal or a whole window dragged over this one would go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    /// Among the tabs: at this place of the bar, else the last.
    Tabs(Option<usize>),
    Beside(EntityId, Side),
    /// The middle of a terminal: a dragged window's tabs join as tabs too, and the whole terminal shows it.
    Middle(EntityId),
}

impl Landing {
    /// The terminal it is over.
    pub fn over(self) -> Option<EntityId> {
        match self {
            Landing::Tabs(_) => None,
            Landing::Beside(id, _) | Landing::Middle(id) => Some(id),
        }
    }

    fn spot(self) -> Spot {
        match self {
            Landing::Tabs(slot) => Spot::Tab(slot),
            Landing::Beside(at, side) => Spot::Beside(at, side),
            Landing::Middle(_) => Spot::Tab(None),
        }
    }
}

/// What letting go of a tab or a terminal would do.
enum Drop {
    Here(Landing),
    There(Entity<Workspace>, Landing),
    /// A window of its own.
    Out,
}

/// A tab, or one terminal of it, on its way to another window.
pub struct Cargo {
    pub(super) root: Node,
    pub(super) active: EntityId,
    pub(super) panes: Vec<Pane>,
    /// The terminal its window was opened for is among them: that one, and the window's number.
    pub(super) own: Option<(EntityId, u64)>,
}

/// The side of `b` nearest to `at`.
fn side_near(at: Point<Pixels>, b: &Bounds<Pixels>) -> Side {
    let (x, y) = ((at.x - b.left()) / b.size.width, (at.y - b.top()) / b.size.height);
    let sides = [(x, Side::Left), (1.0 - x, Side::Right), (y, Side::Up), (1.0 - y, Side::Down)];
    sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Side::Right, |s| s.1)
}

/// Whether it is within the middle fifth of `b` each way.
fn in_middle(at: Point<Pixels>, b: &Bounds<Pixels>) -> bool {
    (at.x - b.center().x).abs() < b.size.width * 0.2 && (at.y - b.center().y).abs() < b.size.height * 0.2
}

/// A tab on its way, by the terminal in front of it.
pub(super) struct TabDrag(pub(super) EntityId, pub(super) SharedString);

/// A terminal of a split on its way.
pub struct PaneDrag(pub EntityId, pub SharedString);

/// The place of the window for what is let go at `at` in one that stands at `from`: as large, the pointer on its header, whole on that screen.
fn torn_place(from: Bounds<Pixels>, at: Point<Pixels>, cx: &App) -> Bounds<Pixels> {
    let on_screen = from.origin + at;
    desk::whole_near(Bounds::new(on_screen - point(from.size.width / 2.0, px(30.0)), from.size), on_screen, cx)
}

impl Workspace {
    /// Takes a terminal out of its tab without ending it; a tab left empty goes.
    pub(super) fn lift(&mut self, id: EntityId) {
        self.used.retain(|u| *u != id);
        let Some(i) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return };
        if self.tabs[i].root.remove(id) {
            self.tabs.remove(i);
            if self.active > i || self.active >= self.tabs.len() {
                self.active = self.active.saturating_sub(1);
            }
            return;
        }
        // The Mac shows them all again whichever went.
        if cfg!(target_os = "macos") || self.tabs[i].active == id {
            self.tabs[i].maximized = false;
        }
        if self.tabs[i].active == id {
            self.tabs[i].active = self.last_used(&self.tabs[i]);
        }
    }

    /// A terminal of a split gets a tab of its own, at `slot` or the last.
    pub(super) fn pane_to_tab(&mut self, id: EntityId, slot: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return };
        if self.tabs[from].panes().len() < 2 {
            return;
        }
        self.lift(id);
        let first = usize::from(self.tabs.first().is_some_and(|t| t.page.as_ref().is_some_and(|p| p.key == HOME)));
        let at = slot.unwrap_or(usize::MAX).clamp(first, self.tabs.len());
        self.insert_tab(at, Tab::terminal(id));
        self.select(at, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    /// A tab (by the terminal in front of it) or one terminal goes into the tab shown, at a side of `target`.
    fn drop_beside(&mut self, moved: EntityId, whole_tab: bool, target: EntityId, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.tabs.iter().position(|t| t.active == moved || t.panes().contains(&moved)) else { return };
        let node = if whole_tab {
            if self.tabs[from].page.is_some() || self.tabs[from].panes().contains(&target) {
                return cx.notify();
            }
            let tab = self.tabs.remove(from);
            if self.active > from {
                self.active -= 1;
            }
            tab.root
        } else {
            if moved == target {
                return cx.notify();
            }
            self.lift(moved);
            Node::Leaf(moved)
        };
        let Some(tab) = self.tabs.iter_mut().find(|t| t.panes().contains(&target)) else { return };
        tab.maximized = false;
        let _ = tab.root.join(target, side, node);
        self.focus_pane(moved, window, cx);
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
    }

    /// The place of the tab bar the pointer is at, a little above and below it too. None: not on it, or there is only one tab.
    fn slot(&self, at: Point<Pixels>) -> Option<usize> {
        let bar = self.strip_at.get();
        let near = Bounds::from_corners(bar.origin - point(px(0.0), px(12.0)), bar.bottom_right() + point(px(0.0), px(12.0)));
        if self.tabs.len() < 2 || !near.contains(&at) {
            return None;
        }
        let x = at.x - self.strip.offset().x;
        Some((0..self.tabs.len()).find(|i| self.strip.bounds_for_item(*i).is_some_and(|b| b.center().x > x)).unwrap_or(self.tabs.len()))
    }

    /// Where the terminals start, under the window's header and its tabs.
    fn terminals_top(&self) -> Pixels {
        self.shown().iter().map(|(_, b)| b.top()).min_by(|a, b| f32::from(*a).total_cmp(&f32::from(*b))).unwrap_or_default()
    }

    /// Where the window's header ends, over the tabs when it has some.
    pub(super) fn header(&self) -> Pixels {
        if self.tabs.len() > 1 { self.strip_at.get().top() } else { self.terminals_top() }
    }

    /// What a window let go at `at` would become here, and whether that is well inside a terminal, not skimming its edge.
    pub fn landing(&self, at: Point<Pixels>) -> Option<(Landing, bool)> {
        if at.y < self.terminals_top() {
            return Some((Landing::Tabs(None), true));
        }
        let (id, b) = self.shown().into_iter().find(|(_, b)| b.contains(&at))?;
        let landing = if in_middle(at, &b) { Landing::Middle(id) } else { Landing::Beside(id, side_near(at, &b)) };
        Some((landing, b.inset(px(24.0)).contains(&at)))
    }

    /// Where a tab (`whole`) or a terminal of another window would go.
    fn incoming(&self, whole: bool, at: Point<Pixels>) -> Landing {
        match self.shown().into_iter().find(|(_, b)| b.contains(&at)) {
            Some((id, b)) if !(whole && in_middle(at, &b)) => Landing::Beside(id, side_near(at, &b)),
            _ => Landing::Tabs(self.slot(at)),
        }
    }

    /// What letting go of a tab (`whole`, by a terminal in it) or a terminal of this window would do (dropgeom.js tabDrop, paneDrop).
    fn drop_at(&self, id: EntityId, whole: bool, at: Point<Pixels>, window: &Window, cx: &mut App) -> Option<Drop> {
        let from = self.tabs.iter().position(|t| t.panes().contains(&id))?;
        let leaves = if whole { self.can_leave(from, cx) } else { !self.env_dirty(id, cx) };
        let on_screen = crate::native::place(window).origin + at;
        // A pinned window may lie over this one.
        if let Some((to, inside)) = Desk::global(cx).update(cx, |d, cx| d.under(on_screen, window, false, cx)) {
            let landing = to.read(cx).incoming(whole, inside);
            return Some(Drop::There(to, landing));
        }
        if !Bounds::new(Point::default(), window.viewport_size()).contains(&at) {
            return leaves.then_some(Drop::Out);
        }
        if let Some(slot) = self.slot(at) {
            return Some(Drop::Here(Landing::Tabs(Some(slot))));
        }
        if !whole && at.y < self.header() {
            return Some(Drop::Here(Landing::Tabs(None)));
        }
        let own = |to: EntityId| if whole { self.tabs[from].panes().contains(&to) } else { to == id };
        match self.shown().into_iter().find(|(_, b)| b.contains(&at)) {
            Some((to, b)) if !own(to) => Some(Drop::Here(Landing::Beside(to, side_near(at, &b)))),
            // A terminal over itself.
            Some(_) if !whole => None,
            // Well below the tabs it is torn off, so that a window that fills the screen has room for it too.
            _ => (leaves && at.y > self.terminals_top() + px(40.0)).then_some(Drop::Out),
        }
    }

    /// Shows, or no longer shows, where the window dragged over this one would go.
    pub fn land(&mut self, landing: Option<Landing>, cx: &mut Context<Self>) {
        if self.landing != landing {
            self.landing = landing;
            cx.notify();
        }
    }

    /// Every tab with its terminals, taken out of this window. A page's stays, and one held by env edits.
    pub fn unload_all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Cargo> {
        std::iter::from_fn(|| self.unload_tab(0, window, cx)).collect()
    }

    /// Another tab stays here, and no env edits that aren't saved are in it: they belong to this window.
    pub fn can_leave(&self, i: usize, cx: &App) -> bool {
        !self.tabs.get(i).is_some_and(|t| t.panes().into_iter().any(|id| self.env_dirty(id, cx))) && self.tabs.len() > 1 && self.tabs.get(i).is_some_and(|t| t.page.is_none())
    }

    /// Every tab can join another window: none holds env edits that aren't saved.
    pub fn can_dissolve(&self, cx: &App) -> bool {
        !self.tabs.is_empty() && (0..self.tabs.len()).all(|i| self.tabs[i].page.is_none() && !self.tabs[i].panes().into_iter().any(|id| self.env_dirty(id, cx)))
    }

    /// The tab in front can go beside a terminal of another window.
    pub fn can_split_out(&self, cx: &App) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.page.is_none() && !t.panes().into_iter().any(|id| self.env_dirty(id, cx)))
    }

    /// Takes a tab with its terminals out of this window. None: a page's, there is no such tab, or env edits hold it.
    pub fn unload_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<Cargo> {
        let tab = self.tabs.get(i)?;
        if tab.page.is_some() || self.env_holds(&tab.panes(), window, cx) {
            return None;
        }
        let tab = self.tabs.remove(i);
        if self.active > i || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(self.unload(tab.root, tab.active, window, cx))
    }

    /// Takes one terminal out of its split, unless env edits hold it.
    pub fn unload_pane(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> Option<Cargo> {
        self.pane(id)?;
        if self.env_holds(&[id], window, cx) {
            return None;
        }
        self.lift(id);
        Some(self.unload(Node::Leaf(id), id, window, cx))
    }

    fn unload(&mut self, root: Node, active: EntityId, window: &mut Window, cx: &mut Context<Self>) -> Cargo {
        let ids = root.ids();
        self.used.retain(|u| !ids.contains(u));
        self.drop_reader(|over| ids.contains(&over), cx);
        self.rename = self.rename.take().filter(|r| !ids.contains(&r.0));
        self.badge = self.badge.take().filter(|b| !ids.contains(&b.0));
        let (gone, stay) = std::mem::take(&mut self.panes).into_iter().partition(|p| ids.contains(&p.view.entity_id()));
        self.panes = stay;
        // The rest is a window for the first of them.
        let own = self.own.filter(|own| ids.contains(own)).map(|own| (own, std::mem::replace(&mut self.number, next_number())));
        if own.is_some() {
            self.own = self.tabs.iter().find(|t| t.page.is_none()).and_then(|t| t.panes().first().copied());
        }
        self.focus_front(window, cx);
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
        Cargo { root, active, panes: gone, own }
    }

    pub fn load(&mut self, cargo: Cargo, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        // In a window that has terminals already it is one more of them.
        let Cargo { root, active, panes, .. } = cargo;
        for mut p in panes {
            p._events = cx.subscribe_in(&p.view, window, Self::on_terminal);
            (p.env, p.out_of) = (None, None);
            self.panes.push(p);
        }
        let left = match spot {
            Spot::Beside(at, side) => match self.tabs.iter_mut().find(|t| t.panes().contains(&at)) {
                Some(tab) => {
                    tab.maximized = false;
                    tab.root.join(at, side, root).err()
                }
                None => Some(root),
            },
            Spot::Tab(_) => Some(root),
        };
        if let Some(root) = left {
            let first = usize::from(self.tabs.first().is_some_and(|t| t.page.as_ref().is_some_and(|p| p.key == HOME)));
            let at = if let Spot::Tab(Some(at)) = spot { at.clamp(first, self.tabs.len()) } else { self.tabs.len() };
            self.insert_tab(at, Tab { root, active, maximized: false, page: None });
        }
        self.focus_pane(active, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    /// A window as large as this one, a little right of it, on Windows a little down too.
    pub(super) fn beside_window(&self, window: &Window, cx: &App) -> Bounds<Pixels> {
        let b = crate::native::place(window);
        let down = px(if cfg!(windows) { 30.0 } else { 0.0 });
        desk::whole_near(Bounds::new(b.origin + point(px(30.0), down), b.size), b.center(), cx)
    }

    pub(super) fn tab_to_window(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.beside_window(window, cx);
        if self.can_leave(i, cx)
            && let Some(cargo) = self.unload_tab(i, window, cx)
        {
            self.tear(cargo, at, cx);
        }
    }

    /// A dragged tab (by a terminal in it) or terminal is here now: the window it is over shows where it would go.
    pub(super) fn carry(&mut self, id: EntityId, whole: bool, name: SharedString, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // Every terminal of the tab shown is a place to go.
        if self.carried.replace((id, whole)).is_none()
            && let Some(tab) = self.tabs.get_mut(self.active).filter(|t| t.maximized)
        {
            tab.maximized = false;
            cx.notify();
        }
        let drop = self.drop_at(id, whole, at, window, cx);
        self.mark(drop.as_ref(), cx);
        let from = crate::native::place(window);
        let frame = matches!(drop, Some(Drop::Out)).then(|| torn_place(from, at, cx));
        cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
        ghost::show(name, from.origin + at, frame, from.size, window.scale_factor(), cx);
    }

    fn mark(&mut self, drop: Option<&Drop>, cx: &mut Context<Self>) {
        self.land(if let Some(Drop::Here(l)) = drop { Some(*l) } else { None }, cx);
        let me = cx.entity_id();
        for w in Desk::global(cx).read(cx).workspaces().into_iter().filter(|w| w.entity_id() != me) {
            let there = drop.and_then(|d| if let Drop::There(to, l) = d && *to == w { Some(*l) } else { None });
            w.update(cx, |w, cx| w.land(there, cx));
        }
    }

    pub(super) fn call_off(&mut self, cx: &mut Context<Self>) {
        self.carried = None;
        self.mark(None, cx);
    }

    /// The button is up: what was dragged goes where it was shown to.
    pub(super) fn let_go(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.dividing.take().is_some() {
            cx.notify();
        }
        let Some((id, whole)) = self.carried.take() else { return };
        self.mark(None, cx);
        let Some(drop) = self.drop_at(id, whole, at, window, cx).filter(|_| cx.has_active_drag()) else { return };
        let Some(from) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return };
        match drop {
            // The place is counted with the tab still in the bar.
            Drop::Here(Landing::Tabs(slot)) if whole => self.move_tab(from, slot.map_or(from, |to| if to > from { to - 1 } else { to }), cx),
            Drop::Here(Landing::Tabs(slot)) => self.pane_to_tab(id, slot, window, cx),
            Drop::Here(Landing::Beside(to, side)) => self.drop_beside(id, whole, to, side, window, cx),
            Drop::Here(Landing::Middle(_)) => {}
            Drop::There(to, landing) => {
                if let Some(cargo) = self.unload_one(from, id, whole, window, cx) {
                    desk::hand_over(cargo, &to, landing.spot(), cx);
                }
            }
            Drop::Out => {
                let place = torn_place(crate::native::place(window), at, cx);
                if let Some(cargo) = self.unload_one(from, id, whole, window, cx) {
                    self.tear(cargo, place, cx);
                }
            }
        }
    }

    fn unload_one(&mut self, tab: usize, id: EntityId, whole: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<Cargo> {
        if whole { self.unload_tab(tab, window, cx) } else { self.unload_pane(id, window, cx) }
    }

    /// Torn off this window, into one of its own: pinned when this one is.
    pub(super) fn tear(&self, cargo: Cargo, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        let mut contents = Contents::from(cargo);
        (contents.folded.place, contents.folded.pinned) = (Some(WindowBounds::Windowed(at)), crate::pin::is(cx.entity_id(), cx));
        desk::open(contents, cx);
    }
}
