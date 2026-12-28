//! The tabs and the terminals split inside them.

use crate::pages;
use crate::ui::{self, c, ca, em, icon, icons, line, menu, mono, one_line};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{paths, proc, t, tp};
use orbiterm_term::session::Launch;
use orbiterm_term::{Session, TerminalEvent, TerminalView};
use std::path::PathBuf;
use std::sync::Arc;

actions!(
    workspace,
    [
        NewTab, NewTabNext, ClosePane, NextTab, PreviousTab, MoveTabLeft, MoveTabRight, SplitVertically, SplitHorizontally, NextPane,
        PreviousPane, UndoClose, PaneAbove, PaneBelow, PaneLeft, PaneRight, DividerUp, DividerDown, DividerLeft, DividerRight, MaximizePane
    ]
);

/// ⌘1…⌘8 pick that tab, ⌘9 the last one.
#[derive(Clone, PartialEq, serde::Deserialize, Action)]
#[action(namespace = workspace, no_json)]
pub struct SelectTab(pub usize);

/// Each build keeps its own session names, so it never ends another's.
pub const SESSION_PREFIX: &str = "atlr-";

/// The key of the first tab, the dashboard: it stays where it is and has no ×.
pub const HOME: &str = "home";

/// What runs in a terminal, for its tab: filled in from the engine's news.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaneInfo {
    /// "busy", "idle", "waiting", or empty for a plain terminal.
    pub status: String,
    pub title: String,
    pub tool: String,
}

pub struct Pane {
    pub view: Entity<TerminalView>,
    pub info: PaneInfo,
    /// A name typed by hand; it stays over the chat's own.
    pub named: Option<String>,
    _events: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    fn axis(self) -> Axis {
        if matches!(self, Side::Left | Side::Right) { Axis::Horizontal } else { Axis::Vertical }
    }

    fn forward(self) -> bool {
        matches!(self, Side::Right | Side::Down)
    }
}

/// A tab's terminals: one, or a row or a column of nodes with the share each takes.
enum Node {
    Leaf(EntityId),
    Split { axis: Axis, children: Vec<(Node, f32)> },
}

impl Node {
    fn leaves(&self, out: &mut Vec<EntityId>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Split { children, .. } => children.iter().for_each(|(n, _)| n.leaves(out)),
        }
    }

    /// Puts `new` beside `at`; in a split of the same direction it becomes one more child, with half of its neighbour's room.
    fn split(&mut self, at: EntityId, axis: Axis, new: EntityId) -> bool {
        match self {
            Node::Leaf(id) if *id == at => {
                *self = Node::Split { axis, children: vec![(Node::Leaf(at), 0.5), (Node::Leaf(new), 0.5)] };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { axis: own, children } => {
                if *own == axis && let Some(i) = children.iter().position(|(n, _)| matches!(n, Node::Leaf(id) if *id == at)) {
                    let half = children[i].1 / 2.0;
                    children[i].1 = half;
                    children.insert(i + 1, (Node::Leaf(new), half));
                    return true;
                }
                children.iter_mut().any(|(n, _)| n.split(at, axis, new))
            }
        }
    }

    /// Takes a terminal out; its room goes to the ones beside it. True when nothing is left.
    fn remove(&mut self, at: EntityId) -> bool {
        match self {
            Node::Leaf(id) => *id == at,
            Node::Split { children, .. } => {
                children.retain_mut(|(n, _)| !n.remove(at));
                let total: f32 = children.iter().map(|(_, r)| r).sum();
                if total > 0.0 {
                    children.iter_mut().for_each(|(_, r)| *r /= total);
                }
                match children.len() {
                    0 => true,
                    1 => {
                        *self = children.remove(0).0;
                        false
                    }
                    _ => false,
                }
            }
        }
    }

    /// Moves the divider nearest to `at` towards `side` by `step` of the split's room.
    fn push(&mut self, at: EntityId, side: Side, step: f32) -> bool {
        let Node::Split { axis, children } = self else { return false };
        let Some(i) = children.iter().position(|(n, _)| {
            let mut ids = Vec::new();
            n.leaves(&mut ids);
            ids.contains(&at)
        }) else {
            return false;
        };
        if children[i].0.push(at, side, step) {
            return true;
        }
        if *axis != side.axis() {
            return false;
        }
        let first = if i + 1 < children.len() { i } else { i.saturating_sub(1) };
        move_divider(children, first, if side.forward() { step } else { -step });
        true
    }
}

const SMALLEST: f32 = 0.08;

fn move_divider(children: &mut [(Node, f32)], first: usize, by: f32) {
    let both = children[first].1 + children[first + 1].1;
    let to = (children[first].1 + by).clamp(SMALLEST.min(both / 2.0), (both - SMALLEST).max(both / 2.0));
    children[first].1 = to;
    children[first + 1].1 = both - to;
}

pub struct Tab {
    root: Node,
    pub active: EntityId,
    /// The active terminal alone, over the others.
    maximized: bool,
    /// A screen that isn't a terminal: then `root` is only its place.
    page: Option<pages::Handle>,
}

impl Tab {
    fn terminal(id: EntityId) -> Tab {
        Tab { root: Node::Leaf(id), active: id, maximized: false, page: None }
    }

    pub fn panes(&self) -> Vec<EntityId> {
        let mut out = Vec::new();
        self.root.leaves(&mut out);
        out
    }
}

pub enum WorkspaceEvent {
    /// Terminals came, went or moved.
    Changed,
    /// Another terminal is in front.
    Front,
    OpenFile(PathBuf),
}

pub struct Workspace {
    pub panes: Vec<Pane>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Closed with ⌘W and still running, the latest last.
    pub parked: Vec<Pane>,
    focus: FocusHandle,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    /// Where each terminal was drawn last: the way to the one above, below or beside.
    drawn: Vec<(EntityId, Bounds<Pixels>)>,
    strip: ScrollHandle,
}

impl EventEmitter<WorkspaceEvent> for Workspace {}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The divider being dragged: its split, by the terminal before it, and where the drag was last.
struct DividerDrag {
    before: EntityId,
    after: EntityId,
    axis: Axis,
}

impl Render for DividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

struct TabDrag(usize, SharedString);

impl Render for TabDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(em(0.9))
            .py(em(0.4))
            .rounded(em(0.35))
            .border_1()
            .border_color(line())
            .bg(c("panel"))
            .text_color(c("hi"))
            .font_family(mono())
            .child(self.1.clone())
    }
}

impl Workspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Workspace {
            panes: Vec::new(),
            tabs: Vec::new(),
            active: 0,
            parked: Vec::new(),
            focus: cx.focus_handle(),
            menu: None,
            drawn: Vec::new(),
            strip: ScrollHandle::new(),
        }
    }

    pub fn pane(&self, id: EntityId) -> Option<&Pane> {
        self.panes.iter().find(|p| p.view.entity_id() == id)
    }

    fn pane_mut(&mut self, id: EntityId) -> Option<&mut Pane> {
        self.panes.iter_mut().chain(&mut self.parked).find(|p| p.view.entity_id() == id)
    }

    /// The terminal in front.
    pub fn front(&self) -> Option<&Pane> {
        self.pane(self.tabs.get(self.active)?.active)
    }

    /// The folder a new terminal starts in: the front one's own, else the home folder.
    pub fn front_dir(&self, cx: &App) -> PathBuf {
        self.front().map_or_else(|| paths::home().to_path_buf(), |p| p.view.read(cx).session().current_dir())
    }

    fn start(&mut self, launch: Launch, history: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        let name = format!("{SESSION_PREFIX}{}", uuid::Uuid::new_v4());
        // The size of the terminal in front, so the shell (and the AI in it) starts at about its size instead of drawing twice.
        let (cols, rows) = self.front().map_or((100, 30), |p| p.view.read(cx).session().size());
        match Session::start(&name, launch, cols, rows) {
            Ok(session) => Some(self.adopt(session, history, window, cx)),
            Err(e) => {
                tracing::error!("cannot start a terminal: {e:#}");
                None
            }
        }
    }

    fn adopt(&mut self, session: Arc<Session>, history: &str, window: &mut Window, cx: &mut Context<Self>) -> EntityId {
        let view = cx.new(|cx| TerminalView::new(session, history, cx));
        let events = cx.subscribe_in(&view, window, Self::on_terminal);
        let id = view.entity_id();
        self.panes.push(Pane { view, info: PaneInfo::default(), named: None, _events: events });
        id
    }

    fn on_terminal(&mut self, view: &Entity<TerminalView>, event: &TerminalEvent, window: &mut Window, cx: &mut Context<Self>) {
        let id = view.entity_id();
        match event {
            TerminalEvent::TitleChanged => cx.notify(),
            // `exit` or Ctrl-D: the terminal goes, as in every terminal app.
            TerminalEvent::Ended => self.close(id, window, cx),
            TerminalEvent::ContextMenu(at) => self.terminal_menu(view.clone(), *at, window, cx),
            TerminalEvent::OpenFile(path) => cx.emit(WorkspaceEvent::OpenFile(path.clone())),
            TerminalEvent::Bell | TerminalEvent::Typed | TerminalEvent::SelectionChanged => {}
        }
    }

    /// Opens a terminal in a tab of its own, after the last one or after the one in front.
    pub fn open(&mut self, launch: Launch, next: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        self.open_with_history(launch, "", next, window, cx)
    }

    pub fn open_with_history(&mut self, launch: Launch, history: &str, next: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        let id = self.start(launch, history, window, cx)?;
        let at = if next && !self.tabs.is_empty() { self.active + 1 } else { self.tabs.len() };
        self.tabs.insert(at, Tab::terminal(id));
        self.select(at, window, cx);
        cx.emit(WorkspaceEvent::Changed);
        Some(id)
    }

    fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<Self>) {
        let Some(front) = self.front().map(|p| p.view.entity_id()) else { return };
        let launch = Launch { cwd: self.front_dir(cx), ..Default::default() };
        let Some(new) = self.start(launch, "", window, cx) else { return };
        let tab = &mut self.tabs[self.active];
        tab.root.split(front, axis, new);
        tab.maximized = false;
        self.focus_pane(new, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    /// Takes a terminal off the screen and ends what runs in it.
    pub fn close(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let pane = match self.parked.iter().position(|p| p.view.entity_id() == id) {
            Some(at) => {
                cx.emit(WorkspaceEvent::Changed);
                Some(self.parked.remove(at))
            }
            None => self.take_off(id, window, cx),
        };
        if let Some(pane) = pane {
            pane.view.read(cx).session().end();
        }
    }

    /// ⌘W: a terminal goes off the screen and what runs in it goes on, until it is opened again or ended.
    pub fn park(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.take_off(id, window, cx) {
            pane.view.clone().update(cx, |v, _| v.blur());
            self.parked.push(pane);
        }
    }

    /// A terminal closed with ⌘W comes back, in a tab of its own.
    pub fn unpark(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.parked.iter().position(|p| p.view.entity_id() == id) else { return };
        let pane = self.parked.remove(at);
        self.panes.push(pane);
        self.tabs.push(Tab::terminal(id));
        self.select(self.tabs.len() - 1, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    fn take_off(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> Option<Pane> {
        let at = self.panes.iter().position(|p| p.view.entity_id() == id)?;
        let pane = self.panes.remove(at);
        if let Some(i) = self.tabs.iter().position(|t| t.panes().contains(&id)) {
            let tab = &mut self.tabs[i];
            if tab.root.remove(id) {
                self.tabs.remove(i);
                if self.active > i || self.active >= self.tabs.len() {
                    self.active = self.active.saturating_sub(1);
                }
            } else if tab.active == id {
                tab.active = tab.panes()[0];
                tab.maximized = false;
            }
        }
        self.focus_front(window, cx);
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
        Some(pane)
    }

    /// The key of the page in front, if a page is.
    pub fn front_page(&self) -> Option<SharedString> {
        self.tabs.get(self.active)?.page.as_ref().map(|p| p.key.clone())
    }

    /// Brings an open page's tab to the front. False: there is none with this key.
    pub fn show_page(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let at = self.tabs.iter().position(|t| t.page.as_ref().is_some_and(|p| p.key == key));
        if let Some(i) = at {
            self.select(i, window, cx);
        }
        at.is_some()
    }

    pub fn open_page(&mut self, page: pages::Handle, window: &mut Window, cx: &mut Context<Self>) {
        let id = page.view.entity_id();
        let at = if page.key == HOME { 0 } else { self.tabs.len() };
        if at < self.tabs.len() && self.active >= at {
            self.active += 1;
        }
        self.tabs.insert(at, Tab { page: Some(page), ..Tab::terminal(id) });
        self.select(at, window, cx);
    }

    /// Takes a page's tab away, without a question.
    pub fn drop_page(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.iter().position(|t| t.page.as_ref().is_some_and(|p| p.key == key)) else { return };
        self.tabs.remove(i);
        if self.active > i || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.focus_front(window, cx);
        cx.emit(WorkspaceEvent::Front);
        cx.notify();
    }

    /// Something runs in one of these tabs besides the shells.
    fn runs(&self, tabs: &[usize], cx: &App) -> bool {
        let panes = tabs.iter().filter_map(|i| self.tabs.get(*i)).flat_map(Tab::panes);
        panes.filter_map(|id| self.pane(id)?.view.read(cx).session().pid()).any(|shell| !proc::children(shell).is_empty())
    }

    /// Closes tabs from a menu: asks first when something runs in them.
    fn ask_close_tabs(&mut self, tabs: Vec<usize>, title: &str, text: &str, yes: &str, window: &mut Window, cx: &mut Context<Self>) {
        let fronts: Vec<EntityId> = tabs.iter().filter_map(|i| Some(self.tabs.get(*i)?.active)).collect();
        let close = move |w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            for front in &fronts {
                if let Some(i) = w.tabs.iter().position(|t| t.active == *front) {
                    w.close_tab(i, window, cx);
                }
            }
        };
        if !self.runs(&tabs, cx) {
            return close(self, window, cx);
        }
        let this = cx.weak_entity();
        ui::ask::confirm(t(title), t(text), t(yes), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| close(w, window, cx));
        });
    }

    pub fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.tabs.get(i).and_then(|t| t.page.clone()) {
            if page.key == HOME {
                return;
            }
            // The page may ask first, and looks at the tabs while it does.
            return window.defer(cx, move |window, cx| {
                if page.may_close(window, cx) {
                    pages::close(&page.key, window, cx);
                }
            });
        }
        for id in self.tabs.get(i).map(Tab::panes).unwrap_or_default() {
            self.close(id, window, cx);
        }
    }

    pub fn select(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        if self.active != i {
            for id in self.tabs.get(self.active).map(Tab::panes).unwrap_or_default() {
                if let Some(p) = self.pane(id) {
                    p.view.clone().update(cx, |v, _| v.blur());
                }
            }
        }
        self.active = i;
        self.strip.scroll_to_item(i);
        self.focus_front(window, cx);
        cx.emit(WorkspaceEvent::Front);
        cx.notify();
    }

    fn focus_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.tabs.get(self.active).and_then(|t| t.page.as_ref()).map(|p| p.focus(cx));
        match page.or_else(|| self.front().map(|p| p.view.focus_handle(cx))) {
            Some(handle) => window.focus(&handle, cx),
            None => window.focus(&self.focus.clone(), cx),
        }
    }

    /// Brings a terminal to the front, whichever tab it is in.
    pub fn focus_pane(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return };
        self.tabs[i].active = id;
        self.select(i, window, cx);
    }

    /// The terminal whose session has this name.
    pub fn by_session(&self, name: &str, cx: &App) -> Option<EntityId> {
        self.panes.iter().chain(&self.parked).find(|p| p.view.read(cx).name == name).map(|p| p.view.entity_id())
    }

    /// Brings the terminal of this session to the front, from wherever it is. False: it is none of ours.
    pub fn show(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.by_session(name, cx) else { return false };
        if self.pane(id).is_some() { self.focus_pane(id, window, cx) } else { self.unpark(id, window, cx) }
        true
    }

    pub fn set_info(&mut self, id: EntityId, info: PaneInfo, cx: &mut Context<Self>) {
        if let Some(p) = self.pane_mut(id)
            && p.info != info
        {
            p.info = info;
            cx.notify();
        }
    }

    fn step_tab(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            let n = self.tabs.len() as isize;
            self.select((self.active as isize + by).rem_euclid(n) as usize, window, cx);
        }
    }

    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let home = |i: usize| self.tabs.get(i).is_some_and(|t| t.page.as_ref().is_some_and(|p| p.key == HOME));
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() || home(from) || home(to) {
            return;
        }
        let front = self.tabs[self.active].active;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.tabs.iter().position(|t| t.active == front).unwrap_or(0);
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
    }

    fn step_pane(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let panes = tab.panes();
        let now = panes.iter().position(|p| *p == tab.active).unwrap_or(0) as isize;
        self.focus_pane(panes[(now + by).rem_euclid(panes.len() as isize) as usize], window, cx);
    }

    /// The terminal beside the front one on that side: the nearest whose edge it shares.
    fn go(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let Some(front) = self.tabs.get(self.active).map(|t| t.active) else { return };
        let Some(here) = self.drawn.iter().find(|(id, _)| *id == front).map(|(_, b)| *b) else { return };
        let gap = |b: &Bounds<Pixels>| match side {
            Side::Left => here.left() - b.right(),
            Side::Right => b.left() - here.right(),
            Side::Up => here.top() - b.bottom(),
            Side::Down => b.top() - here.bottom(),
        };
        let shares = |b: &Bounds<Pixels>| match side.axis() {
            Axis::Horizontal => here.bottom().min(b.bottom()) - here.top().max(b.top()),
            Axis::Vertical => here.right().min(b.right()) - here.left().max(b.left()),
        };
        let next = self
            .drawn
            .iter()
            .filter(|(id, b)| *id != front && gap(b) > px(-2.0) && shares(b) > px(0.0))
            .min_by(|(_, a), (_, b)| f32::from(gap(a)).total_cmp(&f32::from(gap(b))).then(f32::from(shares(b)).total_cmp(&f32::from(shares(a)))));
        if let Some(id) = next.map(|(id, _)| *id) {
            self.focus_pane(id, window, cx);
        }
    }

    fn push_divider(&mut self, side: Side, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.root.push(tab.active, side, 0.03)
        {
            cx.notify();
        }
    }

    fn show_menu(&mut self, items: Vec<menu::Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = menu::Menu::open(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            this.focus_front(window, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    fn terminal_menu(&mut self, view: Entity<TerminalView>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (id, this) = (view.entity_id(), cx.weak_entity());
        let on = |key: &str, act: fn(&mut TerminalView, &mut Window, &mut Context<TerminalView>)| {
            let view = view.clone();
            menu::Item::new(t(key), move |window, cx| view.update(cx, |v, cx| act(v, window, cx)))
        };
        let with = |key: &str, act: fn(&mut Workspace, EntityId, &mut Window, &mut Context<Workspace>)| {
            let this = this.clone();
            menu::Item::new(t(key), move |window, cx| {
                let _ = this.update(cx, |w, cx| act(w, id, window, cx));
            })
        };
        let mut items = Vec::new();
        if view.read(cx).selection().is_some() {
            items.push(on("chat.menu.copy", |v, _, cx| {
                v.copy(cx);
            }));
        }
        items.push(on("chat.menu.paste", |v, _, cx| v.paste(cx)));
        items.push(menu::Item::Separator);
        items.push(on("chat.menu.find", |v, window, cx| v.open_search(window, cx)));
        items.push(on("chat.menu.clearBuffer", |v, _, cx| v.clear_buffer(cx)));
        items.push(menu::Item::Separator);
        items.push(with("chat.menu.splitV", |w, id, window, cx| {
            w.focus_pane(id, window, cx);
            w.split(Axis::Horizontal, window, cx);
        }));
        items.push(with("chat.menu.splitH", |w, id, window, cx| {
            w.focus_pane(id, window, cx);
            w.split(Axis::Vertical, window, cx);
        }));
        items.push(menu::Item::Separator);
        items.push(with("chat.pane.close", |w, id, window, cx| w.park(id, window, cx)));
        self.show_menu(items, at, window, cx);
    }

    fn tab_menu(&mut self, i: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let with = |key: &str, act: fn(&mut Workspace, usize, &mut Window, &mut Context<Workspace>)| {
            let this = this.clone();
            menu::Item::new(t(key), move |window, cx| {
                let _ = this.update(cx, |w, cx| act(w, i, window, cx));
            })
        };
        let mut items = vec![with("chat.tab.newRight", |w, i, window, cx| {
            w.select(i, window, cx);
            let cwd = w.front_dir(cx);
            w.open(Launch { cwd, ..Default::default() }, true, window, cx);
        })];
        items.push(menu::Item::Separator);
        items.push(with("chat.tab.close", |w, i, window, cx| {
            w.ask_close_tabs(vec![i], "chat.closeTab.title", "chat.runsStops", "chat.tab.close", window, cx);
        }));
        if self.tabs.len() > 1 {
            items.push(with("chat.tab.closeOthers", |w, i, window, cx| {
                let others = (0..w.tabs.len()).filter(|o| *o != i && w.tabs[*o].page.as_ref().is_none_or(|p| p.key != HOME)).collect();
                w.ask_close_tabs(others, "chat.closeOthers.title", "chat.runsStopsMany", "chat.closeTabs.ok", window, cx);
            }));
        }
        self.show_menu(items, at, window, cx);
    }

    /// A terminal's name on its tab: the one typed by hand, the chat's, else its folder.
    fn title(&self, pane: &Pane, cx: &App) -> String {
        let view = pane.view.read(cx);
        if let Some(named) = &pane.named {
            return named.clone();
        }
        if !pane.info.title.is_empty() {
            return pane.info.title.clone();
        }
        let cwd = view.session().cwd();
        if cwd == paths::home() { "~".into() } else { cwd.file_name().map_or_else(|| cwd.display().to_string(), |n| n.to_string_lossy().into_owned()) }
    }

    fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = self.tabs.iter().enumerate().filter_map(|(i, tab)| {
            let front = i == self.active;
            let title = match &tab.page {
                Some(page) => page.title(cx),
                None => self.title(self.pane(tab.active)?, cx).into(),
            };
            let home = tab.page.as_ref().is_some_and(|p| p.key == HOME);
            // The most urgent of its terminals: one that needs you shows whichever is in front.
            let statuses: Vec<&str> = tab.panes().iter().filter_map(|id| Some(self.pane(*id)?.info.status.as_str())).collect();
            let status = ["waiting", "busy", "idle"].into_iter().find(|s| statuses.contains(s)).unwrap_or("");
            let mark = match status {
                _ if tab.page.is_some() => icon(tab.page.as_ref().map_or("", |p| p.icon), 1.0, if front { c("accent-soft") } else { c("txt3") }),
                "waiting" => icon(icons::HEX, 0.85, c("warn")),
                "busy" => icon(icons::HEX, 0.85, c("accent")),
                "idle" => icon(icons::HEX, 0.85, c("cyan")),
                _ => icon(icons::TERMINAL, 0.95, if front { c("accent-soft") } else { c("txt3") }),
            };
            let count = tab.panes().len();
            let label = title.clone();
            Some(
                div()
                    .id(("tab", i))
                    .group("tab")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(em(0.55))
                    .h_full()
                    .when(!home, |d| d.min_w(em(9.0)))
                    .max_w(em(20.0))
                    .pl(em(0.9))
                    .pr(em(0.4))
                    .border_r_1()
                    .border_color(ui::hair())
                    .cursor_pointer()
                    .text_color(if front { c("hi") } else { c("txt3") })
                    .when(front, |d| d.bg(c("code-bg")).border_t_2().border_color(c("accent")))
                    .when(!front, |d| d.hover(|s| s.bg(ca("accent", 0.07)).text_color(c("txt"))))
                    .tooltip(ui::tip(title.clone()))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                        if ev.is_middle_click() { this.close_tab(i, window, cx) } else { this.select(i, window, cx) }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.tab_menu(i, ev.position, window, cx)))
                    .on_drag(TabDrag(i, label), |drag, _, _, cx| cx.new(|_| TabDrag(drag.0, drag.1.clone())))
                    .drag_over::<TabDrag>(|s, _, _, _| s.bg(ca("accent", 0.2)))
                    .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| this.move_tab(drag.0, i, cx)))
                    .child(mark)
                    .child(one_line(title).flex_1())
                    .when(tab.page.as_ref().is_some_and(|p| p.dirty(cx)), |d| d.child(div().flex_none().size(em(0.5)).rounded_full().bg(c("amber"))))
                    .when(count > 1, |d| d.child(div().flex_none().text_color(c("dim")).text_size(em(0.85)).child(count.to_string())))
                    .when(!home, |d| d.child(
                        ui::icon_button(("tab-close", i), icons::CLOSE, tp("tabs.endTabN", &[("n", &(i + 1).to_string())]))
                            .size(em(1.5))
                            .invisible()
                            .group_hover("tab", |s| s.visible())
                            .when(front, |d| d.visible())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(i, window, cx);
                            })),
                    )),
            )
        });
        div()
            .flex()
            .flex_none()
            .h(em(2.9))
            .border_b_1()
            .border_color(ui::hair())
            .bg(c("surface"))
            .child(div().id("tabs").flex().min_w_0().overflow_x_scroll().track_scroll(&self.strip).children(tabs))
            .child(
                div().flex().items_center().px(em(0.4)).child(
                    ui::icon_button("new-tab", icons::PLUS, t("menu.newTab"))
                        .on_click(cx.listener(|this, _, window, cx| this.new_tab(false, window, cx))),
                ),
            )
    }

    pub fn new_tab(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let cwd = self.front_dir(cx);
        self.open(Launch { cwd, ..Default::default() }, next, window, cx);
    }

    fn node(&self, node: &Node, many: bool, front: EntityId, cx: &mut Context<Self>) -> AnyElement {
        match node {
            Node::Leaf(id) => {
                if let Some(page) = self.tabs.iter().filter_map(|t| t.page.as_ref()).find(|p| p.view.entity_id() == *id) {
                    return page.view.clone().into_any_element();
                }
                let Some(pane) = self.pane(*id) else { return div().into_any_element() };
                let (id, this) = (*id, cx.weak_entity());
                div()
                    .size_full()
                    .relative()
                    .overflow_hidden()
                    .child(pane.view.clone())
                    // Which one has the keyboard, only when there are several.
                    .when(many, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .border_1()
                                .border_color(if id == front { ca("accent", 0.55) } else { transparent_black() })
                                .when(id != front, |d| d.bg(ca("bg", 0.25))),
                        )
                    })
                    .child(
                        canvas(
                            move |bounds, _, cx| {
                                let _ = this.update(cx, |w, _| match w.drawn.iter_mut().find(|(d, _)| *d == id) {
                                    Some(d) => d.1 = bounds,
                                    None => w.drawn.push((id, bounds)),
                                });
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .into_any_element()
            }
            Node::Split { axis, children } => {
                let axis = *axis;
                let mut row = div().size_full().flex();
                if axis == Axis::Vertical {
                    row = row.flex_col();
                }
                for (i, (child, share)) in children.iter().enumerate() {
                    if i > 0 {
                        row = row.child(self.divider(&children[i - 1].0, child, axis, cx));
                    }
                    let mut cell = div().min_w_0().min_h_0().flex_basis(relative(0.0)).child(self.node(child, many, front, cx));
                    cell.style().flex_grow = Some(*share);
                    cell.style().flex_shrink = Some(1.0);
                    row = row.child(cell);
                }
                row.into_any_element()
            }
        }
    }

    fn divider(&self, before: &Node, after: &Node, axis: Axis, cx: &mut Context<Self>) -> impl IntoElement {
        let edge = |n: &Node| {
            let mut ids = Vec::new();
            n.leaves(&mut ids);
            ids[0]
        };
        let (before, after) = (edge(before), edge(after));
        let line = div().bg(ca("accent", 0.28)).when(axis == Axis::Horizontal, |d| d.w(px(1.0)).h_full()).when(axis == Axis::Vertical, |d| d.h(px(1.0)).w_full());
        div()
            .id(SharedString::from(format!("divider-{before}-{after}")))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(axis == Axis::Horizontal, |d| d.w(px(5.0)).h_full().cursor_col_resize())
            .when(axis == Axis::Vertical, |d| d.h(px(5.0)).w_full().cursor_row_resize())
            .hover(|s| s.bg(ca("accent", 0.35)))
            .on_drag(DividerDrag { before, after, axis }, |d, _, _, cx| cx.new(|_| DividerDrag { before: d.before, after: d.after, axis: d.axis }))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                // Double click: the two share their room evenly.
                if ev.click_count() == 2 {
                    this.with_divider(before, after, |children, i| {
                        let half = (children[i].1 + children[i + 1].1) / 2.0;
                        (children[i].1, children[i + 1].1) = (half, half);
                    });
                    cx.notify();
                }
            }))
            .child(line)
    }

    /// The split of the front tab where `after` starts right behind the part `before` starts.
    fn with_divider(&mut self, before: EntityId, after: EntityId, f: impl FnOnce(&mut Vec<(Node, f32)>, usize)) {
        fn find(node: &mut Node, before: EntityId, after: EntityId) -> Option<(&mut Vec<(Node, f32)>, usize)> {
            let Node::Split { children, .. } = node else { return None };
            let first = |n: &Node| {
                let mut ids = Vec::new();
                n.leaves(&mut ids);
                ids[0]
            };
            match children.windows(2).position(|w| first(&w[0].0) == before && first(&w[1].0) == after) {
                Some(i) => Some((children, i)),
                None => children.iter_mut().find_map(|(n, _)| find(n, before, after)),
            }
        }
        if let Some(tab) = self.tabs.get_mut(self.active)
            && let Some((children, i)) = find(&mut tab.root, before, after)
        {
            f(children, i);
        }
    }

    /// Where a dragged divider goes: the pointer's place between the far edges of the two parts beside it.
    fn drag_divider(&mut self, ev: &DragMoveEvent<DividerDrag>, cx: &mut Context<Self>) {
        let drag = ev.drag(cx);
        let (before, after, axis) = (drag.before, drag.after, drag.axis);
        let drawn = self.drawn.clone();
        self.with_divider(before, after, |children, i| {
            let span = |n: &Node| {
                let mut ids = Vec::new();
                n.leaves(&mut ids);
                let mut all = drawn.iter().filter(|(id, _)| ids.contains(id)).map(|(_, b)| *b);
                let first = all.next()?;
                Some(all.fold(first, |a, b| a.union(&b)))
            };
            let (Some(a), Some(b)) = (span(&children[i].0), span(&children[i + 1].0)) else { return };
            let (from, to, at) = match axis {
                Axis::Horizontal => (a.left(), b.right(), ev.event.position.x),
                Axis::Vertical => (a.top(), b.bottom(), ev.event.position.y),
            };
            if to <= from {
                return;
            }
            let both = children[i].1 + children[i + 1].1;
            let want = both * ((at - from) / (to - from)).clamp(0.0, 1.0);
            let by = want - children[i].1;
            move_divider(children, i, by);
        });
        cx.notify();
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.tabs.get(self.active).map(Tab::panes).unwrap_or_default();
        self.drawn.retain(|(id, _)| shown.contains(id));
        let body = match self.tabs.get(self.active) {
            Some(tab) if tab.maximized => self.node(&Node::Leaf(tab.active), false, tab.active, cx),
            Some(tab) => self.node(&tab.root, shown.len() > 1, tab.active, cx),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("empty-new")
                        .flex()
                        .items_center()
                        .gap(em(0.6))
                        .px(em(1.2))
                        .py(em(0.7))
                        .rounded(em(0.4))
                        .border_1()
                        .border_color(ca("accent", 0.45))
                        .bg(ca("accent", 0.1))
                        .text_color(c("accent-soft"))
                        .cursor_pointer()
                        .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                        .child(icon(icons::PLUS, 1.0, c("accent-soft")))
                        .child(t("menu.newTab"))
                        .on_click(cx.listener(|this, _, window, cx| this.new_tab(false, window, cx))),
                )
                .into_any_element(),
        };
        div()
            .track_focus(&self.focus)
            .key_context("Workspace")
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.new_tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &NewTabNext, window, cx| this.new_tab(true, window, cx)))
            .on_action(cx.listener(|this, _: &ClosePane, window, cx| {
                match this.front().map(|p| p.view.entity_id()) {
                    Some(id) => this.park(id, window, cx),
                    None => this.close_tab(this.active, window, cx),
                }
            }))
            .on_action(cx.listener(|this, _: &UndoClose, window, cx| {
                if let Some(id) = this.parked.last().map(|p| p.view.entity_id()) {
                    this.unpark(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step_tab(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| this.step_tab(-1, window, cx)))
            .on_action(cx.listener(|this, _: &MoveTabLeft, _, cx| this.move_tab(this.active, this.active.saturating_sub(1), cx)))
            .on_action(cx.listener(|this, _: &MoveTabRight, _, cx| this.move_tab(this.active, this.active + 1, cx)))
            .on_action(cx.listener(|this, a: &SelectTab, window, cx| {
                // The home tab has no number.
                let home = usize::from(this.tabs.first().is_some_and(|t| t.page.as_ref().is_some_and(|p| p.key == HOME)));
                let i = if a.0 >= 9 { this.tabs.len().saturating_sub(1) } else { a.0 - 1 + home };
                this.select(i, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SplitVertically, window, cx| this.split(Axis::Horizontal, window, cx)))
            .on_action(cx.listener(|this, _: &SplitHorizontally, window, cx| this.split(Axis::Vertical, window, cx)))
            .on_action(cx.listener(|this, _: &NextPane, window, cx| this.step_pane(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousPane, window, cx| this.step_pane(-1, window, cx)))
            .on_action(cx.listener(|this, _: &PaneAbove, window, cx| this.go(Side::Up, window, cx)))
            .on_action(cx.listener(|this, _: &PaneBelow, window, cx| this.go(Side::Down, window, cx)))
            .on_action(cx.listener(|this, _: &PaneLeft, window, cx| this.go(Side::Left, window, cx)))
            .on_action(cx.listener(|this, _: &PaneRight, window, cx| this.go(Side::Right, window, cx)))
            .on_action(cx.listener(|this, _: &DividerUp, _, cx| this.push_divider(Side::Up, cx)))
            .on_action(cx.listener(|this, _: &DividerDown, _, cx| this.push_divider(Side::Down, cx)))
            .on_action(cx.listener(|this, _: &DividerLeft, _, cx| this.push_divider(Side::Left, cx)))
            .on_action(cx.listener(|this, _: &DividerRight, _, cx| this.push_divider(Side::Right, cx)))
            .on_action(cx.listener(|this, _: &MaximizePane, _, cx| {
                if let Some(tab) = this.tabs.get_mut(this.active) {
                    tab.maximized = !tab.maximized && tab.panes().len() > 1;
                    cx.notify();
                }
            }))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<DividerDrag>, _, cx| this.drag_divider(ev, cx)))
            .child(self.tab_strip(cx))
            .child(div().flex_1().min_h_0().bg(c(if self.tabs.get(self.active).is_some_and(|t| t.page.is_some()) { "bg" } else { "code-bg" })).child(body))
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}
