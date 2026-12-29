//! The tabs and the terminals split inside them.

use crate::desk::{self, Desk, Spot};
use crate::head::{self, Facts};
use crate::hub::Hub;
use crate::{accounts, outside, pages, worktrees};
use crate::reader::{self, Reader};
use crate::ui::{self, c, ca, em, fmt, icon, icons, line, menu, mono, one_line};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{paths, proc, t, tp};
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::launch::{self, AccountPick};
use orbiterm_model::session::{self, Restored};
use orbiterm_model::shortcuts::Shortcuts;
use orbiterm_model::streamer;
use orbiterm_term::session::Launch;
use orbiterm_term::terminal::{cell_size, grid_size};
use orbiterm_term::{Session, TerminalEvent, TerminalView};
use orbiterm_ui_env::{self as env, EnvEditor};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

actions!(
    workspace,
    [
        NewTab, NewTabNext, ClosePane, NextTab, PreviousTab, MoveTabLeft, MoveTabRight, SplitVertically, SplitHorizontally, NextPane,
        PreviousPane, UndoClose, PaneAbove, PaneBelow, PaneLeft, PaneRight, DividerUp, DividerDown, DividerLeft, DividerRight, MaximizePane, MoveTabToNewWindow, CopyReply,
        SpeedRead
    ]
);

/// ⌘1…⌘8 pick that tab, ⌘9 the last one.
#[derive(Clone, PartialEq, serde::Deserialize, Action)]
#[action(namespace = workspace, no_json)]
pub struct SelectTab(pub usize);

/// How long an AI that was asked for may take to show up before its terminal is only a terminal.
const STARTING: Duration = Duration::from_secs(15);

/// The key of the first tab, the dashboard: it stays where it is and has no ×.
pub const HOME: &str = "home";

thread_local! {
    /// The last Esc that closed a terminal.
    static ESC_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The last Ctrl+W that became an Esc, until its key is let go (Windows).
    #[cfg(windows)]
    static ESC_ASKED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// That Esc is on its way to the terminal: it isn't one to close it.
    static ESC_SENT: Cell<bool> = const { Cell::new(false) };
    /// Antigravity's rewind: the Esc before this one.
    static REWIND: std::cell::RefCell<orbiterm_engine::agy_rewind::AgyRewind> = std::cell::RefCell::default();
}

/// What ending a copy says while the Claude it was copied from still runs in its iTerm2 tab: that one ends too.
pub fn copied_text(ids: &[EntityId], cx: &mut App) -> Option<String> {
    let pid = ids.iter().find_map(|id| outside::original_of(*id, cx))?;
    let busy = Hub::global(cx).read(cx).chats.briefs.values().any(|b| b.pid == Some(pid) && b.status == "busy");
    Some(tp("chat.copiedStops", &[("busy", &if busy { t("chat.copiedStops.busy") } else { String::new() })]))
}

/// Whether an AI (Claude, Codex, Antigravity...) is the program in front of the shell with this pid.
fn ai_in_front(shell: i32) -> bool {
    proc::foreground_group(shell).filter(|g| *g != shell).is_some_and(|g| orbiterm_engine::support::is_claude(g) || orbiterm_engine::support::other_ai(g).is_some())
}

/// A real Esc to the terminal that has the keys. A held ⌘W doesn't go on sending it: twice opens the AI's rewind.
fn send_esc(window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "macos")]
    let held = crate::native::repeats();
    // The first repeat comes up to a second after the press.
    #[cfg(windows)]
    let held = ESC_ASKED.replace(Some(Instant::now())).is_some_and(|at| at.elapsed() < Duration::from_millis(1100));
    if held {
        return;
    }
    window.defer(cx, |window, cx| {
        ESC_SENT.set(true);
        window.dispatch_keystroke(Keystroke { key: "escape".into(), ..Default::default() }, cx);
        ESC_SENT.set(false);
    });
}

pub struct Pane {
    pub view: Entity<TerminalView>,
    /// The AI in it, from the engine's news.
    pub brief: Option<SessionBrief>,
    /// A name typed by hand; it stays over the chat's own.
    pub named: Option<String>,
    opened: Instant,
    /// The env files of its folder, over it.
    env: Option<(Entity<EnvEditor>, Subscription)>,
    /// The worktree that is deleted under it: it stays here, ended.
    deleted: Option<String>,
    _events: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

/// Where a window dragged over this one would go: its tabs beside these, or its tab in front beside this terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    Tabs,
    Beside(EntityId, Side),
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
#[derive(Clone)]
pub enum Node {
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

    /// Puts `new` at a side of `at`; in a split of the same direction it becomes one more child, with half of its neighbour's
    /// room. Given back when `at` isn't here.
    fn join(&mut self, at: EntityId, side: Side, new: Node) -> Result<(), Node> {
        let axis = side.axis();
        match self {
            Node::Leaf(id) if *id == at => {
                let mut children = vec![(Node::Leaf(at), 0.5), (new, 0.5)];
                if !side.forward() {
                    children.reverse();
                }
                *self = Node::Split { axis, children };
                Ok(())
            }
            Node::Leaf(_) => Err(new),
            Node::Split { axis: own, children } => {
                if *own == axis && let Some(i) = children.iter().position(|(n, _)| matches!(n, Node::Leaf(id) if *id == at)) {
                    let half = children[i].1 / 2.0;
                    children[i].1 = half;
                    children.insert(if side.forward() { i + 1 } else { i }, (new, half));
                    return Ok(());
                }
                let mut new = new;
                for (n, _) in children {
                    match n.join(at, side, new) {
                        Ok(()) => return Ok(()),
                        Err(back) => new = back,
                    }
                }
                Err(new)
            }
        }
    }

    /// The terminal beside `at` in its own split, and the side of it that `at` is on.
    fn beside(&self, at: EntityId) -> Option<(EntityId, Side)> {
        let Node::Split { axis, children } = self else { return None };
        let Some(i) = children.iter().position(|(n, _)| matches!(n, Node::Leaf(id) if *id == at)) else {
            return children.iter().find_map(|(n, _)| n.beside(at));
        };
        let mut near = Vec::new();
        children[if i > 0 { i - 1 } else { 1 }].0.leaves(&mut near);
        let side = match (axis, i > 0) {
            (Axis::Horizontal, true) => Side::Right,
            (Axis::Horizontal, false) => Side::Left,
            (Axis::Vertical, true) => Side::Down,
            (Axis::Vertical, false) => Side::Up,
        };
        Some((*near.first()?, side))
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
    pub(crate) page: Option<pages::Handle>,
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

/// What ⇧⌘T brings back, with the place it had.
pub enum Shut {
    /// A terminal: its tab's tree and the tab's number.
    Pane { id: EntityId, root: Node, tab: usize },
    /// A window: its tabs, each with the terminal that was in front.
    Window { tabs: Vec<(Node, EntityId)>, bounds: Bounds<Pixels> },
}

pub enum WorkspaceEvent {
    /// Terminals came, went or moved.
    Changed,
    /// Another terminal is in front.
    Front,
    OpenFile(PathBuf, Option<u32>),
}

pub struct Workspace {
    pub panes: Vec<Pane>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Closed with ⌘W and still running, the latest last.
    pub parked: Vec<Pane>,
    /// Where they and the closed windows were, the latest last.
    shut: Vec<Shut>,
    focus: FocusHandle,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    /// Where each terminal was drawn last: the way to the one above, below or beside.
    drawn: Vec<(EntityId, Bounds<Pixels>)>,
    strip: ScrollHandle,
    /// How wide the row of tabs is, in em.
    strip_width: f32,
    hub: Entity<Hub>,
    /// The speed reader, over the terminal it reads the reply of.
    reader: Option<(EntityId, Entity<Reader>, Subscription)>,
    /// A name being typed: the terminal it is kept with, whether on its tab (else on its bar), the field.
    rename: Option<(EntityId, bool, Entity<InputState>, Subscription)>,
    /// The note in a terminal's corner: how much is selected, or was just copied.
    badge: Option<(EntityId, SharedString)>,
    badge_gone: Option<Task<()>>,
    /// Draws the clocks of the terminals in front again.
    tick: Option<Task<()>>,
    /// Where a dragged tab or terminal would go: beside this terminal, at this side of it.
    zone: Option<(EntityId, Side)>,
    /// The same for a whole window dragged over this one.
    landing: Option<Landing>,
    /// Where the row of tabs is, from the last frame.
    strip_at: Rc<Cell<Bounds<Pixels>>>,
    /// What is being dragged and where on the screen it is: a terminal, or its whole tab.
    carried: Option<(EntityId, bool, Point<Pixels>)>,
    /// How large what a tab shows is, from the last frame.
    room: Rc<Cell<Option<Size<Pixels>>>>,
}

/// A tab, or one terminal of it, on its way to another window.
pub struct Cargo {
    root: Node,
    active: EntityId,
    panes: Vec<Pane>,
}

/// The side of `b` nearest to `at`.
fn side_near(at: Point<Pixels>, b: &Bounds<Pixels>) -> Side {
    let (x, y) = ((at.x - b.left()) / b.size.width, (at.y - b.top()) / b.size.height);
    let sides = [(x, Side::Left), (1.0 - x, Side::Right), (y, Side::Up), (1.0 - y, Side::Down)];
    sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Side::Right, |s| s.1)
}

/// A shell in a folder, with the Claude account new terminals there start with.
pub fn shell_in(cwd: PathBuf) -> Launch {
    let account = launch::account_for(&AccountPick::Rule, &[], &cwd.to_string_lossy());
    let account_dir = account.and_then(|id| ClaudeAccounts::account(Some(&id))).and_then(|a| a.env_dir().map(PathBuf::from));
    Launch { cwd, command: None, account_dir }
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

/// A tab on its way, by the terminal in front of it.
struct TabDrag(EntityId, SharedString);

/// A terminal of a split on its way.
pub struct PaneDrag(pub EntityId, pub SharedString);

fn dragged(name: &SharedString) -> Div {
    div().px(em(0.9)).py(em(0.4)).rounded(em(0.35)).border_1().border_color(line()).bg(c("panel")).text_color(c("hi")).font_family(mono()).child(name.clone())
}

impl Render for TabDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        dragged(&self.1)
    }
}

impl Render for PaneDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        dragged(&self.1)
    }
}

impl Workspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        orbiterm_term::terminal::set_ai_probe(ai_in_front);
        Workspace {
            panes: Vec::new(),
            tabs: Vec::new(),
            active: 0,
            parked: Vec::new(),
            shut: Vec::new(),
            focus: cx.focus_handle(),
            menu: None,
            drawn: Vec::new(),
            strip: ScrollHandle::new(),
            strip_width: 60.0,
            hub: Hub::global(cx),
            reader: None,
            rename: None,
            badge: None,
            badge_gone: None,
            tick: None,
            zone: None,
            landing: None,
            strip_at: Rc::default(),
            carried: None,
            room: Rc::default(),
        }
    }

    /// The size a terminal in a tab of its own starts at, in cells: the one it is drawn at a moment later. A shell that starts at
    /// another draws its prompt twice.
    fn grid(&self, window: &Window) -> (u16, u16) {
        let Some(room) = self.room.get() else { return (100, 30) };
        // The bar over the terminal and the line under it.
        let taken = em(4.4).to_pixels(window.rem_size());
        grid_size(size(room.width, room.height - taken), cell_size(window))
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
        let name = format!("{}{}", session::prefix(), uuid::Uuid::new_v4());
        let (cols, rows) = self.front().map_or_else(|| self.grid(window), |p| p.view.read(cx).session().size());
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
        self.panes.push(Pane { view, brief: None, named: None, opened: Instant::now(), env: None, deleted: None, _events: events });
        id
    }

    fn on_terminal(&mut self, view: &Entity<TerminalView>, event: &TerminalEvent, window: &mut Window, cx: &mut Context<Self>) {
        let id = view.entity_id();
        match event {
            TerminalEvent::TitleChanged => cx.notify(),
            // Env edits over it that aren't saved keep its place until the user is done with them.
            TerminalEvent::Ended if self.env_dirty(id, cx) => {}
            TerminalEvent::Ended if self.pane(id).is_some_and(|p| p.deleted.is_some()) => cx.notify(),
            // `exit` or Ctrl-D: the terminal goes, as in every terminal app.
            TerminalEvent::Ended => {
                outside::copy_gone(id, false, cx);
                self.close(id, window, cx);
            }
            TerminalEvent::ContextMenu(at) => self.terminal_menu(view.clone(), *at, window, cx),
            TerminalEvent::OpenFile { path, line, .. } => cx.emit(WorkspaceEvent::OpenFile(path.clone(), *line)),
            TerminalEvent::OpenLink(target) => crate::openlink::open(target, window, cx),
            TerminalEvent::SelectionChanged => self.show_selection(id, view.read(cx).selected_text(), cx),
            TerminalEvent::Copied(text) => self.copied(id, text, cx),
            TerminalEvent::Bell => crate::window::bell(window),
            TerminalEvent::Typed => {}
        }
    }

    /// Opens a terminal in a tab of its own, after the last one or after the one in front.
    pub fn open(&mut self, launch: Launch, next: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        self.open_with_history(launch, "", next, window, cx)
    }

    pub fn open_with_history(&mut self, launch: Launch, history: &str, next: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        let id = self.start(launch, history, window, cx)?;
        let at = if next && !self.tabs.is_empty() { self.active + 1 } else { self.tabs.len() };
        self.insert_tab(at, Tab::terminal(id));
        self.select(at, window, cx);
        cx.emit(WorkspaceEvent::Changed);
        Some(id)
    }

    /// The tab in front stays the one in front, also when another comes before it.
    fn insert_tab(&mut self, at: usize, tab: Tab) {
        if at <= self.active && !self.tabs.is_empty() {
            self.active += 1;
        }
        self.tabs.insert(at, tab);
    }

    fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<Self>) {
        let launch = shell_in(self.front_dir(cx));
        self.split_with(launch, axis, window, cx);
    }

    /// One more terminal beside the one in front.
    pub fn split_with(&mut self, launch: Launch, axis: Axis, window: &mut Window, cx: &mut Context<Self>) {
        let Some(front) = self.front().map(|p| p.view.entity_id()) else { return };
        let Some(new) = self.start(launch, "", window, cx) else { return };
        let tab = &mut self.tabs[self.active];
        let _ = tab.root.join(front, if axis == Axis::Horizontal { Side::Right } else { Side::Down }, Node::Leaf(new));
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
        outside::copy_gone(id, true, cx);
        if let Some(pane) = pane {
            pane.view.read(cx).session().end();
        }
    }

    /// Ends a terminal of a worktree that is being deleted. Its tab stays, to say what became of the folder.
    pub fn end_deleted(&mut self, id: EntityId, top: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.pane_mut(id) {
            Some(pane) => {
                pane.deleted = Some(top.to_owned());
                pane.view.read(cx).session().end();
            }
            None => self.close(id, window, cx),
        }
    }

    pub fn note_deleted(&self, top: &str, line: &str, cx: &mut Context<Self>) {
        for pane in self.panes.iter().filter(|p| p.deleted.as_deref() == Some(top)) {
            pane.view.update(cx, |v, cx| v.note(line, cx));
        }
        cx.notify();
    }

    /// The same from the chats list or the clean up. False: unsaved env edits over it are asked about first.
    pub fn close_at(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let go = !self.env_holds(&[id], window, cx);
        if go {
            self.close(id, window, cx);
        }
        go
    }

    /// ⌘W: a terminal goes off the screen and what runs in it goes on, until it is opened again or ended.
    pub fn park(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.tabs.iter().position(|t| t.panes().contains(&id)).map(|tab| Shut::Pane { id, root: self.tabs[tab].root.clone(), tab });
        if let Some(pane) = self.take_off(id, window, cx) {
            // It stood there ended, for its note: nothing of it goes on.
            if pane.view.read(cx).session().finished() {
                return outside::copy_gone(id, false, cx);
            }
            self.remember(place);
            pane.view.clone().update(cx, |v, _| v.blur());
            self.parked.push(pane);
        }
    }

    fn remember(&mut self, shut: Option<Shut>) {
        self.shut.extend(shut);
        if self.shut.len() > 30 {
            self.shut.remove(0);
        }
    }

    /// ⇧⌘T: what was closed last comes back where it was. False: nothing is left to bring back.
    pub fn undo_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        while let Some(last) = self.shut.pop() {
            match last {
                Shut::Pane { id, root, tab } if self.parked.iter().any(|p| p.view.entity_id() == id) => {
                    self.unpark_at(id, root, tab, window, cx);
                    return true;
                }
                Shut::Window { tabs, bounds } if tabs.iter().any(|t| self.has_parked(&t.0)) => {
                    let cargos = tabs.into_iter().filter_map(|(root, active)| self.cargo_of(root, active)).collect();
                    desk::open_all(cargos, bounds, cx);
                    cx.emit(WorkspaceEvent::Changed);
                    return true;
                }
                // Ended or opened again meanwhile.
                _ => {}
            }
        }
        // One of the last run's, whose place nobody knows.
        let last = self.parked.last().map(|p| p.view.entity_id());
        if let Some(id) = last {
            self.unpark(id, window, cx);
        }
        last.is_some()
    }

    fn has_parked(&self, root: &Node) -> bool {
        let mut ids = Vec::new();
        root.leaves(&mut ids);
        self.parked.iter().any(|p| ids.contains(&p.view.entity_id()))
    }

    /// The closed terminals of a tab, with its tree as far as they still wait here.
    fn cargo_of(&mut self, mut root: Node, active: EntityId) -> Option<Cargo> {
        let mut ids = Vec::new();
        root.leaves(&mut ids);
        let (panes, stay): (Vec<Pane>, Vec<Pane>) = std::mem::take(&mut self.parked).into_iter().partition(|p| ids.contains(&p.view.entity_id()));
        self.parked = stay;
        let here: Vec<EntityId> = panes.iter().map(|p| p.view.entity_id()).collect();
        for gone in ids.iter().filter(|id| !here.contains(id)) {
            root.remove(*gone);
        }
        let active = if here.contains(&active) { active } else { *here.first()? };
        Some(Cargo { root, active, panes })
    }

    /// Back into its split when the rest of it is as it was left, else beside its old neighbour, else as the tab it was.
    fn unpark_at(&mut self, id: EntityId, root: Node, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.parked.iter().position(|p| p.view.entity_id() == id) else { return };
        let pane = self.parked.remove(at);
        self.panes.push(pane);
        let mut rest = Vec::new();
        root.leaves(&mut rest);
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
        self.drop_reader(|over| over == id, cx);
        self.rename = self.rename.take().filter(|r| r.0 != id);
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

    /// The terminals on the screen in this window, and where: only the one that fills its tab, while one does.
    pub fn shown(&self) -> Vec<(EntityId, Bounds<Pixels>)> {
        let Some(tab) = self.tabs.get(self.active).filter(|t| t.page.is_none()) else { return Vec::new() };
        self.drawn.iter().filter(|(id, _)| !tab.maximized || *id == tab.active).copied().collect()
    }

    /// The key of the page in front, if a page is.
    pub fn front_page(&self) -> Option<SharedString> {
        self.tabs.get(self.active)?.page.as_ref().map(|p| p.key.clone())
    }

    pub fn page(&self, key: &str) -> Option<crate::pages::Handle> {
        self.tabs.iter().filter_map(|t| t.page.as_ref()).find(|p| p.key == key).cloned()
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
        self.insert_tab(at, Tab { page: Some(page), ..Tab::terminal(id) });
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
        let ids: Vec<EntityId> = tabs.iter().filter_map(|i| self.tabs.get(*i)).flat_map(Tab::panes).collect();
        if self.env_holds(&ids, window, cx) {
            return;
        }
        let fronts: Vec<EntityId> = tabs.iter().filter_map(|i| Some(self.tabs.get(*i)?.active)).collect();
        let close = move |w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            for front in &fronts {
                if let Some(i) = w.tabs.iter().position(|t| t.active == *front) {
                    w.close_tab(i, window, cx);
                }
            }
        };
        let copied = copied_text(&ids, cx);
        if copied.is_none() && !self.runs(&tabs, cx) {
            return close(self, window, cx);
        }
        let this = cx.weak_entity();
        ui::ask::confirm(t(title), copied.unwrap_or_else(|| t(text)), t(yes), window, cx, move |window, cx| {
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
        let ids = self.tabs.get(i).map(Tab::panes).unwrap_or_default();
        if self.env_holds(&ids, window, cx) {
            return;
        }
        for id in ids {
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
        // It reads only where it is seen.
        let shown = self.tabs[i].panes();
        self.drop_reader(|over| !shown.contains(&over), cx);
        self.strip.scroll_to_item(i);
        self.focus_front(window, cx);
        cx.emit(WorkspaceEvent::Front);
        cx.notify();
    }

    fn focus_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.tabs.get(self.active).and_then(|t| t.page.as_ref()).map(|p| p.focus(cx));
        let front = self.front().map(|p| {
            // What lies over a terminal has the keys: else they would go to the program under it.
            let reader = self.reader.as_ref().filter(|r| r.0 == p.view.entity_id()).map(|r| r.1.focus_handle(cx));
            reader.or_else(|| Some(p.env.as_ref()?.0.focus_handle(cx))).unwrap_or_else(|| p.view.focus_handle(cx))
        });
        window.focus(&page.or(front).unwrap_or_else(|| self.focus.clone()), cx);
    }

    /// The keys go from something that closes back to the front, unless a click took them elsewhere meanwhile.
    fn focus_back(&mut self, from: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        if window.focused(cx).is_none_or(|f| f == *from) {
            self.focus_front(window, cx);
        }
    }

    /// What had the keys is gone from the window (a menu, a field): they go to the front, or no shortcut works until a click.
    pub fn catch_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing has them on purpose after `window.blur`. Under a sheet or a question they would reach the AI behind it.
        if !window.focus_was_yielded() && !ui::layer::has_sheet(window, cx) && ui::ask::layer(window, cx).is_none() {
            self.focus_front(window, cx);
        }
    }

    /// The terminal that has the keys itself, not its find bar or what lies over it.
    fn typing(&self, window: &Window, cx: &App) -> Option<EntityId> {
        self.front().filter(|p| p.view.focus_handle(cx).is_focused(window)).map(|p| p.view.entity_id())
    }

    /// Settings > Shortcuts > Swap Esc and Close: Esc does in a terminal what ⌘W does, and ⌘W sends it an Esc.
    /// Also Esc Esc in an idle Antigravity chat with an empty prompt: it types `/rewind` (agy has no key for it), the second Esc
    /// swallowed. With the swap on, only the Esc ⌘W sends counts, so ⌘W ⌘W.
    fn esc_closes(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key != "escape" || ev.keystroke.modifiers.modified() {
            return;
        }
        let Some(id) = self.typing(window, cx) else { return };
        if !Shortcuts::esc_closes() || ESC_SENT.get() {
            if !ev.is_held {
                self.agy_rewind(id, cx);
            }
            return;
        }
        REWIND.with(|r| r.borrow_mut().reset());
        cx.stop_propagation();
        // Held, or pressed again right after, it would stop the AI that comes in front next.
        let soon = ESC_AT.get().is_some_and(|at| at.elapsed() < Duration::from_millis(500));
        if !ev.is_held && !soon {
            ESC_AT.set(Some(Instant::now()));
            self.park(id, window, cx);
        }
    }

    /// An Esc that may count for the rewind came to this terminal: types `/rewind` when it is the second one.
    fn agy_rewind(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(id) else { return };
        let (view, brief) = (pane.view.clone(), pane.brief.as_ref());
        let idle = brief.is_some_and(|b| b.live && b.status == "idle" && worktrees::ai_name(b) == "Antigravity");
        let ready = idle && view.read(cx).ai_front() && view.read(cx).agy_prompt_empty();
        let now = orbiterm_base::now_ms() / 1000.0;
        // Every second Esc starts over, swallowed or not: a third one never rewinds. The double-click interval is 0.5 s.
        if REWIND.with(|r| r.borrow_mut().on_esc(now, id.as_u64(), ready, 0.5)) {
            cx.stop_propagation();
            view.update(cx, |v, _| v.type_text("/rewind\r"));
        }
    }

    /// A click into a terminal of a split: it is the one in front now.
    fn clicked(&mut self, id: EntityId, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| t.page.is_none() && t.active != id) {
            tab.active = id;
            cx.emit(WorkspaceEvent::Front);
            cx.notify();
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

    pub fn set_brief(&mut self, id: EntityId, brief: Option<SessionBrief>, cx: &mut Context<Self>) {
        if let Some(p) = self.pane_mut(id)
            && p.brief != brief
        {
            p.brief = brief;
            let agy = p.brief.as_ref().is_some_and(|b| worktrees::ai_name(b) == "Antigravity");
            p.view.update(cx, |v, _| v.agy = agy);
            cx.notify();
        }
    }

    // ---------- what the heads' buttons and menus do ----------

    fn brief(&self, id: EntityId) -> Option<&SessionBrief> {
        self.pane(id)?.brief.as_ref()
    }

    /// How much is selected in a terminal, in its corner.
    fn show_selection(&mut self, id: EntityId, text: Option<String>, cx: &mut Context<Self>) {
        self.badge = text.filter(|t| !t.is_empty()).map(|text| {
            let lines = text.trim_end_matches('\n').lines().count().max(1);
            (id, tp("chat.selection", &[("count", &lines.to_string()), ("chars", &text.chars().count().to_string())]).into())
        });
        self.badge_gone = None;
        cx.notify();
    }

    /// Text from a terminal landed on the clipboard: the Mac counts its lines, Windows its characters.
    fn copied(&mut self, id: EntityId, text: &str, cx: &mut Context<Self>) {
        let said = if cfg!(windows) {
            tp("chat.copied.chars", &[("count", &text.chars().count().to_string())])
        } else {
            tp("chat.copied.lines", &[("count", &text.trim_end_matches('\n').lines().count().max(1).to_string())])
        };
        self.say(id, said, cx);
    }

    fn say_copied(&mut self, id: EntityId, lines: usize, cx: &mut Context<Self>) {
        self.say(id, tp("chat.copied.lines", &[("count", &lines.to_string())]), cx);
    }

    fn say(&mut self, id: EntityId, said: String, cx: &mut Context<Self>) {
        self.badge = Some((id, said.into()));
        self.badge_gone = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(2600)).await;
            let _ = this.update(cx, |w, cx| {
                w.badge = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The AI's last reply onto the clipboard, the whole of it: on the terminal a reply can only be selected as far as it fits.
    pub fn copy_reply(&mut self, id: EntityId, _: &mut Window, cx: &mut Context<Self>) {
        let Some(read) = self.brief(id).map(|b| head::last_reply(self.hub.read(cx), b)) else { return };
        cx.spawn(async move |this, cx| {
            let Some(text) = cx.background_spawn(async move { read() }).await else { return };
            let _ = this.update(cx, |w, cx| {
                let lines = text.lines().count().max(1);
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                w.say_copied(id, lines, cx);
            });
        })
        .detach();
    }

    /// Opens the speed reader over a terminal, or closes it.
    pub fn speed_read(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let same = self.reader.as_ref().is_some_and(|r| r.0 == id);
        self.drop_reader(|_| true, cx);
        if same {
            return self.focus_front(window, cx);
        }
        let Some(session) = self.brief(id).map(|b| b.id.clone()) else { return };
        let reader = cx.new(|cx| Reader::new(session, cx));
        reader.focus_handle(cx).focus(window, cx);
        let closed = cx.subscribe_in(&reader, window, |this, reader, _: &reader::Closed, window, cx| {
            this.reader = None;
            this.focus_back(&reader.focus_handle(cx), window, cx);
            cx.notify();
        });
        self.reader = Some((id, reader, closed));
        cx.notify();
    }

    /// Closes the speed reader when it is over one of these terminals.
    fn drop_reader(&mut self, over: impl FnOnce(EntityId) -> bool, cx: &mut Context<Self>) {
        if let Some((_, reader, _)) = self.reader.take_if(|r| over(r.0)) {
            reader.update(cx, |r, cx| r.close(cx));
            cx.notify();
        }
    }

    /// Shows the env files of a terminal's folder over it, or goes back to the terminal (asking about edits not saved).
    pub fn env_files(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.leave_env(id, window, cx) {
            return;
        }
        let Some(session) = self.pane(id).map(|p| p.view.read(cx).session().clone()) else { return };
        let editor = env::editor(&session.current_dir().to_string_lossy(), &session.name(), window, cx);
        editor.focus_handle(cx).focus(window, cx);
        let closed = cx.subscribe_in(&editor, window, move |this, _, _: &env::Closed, window, cx| {
            let Some(p) = this.pane_mut(id) else { return };
            p.env = None;
            // Its shell ended meanwhile.
            if p.view.read(cx).session().finished() {
                return this.close(id, window, cx);
            }
            this.focus_front(window, cx);
            cx.notify();
        });
        if let Some(p) = self.pane_mut(id) {
            p.env = Some((editor, closed));
        }
        cx.notify();
    }

    /// The env files over it, unless they are there already.
    pub fn show_env(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane(id).is_some_and(|p| p.env.is_none()) {
            self.env_files(id, window, cx);
        }
    }

    /// Whether the env files were over this terminal: they go, after a question when edits aren't saved.
    fn leave_env(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editor) = self.pane(id).and_then(|p| Some(p.env.as_ref()?.0.clone())) else { return false };
        editor.update(cx, |e, cx| e.leave(window, cx));
        true
    }

    fn env_dirty(&self, id: EntityId, cx: &App) -> bool {
        self.pane(id).and_then(|p| p.env.as_ref()).is_some_and(|e| e.0.read(cx).dirty())
    }

    /// Env edits over one of these terminals that aren't saved: they are asked about, and what would close them doesn't go on.
    fn env_holds(&mut self, ids: &[EntityId], window: &mut Window, cx: &mut Context<Self>) -> bool {
        let held = ids.iter().copied().find(|id| self.env_dirty(*id, cx));
        held.is_some_and(|id| {
            self.focus_pane(id, window, cx);
            self.leave_env(id, window, cx)
        })
    }

    /// The same for the whole window, before it closes.
    pub fn holds_env(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let all: Vec<EntityId> = self.panes.iter().map(|p| p.view.entity_id()).collect();
        self.env_holds(&all, window, cx)
    }

    /// The chat's star in the list, on or off.
    pub fn star(&mut self, id: EntityId, _: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.brief(id).map(|b| b.conv_id.clone().unwrap_or_else(|| b.id.clone())) else { return };
        self.hub.update(cx, |hub, cx| {
            if let Some(item) = hub.chats.items.iter().find(|i| i.id == chat).cloned() {
                hub.edit(cx, |m| m.toggle_favorite(&item));
            }
        });
        cx.notify();
    }

    /// The head's End button: asks, then the terminal goes with what runs in it.
    pub fn ask_end(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.env_holds(&[id], window, cx) {
            return;
        }
        let (title, text, yes) = match self.brief(id) {
            Some(b) if b.id.starts_with("ai:") => ("chat.endChat.title", tp("chat.toolStops", &[("tool", &b.name)]), "chat.endChat.ok"),
            Some(_) => ("chat.endChat.title", t("chat.claudeStops"), "chat.endChat.ok"),
            None if self.pane_runs(id, cx) => ("chat.closeTerminal.title", t("chat.shellStops"), "chat.closeTerminal.ok"),
            None => return self.close(id, window, cx),
        };
        let this = cx.weak_entity();
        ui::ask::confirm(t(title), text, t(yes), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| w.close(id, window, cx));
        });
    }

    fn pane_runs(&self, id: EntityId, cx: &App) -> bool {
        self.pane(id).and_then(|p| p.view.read(cx).session().pid()).is_some_and(|shell| !proc::children(shell).is_empty())
    }

    /// The × of a terminal in a split.
    pub fn ask_close_pane(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.env_holds(&[id], window, cx) {
            return;
        }
        let copied = copied_text(&[id], cx);
        if copied.is_none() && !self.pane_runs(id, cx) {
            return self.close(id, window, cx);
        }
        let this = cx.weak_entity();
        ui::ask::confirm(t("chat.closePane.title"), copied.unwrap_or_else(|| t("chat.runsStops")), t("chat.pane.close"), window, cx, move |window, cx| {
            let _ = this.update(cx, |w, cx| w.close(id, window, cx));
        });
    }

    /// Types a name for a terminal, on its tab or on its bar. Empty goes back to the automatic one.
    pub fn start_rename(&mut self, id: EntityId, on_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(id) else { return };
        let title = self.title(pane, cx);
        let field = cx.new(|cx| InputState::new(window, cx).default_value(title.clone()));
        field.update(cx, |f, cx| {
            f.focus(window, cx);
            f.select_all(window, cx);
        });
        let watch = cx.subscribe_in(&field, window, move |this, field, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) && this.rename.take().is_some() {
                let typed = field.read(cx).value().trim().to_owned();
                if typed != title
                    && let Some(p) = this.pane_mut(id)
                {
                    p.named = (!typed.is_empty()).then_some(typed);
                    cx.emit(WorkspaceEvent::Changed);
                }
                this.focus_back(&field.focus_handle(cx), window, cx);
                cx.notify();
            }
        });
        self.rename = Some((id, on_tab, field, watch));
        cx.notify();
    }

    fn rename_field(&self, id: EntityId, on_tab: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, _, field, _) = self.rename.as_ref().filter(|r| r.0 == id && r.1 == on_tab)?;
        let field = field.clone();
        Some(
            div()
                .id("rename")
                .w_full()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.rename = None;
                        this.focus_front(window, cx);
                        cx.notify();
                    }
                }))
                .aria_label(SharedString::from(t("tabs.tabName")))
                .child(Input::new(&field))
                .into_any_element(),
        )
    }

    /// A chat got a new name in the list: a name typed by hand for its terminal gives way to it.
    pub fn chat_renamed(&mut self, chat: &str, cx: &mut Context<Self>) {
        for p in self.panes.iter_mut().chain(&mut self.parked) {
            if p.brief.as_ref().is_some_and(|b| b.id == chat || b.conv_id.as_deref() == Some(chat)) {
                p.named = None;
            }
        }
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
    }

    pub fn pane_menu(&mut self, id: EntityId, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let with = |key: &str, act: fn(&mut Workspace, EntityId, &mut Window, &mut Context<Workspace>)| {
            let this = this.clone();
            menu::Item::new(t(key), move |window, cx| {
                let _ = this.update(cx, |w, cx| act(w, id, window, cx));
            })
        };
        let items = vec![
            with("chat.pane.rename", |w, id, window, cx| w.start_rename(id, false, window, cx)),
            with("chat.pane.moveTab", |w, id, window, cx| w.pane_to_tab(id, None, window, cx)),
            with("chat.pane.moveWindow", |w, id, window, cx| {
                let at = w.beside_window(window);
                if let Some(cargo) = w.unload_pane(id, window, cx) {
                    desk::open(cargo, at, cx);
                }
            }),
            menu::Item::Separator,
            with("chat.pane.close", Workspace::ask_close_pane),
        ];
        self.show_menu(items, at, window, cx);
    }

    /// Takes a terminal out of its tab without ending it; a tab left empty goes.
    fn lift(&mut self, id: EntityId) {
        let Some(i) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return };
        let tab = &mut self.tabs[i];
        if tab.root.remove(id) {
            self.tabs.remove(i);
            if self.active > i {
                self.active -= 1;
            }
        } else if tab.active == id {
            tab.active = tab.panes()[0];
        }
        if let Some(tab) = self.tabs.get_mut(i) {
            tab.maximized = false;
        }
    }

    /// A terminal of a split gets a tab of its own, at `slot` or after the one it was in.
    fn pane_to_tab(&mut self, id: EntityId, slot: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return };
        if self.tabs[from].panes().len() < 2 {
            return;
        }
        self.lift(id);
        let first = usize::from(self.tabs.first().is_some_and(|t| t.page.as_ref().is_some_and(|p| p.key == HOME)));
        let at = slot.unwrap_or(from + 1).clamp(first, self.tabs.len());
        self.insert_tab(at, Tab::terminal(id));
        self.select(at, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    /// A tab (by the terminal in front of it) or one terminal goes into the tab shown, at a side of `target`.
    fn drop_beside(&mut self, moved: EntityId, whole_tab: bool, target: EntityId, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.zone = None;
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

    /// The side of a terminal nearest to the pointer, for what is dragged over it.
    fn drag_over(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let zone = self.shown().iter().find(|(_, b)| b.contains(&at)).map(|(id, b)| (*id, side_near(at, b)));
        if zone != self.zone {
            self.zone = zone;
            cx.notify();
        }
    }

    /// What a window let go at `at` would become here.
    pub fn landing(&self, at: Point<Pixels>) -> Option<Landing> {
        let mut tabs = self.strip_at.get();
        // The window's own header right over them counts with them.
        if tabs.top() <= px(40.0) {
            tabs = Bounds::from_corners(point(tabs.left(), px(0.0)), tabs.bottom_right());
        }
        if tabs.contains(&at) {
            return Some(Landing::Tabs);
        }
        // Well inside a terminal, not skimming its edge.
        let (id, b) = self.shown().into_iter().find(|(_, b)| b.inset(px(24.0)).contains(&at))?;
        Some(Landing::Beside(id, side_near(at, &b)))
    }

    /// Shows, or no longer shows, where the window dragged over this one would go.
    pub fn land(&mut self, landing: Option<Landing>, cx: &mut Context<Self>) {
        if self.landing != landing {
            self.landing = landing;
            cx.notify();
        }
    }

    // ---------- to other windows ----------

    /// Every tab with its terminals, taken out of this window. A page's stays, and one held by env edits.
    pub fn unload_all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Cargo> {
        std::iter::from_fn(|| self.unload_tab(0, window, cx)).collect()
    }

    /// A tab can go to another window: a terminal's, when something else stays here.
    /// Another tab stays here, and no env edits that aren't saved are in it: they belong to this window.
    fn can_leave(&self, i: usize, cx: &App) -> bool {
        !self.tabs.get(i).is_some_and(|t| t.panes().into_iter().any(|id| self.env_dirty(id, cx))) && self.tabs.len() > 1 && self.tabs.get(i).is_some_and(|t| t.page.is_none())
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
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        Some(self.unload(Node::Leaf(id), id, window, cx))
    }

    fn unload(&mut self, root: Node, active: EntityId, window: &mut Window, cx: &mut Context<Self>) -> Cargo {
        let mut ids = Vec::new();
        root.leaves(&mut ids);
        self.drop_reader(|over| ids.contains(&over), cx);
        self.rename = self.rename.take().filter(|r| !ids.contains(&r.0));
        let (gone, stay) = std::mem::take(&mut self.panes).into_iter().partition(|p| ids.contains(&p.view.entity_id()));
        self.panes = stay;
        self.focus_front(window, cx);
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
        Cargo { root, active, panes: gone }
    }

    pub fn load(&mut self, cargo: Cargo, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        let Cargo { root, active, panes } = cargo;
        for mut p in panes {
            p._events = cx.subscribe_in(&p.view, window, Self::on_terminal);
            p.env = None;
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
        self.zone = None;
        self.focus_pane(active, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    /// The tabs of a window that closes, to bring it back with.
    pub fn shape(&self, bounds: Bounds<Pixels>) -> Shut {
        Shut::Window { tabs: self.tabs.iter().filter(|t| t.page.is_none()).map(|t| (t.root.clone(), t.active)).collect(), bounds }
    }

    /// Every terminal of a window that closes.
    pub fn empty(&mut self) -> Vec<Pane> {
        (self.reader, self.rename) = (None, None);
        self.tabs.clear();
        std::mem::take(&mut self.panes).into_iter().chain(std::mem::take(&mut self.parked)).collect()
    }

    /// The terminals of a closed window wait here, running, as those closed with ⌘W do.
    pub fn keep(&mut self, panes: Vec<Pane>, shape: Shut, window: &mut Window, cx: &mut Context<Self>) {
        self.remember(Some(shape));
        for mut p in panes {
            p._events = cx.subscribe_in(&p.view, window, Self::on_terminal);
            p.view.clone().update(cx, |v, _| v.blur());
            p.env = None;
            self.parked.push(p);
        }
        cx.emit(WorkspaceEvent::Changed);
    }

    /// A window as large as this one, a little down and right of it.
    fn beside_window(&self, window: &Window) -> Bounds<Pixels> {
        let b = crate::native::place(window);
        Bounds::new(b.origin + point(px(30.0), px(30.0)), b.size.min(&size(px(1100.0), px(760.0))))
    }

    fn tab_to_window(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.beside_window(window);
        if self.can_leave(i, cx)
            && let Some(cargo) = self.unload_tab(i, window, cx)
        {
            desk::open(cargo, at, cx);
        }
    }

    /// A dragged tab or terminal is here now: over one of ours, or over another window.
    fn carry(&mut self, id: EntityId, whole_tab: bool, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let on_screen = crate::native::place(window).origin + at;
        self.carried = Some((id, whole_tab, on_screen));
        let inside = Bounds::new(Point::default(), window.viewport_size()).contains(&at);
        if inside {
            return self.drag_over(at, cx);
        }
        if self.zone.take().is_some() {
            cx.notify();
        }
        let over = Desk::global(cx).update(cx, |d, cx| d.under(on_screen, window, cx));
        let (all, me) = (Desk::global(cx).read(cx).workspaces(), cx.entity_id());
        for w in all.into_iter().filter(|w| w.entity_id() != me) {
            let here = over.as_ref().filter(|(o, _)| *o == w).map(|(_, at)| *at);
            w.update(cx, |w, cx| w.drag_over(here.unwrap_or(point(px(-1.0), px(-1.0))), cx));
        }
    }

    /// The drag ended outside this window: into another one, or into a new one at that place.
    fn put_down(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, whole_tab, on_screen)) = self.carried.take().filter(|_| cx.has_active_drag()) else { return };
        if Bounds::new(Point::default(), window.viewport_size()).contains(&at) {
            return;
        }
        let Some(i) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return };
        if self.tabs[i].page.is_some() {
            return;
        }
        let whole_tab = whole_tab || self.tabs[i].panes().len() == 1;
        let over = Desk::global(cx).update(cx, |d, cx| d.under(on_screen, window, cx));
        // The only tab of a window that is dropped on nothing stays where it is.
        if over.is_none() && whole_tab && !self.can_leave(i, cx) {
            return;
        }
        let like = self.beside_window(window).size;
        let Some(cargo) = (if whole_tab { self.unload_tab(i, window, cx) } else { self.unload_pane(id, window, cx) }) else { return };
        match over {
            Some((to, _)) => {
                let spot = to.read(cx).zone.map_or(Spot::Tab(None), |(at, side)| Spot::Beside(at, side));
                desk::hand_over(cargo, &to, spot, cx);
            }
            None => desk::open(cargo, Bounds::new(on_screen - point(like.width / 2.0, px(18.0)), like), cx),
        }
    }

    /// What the window in front is called.
    pub fn front_title(&self, cx: &App) -> String {
        let Some(pane) = self.front() else { return "Orbiterm".into() };
        let title = self.title(pane, cx);
        if streamer::on() { streamer::fake("title", &title) } else { title }
    }

    fn facts(&self, id: EntityId, focused: bool, window: &Window, cx: &App) -> Option<Facts> {
        let pane = self.pane(id)?;
        let s = pane.view.read(cx).session();
        let started = s.launch().command.and_then(|c| c.into_iter().next());
        // Asked for and not seen yet: named until it shows or a while has passed.
        let starting = started.filter(|_| pane.brief.is_none() && pane.opened.elapsed() < STARTING).map(|c| match c.as_str() {
            "codex" => "codex",
            "agy" => "antigravity",
            "cursor-agent" => "cursor",
            _ => "claude",
        });
        let width = self.drawn.iter().find(|(p, _)| *p == id).map_or(72.0, |(_, b)| b.size.width / window.rem_size());
        Some(Facts { id, session: s.name(), title: self.title(pane, cx), cwd: s.current_dir().to_string_lossy().into_owned(), brief: pane.brief.clone(), focused, starting, width })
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

    pub fn show_menu(&mut self, items: Vec<menu::Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = menu::Menu::open(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, menu, _: &DismissEvent, window, cx| {
            this.menu = None;
            this.focus_back(&menu.focus_handle(cx), window, cx);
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
        // With an AI in front Copy also works with nothing selected here: its own selection is asked to copy itself.
        if view.read(cx).selection().is_some() || view.read(cx).ai_front() {
            items.push(on("chat.menu.copy", |v, _, cx| {
                if !v.copy(cx) {
                    v.copy_ai_selection();
                }
            }));
        }
        items.push(on("chat.menu.paste", |v, _, cx| v.paste(cx)));
        items.push(on("chat.menu.selectAll", |v, _, cx| v.select_all(cx)));
        items.push(menu::Item::Separator);
        items.push(on("chat.menu.find", |v, window, cx| v.open_search(window, cx)));
        // On Windows too, named for the AI that runs here (Codex's, Antigravity's).
        if cfg!(windows) && let Some(ai) = self.brief(id).map(|b| worktrees::ai_name(b).to_owned()) {
            let this = this.clone();
            items.push(menu::Item::new(tp("chat.menu.copyReply", &[("tool", &ai)]), move |window, cx| {
                let _ = this.update(cx, |w, cx| w.copy_reply(id, window, cx));
            }));
        }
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
        // Tabs may come and go while the menu is open: this one is known by a terminal in it.
        let Some(inside) = self.tabs.get(i).map(|t| t.active) else { return };
        let with = |key: &str, act: fn(&mut Workspace, usize, &mut Window, &mut Context<Workspace>)| {
            let this = this.clone();
            menu::Item::new(t(key), move |window, cx| {
                let _ = this.update(cx, |w, cx| {
                    if let Some(i) = w.tabs.iter().position(|t| t.panes().contains(&inside)) {
                        act(w, i, window, cx);
                    }
                });
            })
        };
        let mut items = Vec::new();
        if self.tabs.get(i).is_some_and(|t| t.page.is_none()) {
            items.push(with("chat.tab.rename", |w, i, window, cx| {
                if let Some(id) = w.tabs.get(i).and_then(|t| t.panes().first().copied()) {
                    w.start_rename(id, true, window, cx);
                }
            }));
        }
        items.push(with("chat.tab.newRight", |w, i, window, cx| {
            w.select(i, window, cx);
            w.new_tab(true, window, cx);
        }));
        if self.can_leave(i, cx) {
            items.push(with("chat.tab.moveWindow", |w, i, window, cx| w.tab_to_window(i, window, cx)));
        }
        items.push(menu::Item::Separator);
        items.push(with("chat.tab.close", |w, i, window, cx| {
            w.ask_close_tabs(vec![i], "chat.closeTab.title", "chat.runsStops", "chat.tab.close", window, cx);
        }));
        if self.tabs.len() > 1 {
            items.push(with("chat.tab.closeOthers", |w, i, window, cx| {
                // The tab that stays is the one shown afterwards.
                w.select(i, window, cx);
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
        if let Some(b) = &pane.brief {
            return if b.title.is_empty() { b.name.clone() } else { b.title.clone() };
        }
        let cwd = view.session().cwd();
        if cwd == paths::home() { "~".into() } else { cwd.file_name().map_or_else(|| cwd.display().to_string(), |n| n.to_string_lossy().into_owned()) }
    }

    /// Every tab by its name: the » at the end of a row they don't fit in.
    fn all_tabs(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let items = (0..self.tabs.len()).filter_map(|i| {
            let (this, inside) = (this.clone(), self.tabs[i].active);
            let label = format!("{}  {}", i + 1, fmt::clip(&self.tab_title(&self.tabs[i], cx)?, 60));
            Some(menu::Item::choice(label, "", i == self.active, move |window, cx| {
                let _ = this.update(cx, |w, cx| {
                    if let Some(i) = w.tabs.iter().position(|t| t.active == inside) {
                        w.select(i, window, cx);
                    }
                });
            }))
        });
        let items = items.collect();
        self.show_menu(items, at, window, cx);
    }

    fn tab_title(&self, tab: &Tab, cx: &App) -> Option<SharedString> {
        if let Some(page) = &tab.page {
            return Some(page.title(cx));
        }
        // A name typed for the tab stays with its first terminal, whichever is in front.
        if let Some(named) = tab.panes().first().and_then(|id| self.pane(*id)?.named.clone()) {
            return Some(named.into());
        }
        let pane = self.pane(tab.active)?;
        let title = self.title(pane, cx);
        Some(if !streamer::on() { title.into() } else { streamer::fake(if pane.brief.is_some() { "title" } else { "project" }, &title).into() })
    }

    fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        const WIDEST: f32 = 22.0;
        const NARROWEST: f32 = 9.5;
        const HOME_TAB: f32 = 11.0;
        let many = self.tabs.iter().filter(|t| t.page.as_ref().is_none_or(|p| p.key != HOME)).count();
        let room = self.strip_width - 2.6 - if many < self.tabs.len() { HOME_TAB } else { 0.0 };
        let crowded = many as f32 * NARROWEST > room;
        let each = ((room - if crowded { 2.0 } else { 0.0 }) / many.max(1) as f32).clamp(NARROWEST, WIDEST);
        let tabs = self.tabs.iter().enumerate().filter_map(|(i, tab)| {
            let front = i == self.active;
            let title = self.tab_title(tab, cx)?;
            let pane = self.pane(tab.active);
            let brief = pane.and_then(|p| p.brief.as_ref());
            let account = pane.and_then(|p| accounts::on_tab(&p.view.read(cx).session().name(), cx)).filter(|_| each > NARROWEST);
            let starred = head::starred(brief, self.hub.read(cx));
            let (meter, counted) = (brief.filter(|_| each >= 13.0), brief.filter(|_| each >= 18.0));
            let home = tab.page.as_ref().is_some_and(|p| p.key == HOME);
            // The most urgent of its terminals: one that needs you shows whichever is in front.
            let statuses: Vec<&str> = tab.panes().iter().filter_map(|id| Some(self.pane(*id)?.brief.as_ref()?.status.as_str())).collect();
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
            let front_pane = tab.active;
            let named_by = tab.page.is_none().then(|| tab.panes().first().copied()).flatten();
            Some(
                div()
                    .id(("tab", i))
                    .group("tab")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(em(0.55))
                    .h_full()
                    .map(|d| if home { d.max_w(em(20.0)) } else { d.w(em(each)) })
                    .pl(em(0.9))
                    .pr(em(if home { 0.9 } else { 0.4 }))
                    .border_r_1()
                    .border_color(ui::hair())
                    .cursor_pointer()
                    .text_color(if front { c("hi") } else { c("txt3") })
                    .when(front, |d| d.bg(c("code-bg")).border_t_2().border_color(c("accent")))
                    .when(!front, |d| d.hover(|s| s.bg(ca("accent", 0.07)).text_color(c("txt"))))
                    .tooltip(ui::tip(title.clone()))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                        this.select(i, window, cx);
                        if ev.click_count() == 2
                            && let Some(id) = named_by
                        {
                            this.start_rename(id, true, window, cx);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.tab_menu(i, ev.position, window, cx)))
                    .when(!home, |d| d.on_drag(TabDrag(front_pane, label), |drag, _, _, cx| cx.new(|_| TabDrag(drag.0, drag.1.clone()))))
                    .drag_over::<TabDrag>(|s, _, _, _| s.bg(ca("accent", 0.2)))
                    .drag_over::<PaneDrag>(|s, _, _, _| s.bg(ca("accent", 0.2)))
                    .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| {
                        if let Some(from) = this.tabs.iter().position(|t| t.active == drag.0) {
                            this.move_tab(from, i, cx);
                        }
                    }))
                    .on_drop(cx.listener(move |this, drag: &PaneDrag, window, cx| this.pane_to_tab(drag.0, Some(i + 1), window, cx)))
                    .child(mark)
                    .children(account)
                    .map(|d| match named_by.and_then(|id| self.rename_field(id, true, cx)) {
                        Some(field) => d.child(div().flex_1().min_w(em(6.0)).child(field)),
                        None => d.child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div().flex().items_center().gap(em(0.5)).child(one_line(title).flex_1()).when_some(meter, |d, b| {
                                        d.child(head::context(b, 40.0)).child(div().flex_none().text_size(em(0.8)).text_color(c("txt")).child(fmt::tokens(b.ctx as f64)))
                                    }),
                                )
                                .when_some(counted, |d, b| d.child(div().overflow_hidden().text_size(em(0.75)).child(head::counts(b)))),
                        ),
                    })
                    .when(tab.page.as_ref().is_some_and(|p| p.dirty(cx)), |d| d.child(div().flex_none().size(em(0.5)).rounded_full().bg(c("amber"))))
                    .when(count > 1, |d| d.child(div().flex_none().text_color(c("dim")).text_size(em(0.85)).child(count.to_string())))
                    .when(brief.is_some(), |d| {
                        let help = t(if starred { "tabs.favorite.remove" } else { "tabs.favorite.add" });
                        d.child(
                            div()
                                .id("star")
                                .flex_none()
                                .p(em(0.2))
                                .rounded(em(0.3))
                                .invisible()
                                .group_hover("tab", |s| s.visible())
                                .when(front || starred, |d| d.visible())
                                .hover(|s| s.bg(ca("amber", 0.2)))
                                .aria_label(SharedString::from(help.clone()))
                                .tooltip(ui::tip(help))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.star(front_pane, window, cx);
                                }))
                                .child(icon(if starred { icons::STAR_FILL } else { icons::STAR }, 0.85, c(if starred { "amber" } else { "accent-soft" }))),
                        )
                    })
                    .when(!home, |d| d.child(
                        ui::icon_button(("tab-close", i), icons::CLOSE, tp("tabs.endTabN", &[("n", &(i + 1).to_string())]))
                            .size(em(1.5))
                            .invisible()
                            .group_hover("tab", |s| s.visible())
                            .when(front, |d| d.visible())
                            .when(front && tab.page.is_none(), |d| d.relative().children(crate::companion::mark("x")))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(i, window, cx);
                            })),
                    )),
            )
        });
        let tabs: Vec<_> = tabs.collect();
        let this = cx.weak_entity();
        let (seen, rem, strip_at) = (self.strip_width, ui::TEXT * crate::look::ui_scale(), self.strip_at.clone());
        div()
            .relative()
            .flex()
            .flex_none()
            .h(em(2.9))
            .border_b_1()
            .border_color(ui::hair())
            .bg(c("surface"))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        strip_at.set(bounds);
                        let wide = f32::from(bounds.size.width) / rem;
                        if (wide - seen).abs() > 0.1 {
                            let this = this.clone();
                            window.defer(cx, move |_, cx| {
                                let _ = this.update(cx, |w, cx| {
                                    w.strip_width = wide;
                                    cx.notify();
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(div().id("tabs").flex().min_w_0().overflow_x_scroll().track_scroll(&self.strip).children(tabs))
            // The place the tabs of a window dragged here would take.
            .when(self.landing == Some(Landing::Tabs), |d| d.child(div().flex_none().w(em(8.0)).h_full().bg(ca("accent", 0.2)).border_1().border_dashed().border_color(c("accent"))))
            .child(
                div().flex().items_center().px(em(0.4)).child(
                    ui::icon_button("new-tab", icons::PLUS, t("menu.newTab"))
                        .on_click(cx.listener(|this, _, window, cx| this.new_tab(false, window, cx))),
                ),
            )
            .when(crowded, |d| {
                d.child(
                    div().flex().flex_none().items_center().child(
                        div()
                            .id("all-tabs")
                            .px(em(0.4))
                            .cursor_pointer()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(em(1.2))
                            .text_color(c("accent-soft"))
                            .hover(|s| s.text_color(c("hi")))
                            .aria_label(SharedString::from(t("tabs.allTabs")))
                            .tooltip(ui::tip(t("tabs.allTabs")))
                            .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| this.all_tabs(ev.position(), window, cx)))
                            .child("»"),
                    ),
                )
            })
    }

    /// The tabs as they stand, by the terminals' session names, for the next launch.
    pub fn layout(&self, cx: &App) -> Value {
        let name = |id: &EntityId| self.pane(*id).map(|p| p.view.read(cx).session().name());
        fn node(n: &Node, name: &impl Fn(&EntityId) -> Option<String>) -> Value {
            match n {
                Node::Leaf(id) => json!(name(id)),
                Node::Split { axis, children } => json!({
                    "column": *axis == Axis::Vertical,
                    "parts": children.iter().map(|(n, share)| json!([node(n, name), share])).collect::<Vec<_>>(),
                }),
            }
        }
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.page.is_none())
            .map(|(i, t)| json!({ "root": node(&t.root, &name), "active": name(&t.active), "front": i == self.active }))
            .collect();
        let named: HashMap<String, String> = self.panes.iter().chain(&self.parked).filter_map(|p| Some((p.view.read(cx).session().name(), p.named.clone()?))).collect();
        let parked: Vec<String> = self.parked.iter().map(|p| p.view.read(cx).session().name()).collect();
        json!({ "tabs": tabs, "names": named, "parked": parked })
    }

    /// The terminals of the last run start again, in the tabs and splits they were in; one the tabs don't know gets its own.
    pub fn restore(&mut self, restored: Vec<Restored>, layout: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        let mut ids: HashMap<String, EntityId> = HashMap::new();
        let mut order = Vec::new();
        let (cols, rows) = self.grid(window);
        for r in restored {
            let command = r.args.clone().map(|a| if orbiterm_model::launch::is_other_ai(&a) { a } else { std::iter::once("claude".to_owned()).chain(a).collect() });
            let account = r.account.as_deref().and_then(|id| ClaudeAccounts::account(Some(id)));
            let launch = Launch { cwd: PathBuf::from(&r.cwd), command, account_dir: account.and_then(|a| a.env_dir().map(PathBuf::from)) };
            match Session::start(&r.name, launch, cols, rows) {
                Ok(s) => {
                    // Kept for a shell that starts anew: one that never stopped shows its own screen.
                    let first = crate::restore::first_text(&r);
                    let first = if s.replayed() { "" } else { &first };
                    let id = self.adopt(s, first, window, cx);
                    order.push(id);
                    ids.insert(r.name, id);
                }
                Err(e) => tracing::error!("cannot start a terminal again: {e:#}"),
            }
        }
        let layout = layout.unwrap_or_default();
        fn node(v: &Value, ids: &HashMap<String, EntityId>) -> Option<Node> {
            if let Some(name) = v.as_str() {
                return ids.get(name).map(|id| Node::Leaf(*id));
            }
            let parts = v.get("parts")?.as_array()?;
            let mut children: Vec<(Node, f32)> = parts.iter().filter_map(|p| Some((node(p.get(0)?, ids)?, p.get(1)?.as_f64()?.clamp(0.01, 1.0) as f32))).collect();
            let total: f32 = children.iter().map(|(_, s)| s).sum();
            children.iter_mut().for_each(|(_, s)| *s /= total);
            match children.len() {
                0 => None,
                1 => Some(children.remove(0).0),
                _ => Some(Node::Split { axis: if v["column"] == true { Axis::Vertical } else { Axis::Horizontal }, children }),
            }
        }
        for (name, given) in layout["names"].as_object().into_iter().flatten() {
            if let (Some(id), Some(given)) = (ids.get(name), given.as_str())
                && let Some(p) = self.pane_mut(*id)
            {
                p.named = Some(given.to_owned());
            }
        }
        let mut front = None;
        for tab in layout["tabs"].as_array().into_iter().flatten() {
            let Some(root) = node(&tab["root"], &ids) else { continue };
            let mut leaves = Vec::new();
            root.leaves(&mut leaves);
            // A terminal is in one place only, whatever the file says.
            if leaves.iter().any(|id| !order.contains(id)) {
                continue;
            }
            order.retain(|id| !leaves.contains(id));
            let active = tab["active"].as_str().and_then(|n| ids.get(n)).copied().filter(|id| leaves.contains(id)).unwrap_or(leaves[0]);
            if tab["front"] == true {
                front = Some(self.tabs.len());
            }
            self.tabs.push(Tab { root, active, maximized: false, page: None });
        }
        for name in layout["parked"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if let Some(id) = ids.get(name)
                && order.contains(id)
                && let Some(at) = self.panes.iter().position(|p| p.view.entity_id() == *id)
            {
                order.retain(|o| o != id);
                let pane = self.panes.remove(at);
                self.parked.push(pane);
            }
        }
        self.tabs.extend(order.into_iter().map(Tab::terminal));
        if let Some(front) = front {
            self.select(front, window, cx);
        }
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
    }

    pub fn new_tab(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open(shell_in(self.front_dir(cx)), next, window, cx);
    }

    fn node(&self, node: &Node, many: bool, front: EntityId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match node {
            Node::Leaf(id) => {
                if let Some(page) = self.tabs.iter().filter_map(|t| t.page.as_ref()).find(|p| p.view.entity_id() == *id) {
                    return page.view.clone().into_any_element();
                }
                let Some(pane) = self.pane(*id) else { return div().into_any_element() };
                let (view, session) = (pane.view.clone(), pane.view.read(cx).name.clone());
                let (id, this) = (*id, cx.weak_entity());
                let Some(facts) = self.facts(id, id == front, window, cx) else { return div().into_any_element() };
                let starred = head::starred(facts.brief.as_ref(), self.hub.read(cx));
                let rename = self.rename_field(id, false, cx);
                let head = if many { head::bar(&facts, starred, rename, cx).into_any_element() } else { head::head(&facts, starred, cx).into_any_element() };
                let note = accounts::note(&session, facts.width, cx).or_else(|| worktrees::note(&session, facts.width, cx));
                let zone = self.zone.filter(|_| cx.has_active_drag()).or(match self.landing {
                    Some(Landing::Beside(at, side)) => Some((at, side)),
                    _ => None,
                });
                let zone = zone.filter(|z| z.0 == id).map(|z| z.1);
                let env = pane.env.as_ref().map(|e| div().absolute().inset_0().child(e.0.clone()));
                let reader = self.reader.as_ref().filter(|r| r.0 == id).map(|r| r.1.clone());
                let badge = self.badge.as_ref().filter(|b| b.0 == id).map(|b| b.1.clone());
                let body = div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .capture_any_mouse_down(cx.listener(move |this, _, _, cx| this.clicked(id, cx)))
                    .child(view)
                    .on_drop(cx.listener(move |this, drag: &TabDrag, window, cx| {
                        if let Some((at, side)) = this.zone {
                            this.drop_beside(drag.0, true, at, side, window, cx);
                        }
                    }))
                    .on_drop(cx.listener(move |this, drag: &PaneDrag, window, cx| {
                        if let Some((at, side)) = this.zone {
                            this.drop_beside(drag.0, false, at, side, window, cx);
                        }
                    }))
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
                    // What a terminal shows can't be swapped for made-up text: it goes on under this.
                    .when(streamer::on(), |d| d.child(div().absolute().inset_0().bg(c("surface"))))
                    .children(env)
                    .children(reader)
                    .when_some(badge, |d, b| {
                        d.child(div().absolute().right(em(1.2)).bottom(em(0.6)).px(em(0.4)).rounded(em(0.25)).bg(c("accent")).text_color(c("ink")).text_size(em(0.85)).child(b))
                    })
                    .when_some(zone, |d, side| {
                        let half = relative(0.5);
                        let z = div().absolute().border_2().border_color(c("accent")).bg(ca("accent", 0.22));
                        d.child(match side {
                            Side::Left => z.left_0().top_0().h_full().w(half),
                            Side::Right => z.right_0().top_0().h_full().w(half),
                            Side::Up => z.top_0().left_0().w_full().h(half),
                            Side::Down => z.bottom_0().left_0().w_full().h(half),
                        })
                    });
                div().size_full().flex().flex_col().overflow_hidden().child(head).children(note).child(body).into_any_element()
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
                    let mut cell = div().min_w_0().min_h_0().flex_basis(relative(0.0)).child(self.node(child, many, front, window, cx));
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.tabs.get(self.active).map(Tab::panes).unwrap_or_default();
        self.drawn.retain(|(id, _)| shown.contains(id));
        let body = match self.tabs.get(self.active) {
            Some(tab) if tab.maximized => self.node(&Node::Leaf(tab.active), false, tab.active, window, cx),
            Some(tab) => self.node(&tab.root, shown.len() > 1, tab.active, window, cx),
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
        // What a terminal nobody sees prints draws nothing, and an env view that isn't on screen leaves its file alone.
        let alone = self.tabs.get(self.active).filter(|t| t.maximized).map(|t| t.active);
        for p in self.panes.iter().chain(&self.parked) {
            let id = p.view.entity_id();
            let seen = shown.contains(&id) && alone.is_none_or(|a| a == id);
            p.view.read(cx).set_shown(seen);
            if let Some((env, _)) = &p.env {
                env.read(cx).set_visible(seen);
            }
        }
        let room = self.room.clone();
        let front = self.tabs.get(self.active).filter(|t| t.page.is_none()).and_then(|t| self.facts(t.active, true, window, cx));
        let foot = front.as_ref().map(|f| head::foot(f, self.hub.read(cx)));
        let ground = match self.tabs.get(self.active).is_some_and(|t| t.page.is_some()) {
            true => Some("bg"),
            false => (!orbiterm_term::terminal::see_through(window, cx)).then_some("code-bg"),
        };
        // The clocks go on only while they are drawn: a window that isn't shown doesn't ask for the next second.
        let counts = shown.iter().any(|id| self.facts(*id, false, window, cx).is_some_and(|f| head::ticks(&f)));
        self.tick = counts.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(head::TICK).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
        });
        div()
            .track_focus(&self.focus)
            .key_context(if shown.len() > 1 { "Workspace tabs split" } else if self.tabs.len() > 1 { "Workspace tabs" } else { "Workspace" })
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.new_tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &NewTabNext, window, cx| this.new_tab(true, window, cx)))
            // A click on a bar or a button leaves the keys with the terminal.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .capture_key_down(cx.listener(Self::esc_closes))
            .capture_key_up(|_, _, _| {
                #[cfg(windows)]
                ESC_ASKED.set(None);
            })
            .on_action(cx.listener(|this, _: &ClosePane, window, cx| {
                if Shortcuts::esc_closes() && this.typing(window, cx).is_some() {
                    return send_esc(window, cx);
                }
                match this.front().map(|p| p.view.entity_id()) {
                    Some(id) if this.leave_env(id, window, cx) => {}
                    Some(id) => this.park(id, window, cx),
                    None => this.close_tab(this.active, window, cx),
                }
            }))
            .on_action(cx.listener(|this, _: &UndoClose, window, cx| {
                if !this.undo_close(window, cx) {
                    // The windows that were closed wait in the main one.
                    cx.defer(crate::window::undo_close);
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
            .on_action(cx.listener(|this, _: &MoveTabToNewWindow, window, cx| this.tab_to_window(this.active, window, cx)))
            .on_action(cx.listener(|this, _: &CopyReply, window, cx| {
                if let Some(id) = this.front().map(|p| p.view.entity_id()) {
                    this.copy_reply(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SpeedRead, window, cx| {
                if let Some(id) = this.front().map(|p| p.view.entity_id()) {
                    this.speed_read(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &MaximizePane, window, cx| {
                let Some(tab) = this.tabs.get_mut(this.active) else { return };
                if tab.panes().len() > 1 {
                    tab.maximized = !tab.maximized;
                    cx.notify();
                } else {
                    // Alone in its tab: the window fills the screen, and back.
                    window.zoom_window();
                }
            }))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<DividerDrag>, _, cx| this.drag_divider(ev, cx)))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<TabDrag>, window, cx| {
                let id = ev.drag(cx).0;
                this.carry(id, true, ev.event.position, window, cx);
            }))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<PaneDrag>, window, cx| {
                let id = ev.drag(cx).0;
                this.carry(id, false, ev.event.position, window, cx);
            }))
            // Let go in here: the tab strip and the terminals take it, and a later drag of something else must not find it.
            .capture_any_mouse_up(cx.listener(|this, _: &MouseUpEvent, _, _| this.carried = None))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, ev: &MouseUpEvent, window, cx| this.put_down(ev.position, window, cx)))
            .child(self.tab_strip(cx))
            .child(div().relative().flex_1().min_h_0().when_some(ground, |d, name| d.bg(c(name))).child(body).child(canvas(move |b, _, _| room.set(Some(b.size)), |_, _, _, _| {}).absolute().size_full()))
            .children(foot)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}
