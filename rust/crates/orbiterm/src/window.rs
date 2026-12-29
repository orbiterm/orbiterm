//! The main window: the top bar, the chats on the left, the terminals in the middle.

use crate::activity::Activity;
use crate::chats::{ChatsEvent, ChatsView};
use crate::cleanup;
use crate::desk::{self, Desk, DeskEvent};
use crate::home::{Home, Ticker};
use crate::home::layout::Layout;
use crate::hub::{Hub, HubEvent, Shell};
use crate::{look, native, outside};
use crate::pages::{Frame, Handle};
use crate::restore::{self, Keeper};
use crate::top::{self, TopBar};
use crate::ui::scope::cpx;
use crate::ui::{self, ask, ask::Kind, c, ca, em, fmt, mono};
use crate::workspace::{Workspace, shell_in};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{paths, proc, t, tp};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::launch::{self, AccountPick, Hosting, OpenFacts, OpenPlan};
use orbiterm_model::streamer;
use orbiterm_model::trash::Roots;
use orbiterm_term::session::{self, Launch};
use orbiterm_ui::{modes, party};
use orbiterm_ui_messages::banner::RequestBanner;
use orbiterm_ui_messages::store::Messages;
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

actions!(app, [ToggleChats, BiggerText, SmallerText, DefaultText]);

/// How long the window's edge stays red when a chat begins to need the user.
const EDGE: Duration = Duration::from_millis(1300);

/// The main window, for the screens that ask something of it.
struct Main(WeakEntity<MainWindow>);
impl Global for Main {}

/// Something for the main window to do, whichever window asks. From another one it comes to the front for it.
pub fn with_main(window: &mut Window, cx: &mut App, f: impl FnOnce(&mut MainWindow, &mut Window, &mut Context<MainWindow>) + 'static) {
    let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) else { return };
    let handle = main.read(cx).handle;
    if handle == window.window_handle() {
        return main.update(cx, |w, cx| f(w, window, cx));
    }
    in_main(cx, move |window, cx| main.update(cx, |w, cx| f(w, window, cx)));
}

/// The same without bringing it to the front: what it does shows in another window.
fn behind(window: &mut Window, cx: &mut App, f: impl FnOnce(&mut MainWindow, &mut Window, &mut Context<MainWindow>) + 'static) {
    let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) else { return };
    if main.read(cx).handle == window.window_handle() {
        return main.update(cx, |w, cx| f(w, window, cx));
    }
    quietly(cx, move |window, cx| main.update(cx, |w, cx| f(w, window, cx)));
}

fn place_file() -> PathBuf {
    paths::data().join("window.json")
}

/// Where the main window was when the app was last used.
pub fn last_place(cx: &App) -> WindowBounds {
    let saved: Value = std::fs::read(place_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).or_else(|| older_place(cx)).unwrap_or_default();
    let bounds = desk::placed(&saved["bounds"], cx).unwrap_or_else(|| Bounds::centered(None, size(px(1240.0), px(780.0)), cx));
    match saved["state"].as_str() {
        Some("full") => WindowBounds::Fullscreen(bounds),
        Some("max") => WindowBounds::Maximized(bounds),
        _ => WindowBounds::Windowed(bounds),
    }
}

/// Where the older app's dashboard was, as `write_place` would have kept it. The Mac's text has the place from below and the
/// screen's own after it; Windows' has names.
fn older_place(cx: &App) -> Option<Value> {
    let kept = orbiterm_base::prefs::get(orbiterm_model::import::PLACE)?;
    let [x, y, w, h] = match kept.as_str() {
        Some(text) => {
            let n: Vec<f64> = text.split_whitespace().take(4).filter_map(|n| n.parse().ok()).collect();
            let [x, y, w, h] = n[..] else { return None };
            [x, f64::from(f32::from(cx.primary_display()?.bounds().size.height)) - y - h, w, h]
        }
        None => {
            let n = |k: &str| kept[k].as_f64();
            [n("x")?, n("y")?, n("width")?, n("height")?]
        }
    };
    let b = desk::placed(&json!([x, y, w, h]), cx)?;
    Some(json!({ "bounds": desk::numbers(desk::whole_near(b, b.center(), cx)), "state": if kept["maximized"] == true { "max" } else { "" } }))
}

fn write_place(place: WindowBounds) {
    let state = match place {
        WindowBounds::Fullscreen(_) => "full",
        WindowBounds::Maximized(_) => "max",
        WindowBounds::Windowed(_) => "",
    };
    let text = json!({ "bounds": desk::numbers(place.get_bounds()), "state": state }).to_string();
    if let Err(e) = paths::write_private(&place_file(), text.as_bytes()) {
        tracing::warn!("cannot keep the window's place: {e}");
    }
}

/// The main window in front, for the Dock's icon and the menus.
pub fn show_main(cx: &mut App) {
    if let Some(handle) = main_window(cx) {
        let _ = handle.update(cx, |_, window, cx| come_up(window, true, cx));
        if cfg!(windows) {
            crate::watch::number(cx);
        }
    }
}

/// To the front with the keys (and the app with it), also from where `close_main` put it.
pub fn come_up(window: &Window, app: bool, cx: &App) {
    if cfg!(windows) && !window.is_visible() && std::env::var_os("ORBITERM_HIDDEN").is_none() {
        native::away(window, false);
    }
    native::to_front(window, app, cx);
}

/// Something of the main window's, which comes to the front for it.
pub fn in_main(cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        show_main(cx);
        if let Some(main) = main_window(cx) {
            let _ = main.update(cx, |_, window, cx| act(window, cx));
        }
    });
}

/// The saved chats in the main window's list, folded or shown (the settings that follow the account).
pub fn fold_chats(on: bool, cx: &mut App) {
    if let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) {
        let chats = main.read(cx).chats.clone();
        chats.update(cx, |v, cx| v.fold_saved(on, cx));
    }
}

/// One folder of the saved chats, folded or opened.
pub fn fold_folder(key: &str, cx: &mut App) {
    if let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) {
        let chats = main.read(cx).chats.clone();
        chats.update(cx, |v, cx| v.fold_folder(key, cx));
    }
}

/// The main window's tabs.
pub fn main_workspace(cx: &App) -> Option<Entity<Workspace>> {
    Some(cx.try_global::<Main>()?.0.upgrade()?.read(cx).workspace.clone())
}

/// The env panel started: the chats list shows its row.
pub fn follow_envs(cx: &mut App) {
    if let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) {
        let chats = main.read(cx).chats.clone();
        chats.update(cx, |v, cx| v.follow_envs(cx));
    }
}

/// Something for the main window that doesn't bring it to the front.
pub fn quietly(cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        if let Some(main) = main_window(cx) {
            let _ = main.update(cx, |_, window, cx| act(window, cx));
        }
    });
}

/// A file of the user's, in the app's editor. `terminal`: it was clicked in one, not chosen in a repo.
fn open_file(path: &Path, line: Option<u32>, terminal: bool, window: &mut Window, cx: &mut App) {
    let cwd = path.parent().unwrap_or(path).to_string_lossy();
    orbiterm_ui_git::fileedit::open_file(&path.to_string_lossy(), line, &[], terminal, &cwd, window, cx);
}

/// The bell of a terminal in `window`: the system's beep, and on Windows (at most once a second, as a program spilling bells
/// would be heard otherwise) the window's taskbar button flashes while another window has the keys.
pub fn bell(window: &Window) {
    if cfg!(windows) {
        thread_local!(static LAST: Cell<Option<Instant>> = const { Cell::new(None) });
        if LAST.get().is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return;
        }
        LAST.set(Some(Instant::now()));
        if !window.is_window_active() {
            native::attend(Some(window));
        }
    }
    native::beep();
}

/// ⌘F outside a terminal: the search of the chats, on Friends the search of the friends. False: the screen in front has a
/// search of its own.
pub fn find(cx: &mut App) -> bool {
    let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) else { return false };
    let this = main.read(cx);
    if cx.active_window().is_some_and(|w| w != this.handle) {
        return false;
    }
    match this.workspace.read(cx).front_page().as_deref() {
        None | Some(crate::workspace::HOME) => {
            let chats = this.chats.clone();
            in_main(cx, move |window, cx| {
                if !ui::layer::has_sheet(window, cx) {
                    chats.update(cx, |c, cx| c.find(window, cx));
                }
            });
        }
        Some("friends") => {
            let page = this.workspace.read(cx).page("friends").and_then(|p| p.view.downcast::<orbiterm_ui_messages::friends::FriendsPage>().ok());
            in_main(cx, move |window, cx| _ = page.map(|p| p.update(cx, |p, cx| p.find(window, cx))));
        }
        _ => return false,
    }
    true
}

/// A chat that runs in another app's terminal, brought to the front there. False: it runs in ours, in another Orbiterm, or
/// not at all.
pub fn show_outside(id: &str, cx: &mut App) -> bool {
    let brief = Hub::global(cx).read(cx).chats.briefs.get(id).filter(|b| b.live && b.tab.is_none()).cloned();
    let Some(pid) = brief.and_then(|b| b.pid).filter(|pid| session::hosting(*pid).is_none() && other_orbiterm(*pid).is_none()) else { return false };
    outside::show(pid);
    true
}

/// Whether the main window is on the screen.
pub fn shown(cx: &mut App) -> bool {
    main_window(cx).is_some_and(|h| h.update(cx, |_, window, _| window.is_visible()).unwrap_or(false))
}

/// Windows: whether the main window was closed (`close_main`). Minimised it isn't, though GPUI doesn't call it visible then; nor
/// is the one of a hidden run.
fn put_away(cx: &mut App) -> bool {
    std::env::var_os("ORBITERM_HIDDEN").is_none()
        && main_window(cx).is_some_and(|h| h.update(cx, |_, window, _| !window.is_visible() && !native::minimized(window)).unwrap_or(false))
}

/// Closing the main window. It only goes from the screen, and the chats go on: the Mac's Dock icon brings it back, on Windows starting
/// the app again. With no chat or terminal left there is nothing Windows would keep it for: it quits.
pub fn close_main(window: &mut Window, cx: &mut App) {
    if cfg!(target_os = "macos") {
        return native::away(window, true);
    }
    cx.defer(|cx| {
        if desk::idle(cx) {
            return crate::quit::quit(false, cx);
        }
        // Windows takes the windows it owns along.
        crate::ride::release_all(cx);
        quietly(cx, |window, cx| {
            native::away(window, true);
            cx.defer(crate::watch::number);
        });
    });
}

/// Where a window's header starts, to leave the Mac's traffic lights their place (main puts them 78 points in).
pub fn title_left(window: &Window) -> Pixels {
    if cfg!(target_os = "macos") && !window.is_fullscreen() { px(78.0) } else { px(10.0) }
}

/// What the Windows buttons take at the right end.
pub fn title_right() -> Pixels {
    if cfg!(windows) { px(3.0 * ui::caption::WIDTH + 6.0) } else { px(10.0) }
}

/// The bar at the top of a window that holds it: it moves the window, a double click enlarges it.
pub fn window_title_bar(id: &'static str, window: &Window) -> Stateful<Div> {
    let left = if cfg!(target_os = "macos") && !window.is_fullscreen() { px(78.0) } else { px(10.0) };
    // The window's own buttons go after it (`caption::with_buttons`), so it has the row's rest, at the row's height.
    div()
        .id(id)
        .h_full()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .pl(left)
        .pr(px(10.0))
        .border_b_1()
        .border_color(ui::line())
        .bg(c("panel"))
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, _| {
            if ev.click_count == 2 { window.titlebar_double_click() } else { window.start_window_move() }
        })
}

/// The same from where no window is at hand.
pub fn with_main_app(cx: &mut App, f: impl FnOnce(&mut MainWindow, &mut Context<MainWindow>)) {
    if let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) {
        main.update(cx, f);
    }
}

pub fn main_window(cx: &App) -> Option<AnyWindowHandle> {
    let main = cx.try_global::<Main>()?.0.upgrade()?;
    Some(main.read(cx).handle)
}

/// What a restart would cut off for good: AI chats at work or waiting for the user, one that can't be resumed, and jobs in the
/// plain terminals. The session host's terminals (Windows) outlive a restart.
pub fn interrupted(cx: &mut App) -> Vec<String> {
    let hub = Hub::global(cx);
    // In the background the hub looks at the plain terminals only when the engine has news.
    hub.update(cx, |hub, cx| hub.look_at_shells(cx));
    let hub = hub.read(cx);
    let mut live: Vec<String> = session::live().iter().filter(|s| !s.in_host()).map(|s| s.name()).collect();
    live.sort();
    let one = |name: String| {
        let Some(b) = hub.brief_in(&name) else {
            return hub.chats.terminals.iter().find(|t| t.id == name).map(|t| t.job.clone()).filter(|job| !job.is_empty());
        };
        let what = fmt::clip(if b.title.is_empty() { &b.name } else { &b.title }, 40);
        let key = match b.status.as_str() {
            "idle" if b.id.starts_with("ai:") && b.conv_id.is_none() => "window.restart.noResume",
            "idle" => return None,
            "waiting" => "window.restart.waiting",
            _ => "window.restart.working",
        };
        Some(tp(key, &[("what", &what)]))
    };
    live.into_iter().filter_map(one).collect()
}

/// What the screens reach of this window. They ask while something of theirs is being updated, so the answer waits its turn
/// where it changes the window itself.
struct Tabs(WeakEntity<Workspace>);

impl Tabs {
    fn with<R>(&self, cx: &mut App, f: impl FnOnce(&mut Workspace, &mut Context<Workspace>) -> R) -> Option<R> {
        self.0.update(cx, f).ok()
    }
}

impl Frame for Tabs {
    fn show_page(&self, key: &str, window: &mut Window, cx: &mut App) -> bool {
        self.with(cx, |w, cx| w.show_page(key, window, cx)).unwrap_or(false)
    }

    fn open_page(&self, page: Handle, window: &mut Window, cx: &mut App) {
        self.with(cx, |w, cx| w.open_page(page, window, cx));
    }

    fn drop_page(&self, key: &str, window: &mut Window, cx: &mut App) {
        self.with(cx, |w, cx| w.drop_page(key, window, cx));
    }

    fn front_page(&self, cx: &App) -> Option<SharedString> {
        self.0.upgrade()?.read(cx).front_page()
    }

    fn open_chat(&self, id: &str, window: &mut Window, cx: &mut App) {
        let id = id.to_owned();
        window.defer(cx, move |window, cx| behind(window, cx, move |w, window, cx| w.open_chat(&id, false, window, cx)));
    }

    fn open_terminal(&self, cwd: &Path, command: Option<Vec<String>>, _: &mut Window, cx: &mut App) {
        let cwd = cwd.to_path_buf();
        cx.defer(move |cx| _ = desk::start(Launch { command, ..shell_in(cwd) }, cx));
    }

    fn front_dir(&self, cx: &App) -> PathBuf {
        self.0.upgrade().map_or_else(|| paths::home().to_path_buf(), |w| w.read(cx).front_dir(cx))
    }

    fn open_file(&self, path: &Path, window: &mut Window, cx: &mut App) {
        open_file(path, None, true, window, cx);
    }
}

/// The line between the chats and the tabs.
struct ChatsLine;
impl Render for ChatsLine {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub struct MainWindow {
    pub workspace: Entity<Workspace>,
    chats: Entity<ChatsView>,
    top: Entity<TopBar>,
    activity: Entity<Activity>,
    ticker: Entity<Ticker>,
    layout: Entity<Layout>,
    hub: Entity<Hub>,
    desk: Entity<Desk>,
    handle: AnyWindowHandle,
    keeper: Keeper,
    /// The window was moved or sized: its place is written down once it rests.
    moved: Option<Task<()>>,
    /// A sheet or a question is over it: the windows above it stepped aside.
    covered: bool,
    /// Somebody asks to be friends, under the top bar.
    request: Entity<RequestBanner>,
    title: String,
    /// The window's edge is red for a moment: a chat began to need the user. Which time it is, and what ends it.
    edge: Option<(usize, Task<()>)>,
    /// Where the workspace was drawn last.
    room: std::rc::Rc<Cell<Bounds<Pixels>>>,
    _subs: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let workspace = cx.new(|cx| {
            let mut w = Workspace::new(cx);
            w.dashboard = true;
            w
        });
        let chats = cx.new(|cx| ChatsView::new(window, cx));
        crate::pages::set_frame(std::rc::Rc::new(Tabs(workspace.downgrade())), cx);
        cx.set_global(Main(cx.weak_entity()));
        let (top, activity) = (cx.new(|cx| TopBar::new(window, cx)), cx.new(|cx| Activity::new(&workspace, cx)));
        let ticker = cx.new(|cx| Ticker::new(hub.clone(), cx));
        let layout = Layout::global(cx);
        let desk = Desk::global(cx);
        desk.update(cx, |d, cx| d.add(&workspace, window, cx));
        window.on_window_should_close(cx, |window, cx| {
            close_main(window, cx);
            false
        });
        window.focus(&workspace.focus_handle(cx), cx);
        window.defer(cx, |window, cx| crate::ride::init(window, cx));
        Home::open(window, cx);
        let request = cx.new(|cx| RequestBanner::new(Messages::init(cx), cx));
        let subs = vec![
            // The friends page has the requests itself.
            cx.observe(&workspace, |this, w, cx| {
                let here = w.read(cx).front_page().is_some_and(|p| p == "friends");
                this.request.update(cx, |r, cx| r.set_friends(here, cx));
            }),
            cx.subscribe(&desk, |this, _, event: &DeskEvent, cx| match event {
                DeskEvent::Changed => {
                    this.tell_shells(cx);
                    this.keep(cx);
                    // Windows: closed before, and now the last chat went too.
                    if cfg!(windows) && !crate::quit::going() {
                        cx.defer(|cx| if put_away(cx) && desk::idle(cx) { crate::quit::quit(false, cx) });
                    }
                }
                DeskEvent::OpenFile(path, line) => {
                    let (path, line) = (path.clone(), *line);
                    in_main(cx, move |window, cx| open_file(&path, line, true, window, cx));
                }
            }),
            cx.subscribe(&hub, |this, _, event: &HubEvent, cx| match event {
                HubEvent::State => {
                    if cx.active_window().is_some() {
                        orbiterm_ui_git::look_for_badge(cx);
                    }
                    this.name_tabs(cx);
                    this.tell_shells(cx);
                    this.keep(cx);
                    this.name_window(cx);
                }
                HubEvent::Needs => this.flash_edge(cx),
                HubEvent::Renamed(chat) => {
                    for w in this.desk.read(cx).workspaces() {
                        w.update(cx, |w, cx| w.chat_renamed(chat, cx));
                    }
                }
                _ => {}
            }),
            cx.subscribe_in(&chats, window, Self::on_chats),
            cx.observe(&layout, |_, _, cx| cx.notify()),
            cx.on_focus_lost(window, |this, window, cx| this.workspace.update(cx, |w, cx| w.catch_focus(window, cx))),
            cx.observe_window_activation(window, |_, window, cx| {
                if window.is_window_active() {
                    orbiterm_ui_messages::chat_window::set_main(window, cx);
                    cx.defer(crate::ride::rejoin);
                }
                orbiterm_mascot::main_moved(cx);
                crate::joins::looked_at(cx);
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                orbiterm_mascot::main_moved(cx);
                if cfg!(target_os = "macos") {
                    cx.defer(crate::ride::rejoin);
                }
                let place = native::kept_place(window);
                this.moved = Some(cx.background_spawn({
                    let rest = cx.background_executor().timer(Duration::from_secs(1));
                    async move {
                        rest.await;
                        write_place(place);
                    }
                }));
            }),
        ];
        let this = cx.weak_entity();
        let handle = window.window_handle();
        window.defer(cx, move |_, cx| {
            restore::read(cx, move |restored, tabs, cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        // What it leaves out must be known before the first word of it is written down.
                        let lost = this.workspace.update(cx, |w, cx| w.restore(restored, tabs, window, cx));
                        this.keeper.begin(lost);
                    });
                });
            });
        });
        MainWindow { workspace, chats, top, activity, ticker, layout, hub, desk, handle, keeper: Keeper::default(), title: String::new(), edge: None, moved: None, covered: false, request, room: Default::default(), _subs: subs }
    }

    fn flash_edge(&mut self, cx: &mut Context<Self>) {
        let time = self.edge.as_ref().map_or(0, |(n, _)| n + 1);
        let over = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EDGE).await;
            let _ = this.update(cx, |this, cx| {
                this.edge = None;
                cx.notify();
            });
        });
        self.edge = Some((time, over));
        cx.notify();
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        self.keeper.keep(&self.desk, &self.hub, cx);
    }

    /// The app quits: what comes back is written down, or forgotten.
    pub fn leave(&mut self, back: restore::Back, cx: &mut Context<Self>) {
        self.keeper.leave(back, &self.desk, &self.hub, cx);
    }

    /// The engine and the chats list learn which terminals the app has.
    fn tell_shells(&mut self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        let all = desk.workspaces();
        let shell = |p: &crate::workspace::Pane, shown: bool| {
            let s = p.view.read(cx).session();
            Shell { name: s.name(), pid: s.pid(), cwd: s.cwd().to_string_lossy().into_owned(), shown }
        };
        let shells = all.iter().map(|w| w.read(cx)).flat_map(|w| w.panes.iter().map(|p| shell(p, true)).chain(w.parked.iter().map(|p| shell(p, false)))).collect();
        let front = desk.front(cx).and_then(|w| w.read(cx).front().map(|p| p.view.read(cx).session().name()));
        self.hub.update(cx, |hub, cx| hub.set_shells(shells, front, cx));
    }

    /// Each tab's name and status from the AI in it.
    fn name_tabs(&mut self, cx: &mut Context<Self>) {
        for workspace in self.desk.read(cx).workspaces() {
            let (hub, w) = (self.hub.read(cx), workspace.read(cx));
            let briefs: Vec<_> = w.panes.iter().chain(&w.parked).map(|p| (p.view.entity_id(), hub.brief_in(&p.view.read(cx).session().name()).cloned())).collect();
            workspace.update(cx, |w, cx| {
                for (id, brief) in briefs {
                    w.set_brief(id, brief, cx);
                }
            });
        }
    }

    fn on_chats(&mut self, _: &Entity<ChatsView>, event: &ChatsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // Party mode's made-up sessions have no terminal: their red button takes them off the show.
            ChatsEvent::Open { id, .. } if party::is_show(id) => {}
            ChatsEvent::EndSession(id) if party::is_show(id) => self.hub.update(cx, |hub, cx| hub.end_show(id, cx)),
            ChatsEvent::Open { id, fork } => self.open_chat(id, *fork, window, cx),
            ChatsEvent::ShowTerminal(name) => {
                desk::show(name, window, cx);
            }
            ChatsEvent::EndTerminal(name) => self.end_terminal(name.clone(), window, cx),
            ChatsEvent::NewTerminal(cwd) => {
                self.start(cwd, None, &AccountPick::Rule, window, cx);
            }
            ChatsEvent::OpenFolder => self.pick_folder(window, cx),
            ChatsEvent::EndSession(id) => self.ask_end(id.clone(), window, cx),
            ChatsEvent::Delete(ids) => self.ask_delete(ids, window, cx),
        }
    }

    /// A new terminal in a folder, with an AI's command line (Claude's as what follows `claude`): the name of the session it runs in.
    pub fn start(&mut self, cwd: &str, args: Option<Vec<String>>, account: &AccountPick, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        if let Some((title, text)) = launch::folder_problem(cwd) {
            come_up(window, false, cx);
            ask::say(title, text, window, cx);
            return None;
        }
        let account = launch::account_for(account, args.as_deref().unwrap_or_default(), cwd);
        let command = args.map(|a| if launch::is_other_ai(&a) { a } else { std::iter::once("claude".to_owned()).chain(a).collect() });
        let dir = account.and_then(|id| ClaudeAccounts::account(Some(&id))).and_then(|a| a.env_dir().map(PathBuf::from));
        let launch = Launch { cwd: cwd.into(), command, account_dir: dir };
        desk::start(launch, cx)
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(t("dialog.openFolder.prompt").into()), title: Some(t("dialog.openFolder.title").into()), message: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let cwd = path.to_string_lossy().into_owned();
            let _ = this.update_in(cx, |this, window, cx| {
                this.hub.update(cx, |hub, cx| hub.edit(cx, |m| m.pin(&cwd)));
                this.start(&cwd, None, &AccountPick::Rule, window, cx);
            });
        })
        .detach();
    }

    /// The window's title, for the window lists: how many chats need the user, or wait for the next prompt.
    fn name_window(&mut self, cx: &mut Context<Self>) {
        let status = |s: &str| self.hub.read(cx).sessions().iter().filter(|x| x.status == s).count();
        let (needs, turns) = (status("waiting"), status("idle"));
        let title = match needs + turns {
            0 => "Orbiterm".to_owned(),
            _ if needs > 0 => tp("app.title.need", &[("n", &needs.to_string())]),
            n => tp("app.title.turn", &[("n", &n.to_string())]),
        };
        if self.title != title {
            self.title.clone_from(&title);
            let handle = self.handle;
            cx.defer(move |cx| _ = handle.update(cx, |_, window, _| window.set_window_title(&title)));
        }
    }

    /// A chat of the list: shown where it runs, else resumed in a new terminal.
    pub fn open_chat(&mut self, id: &str, fork: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Another AI has no conversation to take over from its terminal: that comes to the front.
        if !fork && id.starts_with("ai:") && show_outside(id, cx) {
            return;
        }
        let model = &self.hub.read(cx).chats;
        let brief = model.briefs.get(id).cloned();
        let live = model.briefs.values().find(|b| b.live && b.conv_id.as_deref() == Some(id)).cloned();
        let item = model.items.iter().find(|i| i.id == id).cloned();
        let running = live.as_ref().or(brief.as_ref()).filter(|b| b.live);
        let own = running.and_then(|b| b.tab.clone().or_else(|| b.pid.and_then(session::hosting).map(|s| s.name())));
        let hosting = match (&own, running.and_then(|b| b.pid)) {
            (Some(name), _) if desk::has(name, cx) => Hosting::Shown,
            (None, Some(pid)) if other_orbiterm(pid).is_some() => Hosting::OtherBuildOwn,
            _ => Hosting::Elsewhere,
        };
        let cwd = item.as_ref().map(|i| &i.cwd).filter(|c| !c.is_empty()).or(running.map(|b| &b.cwd)).cloned().unwrap_or_default();
        let facts = OpenFacts { hosting, window_open: false, cwd_exists: std::path::Path::new(&cwd).is_dir(), answer: None };
        let plan = launch::plan_open(id, fork, item.as_ref(), brief.as_ref(), live.as_ref(), &facts);
        self.follow(plan, own, running.and_then(|b| b.pid), window, cx);
    }

    fn follow(&mut self, plan: OpenPlan, own: Option<String>, pid: Option<i32>, window: &mut Window, cx: &mut Context<Self>) {
        match plan {
            OpenPlan::Nothing => {}
            OpenPlan::Show { .. } | OpenPlan::ReopenParked | OpenPlan::Attach { .. } => {
                if let Some(name) = own {
                    desk::show(&name, window, cx);
                }
            }
            OpenPlan::Start { cwd, args, account, origin_pid, .. } => {
                let from = origin_pid.and_then(outside::original);
                if let (Some(name), Some(from)) = (self.start(&cwd, Some(args), &account, window, cx), from)
                    && let Some(view) = desk::view_of(&name, cx)
                {
                    outside::copied(view.entity_id(), from, cx);
                }
            }
            OpenPlan::FolderMissing { text, .. } => {
                come_up(window, false, cx);
                ask::say(t("dialog.projectFolderNotFound"), text, window, cx);
            }
            OpenPlan::OtherApp { title, pid } => {
                come_up(window, false, cx);
                let owner = other_orbiterm(pid).unwrap_or_else(|| "Orbiterm".into());
                let buttons = vec![(t("dialog.otherApp.show"), Kind::Main), (t("common.cancel"), Kind::Plain)];
                ask::ask(tp("dialog.otherApp.title", &[("title", &title), ("owner", &owner)]), t("dialog.otherApp.body"), buttons, window, cx, move |answer, _, _| {
                    if answer == Some(0) {
                        outside::show(pid);
                    }
                });
            }
            OpenPlan::AskElsewhere { title, busy, move_start, copy } => {
                come_up(window, false, cx);
                let (text, _) = launch::elsewhere_text(busy);
                let labels = launch::elsewhere_buttons(busy);
                let buttons = labels.into_iter().enumerate().map(|(i, l)| (l, if i == 0 { Kind::Main } else { Kind::Plain })).collect();
                let this = cx.weak_entity();
                ask::ask(tp("dialog.elsewhere.title", &[("title", &title)]), text, buttons, window, cx, move |answer, window, cx| {
                    let answer = answer.map_or("cancel", |i| launch::elsewhere_answer(busy, i));
                    let _ = this.update(cx, |this, cx| match (answer, move_start, pid) {
                        ("move", Some(start), Some(pid)) => this.take_over(pid, *start, *copy, window, cx),
                        ("copy", ..) => this.follow(*copy, None, None, window, cx),
                        _ => {}
                    });
                });
            }
        }
    }

    /// A chat that runs in another terminal goes on here: its Claude is asked to end first, so two never write to one
    /// conversation.
    fn take_over(&mut self, pid: i32, start: OpenPlan, copy: OpenPlan, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let ended = cx
                .background_spawn(async move {
                    let seen = proc::seen(pid);
                    proc::end_one(pid, false);
                    for step in 0..40 {
                        if !seen.as_ref().is_some_and(proc::Seen::alive) {
                            std::thread::sleep(Duration::from_millis(300));
                            return true;
                        }
                        if step == 15 {
                            proc::end_one(pid, false);
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    false
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if ended {
                    return this.follow(start, None, None, window, cx);
                }
                let me = cx.weak_entity();
                let buttons = vec![(t("dialog.elsewhere.copy"), Kind::Main), (t("common.cancel"), Kind::Plain)];
                ask::ask(t("dialog.elsewhere.failed"), t("dialog.elsewhere.failed.body"), buttons, window, cx, move |answer, window, cx| {
                    if answer == Some(0) {
                        let _ = me.update(cx, |this, cx| this.follow(copy, None, None, window, cx));
                    }
                });
            });
        })
        .detach();
    }

    fn end_terminal(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let runs = session::named(&name).and_then(|s| s.pid()).is_some_and(|p| !proc::children(p).is_empty());
        let end = move |window: &mut Window, cx: &mut App| {
            desk::with(&name, window, cx, |w, id, window, cx| _ = w.close_at(id, window, cx));
        };
        if runs {
            ask::confirm(t("chat.endTerminal.title"), t("chat.runsStops"), t("chat.endTerminal.ok"), window, cx, end);
        } else {
            end(window, cx);
        }
    }

    /// The red light of a card: a session that has ended leaves the list, a live one is asked about.
    fn ask_end(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let Some(s) = hub.sessions().iter().find(|s| s.id == id) else { return };
        if !s.live {
            return hub.engine.dismiss(&id, None);
        }
        let own = s.host.as_deref() == Some("app");
        let tty = s.tty.as_deref().map(|t| format!(" ({})", t.replace("/dev/", ""))).unwrap_or_default();
        let place = if own { t("app.end.where.win") } else { tp("app.end.where.term", &[("tty", &tty)]) };
        let busy = match s.status.as_str() {
            "busy" => t("app.end.busy"),
            "waiting" => t("app.end.waiting"),
            _ => String::new(),
        };
        let (name, called) = if modes::names_on() { (modes::name(&s.name), streamer::fake("title", &s.title)) } else { (s.name.clone(), s.title.clone()) };
        let title = tp("app.end.title", &[("name", &fmt::clip(if called.is_empty() { &name } else { &called }, 60))]);
        let terminal = hub.chats.briefs.get(&id).and_then(|b| b.tab.clone());
        let copied = terminal.and_then(|name| desk::view_of(&name, cx)).and_then(|view| crate::workspace::copied_text(&[view.entity_id()], cx));
        let text = copied.unwrap_or_else(|| tp("app.end.text", &[("where", &place), ("busy", &busy)]));
        let this = cx.weak_entity();
        ask::confirm(title, text, t("app.end.ok"), window, cx, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.end_session(&id, window, cx));
        });
    }

    fn chats_line(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("chats-line")
            .group("chats-line")
            .flex_none()
            .w(cpx(8.0))
            .h_full()
            .px(cpx(3.0))
            .cursor_col_resize()
            .tooltip(ui::tip(format!("{} · {}", t("layout.grid.sess"), t("layout.grid.reset"))))
            .on_drag(ChatsLine, |_, _, _, cx| cx.new(|_| ChatsLine))
            .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                if ev.click_count() == 2 {
                    let screen = window.viewport_size();
                    this.layout.update(cx, |l, cx| l.set_chats_width(None, screen, cx));
                }
            }))
            .child(div().size_full().bg(ca("accent", 0.75)).invisible().group_hover("chats-line", |s| s.visible()))
    }

    fn end_session(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let brief = self.hub.read(cx).chats.briefs.get(id).filter(|b| b.live).cloned();
        let pid = brief.as_ref().and_then(|b| b.pid);
        let own = brief.as_ref().and_then(|b| b.tab.clone());
        let mut ended = true;
        if own.is_some_and(|name| desk::with(&name, window, cx, |w, id, window, cx| ended = w.close_at(id, window, cx))) {
            if !ended {
                return;
            }
        } else if let Some(pid) = pid {
            // Another AI ends with all it started: Codex's launcher left its own program running.
            let all: Vec<i32> = if id.starts_with("ai:") { proc::descendants(pid, 6).into_iter().rev().chain([pid]).collect() } else { vec![pid] };
            for p in all {
                proc::end_one(p, false);
            }
        }
        self.hub.read(cx).engine.dismiss(id, pid);
    }

    /// Chats to the trash, where they stay 30 days. Running ones stay: they are ended first.
    fn ask_delete(&mut self, ids: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let roots = Roots::for_user();
        let model = &self.hub.read(cx).chats;
        let (chats, running, others) = model.deletable(ids, &roots);
        let mut stay = Vec::new();
        if running > 0 {
            stay.push(tp("dialog.stay.running", &[("count", &running.to_string())]));
        }
        if others > 0 {
            stay.push(tp("dialog.stay.unsaved", &[("count", &others.to_string())]));
        }
        if chats.is_empty() {
            if running + others == 0 {
                return ask::say(t("dialog.nothingToDelete"), t("dialog.noSavedChats"), window, cx);
            }
            let count = if running + others == 1 { "1" } else { "2" };
            let text = if others == 0 { tp("dialog.running", &[("count", count)]) } else { stay.join("\n") };
            return ask::say(tp("dialog.cantDelete", &[("count", count)]), text, window, cx);
        }
        let count = chats.len().to_string();
        let title = tp("dialog.delete.title", &[("count", &count), ("title", &fmt::clip(&model.title_of(&chats[0]), 60))]);
        let body = if cfg!(windows) { "dialog.delete.winBody" } else { "dialog.delete.body" };
        let mut text = tp(body, &[("count", &count)]);
        if !stay.is_empty() {
            text = format!("{text}\n\n{}", stay.join("\n"));
        }
        let hub = self.hub.clone();
        ask::confirm(title, text, t("dialog.delete.confirm"), window, cx, move |_, cx| {
            hub.update(cx, |hub, cx| hub.edit(cx, |m| m.delete(&chats, &roots)));
        });
    }
}

/// A part of the window that is drawn again only when something in it changed.
fn still<V: Render>(view: &Entity<V>, size: impl FnOnce(StyleRefinement) -> StyleRefinement) -> impl IntoElement {
    AnyView::from(view.clone()).cached(size(StyleRefinement::default()))
}

/// The other copy of the app whose terminal a process runs in, by the name its sessions start with.
fn other_orbiterm(pid: i32) -> Option<String> {
    let mut cur = pid;
    for _ in 0..8 {
        if let Some(name) = proc::environment_variable(cur, "ORBITERM_SESSION") {
            return (!name.starts_with(&orbiterm_model::session::prefix())).then(|| {
                if name.starts_with("atls-") {
                    t("system.owner.staging")
                } else if name.starts_with("atld-") {
                    t("system.owner.dev")
                } else {
                    "Orbiterm".into()
                }
            });
        }
        cur = proc::parent(cur).filter(|p| *p > 1)?;
    }
    None
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(ui::TEXT * look::ui_scale()));
        ui::scope::set_zoom(look::ui_scale());
        let covered = ui::layer::has_sheet(window, cx) || ask::layer(window, cx).is_some();
        if std::mem::replace(&mut self.covered, covered) != covered {
            cx.defer(move |cx| crate::joins::step_aside(covered, cx));
        }
        let chats_w = self.layout.read(cx).chats_width(window.viewport_size());
        // A terminal in front is not under the scan lines.
        let hole = self.workspace.read(cx).front_page().is_none().then(|| self.room.get());
        // The dashboard's panels stand on the window's ground with their own frames; the other screens sit in a frame of this one.
        let dash = matches!(self.workspace.read(cx).front_page().as_deref(), Some(crate::workspace::HOME | "themes" | "cleanup"));
        // `#app.cloud-mode #chats`, `#app.git-mode #chats`: a page in front takes the chats list's room too.
        let chats_on = self.workspace.read(cx).front_page().as_deref().is_none_or(|p| p == crate::workspace::HOME);
        let root = div()
            .key_context("Main")
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<ChatsLine>, window, cx| {
                let screen = window.viewport_size();
                // The icons' bar and the gaps are before it.
                let w = (ev.event.position.x - cpx(68.0)).clamp(cpx(180.0), screen.width * 0.45);
                this.layout.update(cx, |l, cx| l.set_chats_width(Some(w), screen, cx));
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            // style.css: `font: var(--fs)/1.35`, which every page inherits.
            .line_height(relative(1.35))
            .child(ui::screen::ground())
            .font_family(mono())
            .on_action(cx.listener(|this, _: &ToggleChats, _, cx| this.chats.update(cx, |v, cx| v.toggle_saved(cx))))
            .on_action(|_: &BiggerText, window, cx| look::text_size(Some(1.0), window, cx))
            .on_action(|_: &SmallerText, window, cx| look::text_size(Some(-1.0), window, cx))
            .on_action(|_: &DefaultText, window, cx| look::text_size(None, window, cx))
            .child(div().flex_none().px(cpx(8.0)).pt(cpx(8.0)).child(ui::scope::fs(still(&self.top, |s| s.h(top::height(window)).w_full().flex_none()))))
            .child(self.request.clone())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .px(cpx(8.0))
                    .pt(cpx(8.0))
                    .child(ui::scope::fs(still(&self.activity, |s| s.w(cpx(48.0)).h_full().flex_none())))
                    .child(div().w(cpx(8.0)).flex_none())
                    .children(chats_on.then(|| ui::scope::fs(still(&self.chats, |s| s.w(chats_w).h_full().flex_none()))))
                    .children(chats_on.then(|| self.chats_line(cx)))
                    .child({
                        let room = self.room.clone();
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(!dash, |d| d.border_1().border_color(ui::line()))
                            .child(still(&self.workspace, |s| s.size_full()))
                            .child(canvas(move |b, _, _| room.set(b), |_, _, _, _| {}).absolute().size_full())
                    }),
            )
            // `#ticker` stays under every page of the dashboard's frame, not under a terminal.
            .children(self.workspace.read(cx).front_page().is_some().then(|| div().flex_none().px(cpx(8.0)).py(cpx(8.0)).child(ui::scope::fs(still(&self.ticker, |s| s.w_full().h(cpx(22.0)).flex_none())))))
            .child(ui::screen::lines(hole))
            .children(self.edge.as_ref().map(|(time, _)| {
                let light = |k: f32| {
                    let red = c("warn");
                    vec![
                        BoxShadow::new(px(0.0), px(0.0), red.opacity(1.0 - k)).spread_radius(px(3.0 * (1.0 - k))).inset(),
                        BoxShadow::new(px(0.0), px(0.0), red.opacity(0.5 * (1.0 - k))).blur_radius(px(140.0 * (1.0 - k))).inset(),
                    ]
                };
                div().absolute().inset_0().with_animation(("edge", *time), Animation::new(EDGE).with_easing(ease_out_quint()), move |d, k| d.shadow(light(k)))
            }))
            .children(cleanup::alarm(cx))
            .children(crate::start::tip(cx))
            .children(ui::shape::watermark(window))
            .children(crate::start::welcome(cx))
            .children(ui::layer::layers(window, cx))
            .children(ask::layer(window, cx));
        // Windows: Alt or F10 shows the menus here.
        crate::menubar::attach(root, window, cx)
    }
}
