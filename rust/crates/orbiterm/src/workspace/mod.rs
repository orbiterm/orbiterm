//! The tabs and the terminals split inside them.

mod body;
mod chips;
mod closed;
mod ending;
mod escape;
mod ghost;
mod moving;
mod over;
mod saved;
mod strip;
mod tree;

pub use closed::{Contents, Folded};
pub use ending::{Along, Card, end_ai};
pub use ghost::{SLOP, dragged};
pub use moving::{Cargo, Landing, PaneDrag};
pub use tree::Side;

use crate::{desk, head, native, outside, pages, worktrees};
use crate::hub::Hub;
use crate::reader::Reader;
use crate::ui::{self, c, menu};
use gpui_base::input::InputState;
use orbiterm_base::{paths, t};
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::session;
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::launch::{self, AccountPick};
use orbiterm_model::shortcuts::Shortcuts;
use orbiterm_term::{Session, TerminalEvent, TerminalView};
use orbiterm_term::session::Launch;
use orbiterm_term::terminal::{cell_size, grid_size};
use orbiterm_ui_env::EnvEditor;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use gpui::prelude::*;
use gpui::*;
use closed::Shut;
use escape::{ai_in_front, send_esc};
use moving::TabDrag;
use strip::chat_name;
use tree::{DividerDrag, Node};

actions!(
    workspace,
    [
        NewTab, NewTabNext, ClosePane, NextTab, PreviousTab, MoveTabLeft, MoveTabRight, SplitVertically, SplitHorizontally, NextPane,
        PreviousPane, UndoClose, PaneAbove, PaneBelow, PaneLeft, PaneRight, DividerUp, DividerDown, DividerLeft, DividerRight, MaximizePane, MoveTabToNewWindow, CopyReply,
        SpeedRead
    ]
);

/// ⌘1…⌘9 pick that tab.
#[derive(Clone, PartialEq, serde::Deserialize, Action)]
#[action(namespace = workspace, no_json)]
pub struct SelectTab(pub usize);

/// What stays free beside a window's terminals and over and under them (the Mac's paneArea: 14 left, 6 right, 6 over and 4 under them).
const MARGINS: (f32, f32) = if cfg!(windows) { (0.0, 0.0) } else { (20.0, 10.0) };

/// How long an AI that was asked for may take to show up before its terminal is only a terminal.
const STARTING: Duration = Duration::from_secs(15);

/// The key of the first tab, the dashboard: it stays where it is and has no ×.
pub const HOME: &str = "home";

pub struct Pane {
    pub view: Entity<TerminalView>,
    /// The AI in it, from the engine's news.
    pub brief: Option<SessionBrief>,
    /// Closed with ⌘W: the number of the window it was closed out of, which takes it along when it is ended.
    out_of: Option<u64>,
    /// A name typed by hand; it stays over the chat's own.
    pub named: Option<String>,
    /// What it is called without a chat in it: the chat it was opened with or, on the Mac, the last one in it.
    called: Option<String>,
    opened: Instant,
    /// The env files of its folder, over it.
    env: Option<EnvOver>,
    /// The worktree that is deleted under it: it stays here, ended.
    deleted: Option<String>,
    /// An AI has run in it (Windows' ended line says "chat" for such a window, else "terminal").
    was_ai: bool,
    /// Its end was said in it: it stays, ended, until it is closed.
    said_end: bool,
    /// It is being ended and goes with its window: the last one in it.
    pub ending: bool,
    _events: Subscription,
}

/// The env files over a terminal; on the Mac over all of its tab's.
struct EnvOver {
    files: Entity<EnvEditor>,
    /// The Mac: another terminal or tab was picked meanwhile. They stay as they are, behind the terminals, until they are asked for again.
    away: bool,
    _closed: Subscription,
}

pub struct Tab {
    root: Node,
    pub active: EntityId,
    /// The active terminal alone, over the others.
    maximized: bool,
    /// A screen that isn't a terminal: then `root` is only its place.
    pub(crate) page: Option<pages::Handle>,
}

impl Pane {
    /// The env files, while they are in front of it.
    fn env_shown(&self) -> Option<&Entity<EnvEditor>> {
        self.env.as_ref().filter(|e| !e.away).map(|e| &e.files)
    }
}

impl Tab {
    fn terminal(id: EntityId) -> Tab {
        Tab { root: Node::Leaf(id), active: id, maximized: false, page: None }
    }

    pub fn panes(&self) -> Vec<EntityId> {
        self.root.ids()
    }

    /// The terminal a name typed for the tab is kept with: the Mac's its first one, Windows' the one in front.
    fn named_by(&self) -> Option<EntityId> {
        if cfg!(windows) { Some(self.active) } else { self.panes().first().copied() }
    }
}

pub enum WorkspaceEvent {
    /// Terminals came, went or moved.
    Changed,
    /// Another terminal is in front.
    Front,
    OpenFile(PathBuf, Option<u32>),
}

pub struct Workspace {
    /// The dashboard's: its pages only, no strip of tabs; the terminals of closed windows wait in it.
    pub dashboard: bool,
    pub panes: Vec<Pane>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Its terminals by when they had the keys, the latest last.
    used: Vec<EntityId>,
    /// The terminal the window was opened for: on the Mac it stays when it ended.
    own: Option<EntityId>,
    /// What the terminals closed out of this window know it by. It goes where the window's own terminal goes.
    number: u64,
    /// Closed with ⌘W and still running, the latest last.
    pub parked: Vec<Pane>,
    /// Where they and the closed windows were, the latest last, by when they were closed (0: by an earlier run).
    shut: Vec<(u64, Shut)>,
    focus: FocusHandle,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    /// Where each terminal was drawn last: the way to the one above, below or beside.
    drawn: Vec<(EntityId, Bounds<Pixels>)>,
    strip: ScrollHandle,
    hub: Entity<Hub>,
    /// The speed reader, over the terminal it reads the reply of.
    reader: Option<(EntityId, Entity<Reader>, Subscription)>,
    /// A name being typed: the terminal it is kept with, whether on its tab (else on its bar), the field.
    rename: Option<(EntityId, bool, Entity<InputState>, Subscription)>,
    /// The note in a terminal's corner: how much is selected, or was just copied.
    badge: Option<(EntityId, SharedString)>,
    /// While it tells of a copy, which what is selected waits for.
    badge_gone: Option<Task<()>>,
    /// Draws the clocks of the terminals in front again.
    tick: Option<Task<()>>,
    /// Where a dragged tab, terminal or window would go here.
    landing: Option<Landing>,
    /// Where the row of tabs is, from the last frame.
    strip_at: Rc<Cell<Bounds<Pixels>>>,
    /// What is being dragged from here: a terminal, or its whole tab.
    carried: Option<(EntityId, bool)>,
    /// The divider being dragged, by the terminals before and after it.
    dividing: Option<(EntityId, EntityId)>,
    /// How large what a tab shows is, from the last frame.
    room: Rc<Cell<Option<Size<Pixels>>>>,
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

impl Workspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        orbiterm_term::terminal::set_ai_probe(ai_in_front);
        Workspace {
            dashboard: false,
            panes: Vec::new(),
            tabs: Vec::new(),
            active: 0,
            used: Vec::new(),
            own: None,
            number: closed::next_number(),
            parked: Vec::new(),
            shut: Vec::new(),
            focus: cx.focus_handle(),
            menu: None,
            drawn: Vec::new(),
            strip: ScrollHandle::new(),
            hub: Hub::global(cx),
            reader: None,
            rename: None,
            badge: None,
            badge_gone: None,
            tick: None,
            landing: None,
            strip_at: Rc::default(),
            carried: None,
            dividing: None,
            room: Rc::default(),
        }
    }

    /// The size a terminal in a tab of its own starts at, in cells: the one it is drawn at a moment later. A shell that starts at
    /// another draws its prompt twice.
    fn grid(&self, window: &Window) -> (u16, u16) {
        let Some(room) = self.room.get() else { return (100, 30) };
        // What a window with a terminal has round it: its head, the line under it and the margins between.
        let (wide, high) = MARGINS;
        grid_size(room - size(px(wide), px(head::HEIGHT + head::FOOT + high)), cell_size(window))
    }

    pub fn pane(&self, id: EntityId) -> Option<&Pane> {
        self.panes.iter().find(|p| p.view.entity_id() == id)
    }

    /// The same, closed ones too.
    fn any_pane(&self, id: EntityId) -> Option<&Pane> {
        self.panes.iter().chain(&self.parked).find(|p| p.view.entity_id() == id)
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

    /// `half`: beside the one in front or under it, in half of its room; else as large as that one.
    fn start(&mut self, launch: Launch, history: &str, half: Option<Axis>, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        let name = format!("{}{}", session::prefix(), uuid::Uuid::new_v4());
        let (cols, rows) = self.front().map_or_else(|| self.grid(window), |p| p.view.read(cx).session().size());
        let less = |cells: u16, cell: Pixels| (((f32::from(cells) - tree::GAP / f32::from(cell)) / 2.0) as u16).max(2);
        let cell = cell_size(window);
        let (cols, rows) = match half {
            Some(Axis::Horizontal) => (less(cols, cell.width), rows),
            Some(Axis::Vertical) => (cols, less(rows, cell.height)),
            None => (cols, rows),
        };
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
        self.panes.push(Pane { view, brief: None, out_of: None, named: None, called: None, opened: Instant::now(), env: None, deleted: None, was_ai: false, said_end: false, ending: false, _events: events });
        id
    }

    fn on_terminal(&mut self, view: &Entity<TerminalView>, event: &TerminalEvent, window: &mut Window, cx: &mut Context<Self>) {
        let id = view.entity_id();
        match event {
            TerminalEvent::Ended if self.pane(id).is_some_and(|p| p.ending) => {}
            // Env edits over it that aren't saved keep its place until the user is done with them.
            TerminalEvent::Ended if self.env_dirty(id, cx) => {}
            TerminalEvent::Ended if self.pane(id).is_some_and(|p| p.deleted.is_some()) => cx.notify(),
            // A terminal that is a window's own stays with its end said, until it is closed; the rest goes, as in every terminal app.
            TerminalEvent::Ended => {
                outside::copy_gone(id, false, cx);
                if self.stays_ended(id, cx) {
                    self.say_end(id, cx);
                } else {
                    self.close(id, window, cx);
                }
            }
            TerminalEvent::ContextMenu(at) => self.terminal_menu(view.clone(), *at, window, cx),
            TerminalEvent::OpenFile { path, line, .. } => cx.emit(WorkspaceEvent::OpenFile(path.clone(), *line)),
            TerminalEvent::OpenLink(target) => crate::openlink::open(target, window, cx),
            TerminalEvent::SelectionChanged => self.show_selection(id, view.read(cx).selected_text(), cx),
            TerminalEvent::Copied(text) => self.copied(id, text, cx),
            TerminalEvent::Bell => crate::window::bell(window),
            TerminalEvent::Dropped => self.clicked(id, cx),
            TerminalEvent::Typed => {}
        }
    }

    /// Whether a terminal that ended stays: the Mac's window keeps the one it was opened for with "[chat ended]", in a split too, and the
    /// tabs and panes added to it go; Windows keeps a chat (one started with an AI) wherever it is, a plain terminal goes with its shell.
    fn stays_ended(&self, id: EntityId, cx: &App) -> bool {
        let Some(pane) = self.pane(id) else { return false };
        if cfg!(target_os = "macos") {
            self.own == Some(id)
        } else {
            pane.view.read(cx).session().launch().command.is_some()
        }
    }

    /// Says how it ended in the terminal itself, as main's window does, and lets the head say ENDED.
    fn say_end(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(pane) = self.pane_mut(id) else { return };
        if std::mem::replace(&mut pane.said_end, true) {
            return;
        }
        let line = t(if cfg!(target_os = "macos") || pane.was_ai { "chat.ended.chat" } else { "chat.ended.terminal" });
        pane.view.update(cx, |v, cx| v.note(&line, cx));
        cx.notify();
    }

    /// Opens a terminal in a tab of its own, after the last one or after the one in front.
    pub fn open(&mut self, launch: Launch, next: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        self.open_with_history(launch, "", next, window, cx)
    }

    pub fn open_with_history(&mut self, launch: Launch, history: &str, next: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<EntityId> {
        let id = self.start(launch, history, None, window, cx)?;
        let at = if next && !self.tabs.is_empty() { self.active + 1 } else { self.tabs.len() };
        self.insert_tab(at, Tab::terminal(id));
        self.select(at, window, cx);
        cx.emit(WorkspaceEvent::Changed);
        Some(id)
    }

    /// The tab in front stays the one in front, also when another comes before it.
    fn insert_tab(&mut self, at: usize, tab: Tab) {
        if tab.page.is_none() && self.tabs.iter().all(|t| t.page.is_some()) {
            self.own = tab.panes().first().copied();
        }
        if at <= self.active && !self.tabs.is_empty() {
            self.active += 1;
        }
        self.tabs.insert(at, tab);
    }

    fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<Self>) {
        self.env_away();
        let launch = shell_in(self.front_dir(cx));
        self.split_with(launch, axis, window, cx);
    }

    /// One more terminal beside the one in front.
    pub fn split_with(&mut self, launch: Launch, axis: Axis, window: &mut Window, cx: &mut Context<Self>) {
        let Some(front) = self.front().map(|p| p.view.entity_id()) else { return };
        let Some(new) = self.start(launch, "", Some(axis), window, cx) else { return };
        let tab = &mut self.tabs[self.active];
        let _ = tab.root.join(front, if axis == Axis::Horizontal { Side::Right } else { Side::Down }, Node::Leaf(new));
        tab.maximized = false;
        self.focus_pane(new, window, cx);
        cx.emit(WorkspaceEvent::Changed);
    }

    /// Takes a terminal off the screen and ends what runs in it. The last one of a window goes with it.
    pub fn close(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dashboard
            && let [pane] = &self.panes[..]
            && pane.view.entity_id() == id
        {
            return self.end_window(window, cx);
        }
        let pane = match self.parked.iter().position(|p| p.view.entity_id() == id) {
            Some(at) => {
                cx.emit(WorkspaceEvent::Changed);
                Some(self.parked.remove(at))
            }
            None => self.take_off(id, window, cx),
        };
        outside::copy_gone(id, true, cx);
        if let Some(pane) = pane {
            self.end_pane(&pane, cx);
        }
    }

    fn take_off(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> Option<Pane> {
        let at = self.panes.iter().position(|p| p.view.entity_id() == id)?;
        let pane = self.panes.remove(at);
        self.drop_reader(|over| over == id, cx);
        self.rename = self.rename.take().filter(|r| r.0 != id);
        self.lift(id);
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

    /// The tab the user picks. The one that is left shows all of its terminals again; the Mac's does so too when it is picked itself.
    pub fn select(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i < self.tabs.len() && (cfg!(target_os = "macos") || self.active != i) {
            self.whole(cx);
            self.env_away();
        }
        self.bring(i, window, cx);
    }

    /// The Mac: the terminals come in front of the env files again.
    pub(super) fn env_away(&mut self) {
        if cfg!(target_os = "macos") {
            self.panes.iter_mut().filter_map(|p| p.env.as_mut()).for_each(|e| e.away = true);
        }
    }

    /// The terminal that is alone over the others of its tab goes back among them.
    pub(super) fn whole(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| t.maximized) {
            tab.maximized = false;
            cx.notify();
        }
    }

    fn bring(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    /// The terminal of a tab that had the keys last, else its first.
    fn last_used(&self, tab: &Tab) -> EntityId {
        let here = tab.panes();
        self.used.iter().rev().find(|id| here.contains(id)).copied().unwrap_or(here[0])
    }

    fn use_now(&mut self, id: EntityId) {
        self.used.retain(|u| *u != id);
        self.used.push(id);
    }

    fn focus_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.front().map(|p| p.view.entity_id()) {
            self.use_now(id);
        }
        let page = self.tabs.get(self.active).and_then(|t| t.page.as_ref()).map(|p| p.focus(cx));
        let front = self.front().map(|p| {
            // What lies over a terminal has the keys: else they would go to the program under it.
            let reader = self.reader.as_ref().filter(|r| r.0 == p.view.entity_id()).map(|r| r.1.focus_handle(cx));
            reader.or_else(|| Some(p.env_shown()?.focus_handle(cx))).unwrap_or_else(|| p.view.focus_handle(cx))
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
        if !window.focus_was_yielded() && !ui::ask::is_open(window, cx) && !ui::layer::catch_focus(window, cx) {
            self.focus_front(window, cx);
        }
    }

    /// A click into a terminal of a split: it is the one in front now.
    fn clicked(&mut self, id: EntityId, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| t.page.is_none() && t.active != id) {
            tab.active = id;
            self.use_now(id);
            cx.emit(WorkspaceEvent::Front);
            cx.notify();
        }
    }

    /// Brings a terminal to the front, whichever tab it is in: one that is alone over the others gives way to it.
    pub fn focus_pane(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return };
        if self.active != i || self.tabs[i].active != id {
            self.whole(cx);
            self.env_away();
        }
        self.tabs[i].active = id;
        self.bring(i, window, cx);
    }

    /// The terminal whose session has this name.
    pub fn by_session(&self, name: &str, cx: &App) -> Option<EntityId> {
        self.panes.iter().chain(&self.parked).find(|p| p.view.read(cx).name == name).map(|p| p.view.entity_id())
    }

    /// Brings the terminal of this session to the front, from wherever it is. False: it is none of ours.
    pub fn show(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.by_session(name, cx) else { return false };
        if self.pane(id).is_some() {
            self.focus_pane(id, window, cx)
        } else if self.dashboard {
            self.reopen(id, cx)
        } else {
            self.unpark(id, window, cx)
        }
        true
    }

    /// The name a terminal has until a chat in it has one.
    pub fn call(&mut self, id: EntityId, name: String, cx: &mut Context<Self>) {
        if let Some(p) = self.pane_mut(id) {
            p.called = Some(name);
            cx.emit(WorkspaceEvent::Changed);
            cx.notify();
        }
    }

    pub fn set_brief(&mut self, id: EntityId, brief: Option<SessionBrief>, cx: &mut Context<Self>) {
        let own = self.own == Some(id);
        if let Some(p) = self.pane_mut(id)
            && p.brief != brief
        {
            p.brief = brief;
            p.was_ai |= p.brief.is_some();
            if let Some(b) = p.brief.as_ref().filter(|_| own && cfg!(target_os = "macos")) {
                p.called = Some(chat_name(b));
            }
            let agy = p.brief.as_ref().is_some_and(|b| worktrees::ai_name(b) == "Antigravity");
            p.view.update(cx, |v, _| v.agy = agy);
            cx.notify();
        }
    }

    fn brief(&self, id: EntityId) -> Option<&SessionBrief> {
        self.pane(id)?.brief.as_ref()
    }

    pub fn new_tab(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        // On the dashboard a new terminal asks for its folder; it opens in a window of its own.
        if self.dashboard {
            orbiterm_ui_overlay::open_picker(Default::default(), window, cx);
            return;
        }
        self.open(shell_in(self.front_dir(cx)), next, window, cx);
    }
}

impl Workspace {
    /// What a terminal nobody sees prints draws nothing, and an env view that isn't on screen leaves its file alone.
    fn show_only(&self, shown: &[EntityId], cx: &App) {
        let alone = self.tabs.get(self.active).filter(|t| t.maximized).map(|t| t.active);
        for p in self.panes.iter().chain(&self.parked) {
            let id = p.view.entity_id();
            let seen = shown.contains(&id) && alone.is_none_or(|a| a == id);
            p.view.read(cx).set_shown(seen);
            if let Some(env) = &p.env {
                env.files.read(cx).set_visible(seen && !env.away);
            }
        }
    }

    /// The clocks go on only while they are drawn: a window that isn't shown doesn't ask for the next second.
    fn keep_time(&mut self, shown: &[EntityId], window: &Window, cx: &mut Context<Self>) {
        let told = self.headed().map(|p| p.view.entity_id());
        let counts = shown.iter().chain(&told).any(|id| self.facts(*id, false, window, cx).is_some_and(|f| head::ticks(&f)));
        self.tick = counts.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(head::TICK).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
        });
    }

    fn keys(d: Div, cx: &mut Context<Self>) -> Div {
        d
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.new_tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &NewTabNext, window, cx| this.new_tab(true, window, cx)))
            // A click on a bar or a button leaves the keys with the terminal.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .capture_key_down(cx.listener(Self::esc_closes))
            .capture_key_up(|_, _, _| escape::key_up())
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
            .on_action(|_: &UndoClose, _, cx| cx.defer(desk::undo_close))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step_tab(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| this.step_tab(-1, window, cx)))
            .on_action(cx.listener(|this, _: &MoveTabLeft, _, cx| this.move_front_tab(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveTabRight, _, cx| this.move_front_tab(1, cx)))
            .on_action(cx.listener(|this, a: &SelectTab, window, cx| {
                // The home tab has no number.
                let home = usize::from(this.tabs.first().is_some_and(|t| t.page.as_ref().is_some_and(|p| p.key == HOME)));
                this.select(a.0 - 1 + home, window, cx);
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
                // The window's chat, as its head's button; with split panes the one with the keys.
                let split = this.tabs.get(this.active).is_some_and(|t| t.panes().len() > 1);
                if let Some(id) = if split { this.front() } else { this.headed() }.map(|p| p.view.entity_id()) {
                    this.copy_reply(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SpeedRead, window, cx| this.speed_key(window, cx)))
            .on_action(cx.listener(|this, _: &MaximizePane, window, cx| {
                let Some(tab) = this.tabs.get_mut(this.active) else { return };
                if tab.panes().len() > 1 {
                    tab.maximized = !tab.maximized;
                    cx.notify();
                } else if !this.dashboard {
                    native::fill(window, cx);
                }
            }))
    }

    fn drags(d: Div, cx: &mut Context<Self>) -> Div {
        d
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<DividerDrag>, _, cx| this.drag_divider(ev, cx)))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<TabDrag>, window, cx| {
                let (id, name) = (ev.drag(cx).0, ev.drag(cx).1.clone());
                this.carry(id, true, name, ev.event.position, window, cx);
            }))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<PaneDrag>, window, cx| {
                let (id, name) = (ev.drag(cx).0, ev.drag(cx).1.clone());
                this.carry(id, false, name, ev.event.position, window, cx);
            }))
            .capture_any_mouse_up(cx.listener(|this, ev: &MouseUpEvent, window, cx| this.let_go(ev.position, window, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, ev: &MouseUpEvent, window, cx| this.let_go(ev.position, window, cx)))
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.tabs.get(self.active).map(Tab::panes).unwrap_or_default();
        self.drawn.retain(|(id, _)| shown.contains(id));
        self.show_only(&shown, cx);
        let room = self.room.clone();
        let mut front = self.tabs.get(self.active).filter(|t| t.page.is_none()).and_then(|t| self.facts(t.active, true, window, cx));
        if let Some(f) = &mut front {
            f.width = window.viewport_size().width / window.rem_size();
        }
        let split = shown.len() > 1 && front.is_some();
        // With split panes the window keeps its head, as a window of today's app does: the panes have bars of their own under it.
        let told = front.as_ref().and_then(|f| Some(head::Facts { width: f.width, ..self.facts(self.headed()?.view.entity_id(), true, window, cx)? }));
        let foot = front.as_ref().zip(told.as_ref()).map(|(f, told)| self.foot(f, told, split, cx));
        let over = front.as_ref().zip(told.as_ref()).map(|(f, told)| {
            let head = head::head(told, f, !self.dashboard, !self.dashboard && self.tabs.len() > 1, split, window, cx);
            let note = if split && cfg!(windows) { None } else { Self::note(&f.session, f.width * ui::TEXT, cx) };
            div().flex_none().w_full().child(head).children(note)
        });
        let own = !self.dashboard && front.is_some();
        let tabs = own && self.tabs.len() > 1;
        let strip = tabs.then(|| self.tab_strip(window, cx));
        let page = self.tabs.get(self.active).is_some_and(|t| t.page.is_some());
        // Behind a page in the main window is that window's own ground (`ui::screen::ground`).
        let ground = match page {
            true => (!self.dashboard).then_some("bg"),
            false => (!orbiterm_term::terminal::see_through(window, cx)).then_some("code-bg"),
        };
        self.keep_time(&shown, window, cx);
        // Over the terminals: under the head, or under the tabs.
        let gap = match cfg!(windows) {
            true => if own && split { 6.0 } else { 0.0 },
            false => if tabs { 5.0 } else if own { 6.0 } else { 0.0 },
        };
        let stage = self.stage(&shown, gap + if tabs { strip::ABOVE + self.strip_high() } else { 0.0 }, window, cx);
        div()
            // A terminal has a selection of its own.
            .text_selectable(page)
            .track_focus(&self.focus)
            .key_context(if shown.len() > 1 { "Workspace tabs split" } else if self.tabs.len() > 1 { "Workspace tabs" } else { "Workspace" })
            .size_full()
            .flex()
            .flex_col()
            .map(|d| Self::keys(d, cx))
            .map(|d| Self::drags(d, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .when_some(ground, |d, name| d.bg(c(name)))
                    .children(over)
                    .children(strip)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .pt(px(gap))
                            .when(!cfg!(windows) && own, |d| d.pl(px(14.0)).pr(px(6.0)).pb(px(4.0)))
                            .child(stage)
                            .child(canvas(move |b, _, _| room.set(Some(b.size)), |_, _, _, _| {}).absolute().inset_0()),
                    ),
            )
            .children(foot)
            // With one tab there is no bar to show it in: the header takes what is dragged here.
            .when(self.tabs.len() == 1 && matches!(self.landing, Some(Landing::Tabs(_))), |d| {
                d.child(body::landing_frame().top_0().left_0().w_full().h(px(head::HEIGHT)))
            })
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}
