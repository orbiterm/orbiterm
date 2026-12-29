//! A note in a window of its own: where it was left, over the other apps when it is told to, back at the next launch.

use crate::panel::NotePanel;
use crate::{native, state};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::paths::hidden;
use orbiterm_base::{prefs, t};
use orbiterm_ui::display;
use orbiterm_ui::system::numbers;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::time::Duration;

/// { note id: { onTop, frame: [x, y, w, h], open } }
const PLACES: &str = "noteWindows";

struct Own {
    window: WindowHandle<gpui_base::Root>,
    panel: Entity<NotePanel>,
    on_top: bool,
    /// Off the screen while something of the dashboard is over it.
    aside: bool,
}

#[derive(Default)]
struct Windows(HashMap<String, Own>);
impl Global for Windows {}

fn place(id: &str) -> Map<String, Value> {
    prefs::get(PLACES).and_then(|v| v.get(id)?.as_object().cloned()).unwrap_or_default()
}

fn keep(id: &str, change: impl FnOnce(&mut Map<String, Value>)) {
    let mut all = prefs::get(PLACES).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let mut one = all.get(id).and_then(Value::as_object).cloned().unwrap_or_default();
    change(&mut one);
    let one = Value::Object(one);
    if all.get(id) != Some(&one) {
        all.insert(id.to_owned(), one);
        prefs::set(PLACES, all);
    }
}

/// Its place is of no use any more: the note is deleted.
fn forget(id: &str) {
    if let Some(mut all) = prefs::get(PLACES).and_then(|v| v.as_object().cloned())
        && all.remove(id).is_some()
    {
        prefs::set(PLACES, all);
    }
}

/// The notes that have a window of their own, with (stays on top, on the screen).
pub fn windows(cx: &App) -> HashMap<String, (bool, bool)> {
    cx.try_global::<Windows>().map(|w| w.0.iter().map(|(id, o)| (id.clone(), (o.on_top, !o.aside))).collect()).unwrap_or_default()
}

pub(crate) fn on_top(id: &str, cx: &App) -> bool {
    cx.try_global::<Windows>().and_then(|w| w.0.get(id)).is_some_and(|o| o.on_top)
}

/// Opens the note's window without taking the keyboard, or shows it when it is open. `keep_on_top` None: as it was last.
pub fn present(id: &str, keep_on_top: Option<bool>, cx: &mut App) {
    if let Some(on) = keep_on_top {
        set_on_top(id, on, cx);
    }
    open(id, false, cx);
}

/// Opens the note's window, or brings it to the front.
pub fn show(id: &str, cx: &mut App) {
    open(id, true, cx);
}

pub(crate) fn set_on_top(id: &str, on: bool, cx: &mut App) {
    keep(id, |p| {
        p.insert("onTop".into(), on.into());
    });
    let main = main_window(cx);
    if let Some(own) = cx.default_global::<Windows>().0.get_mut(id) {
        own.on_top = on;
        let (window, panel) = (own.window, own.panel.clone());
        let _ = window.update(cx, |_, window, _| native::on_top(window, on, main));
        panel.update(cx, |_, cx| cx.notify());
    }
}

/// The app's own window.
fn dashboard(cx: &mut App) -> Option<AnyWindowHandle> {
    let notes: Vec<WindowId> = cx.default_global::<Windows>().0.values().map(|o| o.window.window_id()).collect();
    cx.windows().into_iter().filter(|w| !notes.contains(&w.window_id())).min_by_key(|w| w.window_id())
}

/// A note that isn't kept on top rides above it.
fn main_window(cx: &mut App) -> Option<isize> {
    dashboard(cx)?.update(cx, |_, window, _| native::handle(window)).ok()?
}

fn dashboard_place(cx: &mut App) -> Option<Bounds<Pixels>> {
    dashboard(cx)?.update(cx, |_, window, _| display::place(window)).ok()
}

fn open(id: &str, focus: bool, cx: &mut App) {
    let Some(lib) = state::library(cx) else { return };
    let Some(brief) = lib.brief(id) else { return };
    if let Some(own) = cx.default_global::<Windows>().0.get_mut(id) {
        own.aside = false;
        let window = own.window;
        let _ = window.update(cx, |_, window, _| match (hidden(), focus) {
            (true, _) => {}
            (_, true) => window.activate_window(),
            _ => native::show_quietly(window),
        });
        return;
    }
    let was = place(id);
    let top = was.get("onTop").and_then(Value::as_bool).unwrap_or(false);
    let bounds = start(was.get("frame"), cx);
    let main = main_window(cx);
    let shown = !hidden();
    let options = WindowOptions {
        show: shown,
        focus: shown && focus,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: display::at(&bounds, cx),
        titlebar: Some(TitlebarOptions { title: Some(title(if state::streamer(cx) { "" } else { &brief.name }).into()), appears_transparent: true, traffic_light_position: None }),
        app_owns_titlebar_drag: cfg!(target_os = "macos"),
        is_minimizable: false,
        window_min_size: Some(size(px(280.0), px(160.0))),
        // Windows' is opaque inside and see-through as a whole (`native::bare`).
        window_background: if cfg!(windows) { WindowBackgroundAppearance::Opaque } else { WindowBackgroundAppearance::Transparent },
        ..Default::default()
    };
    // The panel behind it lets the note go first: one editor writes it at a time.
    state::set_out(id, true, cx);
    let key = id.to_owned();
    let mut made = None;
    let opened = cx.open_window(options, |window, cx| {
        native::bare(window);
        native::on_top(window, top, main);
        let panel = cx.new(|cx| NotePanel::windowed(&key, window, cx));
        made = Some(panel.clone());
        let id = key.clone();
        window.on_window_should_close(cx, move |_, cx| {
            let id = id.clone();
            cx.defer(move |cx| close_window(&id, cx));
            false
        });
        let view = cx.new(|cx| NoteWindow::new(key.clone(), panel, window, cx));
        cx.new(|cx| gpui_base::Root::new(view, window, cx))
    });
    match (opened, made) {
        (Ok(window), Some(panel)) => {
            if focus {
                let _ = window.update(cx, |_, window, cx| panel.update(cx, |p, cx| p.focus_text(window, cx)));
            }
            cx.default_global::<Windows>().0.insert(id.to_owned(), Own { window, panel, on_top: top, aside: false });
            keep(id, |p| {
                p.insert("open".into(), true.into());
                p.insert("frame".into(), numbers(bounds));
            });
        }
        (Err(e), _) => {
            tracing::error!("cannot open a note's window: {e:#}");
            state::set_out(id, false, cx);
        }
        _ => {}
    }
}

/// Closes the note's window; the note goes back to its place in the dashboard.
pub fn close_window(id: &str, cx: &mut App) {
    let Some(own) = cx.default_global::<Windows>().0.remove(id) else { return };
    keep(id, |p| {
        p.insert("open".into(), false.into());
    });
    let _ = own.window.update(cx, |_, window, _| window.remove_window());
    drop(own.panel);
    if let Some(lib) = state::library(cx) {
        state::set_out(id, false, cx);
        cx.background_spawn(async move { lib.save_now() }).detach();
        if lib_gone(id, cx) {
            forget(id);
        }
    }
}

fn lib_gone(id: &str, cx: &App) -> bool {
    state::library(cx).is_some_and(|l| l.brief(id).is_none())
}

/// The notes that were in windows when the app last quit come back, without taking the keyboard.
pub fn reopen_windows(cx: &mut App) {
    cx.observe_displays(|_, cx| refit(cx)).detach();
    let Some(lib) = state::library(cx) else { return };
    let places = prefs::get(PLACES).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    for (id, p) in places {
        if lib.brief(&id).is_none() {
            forget(&id);
        } else if p.get("open") == Some(&Value::Bool(true)) {
            open(&id, false, cx);
        }
    }
}

/// A display came, went or changed: each note is whole on one again.
fn refit(cx: &mut App) {
    let all: Vec<_> = cx.default_global::<Windows>().0.values().map(|o| o.window).collect();
    for note in all {
        let Ok(was) = note.update(cx, |_, window, _| display::place(window)) else { continue };
        let now = fit(was, cx);
        if now != was {
            let _ = note.update(cx, |_, window, cx| display::put(window, now, cx));
        }
    }
}

/// Something of the dashboard opened over it (a menu, a question): the notes that ride above it step out of the way, and come
/// back when it closes. The ones kept on top stay.
pub fn step_aside(aside: bool, cx: &mut App) {
    if hidden() {
        return;
    }
    let mut change = Vec::new();
    for own in cx.default_global::<Windows>().0.values_mut().filter(|o| !o.on_top && o.aside != aside) {
        own.aside = aside;
        change.push(own.window);
    }
    let main = main_window(cx);
    for w in change {
        let _ = w.update(cx, |_, window, _| {
            if aside {
                native::hide(window);
            } else {
                native::on_top(window, false, main);
                native::show_quietly(window);
            }
        });
    }
}

/// Where it was left, else 560 × 440 over the middle of the dashboard, each one more a step down.
fn start(saved: Option<&Value>, cx: &mut App) -> Bounds<Pixels> {
    if let Some(b) = saved.and_then(|v| frame_of(v, cx)) {
        return fit(b, cx);
    }
    let own = size(px(560.0), px(440.0));
    let count = cx.default_global::<Windows>().0.len();
    let area = dashboard_place(cx)
        .or_else(|| Some(cx.primary_display()?.visible_bounds()))
        .unwrap_or_else(|| Bounds::new(Point::default(), size(px(1440.0), px(900.0))));
    let step = px((count % 8) as f32 * 28.0);
    let top = area.top() + (area.size.height - own.height).max(px(0.0)) / 3.0;
    fit(Bounds::new(point(area.center().x - own.width / 2.0 + step, top + step), own), cx)
}

/// Our four numbers, or the earlier app's: "{{x, y}, {w, h}}" on the Mac, which counts from the bottom of the main display, and
/// { x, y, width, height } on Windows.
fn frame_of(v: &Value, cx: &App) -> Option<Bounds<Pixels>> {
    let n: Vec<f32> = match v {
        Value::Array(a) => a.iter().filter_map(|v| Some(v.as_f64()? as f32)).collect(),
        Value::Object(o) => ["x", "y", "width", "height"].iter().filter_map(|k| Some(o.get(*k)?.as_f64()? as f32)).collect(),
        Value::String(s) => s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter_map(|x| x.parse().ok()).collect(),
        _ => return None,
    };
    let [x, mut y, w, h] = n[..] else { return None };
    if v.is_string() {
        y = f32::from(cx.primary_display()?.bounds().size.height) - y - h;
    }
    (w >= 100.0 && h >= 100.0).then(|| Bounds::new(point(px(x), px(y)), size(px(w), px(h))))
}

/// All of it on the display it is mostly on (else the dashboard's), smaller only where that display is.
fn fit(b: Bounds<Pixels>, cx: &mut App) -> Bounds<Pixels> {
    let shared = |s: &Bounds<Pixels>| {
        let i = s.intersect(&b);
        f32::from(i.size.width).max(0.0) * f32::from(i.size.height).max(0.0)
    };
    let screens = display::screens(cx);
    let Some(most) = screens.iter().map(|s| s.1).max_by(|a, b| shared(a).total_cmp(&shared(b))) else { return b };
    let s = if shared(&most) > 0.0 {
        most
    } else {
        let main = dashboard_place(cx).map(|b| b.center());
        screens.iter().find(|s| main.is_some_and(|at| s.0.contains(&at))).unwrap_or(&screens[0]).1
    };
    let own = size(b.size.width.max(px(280.0)).min(s.size.width), b.size.height.max(px(160.0)).min(s.size.height));
    Bounds::new(point(b.left().min(s.right() - own.width).max(s.left()), b.top().min(s.bottom() - own.height).max(s.top())), own)
}

fn title(name: &str) -> String {
    let name: String = name.chars().take(80).collect();
    if name.trim().is_empty() { t("notes.windowTitle") } else { name }
}

struct NoteWindow {
    id: String,
    panel: Entity<NotePanel>,
    /// Keeps where it was put, once it stands still.
    settle: Option<Task<()>>,
    /// The title the window has now: a language change makes a nameless note's another.
    titled: String,
    _subs: [Subscription; 2],
}

impl NoteWindow {
    fn new(id: String, panel: Entity<NotePanel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let moved = cx.observe_window_bounds(window, |this: &mut Self, window, cx| {
            let frame = numbers(display::place(window));
            let id = this.id.clone();
            this.settle = Some(cx.spawn(async move |_, cx| {
                cx.background_executor().timer(Duration::from_millis(400)).await;
                keep(&id, |p| {
                    p.insert("frame".into(), frame);
                });
            }));
        });
        // Its name may be another now.
        let again = cx.observe_in(&panel, window, |_, panel, window, cx| {
            let name = if state::streamer(cx) { String::new() } else { panel.read(cx).name(cx) };
            window.set_window_title(&title(&name));
        });
        NoteWindow { id, panel, settle: None, titled: String::new(), _subs: [moved, again] }
    }
}

impl Render for NoteWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = prefs::number("uiScale").filter(|s| (0.5..=3.0).contains(s)).unwrap_or(1.0) as f32;
        window.set_rem_size(px(orbiterm_ui::TEXT * scale));
        let name = if state::streamer(cx) { String::new() } else { self.panel.read(cx).name(cx) };
        let words = title(&name);
        if words != self.titled {
            window.set_window_title(&words);
            self.titled = words;
        }
        let id = self.id.clone();
        div()
            .key_context("Note")
            .relative()
            .size_full()
            .overflow_hidden()
            .map(|d| if cfg!(windows) { d.bg(crate::c("bg")) } else { d.rounded(px(10.0)) })
            .text_color(crate::c("txt"))
            .text_size(crate::pt(12.0))
            .font_family(orbiterm_ui::mono())
            .on_key_down(move |ev, window, cx| {
                let k = &ev.keystroke;
                let closes = k.modifiers.secondary(cx) && (cfg!(windows) || !k.modifiers.shift) && !k.modifiers.alt && k.key == "w";
                // Esc closes it once nothing in the note wanted it.
                if closes || (k.key == "escape" && !k.modifiers.modified() && !orbiterm_ui::layer::has_sheet(window, cx)) {
                    cx.stop_propagation();
                    let id = id.clone();
                    cx.defer(move |cx| close_window(&id, cx));
                }
            })
            .child(self.panel.clone())
            .children(orbiterm_ui::layer::layers(window, cx))
            .children(orbiterm_ui::ask::layer(window, cx))
    }
}
