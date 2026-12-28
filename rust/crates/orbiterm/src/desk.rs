//! The windows with terminals: the main one, and those a tab or a terminal was moved to.

use crate::look;
use crate::ui::{self, ask, c, em, mono, one_line};
use crate::window::{BiggerText, DefaultText, SmallerText, window_title_bar};
use crate::workspace::{Cargo, Side, Workspace, WorkspaceEvent};
use crate::window_options;
use gpui::prelude::*;
use gpui::*;
use orbiterm_model::session::Restored;
use orbiterm_term::terminal::TerminalView;
use serde_json::{Value, json};
use std::path::PathBuf;

struct Place {
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    /// Where it was last, for the next launch.
    bounds: Bounds<Pixels>,
    _events: Subscription,
}

#[derive(Default)]
pub struct Desk {
    /// The main window's first.
    places: Vec<Place>,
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

    pub fn add(&mut self, workspace: &Entity<Workspace>, window: &Window, cx: &mut Context<Self>) {
        let events = cx.subscribe(workspace, |desk, workspace, event: &WorkspaceEvent, cx| match event {
            WorkspaceEvent::Changed | WorkspaceEvent::Front => {
                desk.look_at_bounds(cx);
                cx.emit(DeskEvent::Changed);
                if desk.places.iter().skip(1).any(|p| p.workspace == workspace) && workspace.read(cx).tabs.is_empty() {
                    cx.defer(move |cx| close(&workspace, cx));
                }
            }
            WorkspaceEvent::OpenFile(path, line) => cx.emit(DeskEvent::OpenFile(path.clone(), *line)),
        });
        self.places.push(Place { window: window.window_handle(), workspace: workspace.clone(), bounds: window.bounds(), _events: events });
    }

    pub fn workspaces(&self) -> Vec<Entity<Workspace>> {
        self.places.iter().map(|p| p.workspace.clone()).collect()
    }

    /// The terminals of the window in front; the main one's when none of ours is.
    pub fn front(&self, cx: &App) -> Option<Entity<Workspace>> {
        let active = cx.active_window();
        self.places.iter().find(|p| Some(p.window) == active).or(self.places.first()).map(|p| p.workspace.clone())
    }

    /// The terminals in this window, if it is one of ours.
    pub fn in_window(&self, window: AnyWindowHandle) -> Option<Entity<Workspace>> {
        self.places.iter().find(|p| p.window == window).map(|p| p.workspace.clone())
    }

    fn look_at_bounds(&mut self, cx: &mut App) {
        for p in self.places.iter_mut().skip(1) {
            if let Ok(b) = p.window.update(cx, |_, window, _| window.window_bounds().get_bounds()) {
                p.bounds = b;
            }
        }
    }

    /// Every window's tabs as they stand, for the next launch.
    pub fn layout(&self, cx: &App) -> Value {
        let Some(main) = self.places.first() else { return Value::Null };
        let mut out = main.workspace.read(cx).layout(cx);
        let others: Vec<Value> = self
            .places
            .iter()
            .skip(1)
            .map(|p| {
                let mut one = p.workspace.read(cx).layout(cx);
                one["bounds"] = numbers(p.bounds);
                one
            })
            .collect();
        if !others.is_empty() {
            out["windows"] = json!(others);
        }
        out
    }

    fn of(&self, workspace: &Entity<Workspace>) -> Option<AnyWindowHandle> {
        self.places.iter().find(|p| p.workspace == *workspace).map(|p| p.window)
    }

    /// The window at a place of the screen, the one in front first, and the place in it.
    pub fn under(&self, at: Point<Pixels>, not: AnyWindowHandle, cx: &mut App) -> Option<(Entity<Workspace>, Point<Pixels>)> {
        let order = cx.window_stack().unwrap_or_default();
        let mut places: Vec<_> = self.places.iter().filter(|p| p.window != not).map(|p| (p.window, p.workspace.clone())).collect();
        places.sort_by_key(|(w, _)| order.iter().position(|o| o == w).unwrap_or(usize::MAX));
        places.into_iter().find_map(|(w, workspace)| {
            let b = w.update(cx, |_, window, _| window.bounds()).ok()?;
            b.contains(&at).then(|| (workspace, at - b.origin))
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

/// Brings the terminal of this session to the front, from wherever it is.
pub fn show(name: &str, window: &mut Window, cx: &mut App) -> bool {
    let here = window.window_handle();
    let name = name.to_owned();
    with(&name.clone(), window, cx, move |w, _, window, cx| {
        w.show(&name, window, cx);
        if window.window_handle() != here {
            window.activate_window();
        }
    })
}

/// Puts what was taken out of one window into another.
pub fn hand_over(cargo: Cargo, to: &Entity<Workspace>, spot: Spot, cx: &mut App) {
    let Some(window) = Desk::global(cx).read(cx).of(to) else { return };
    let to = to.clone();
    // The window it comes from is still being updated.
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| {
            to.update(cx, |w, cx| w.load(cargo, spot, window, cx));
            window.activate_window();
        });
    });
}

/// A window of its own for what was taken out of another.
pub fn open(cargo: Cargo, bounds: Bounds<Pixels>, cx: &mut App) {
    open_with(bounds, cx, move |w, window, cx| w.load(cargo, Spot::Tab(None), window, cx));
}

pub fn numbers(b: Bounds<Pixels>) -> Value {
    json!([f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)])
}

/// The place a window was in, unless that screen isn't there anymore.
pub fn placed(saved: &Value, cx: &App) -> Option<Bounds<Pixels>> {
    let n: Vec<f32> = saved.as_array()?.iter().filter_map(|v| v.as_f64().map(|v| v as f32)).collect();
    let [x, y, w, h] = n[..] else { return None };
    let seen = cx.displays().iter().any(|d| d.bounds().contains(&point(px(x + w / 2.0), px(y + 20.0))));
    (seen && w > 200.0 && h > 150.0).then(|| Bounds::new(point(px(x), px(y)), size(px(w), px(h))))
}

/// A closed window comes back with the tabs it had.
pub fn open_all(cargos: Vec<Cargo>, bounds: Bounds<Pixels>, cx: &mut App) {
    cx.defer(move |cx| {
        open_with(bounds, cx, move |w, window, cx| {
            for cargo in cargos {
                w.load(cargo, Spot::Tab(None), window, cx);
            }
        });
    });
}

/// A window of the last run, with the terminals that were in it.
pub fn reopen(restored: Vec<Restored>, layout: Value, cx: &mut App) {
    let bounds = placed(&layout["bounds"], cx).unwrap_or_else(|| Bounds::centered(None, size(px(900.0), px(600.0)), cx));
    open_with(bounds, cx, move |w, window, cx| w.restore(restored, Some(layout), window, cx));
}

fn open_with(bounds: Bounds<Pixels>, cx: &mut App, fill: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) {
    let mut options = window_options(bounds);
    options.window_min_size = Some(size(px(360.0), px(220.0)));
    let opened = cx.open_window(options, |window, cx| {
        let workspace = cx.new(Workspace::new);
        workspace.update(cx, |w, cx| fill(w, window, cx));
        Desk::global(cx).update(cx, |d, cx| {
            d.add(&workspace, window, cx);
            cx.emit(DeskEvent::Changed);
        });
        let own = workspace.clone();
        window.on_window_should_close(cx, move |_, cx| {
            let own = own.clone();
            cx.defer(move |cx| close(&own, cx));
            false
        });
        let view = cx.new(|cx| {
            let looked = cx.observe_window_activation(window, |_, _, cx| crate::joins::looked_at(cx));
            let lost = cx.on_focus_lost(window, |this: &mut TabsWindow, window, cx| this.workspace.update(cx, |w, cx| w.catch_focus(window, cx)));
            TabsWindow { _subs: [cx.observe(&workspace, |_, _, cx| cx.notify()), looked, lost], workspace }
        });
        cx.new(|cx| gpui_base::Root::new(view, window, cx))
    });
    if let Err(e) = opened {
        tracing::error!("cannot open a window: {e:#}");
    }
}

/// Closes one of the other windows. What runs in it goes on: its terminals wait with the ones closed with ⌘W.
fn close(workspace: &Entity<Workspace>, cx: &mut App) {
    let desk = Desk::global(cx);
    let Some(at) = desk.read(cx).places.iter().position(|p| p.workspace == *workspace).filter(|at| *at > 0) else { return };
    let own = desk.read(cx).places[at].window;
    if own.update(cx, |_, window, cx| workspace.update(cx, |w, cx| w.holds_env(window, cx))).unwrap_or(false) {
        return;
    }
    let place = desk.update(cx, |d, _| d.places.remove(at));
    let bounds = own.update(cx, |_, window, _| window.bounds()).unwrap_or_default();
    let (shape, panes) = workspace.update(cx, |w, _| (w.shape(bounds), w.empty()));
    let main = desk.read(cx).places.first().map(|p| (p.window, p.workspace.clone()));
    if let Some((window, main)) = main {
        let _ = window.update(cx, |_, window, cx| main.update(cx, |w, cx| w.keep(panes, shape, window, cx)));
    }
    let _ = place.window.update(cx, |_, window, _| window.remove_window());
    desk.update(cx, |_, cx| cx.emit(DeskEvent::Changed));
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

/// Every tab of the other windows joins the main one.
pub fn merge_all(cx: &mut App) {
    let desk = Desk::global(cx);
    let places: Vec<_> = desk.read(cx).places.iter().map(|p| (p.window, p.workspace.clone())).collect();
    let Some((_, main)) = places.first().cloned() else { return };
    for (window, workspace) in places.into_iter().skip(1) {
        let cargos = window.update(cx, |_, window, cx| {
            workspace.update(cx, |w, cx| std::iter::from_fn(|| w.unload_tab(0, window, cx)).collect::<Vec<_>>())
        });
        for cargo in cargos.unwrap_or_default() {
            hand_over(cargo, &main, Spot::Tab(None), cx);
        }
    }
}

struct TabsWindow {
    workspace: Entity<Workspace>,
    _subs: [Subscription; 3],
}

impl Render for TabsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(ui::TEXT * look::ui_scale()));
        let title = self.workspace.read(cx).front_title(cx);
        window.set_window_title(&title);
        div()
            .key_context("Tabs")
            .on_action(|_: &BiggerText, window, cx| look::text_size(Some(1.0), window, cx))
            .on_action(|_: &SmallerText, window, cx| look::text_size(Some(-1.0), window, cx))
            .on_action(|_: &DefaultText, window, cx| look::text_size(None, window, cx))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .child(window_title_bar("tabs-top", window).h(px(36.0)).child(one_line(title).flex_1().text_center().text_color(c("txt3"))).child(div().w(px(64.0)).flex_none()))
            .child(div().flex_1().min_h_0().child(self.workspace.clone()))
            .children(ui::layer::layers(window, cx))
            .children(ask::layer(window, cx))
    }
}
