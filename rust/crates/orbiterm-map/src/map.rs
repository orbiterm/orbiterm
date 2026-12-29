//! What the app calls: the map as the dashboard's centre panel (`embedded`), and the news it gives the map.

use crate::sim::data::RunawayIn;
use crate::view::{Hosted, MapView};
use gpui::*;
use orbiterm_engine::runaways::Item;
use std::rc::Rc;

pub use crate::sim::data::TermIn;
pub use crate::view::Host;

/// The terminals and runaways last told, for a view made later.
#[derive(Default)]
pub(crate) struct Lists {
    pub terminals: Option<Vec<TermIn>>,
    pub runaways: Option<Vec<RunawayIn>>,
}
impl Global for Lists {}

struct Panel(Entity<MapView>);
impl Global for Panel {}

/// The app says what the clicks do. Once, at the start.
pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    cx.set_global(Hosted(host));
}

fn tell(cx: &mut App, f: impl FnOnce(&mut MapView, &mut Context<MapView>)) {
    if let Some(v) = cx.try_global::<Panel>().map(|p| p.0.clone()) {
        v.update(cx, f);
    }
}

/// The map as a piece of the dashboard: made once, drawn where the panel is.
pub fn embedded(window: &mut Window, cx: &mut App) -> Entity<MapView> {
    if let Some(p) = cx.try_global::<Panel>() {
        return p.0.clone();
    }
    let view = cx.new(|cx| MapView::new(orbiterm_ui::hub::Hub::global(cx), window, cx));
    cx.set_global(Panel(view.clone()));
    view
}

/// Is the map on the screen: the panel was drawn a moment ago.
pub fn shown(cx: &App) -> bool {
    cx.try_global::<Panel>().is_some_and(|p| p.0.read(cx).shown())
}

/// ⌘R: the scene is made again.
pub fn reload(cx: &mut App) {
    tell(cx, |v, cx| v.rebuild(cx));
}

/// Power save's switch in Settings (`powerSaveAuto`) was changed: the map does as it says at once.
pub fn power_changed(cx: &mut App) {
    tell(cx, |v, cx| v.refresh_power(cx));
}

/// The terminals the app has open, for the map's cars.
pub fn set_terminals(list: Vec<TermIn>, cx: &mut App) {
    cx.default_global::<Lists>().terminals = Some(list.clone());
    tell(cx, |v, _| v.set_terminals(list));
}

/// The processes that burn a core with nobody to see it.
pub fn set_runaways(found: &[Item], cx: &mut App) {
    let list: Vec<RunawayIn> = found.iter().map(RunawayIn::from).collect();
    cx.default_global::<Lists>().runaways = Some(list.clone());
    tell(cx, |v, _| v.set_runaways(list));
}

/// A terminal was closed.
pub fn terminal_gone(id: &str, cx: &mut App) {
    tell(cx, |v, _| v.terminal_gone(id));
}

/// Seconds since the user last touched anything (the cinematic camera starts when it is long).
pub fn set_idle(seconds: f64, cx: &mut App) {
    tell(cx, |v, _| v.set_idle(seconds));
}

/// A friend's nudge: the core shakes.
pub fn nudge_core(cx: &mut App) {
    tell(cx, |v, cx| v.nudge_core(cx));
}

/// The runaway of this pid was ended: its box blows up.
pub fn blow_up(pid: i32, cx: &mut App) {
    tell(cx, |v, _| v.blow_up(pid as i64));
}

/// The camera goes to the runaway of this pid (Details, in the app's own window).
pub fn focus_runaway(pid: i32, cx: &mut App) {
    tell(cx, |v, _| v.focus_runaway(pid as i64));
}
