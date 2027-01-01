//! The windows with terminals. Each chat or terminal that is opened has one of its own, above the dashboard; the first place is the
//! dashboard's, where the terminals of closed windows wait, running, until they are brought back.

use crate::ui::{self, ask, c, ca, em, mono};
use crate::window::{BiggerText, DefaultText, SmallerText};
use crate::workspace::{Cargo, Contents, Side, Workspace, WorkspaceEvent};
use crate::window_options;
use crate::{look, native, pin, ride};
use gpui::prelude::*;
use gpui::*;
use orbiterm_term::terminal::{SeeThrough, TerminalView};
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

struct Place {
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    /// It is on its way out; whether something in it was opened again meanwhile (then it comes back).
    going: Option<bool>,
    _events: Subscription,
}

#[derive(Default)]
pub struct Desk {
    /// The dashboard's first, with the terminals of closed windows; then a window for each chat or terminal.
    places: Vec<Place>,
    /// The terminal window that had the keys last.
    last: Option<AnyWindowHandle>,
    /// The one that has the keys now.
    keys: Option<AnyWindowHandle>,
    /// How many windows had no place of their own so far: the next one goes a step further.
    cascade: usize,
    /// A layout keeps the terminals in the dashboard's window: what would open a window of terminals is a tab there.
    docked: bool,
}

pub enum DeskEvent {
    /// Terminals came, went or moved, or another one is in front.
    Changed,
    /// At a line of it.
    OpenFile(PathBuf, Option<u32>),
}

impl EventEmitter<DeskEvent> for Desk {}

struct Global_(Entity<Desk>);
impl Global for Global_ {}

/// Where something that is moved to another window goes.
pub enum Spot {
    /// A tab of its own, at this place of the bar or the last.
    Tab(Option<usize>),
    Beside(EntityId, Side),
}

impl Desk {
    pub fn global(cx: &mut App) -> Entity<Desk> {
        if let Some(d) = cx.try_global::<Global_>() {
            return d.0.clone();
        }
        let desk = cx.new(|_| Desk::default());
        cx.set_global(Global_(desk.clone()));
        desk
    }

    pub fn try_global(cx: &App) -> Option<Entity<Desk>> {
        Some(cx.try_global::<Global_>()?.0.clone())
    }

    /// The windows with terminals, not the dashboard, and their places.
    pub fn terminal_windows(&self) -> Vec<(AnyWindowHandle, EntityId)> {
        self.places.iter().skip(1).map(|p| (p.window, p.workspace.entity_id())).collect()
    }

    /// The windows of terminals with their tabs.
    pub fn clone_places(&self, _: &App) -> Vec<(AnyWindowHandle, Entity<Workspace>)> {
        self.places.iter().skip(1).map(|p| (p.window, p.workspace.clone())).collect()
    }

    pub fn add(&mut self, workspace: &Entity<Workspace>, window: &Window, cx: &mut Context<Self>) {
        let events = cx.subscribe(workspace, |desk, workspace, event: &WorkspaceEvent, cx| match event {
            WorkspaceEvent::Changed | WorkspaceEvent::Front => {
                cx.emit(DeskEvent::Changed);
                if desk.places.iter().skip(1).any(|p| p.workspace == workspace) && workspace.read(cx).tabs.is_empty() {
                    cx.defer(move |cx| close(&workspace, cx));
                }
            }
            WorkspaceEvent::OpenFile(path, line) => cx.emit(DeskEvent::OpenFile(path.clone(), *line)),
        });
        self.places.push(Place { window: window.window_handle(), workspace: workspace.clone(), going: None, _events: events });
    }

    pub fn workspaces(&self) -> Vec<Entity<Workspace>> {
        self.places.iter().map(|p| p.workspace.clone()).collect()
    }

    /// How many places at the front hold no terminals on the screen: the dashboard's, unless a layout keeps them in it.
    fn aside(&self) -> usize {
        usize::from(!self.docked)
    }

    /// The terminals of the window in front; else of the one that had the keys last.
    pub fn front(&self, cx: &App) -> Option<Entity<Workspace>> {
        let active = cx.active_window();
        let mine = |h: Option<AnyWindowHandle>| self.places.iter().skip(self.aside()).find(|p| h.is_some() && Some(p.window) == h);
        mine(active).or_else(|| mine(self.last)).or_else(|| self.places.get(1)).or(self.places.first()).map(|p| p.workspace.clone())
    }

    /// The terminals of the window that has the keys, only when it is one of the terminals' (the Mac's `NSApp.keyWindow`, which the
    /// menus' items ask: with the dashboard or anything else in front there is none).
    pub fn keyed(&self, cx: &App) -> Option<Entity<Workspace>> {
        let active = self.in_front(cx)?;
        self.places.iter().skip(self.aside()).find(|p| p.window == active).map(|p| p.workspace.clone())
    }

    /// The tabs of this window, if it is the dashboard or a window of terminals.
    pub fn in_window(&self, window: AnyWindowHandle) -> Option<Entity<Workspace>> {
        self.places.iter().find(|p| p.window == window).map(|p| p.workspace.clone())
    }

    /// This window of terminals got the keys, or lost them.
    pub fn keys_in(&mut self, window: AnyWindowHandle, got: bool) {
        if got {
            (self.last, self.keys) = (Some(window), Some(window));
        } else if self.keys == Some(window) {
            self.keys = None;
        }
    }

    /// The window that has the keys: the app's in front, or a pinned one of terminals over another app.
    pub fn in_front(&self, cx: &App) -> Option<AnyWindowHandle> {
        cx.active_window().or(self.keys)
    }

    /// Every window's tabs as they stand, for the next launch. Not where it is: as in main, a window opens in a new place then.
    pub fn layout(&self, cx: &App) -> Value {
        let Some(keeper) = self.places.first() else { return Value::Null };
        let mut out = keeper.workspace.read(cx).layout(cx);
        // Its own tabs of terminals, under a layout that keeps them there, are written as a window's: without that layout
        // they come back as one.
        if !self.docked {
            out["tabs"] = json!([]);
        }
        out["windows"] = self.places.iter().skip(1).map(|p| p.workspace.read(cx).layout(cx)).collect();
        out
    }

    fn of(&self, workspace: &Entity<Workspace>) -> Option<AnyWindowHandle> {
        self.places.iter().find(|p| p.workspace == *workspace).map(|p| p.window)
    }

    /// The window other than `from` that is seen at a place of the screen, and the place in it; `through`: as if `from` weren't there.
    /// None: `from` is, another app's, or nothing.
    pub fn under(&self, at: Point<Pixels>, from: &Window, through: bool, cx: &mut App) -> Option<(Entity<Workspace>, Point<Pixels>)> {
        let seen = native::seen(from, at, through)?;
        let (not, scale) = (from.window_handle(), from.scale_factor());
        self.places.iter().skip(1).filter(|p| p.window != not && p.going.is_none()).find_map(|p| {
            let inside = p.window.update(cx, |_, window, _| {
                // On Windows a place is in the points of the window it is told by.
                let by = if cfg!(windows) { scale / window.scale_factor() } else { 1.0 };
                (native::number(window) == Some(seen)).then(|| at * by - native::place(window).origin)
            });
            Some((p.workspace.clone(), inside.ok()??))
        })
    }
}

/// Does something with the terminal of this session, in the window it is in. False: it is none of ours.
pub fn with(name: &str, window: &mut Window, cx: &mut App, f: impl FnOnce(&mut Workspace, EntityId, &mut Window, &mut Context<Workspace>)) -> bool {
    let found = Desk::global(cx).read(cx).places.iter().find_map(|p| Some((p.window, p.workspace.clone(), p.workspace.read(cx).by_session(name, cx)?)));
    let Some((place, workspace, id)) = found else { return false };
    if place == window.window_handle() {
        workspace.update(cx, |w, cx| f(w, id, window, cx));
        return true;
    }
    place.update(cx, |_, window, cx| workspace.update(cx, |w, cx| f(w, id, window, cx))).is_ok()
}

/// A window in Windows' Window menu: one on the screen, or a closed one, by a session that runs on in it.
#[derive(Clone)]
pub enum Listed {
    Window(AnyWindowHandle),
    Closed(String),
}

/// The windows with terminals, as Windows' Window menu lists them: the dashboard first, the closed ones last.
pub fn titles(cx: &mut App) -> Vec<(String, Listed)> {
    let desk = Desk::global(cx);
    let desk = desk.read(cx);
    let open = desk.places.iter().enumerate().map(|(i, p)| (if i == 0 { orbiterm_base::t("menu.dashboard") } else { p.workspace.read(cx).window_title(cx) }, Listed::Window(p.window)));
    let closed = desk.places.iter().flat_map(|p| p.workspace.read(cx).closed(cx)).map(|(name, session)| (name, Listed::Closed(session)));
    open.chain(closed).collect()
}

/// The window the terminal of this session is in.
pub fn window_of(name: &str, cx: &App) -> Option<AnyWindowHandle> {
    let desk = cx.try_global::<Global_>()?.0.read(cx);
    desk.places.iter().find(|p| p.workspace.read(cx).by_session(name, cx).is_some()).map(|p| p.window)
}

pub fn has(name: &str, cx: &mut App) -> bool {
    let desk = Desk::global(cx);
    desk.read(cx).places.iter().any(|p| p.workspace.read(cx).by_session(name, cx).is_some())
}

pub fn view_of(name: &str, cx: &mut App) -> Option<Entity<TerminalView>> {
    let desk = Desk::global(cx);
    desk.read(cx).places.iter().find_map(|p| {
        let w = p.workspace.read(cx);
        w.panes.iter().chain(&w.parked).map(|p| &p.view).find(|v| v.read(cx).session().name() == name).cloned()
    })
}

/// No window of terminals is open and nothing runs in a closed one.
pub fn idle(cx: &mut App) -> bool {
    let desk = Desk::global(cx);
    let places = &desk.read(cx).places;
    // The dashboard's own has terminals on the screen only under a layout that keeps them there.
    places.len() < 2 && places.iter().map(|p| p.workspace.read(cx)).all(|w| w.panes.iter().chain(&w.parked).all(|p| p.view.read(cx).session().finished()))
}

/// Brings the terminal of this session to the front, from wherever it is.
pub fn show(name: &str, window: &mut Window, cx: &mut App) -> bool {
    let desk = Desk::global(cx);
    // Asked for while its window goes: it comes back once that is gone, as main's does.
    let going = desk.update(cx, |d, cx| {
        let place = d.places.iter_mut().find(|p| p.going.is_some() && p.workspace.read(cx).by_session(name, cx).is_some())?;
        place.going = Some(true);
        Some(())
    });
    if going.is_some() {
        return true;
    }
    let owned = name.to_owned();
    with(name, window, cx, move |w, _, window, cx| {
        w.show(&owned, window, cx);
        if !w.dashboard {
            native::to_front(window, !pin::is(cx.entity_id(), cx), cx);
        } else if w.docked {
            crate::window::come_up(window, true, cx);
        }
    })
}

/// ⇧⌘T: the window or terminal that was closed last comes back where it was. With nothing left it beeps.
pub fn undo_close(cx: &mut App) {
    let desk = Desk::global(cx);
    if let Some(place) = desk.update(cx, |d, _| d.places.iter_mut().find(|p| p.going.is_some()).map(|p| p.going = Some(true))) {
        return place;
    }
    let last = desk.read(cx).places.iter().filter_map(|p| Some((p.workspace.read(cx).last_shut()?, p.window, p.workspace.clone()))).max_by_key(|l| l.0);
    let Some((at, window, workspace)) = last else { return native::beep() };
    let _ = window.update(cx, |_, window, cx| {
        workspace.update(cx, |w, cx| w.undo_close(at, window, cx));
        if !workspace.read(cx).dashboard {
            native::to_front(window, !pin::is(workspace.entity_id(), cx), cx);
        }
    });
}

/// Ends terminals that were closed out of the window with this number and still wait, wherever that is; one that was opened again
/// meanwhile goes on.
pub fn end_closed(ids: Vec<EntityId>, number: u64, cx: &mut App) {
    // A window is still being updated.
    cx.defer(move |cx| {
        let all: Vec<_> = Desk::global(cx).read(cx).places.iter().map(|p| (p.window, p.workspace.clone())).collect();
        for (window, workspace) in all {
            let _ = window.update(cx, |_, window, cx| workspace.update(cx, |w, cx| w.end_waiting(&ids, number, window, cx)));
        }
    });
}

/// Puts what was taken out of one window into another.
pub fn hand_over(cargo: Cargo, to: &Entity<Workspace>, spot: Spot, cx: &mut App) {
    let Some(window) = Desk::global(cx).read(cx).of(to) else { return };
    let to = to.clone();
    // The window it comes from is still being updated.
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| {
            to.update(cx, |w, cx| w.load(cargo, spot, window, cx));
            native::to_front(window, false, cx);
        });
    });
}

/// Every tab of a window joins those of another one; the one in front here is the one in front there.
pub fn pour(from: &Entity<Workspace>, to: &Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let front = from.read(cx).front().map(|p| p.view.entity_id());
    for cargo in from.update(cx, |w, cx| w.unload_all(window, cx)) {
        hand_over(cargo, to, Spot::Tab(None), cx);
    }
    let (Some(front), Some(window)) = (front, Desk::global(cx).read(cx).of(to)) else { return };
    let to = to.clone();
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| to.update(cx, |w, cx| w.focus_pane(front, window, cx)));
    });
}

/// The place a window was in, unless that screen isn't there anymore.
pub fn placed(saved: &Value, cx: &App) -> Option<Bounds<Pixels>> {
    let n: Vec<f32> = saved.as_array()?.iter().filter_map(|v| v.as_f64().map(|v| v as f32)).collect();
    let [x, y, w, h] = n[..] else { return None };
    Some(Bounds::new(point(px(x), px(y)), size(px(w), px(h)))).filter(|b| w > 200.0 && h > 150.0 && on_a_screen(b, cx))
}

fn on_a_screen(b: &Bounds<Pixels>, cx: &App) -> bool {
    native::screens(cx).iter().any(|d| d.0.contains(&point(b.center().x, b.origin.y + px(20.0))))
}

/// `b` moved whole onto the display `at` is on, clear of the menu bar, the Dock and the taskbar.
pub fn whole_near(b: Bounds<Pixels>, at: Point<Pixels>, cx: &App) -> Bounds<Pixels> {
    native::screens(cx).iter().find(|d| d.0.contains(&at)).map_or(b, |d| whole(b, d.1))
}

/// The dashboard's window and tabs, while a layout keeps the terminals there.
fn docked_main(cx: &mut App) -> Option<(AnyWindowHandle, Entity<Workspace>)> {
    let desk = Desk::global(cx);
    let desk = desk.read(cx);
    desk.places.first().filter(|_| desk.docked).map(|p| (p.window, p.workspace.clone()))
}

/// A layout that keeps the terminals in the main window goes on, or off: every window's tabs join the main window's, or each
/// tab of terminals there leaves for a window of its own. What runs in them goes on; the closed ones stay closed.
pub fn dock(on: bool, window: &mut Window, cx: &mut App) {
    let desk = Desk::global(cx);
    if desk.read(cx).docked == on {
        return;
    }
    desk.update(cx, |d, _| d.docked = on);
    let Some(main) = desk.read(cx).places.first().map(|p| p.workspace.clone()) else { return };
    main.update(cx, |w, cx| {
        w.docked = on;
        cx.notify();
    });
    if on {
        // What the user looks at stays in front; the terminals line up behind it.
        let (front, handle, here) = (main.read(cx).active, window.window_handle(), main.clone());
        for (theirs, from) in desk.read(cx).clone_places(cx) {
            let main = main.clone();
            let _ = theirs.update(cx, |_, window, cx| pour(&from, &main, window, cx));
        }
        cx.defer(move |cx| _ = handle.update(cx, |_, window, cx| here.update(cx, |w, cx| w.select(front, window, cx))));
    } else {
        let gone = main.update(cx, |w, cx| w.unload_terminals(window, cx));
        // The main window is in the middle of an update.
        cx.defer(move |cx| gone.into_iter().for_each(|contents| open(contents, cx)));
    }
    desk.update(cx, |_, cx| cx.emit(DeskEvent::Changed));
}

/// A window for what was taken out of another one or was closed, in the place it had there; else where a new one goes. Under
/// a layout that keeps the terminals in the main window they become tabs there.
pub fn open(contents: Contents, cx: &mut App) {
    if let Some((window, main)) = docked_main(cx) {
        // The main window may be in the middle of an update.
        return cx.defer(move |cx| _ = window.update(cx, |_, window, cx| main.update(cx, |w, cx| w.join(contents, window, cx))));
    }
    let pinned = contents.folded.pinned;
    let place = contents.folded.place.filter(|p| on_a_screen(&p.get_bounds(), cx)).unwrap_or_else(|| WindowBounds::Windowed(next_place(cx)));
    let contents = Rc::new(Cell::new(Some(contents)));
    let given = contents.clone();
    open_with(place, pinned, cx, move |w, window, cx| {
        if let Some(contents) = given.take() {
            w.unpack(contents, window, cx);
        }
    });
    // No window was to be had: they wait with the closed ones.
    if let Some(left) = contents.take() {
        keep(left, cx);
    }
}

/// What a closed window had waits in the dashboard's.
fn keep(contents: Contents, cx: &mut App) {
    let Some((window, main)) = Desk::global(cx).read(cx).places.first().map(|p| (p.window, p.workspace.clone())) else { return };
    let _ = window.update(cx, |_, window, cx| main.update(cx, |w, cx| w.keep(contents, window, cx)));
}

fn open_with(place: WindowBounds, pinned: bool, cx: &mut App, fill: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) {
    let mut options = window_options(place.get_bounds());
    options.window_bounds = Some(place);
    options.display_id = ui::display::at(&place.get_bounds(), cx);
    options.window_min_size = Some(if cfg!(windows) { size(px(560.0), px(360.0)) } else { size(px(640.0), px(420.0)) });
    // See-through on the Mac only, as today's apps are; and a panel there, which the pin needs.
    if cfg!(target_os = "macos") {
        options.kind = WindowKind::Floating;
        options.window_background = WindowBackgroundAppearance::Transparent;
    }
    let opened = cx.open_window(options, |window, cx| {
        if cfg!(target_os = "macos") {
            cx.default_global::<SeeThrough>().0.insert(window.window_handle().window_id());
        }
        native::terminal(window);
        let workspace = cx.new(Workspace::new);
        // An unpinned one is told too: the Mac then shows it over a dashboard that fills the screen, and never full screen itself.
        pin::set(workspace.entity_id(), pinned, window, cx);
        workspace.update(cx, |w, cx| fill(w, window, cx));
        Desk::global(cx).update(cx, |d, cx| {
            d.add(&workspace, window, cx);
            cx.emit(DeskEvent::Changed);
        });
        let own = workspace.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let own = own.clone();
            cx.defer(move |cx| _ = own.upgrade().map(|own| close(&own, cx)));
            false
        });
        let view = cx.new(|cx| TabsWindow::new(workspace, window, cx));
        cx.new(|cx| gpui_base::Root::new(view, window, cx))
    });
    match opened {
        Ok(handle) => {
            if !pinned {
                let _ = handle.update(cx, |_, window, cx| native::to_front(window, true, cx));
            }
            ride::opened(handle.into(), cx);
            power(handle.into(), true, cx);
        }
        Err(e) => tracing::error!("cannot open a window: {e:#}"),
    }
}

/// The old TV's switch as a window shows or goes (the Mac's): 0.7 s on, 0.55 s off. On Windows, as in main, there is none.
const POWER_ON: std::time::Duration = std::time::Duration::from_millis(700);
const POWER_OFF: std::time::Duration = std::time::Duration::from_millis(550);

/// Whether a window of the app moves so at all.
fn squeezes(cx: &App) -> bool {
    cfg!(target_os = "macos") && !cx.reduce_motion()
}

fn power(handle: AnyWindowHandle, on: bool, cx: &mut App) {
    if !squeezes(cx) {
        return;
    }
    let glow = ["accent", "accent-pale", "accent-soft"].map(native::part);
    // After the window has its first frame.
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, _| native::crt(window, on, glow));
        if on {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(POWER_ON).await;
                cx.update(|cx| {
                    // Closed meanwhile: the picture that goes is not made whole again.
                    if Desk::global(cx).read(cx).places.iter().any(|p| p.window == handle && p.going.is_none()) {
                        let _ = handle.update(cx, |_, window, _| native::crt_over(window));
                    }
                });
            })
            .detach();
        }
    });
}

/// Where the next window of a chat or terminal goes: the size and the cascade of today's apps.
fn next_place(cx: &mut App) -> Bounds<Pixels> {
    let desk = Desk::global(cx);
    let n = desk.update(cx, |d, _| {
        d.cascade += 1;
        d.cascade - 1
    }) % 6;
    if cfg!(windows) {
        let area = home_area(cx);
        let step = px(28.0 * n as f32);
        return whole(Bounds::new(area.origin + point(px(120.0) + step, px(80.0) + step), size(px(960.0), px(640.0))), area);
    }
    // On the dashboard, also while that is hidden.
    let main = desk.read(cx).places.first().map(|p| p.window);
    let main = main.and_then(|m| m.update(cx, |_, window, _| native::place(window)).ok()).unwrap_or(Bounds::new(point(px(0.0), px(0.0)), size(px(1440.0), px(900.0))));
    let (width, height) = ((main.size.width * 0.62).clamp(px(860.0), px(1100.0)), (main.size.height * 0.72).clamp(px(560.0), px(760.0)));
    let k = n as f32 - 2.5;
    Bounds::new(main.center() - point(width / 2.0, height / 2.0) + point(px(k * 28.0), px(k * 24.0)), size(width, height))
}

/// Windows: the display a terminal window comes up on, without the taskbar: the dashboard's while that shows, else the one the
/// pointer is on.
fn home_area(cx: &mut App) -> Bounds<Pixels> {
    let main = Desk::global(cx).read(cx).places.first().map(|p| p.window);
    let on = main.and_then(|m| m.update(cx, |_, window, cx| (window.is_visible() && !native::minimized(window)).then(|| window.display(cx)).flatten()).ok().flatten());
    let area = on.or_else(|| native::pointer_display(cx)).or_else(|| cx.primary_display()).map(|d| d.visible_bounds());
    area.unwrap_or(Bounds::new(point(px(0.0), px(0.0)), size(px(1440.0), px(900.0))))
}

/// Windows: a window that shows again comes up whole on that display.
pub fn brought_home(place: WindowBounds, cx: &mut App) -> WindowBounds {
    if !cfg!(windows) {
        return place;
    }
    let area = home_area(cx);
    match place {
        WindowBounds::Windowed(b) => WindowBounds::Windowed(whole(b, area)),
        WindowBounds::Maximized(b) => WindowBounds::Maximized(whole(b, area)),
        WindowBounds::Fullscreen(b) => WindowBounds::Fullscreen(whole(b, area)),
    }
}

/// `b` moved in from the edges of `area`, cut only where that is smaller.
fn whole(b: Bounds<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let size = b.size.min(&area.size);
    let last = area.bottom_right() - point(size.width, size.height);
    Bounds::new(b.origin.max(&area.origin).min(&last), size)
}

/// A terminal in a window of its own, above the dashboard: the name of the session it runs.
pub fn start(launch: orbiterm_term::session::Launch, cx: &mut App) -> Option<String> {
    // In a tab of the main window, under a layout that keeps the terminals there.
    if let Some((window, main)) = docked_main(cx) {
        let name = window.update(cx, |_, window, cx| {
            crate::window::come_up(window, true, cx);
            main.update(cx, |w, cx| w.open_named(launch, window, cx))
        });
        return name.ok().flatten();
    }
    let name = Rc::new(Cell::new(None));
    let given = name.clone();
    let place = WindowBounds::Windowed(next_place(cx));
    open_with(place, false, cx, move |w, window, cx| given.set(w.open_named(launch, window, cx)));
    name.take()
}

/// Names a terminal that was just opened, until a chat in it has a name of its own.
pub fn call(session: &str, name: String, cx: &mut App) {
    let found = Desk::global(cx).read(cx).places.iter().find_map(|p| Some((p.workspace.clone(), p.workspace.read(cx).by_session(session, cx)?)));
    if let Some((workspace, id)) = found {
        workspace.update(cx, |w, cx| w.call(id, name, cx));
    }
}

/// Closes one of the other windows: on the Mac its picture squeezes to a dot first, with everything still in it.
fn close(workspace: &Entity<Workspace>, cx: &mut App) {
    let desk = Desk::global(cx);
    let Some((window, going)) = desk.read(cx).places.iter().skip(1).find(|p| p.workspace == *workspace).map(|p| (p.window, p.going.is_some())) else { return };
    if going || window.update(cx, |_, window, cx| workspace.update(cx, |w, cx| w.holds_env(window, cx))).unwrap_or(false) {
        return;
    }
    // One whose tabs went to another window goes at once.
    if !squeezes(cx) || workspace.read(cx).tabs.is_empty() {
        return close_now(workspace, cx);
    }
    desk.update(cx, |d, _| d.places.iter_mut().filter(|p| p.workspace == *workspace).for_each(|p| p.going = Some(false)));
    power(window, false, cx);
    let workspace = workspace.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(POWER_OFF).await;
        cx.update(|cx| close_now(&workspace, cx));
    })
    .detach();
}

/// Closes one of the other windows. What runs in it goes on: its terminals wait with the ones closed with ⌘W.
fn close_now(workspace: &Entity<Workspace>, cx: &mut App) {
    let desk = Desk::global(cx);
    let Some(at) = desk.read(cx).places.iter().position(|p| p.workspace == *workspace).filter(|at| *at > 0) else { return };
    let place = desk.update(cx, |d, _| d.places.remove(at));
    let pinned = pin::is(workspace.entity_id(), cx);
    pin::forget(workspace.entity_id(), cx);
    // One in the Dock is where it was before, and in no full screen any more.
    let was = place.window.update(cx, |_, window, _| native::kept_place(window)).ok();
    let was = was.map(|p| if let WindowBounds::Fullscreen(b) = p { WindowBounds::Windowed(b) } else { p });
    let contents = workspace.update(cx, |w, cx| w.fold(was, pinned, cx));
    keep(contents, cx);
    let had_keys = place.window.update(cx, |_, window, cx| {
        let active = window.is_window_active();
        ride::gone(window, cx);
        window.remove_window();
        active
    });
    cx.default_global::<SeeThrough>().0.remove(&place.window.window_id());
    if cfg!(windows) && had_keys.unwrap_or(false) {
        hand_keys_on(cx);
    }
    desk.update(cx, |_, cx| cx.emit(DeskEvent::Changed));
    if place.going == Some(true) {
        undo_close(cx);
    }
}

/// Windows leaves the keys with a window that went: the dashboard takes them when it shows, and with nothing else of the app on the
/// screen it comes back to take them. The Mac hands them on itself and has its Dock icon.
fn hand_keys_on(cx: &mut App) {
    let on_screen = |w: AnyWindowHandle, cx: &mut App| w.update(cx, |_, window, _| window.is_visible() && !native::minimized(window)).unwrap_or(false);
    let mut all: Vec<AnyWindowHandle> = Desk::global(cx).read(cx).places.iter().map(|p| p.window).collect();
    let main = all.first().copied();
    all.extend(cx.windows().into_iter().filter(|w| orbiterm_ui_messages::chat_window::is(*w, cx)));
    if main.is_some_and(|m| on_screen(m, cx)) || !all.into_iter().any(|w| on_screen(w, cx)) {
        crate::window::show_main(cx);
    }
}

/// ⇧⌘W: this window goes from the screen, the terminals in it go on.
pub fn close_window(window: &mut Window, cx: &mut App) {
    let here = window.window_handle();
    let own = Desk::global(cx).read(cx).places.iter().position(|p| p.window == here);
    match own {
        Some(0) => crate::window::close_main(window, cx),
        Some(i) => {
            let workspace = Desk::global(cx).read(cx).places[i].workspace.clone();
            cx.defer(move |cx| close(&workspace, cx));
        }
        // In the chat window ⌘W closes the chat in front, the window with the last one.
        None if orbiterm_ui_messages::chat_window::close_tab(here, cx) => {}
        None => window.remove_window(),
    }
}

/// The windows of terminals on the screen and where they are, on the Mac left to right and top to bottom.
fn on_screen(cx: &mut App) -> Vec<(AnyWindowHandle, Entity<Workspace>, Bounds<Pixels>)> {
    let all: Vec<_> = Desk::global(cx).read(cx).places.iter().skip(1).filter(|p| p.going.is_none()).map(|p| (p.window, p.workspace.clone())).collect();
    let place = |(window, w): (AnyWindowHandle, Entity<Workspace>)| {
        let at = window.update(cx, |_, window, _| (!native::minimized(window)).then(|| native::place(window)));
        Some((window, w, at.ok()??))
    };
    let mut all: Vec<_> = all.into_iter().filter_map(place).collect();
    if cfg!(target_os = "macos") {
        all.sort_by_key(|(_, _, at)| ((f32::from(at.left()) / 24.0) as i32, f32::from(at.top()) as i32));
    }
    all
}

/// The Mac: the window after the one in front, or before it, comes up; with none of them in front the first or the last.
pub fn next_window(by: isize, cx: &mut App) {
    // The window that asks is still being updated.
    cx.defer(move |cx| {
        let front = Desk::global(cx).read(cx).in_front(cx);
        let all = on_screen(cx);
        let n = all.len() as isize;
        if n == 0 {
            return;
        }
        let to = match all.iter().position(|w| Some(w.0) == front) {
            Some(i) => (i as isize + by).rem_euclid(n),
            None if by > 0 => 0,
            None => n - 1,
        };
        bring_up(&all[to as usize], cx);
    });
}

/// The Mac: the window that way from the one in front comes up; with none of them in front the first.
pub fn window_beside(side: Side, cx: &mut App) {
    cx.defer(move |cx| {
        let front = Desk::global(cx).read(cx).in_front(cx);
        let all = on_screen(cx);
        let Some(here) = all.iter().find(|w| Some(w.0) == front).map(|w| w.2.center()) else { return next_window(1, cx) };
        let others = all.iter().filter(|w| Some(w.0) != front);
        let next = others.filter_map(|w| Some((side.far(here, w.2.center(), 20.0)?, w))).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, w)) = next {
            bring_up(w, cx);
        }
    });
}

fn bring_up((window, workspace, _): &(AnyWindowHandle, Entity<Workspace>, Bounds<Pixels>), cx: &mut App) {
    let pinned = pin::is(workspace.entity_id(), cx);
    let _ = window.update(cx, |_, window, cx| native::to_front(window, !pinned, cx));
}

/// The windows Merge All Windows takes into `into`: the others on the screen that can give up all their tabs.
pub fn mergeable(into: &Entity<Workspace>, cx: &mut App) -> Vec<(AnyWindowHandle, Entity<Workspace>)> {
    let others = on_screen(cx).into_iter().filter(|(_, w, _)| w != into).map(|(window, w, _)| (window, w)).collect::<Vec<_>>();
    others.into_iter().filter(|(_, w)| w.read(cx).can_dissolve(cx)).collect()
}

/// Every tab of the other windows joins those of `into`.
pub fn merge_all(into: &Entity<Workspace>, cx: &mut App) {
    let others = mergeable(into, cx);
    if others.is_empty() {
        return native::beep();
    }
    for (window, from) in others {
        let _ = window.update(cx, |_, window, cx| pour(&from, into, window, cx));
    }
}

struct TabsWindow {
    workspace: Entity<Workspace>,
    /// Where it was last.
    place: Bounds<Pixels>,
    /// The Mac's edge as it was made last, and the window's size then.
    edge: Option<(native::Edge, Size<Pixels>)>,
    _subs: [Subscription; 4],
}

impl TabsWindow {
    fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let looked = cx.observe_window_activation(window, |_, window, cx| {
            crate::joins::looked_at(cx);
            // With the keys it is the one in front of the others that ride, and the one the menus act on.
            let (handle, active) = (window.window_handle(), window.is_window_active());
            Desk::global(cx).update(cx, |d, _| d.keys_in(handle, active));
            if active {
                ride::keyed(handle, cx);
            }
        });
        let lost = cx.on_focus_lost(window, |this, window, cx| this.workspace.update(cx, |w, cx| w.catch_focus(window, cx)));
        let moved = cx.observe_window_bounds(window, |this, window, cx| {
            let was = std::mem::replace(&mut this.place, native::place(window));
            if was.origin != this.place.origin && was.size == this.place.size {
                crate::windrag::moved(&this.workspace, was, window, cx);
            }
        });
        TabsWindow { _subs: [cx.observe(&workspace, |_, _, cx| cx.notify()), looked, lost, moved], place: native::place(window), edge: None, workspace }
    }
}

impl TabsWindow {
    /// The ring that goes round the Mac's window in the colours of what its head tells of.
    fn draw_edge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size = window.viewport_size();
        let edge = native::Edge::of(self.workspace.read(cx).head_status());
        if self.edge.as_ref().is_none_or(|was| was.0 != edge || was.1 != size) {
            if native::edge(window, &edge, self.edge.as_ref().is_none_or(|was| was.0 != edge)) {
                self.edge = Some((edge, size));
            } else {
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        }
    }
}

/// The Mac's window behind its terminals (ChatWindow.swift's backdrop and tint): plainly see-through, no frost, as 90% keeps the text
/// easy to read; a breath of the accent from the upper left to the lower right and a sheen in that corner.
fn ground(window: &Window) -> Div {
    let area = window.viewport_size();
    let (w, h) = (f32::from(area.width).max(1.0), f32::from(area.height).max(1.0));
    // As a CAGradientLayer runs between two points of its box, told as a css angle: its lines of one colour are slanted with the box.
    let angle = |x: f32, y: f32| 90.0 + (y * w).atan2(x * h).to_degrees();
    let bg = |a| ca("code-bg", a);
    let warm = ui::mix(c("code-bg"), c("accent"), 0.12).opacity(0.3);
    let sheet = |from: (Hsla, f32), to: (Hsla, f32), angle: f32| {
        div().absolute().inset_0().bg(linear_gradient(angle, linear_color_stop(from.0, from.1), linear_color_stop(to.0, to.1)))
    };
    div()
        .absolute()
        .inset_0()
        .bg(bg(0.9))
        // .3, .22 and .3 again: the second lies over the first's end.
        .child(sheet((warm, 0.0), (bg(0.22), 0.5), angle(1.0, 1.0)))
        .child(sheet((bg(0.0), 0.5), (bg(0.1026), 1.0), angle(1.0, 1.0)))
        .child(sheet((white().opacity(0.08), 0.0), (white().opacity(0.0), 0.3767), angle(0.35, 0.4)))
}

impl Render for TabsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(ui::TEXT * look::ui_scale()));
        let title = self.workspace.read(cx).window_title(cx);
        window.set_window_title(&title);
        self.draw_edge(window, cx);
        let workspace = self.workspace.clone();
        let root = div()
            .key_context("Tabs")
            .capture_key_down(|ev, window, cx| {
                if ev.keystroke.key == "escape" && crate::windrag::escape(window.window_handle(), cx) || native::tile(ev, window, cx) {
                    cx.stop_propagation();
                }
            })
            .on_action(|_: &BiggerText, window, cx| look::text_size(Some(1.0), window, cx))
            .on_action(|_: &SmallerText, window, cx| look::text_size(Some(-1.0), window, cx))
            .on_action(|_: &DefaultText, window, cx| look::text_size(None, window, cx))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .map(|d| if cfg!(target_os = "macos") { d.child(ground(window)) } else { d.bg(c("code-bg")) })
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            // The text size setting leaves the window of a terminal as it is, on both systems.
            .child(div().relative().flex_1().min_h_0().child(ui::scope::at(1.0, move |_, _| workspace)))
            // Windows: the window's own buttons lie over the header's right end, and hide it from the system, or a press on them drags.
            .children(ui::caption::buttons(window, cx).map(|b| div().absolute().top_0().right_0().occlude().child(b)))
            .children(ui::layer::layers(window, cx))
            .children(ask::layer(window, cx));
        crate::menubar::attach(root, window, cx)
    }
}
