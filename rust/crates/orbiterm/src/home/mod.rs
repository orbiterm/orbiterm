//! The dashboard, the first tab: what the sessions search, read, write and spend, and which of them waits for you. The orbit
//! map's place is in the middle; the panels around it are moved, hidden and sized by the user (`layout`).

mod areas;
pub mod column;
pub mod layout;
mod map_panel;
pub(crate) mod moving;
pub(crate) mod panels;
mod ticker;
pub use ticker::Ticker;

use crate::hub::{Hub, HubEvent};
use crate::pages::Page;
use crate::ui::{self, c, ca, em, menu, one_line};
use crate::ui::scope::cpx;
use crate::workspace::HOME;
use gpui::prelude::*;
use gpui::*;
use layout::{Area, Layout};
use moving::{LineDrag, PanelDrag};
use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_model::streamer;
use orbiterm_ui::{modes, party, shape};
use orbiterm_ui_community::welcome::tips;
use orbiterm_ui_notes::NotePanel;
use orbiterm_ui_profile::wrapped;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

/// Where a panel's counters stood when it was cleared, to count on from there until midnight.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Cleared {
    at: f64,
    day: f64,
    web: i64,
    tools: i64,
    cost: f64,
    saved: f64,
    out: i64,
    cr: i64,
    cw: i64,
    cats: HashMap<String, i64>,
    files: HashMap<String, (i64, i64)>,
    /// A model's calls, its tokens out and its cost.
    models: HashMap<String, (i64, i64, f64)>,
}

const CLEARABLE: [&str; 6] = ["p-research", "p-files", "p-mix", "p-log", "p-workers", "p-spend"];
/// The gap between the parts, where the lines to drag are.
const GAP: f32 = 8.0;
pub struct Home {
    hub: Entity<Hub>,
    layout: Entity<Layout>,
    focus: FocusHandle,
    cleared: HashMap<&'static str, Cleared>,
    /// What spend.ledger shows: "today", "7d", "30d", "12w", "12m".
    range: String,
    history: Option<Value>,
    asked: f64,
    asking: bool,
    log: UniformListScrollHandle,
    /// The log follows its last line until the user scrolls up (`stick`).
    follow: bool,
    /// Where the log was scrolled to when it was last drawn, and what stood in it: its lines, the last one's time, its end.
    log_at: Pixels,
    log_seen: (usize, u64, Pixels),
    /// When the last of the log's lines came that were there before the page.
    log_old: Option<f64>,
    /// Where each panel was drawn last.
    drawn: HashMap<&'static str, Bounds<Pixels>>,
    /// Where the line between two panels was taken hold of, from the first one's end.
    held: Point<Pixels>,
    body: Bounds<Pixels>,
    /// Where the panel being moved would go: before this one, or at the area's end.
    drop: Option<(Area, Option<&'static str>)>,
    /// The panel being moved, and the Esc that leaves it where it was.
    moving: Option<(&'static str, Subscription)>,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    notes: Option<Entity<NotePanel>>,
    /// The year's story, under the first panel while it waits to be watched.
    story: Entity<wrapped::EntryCard>,
    /// The right column and the bottom row, each a view that draws itself only when the dashboard changed.
    areas: Option<[Entity<areas::AreaView>; 2]>,
    window: Option<AnyWindowHandle>,
    /// A narrow window: the parts one under the other (`column.rs`), nothing to move.
    column: bool,
    _subs: Vec<Subscription>,
}

/// The page, for what acts on it from outside.
struct Here(WeakEntity<Home>);
impl Global for Here {}

fn with_home(cx: &mut App, f: impl FnOnce(&mut Home, &mut Context<Home>)) {
    if let Some(home) = cx.try_global::<Here>().and_then(|h| h.0.upgrade()) {
        home.update(cx, f);
    }
}

/// The spend's range, as its buttons choose it.
pub fn pick_spend(range: &str, cx: &mut App) {
    if panels::RANGES.contains(&range) {
        with_home(cx, |h, cx| h.pick_range(range, cx));
    }
}

/// The log, a little way up, or down from its beginning.
pub fn scroll_log(cx: &mut App) {
    with_home(cx, |h, cx| {
        let log = h.log.0.borrow().base_handle.clone();
        let at = log.offset();
        log.glide(at + point(px(0.0), cpx(if at.y < -cpx(40.0) { 60.0 } else { -60.0 })), cx);
    });
}

impl Focusable for Home {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for Home {
    fn title(&self, _: &App) -> SharedString {
        t("git.ab.dash").into()
    }
}

impl Home {
    pub fn open(window: &mut Window, cx: &mut App) {
        crate::pages::show(HOME, window, cx, |_, cx| cx.new(Home::new));
    }

    /// The panels and where each was drawn last.
    pub fn drawn(cx: &mut App) -> Vec<(&'static str, Bounds<Pixels>)> {
        let Some(home) = cx.try_global::<Here>().and_then(|h| h.0.upgrade()) else { return Vec::new() };
        let layout = Layout::global(cx);
        let layout = layout.read(cx);
        home.read(cx).drawn.iter().filter(|(id, _)| !layout.hidden(id)).map(|(id, b)| (*id, *b)).collect()
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.set_global(Here(cx.weak_entity()));
        let hub = Hub::global(cx);
        let layout = Layout::global(cx);
        let story = cx.new(wrapped::EntryCard::new);
        let subs = vec![cx.subscribe(&hub, |_, _, _: &HubEvent, cx| cx.notify()), cx.observe(&layout, |_, _, cx| cx.notify()), cx.observe(&story, |_, _, cx| cx.notify())];
        // The clocks and ages, behind another window too: it is still seen. Nothing is drawn while another tab is in front.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let gone = this.update(cx, |this: &mut Self, cx| {
                    let covered = this.window.and_then(|w| w.update(cx, |_, window, _| window.is_covered()).ok()).unwrap_or(false);
                    if !covered && this.hub.read(cx).sessions().iter().any(|s| s.live) {
                        cx.notify();
                    }
                });
                if gone.is_err() {
                    break;
                }
            }
        })
        .detach();
        let range = prefs::string("spend.range").filter(|r| panels::RANGES.contains(&r.as_str())).unwrap_or_else(|| "today".into());
        Home {
            hub,
            layout,
            focus: cx.focus_handle(),
            cleared: kept_clearings(),
            range,
            history: None,
            asked: 0.0,
            asking: false,
            log: UniformListScrollHandle::new(),
            follow: true,
            log_at: px(0.0),
            log_seen: (0, 0, px(0.0)),
            log_old: None,
            drawn: HashMap::new(),
            held: Point::default(),
            body: Bounds::default(),
            drop: None,
            moving: None,
            menu: None,
            notes: None,
            story,
            areas: None,
            window: None,
            column: false,
            _subs: subs,
        }
    }

    /// The clearing of a panel, while it is still the same day: the counters start from nothing at midnight anyway.
    fn cleared(&self, id: &str, cx: &App) -> Option<Cleared> {
        let day = self.hub.read(cx).state.as_ref()?.day0;
        self.cleared.get(id).filter(|c| c.day == day).cloned()
    }

    fn clear(&mut self, id: &'static str, clear: bool, cx: &mut Context<Self>) {
        self.cleared.remove(id);
        if clear && let Some(s) = self.hub.read(cx).state.clone() {
            self.cleared.insert(
                id,
                Cleared {
                    at: now_ms(),
                    day: s.day0,
                    web: s.totals.web,
                    tools: s.totals.tools,
                    cost: s.totals.cost,
                    saved: s.totals.saved,
                    out: s.totals.tok.out,
                    cr: s.totals.tok.cr,
                    cw: s.totals.tok.cw,
                    cats: s.by_cat.clone(),
                    files: s.files.iter().map(|f| (f.p.clone(), (f.r, f.w))).collect(),
                    models: s.by_model.iter().map(|m| (m.model.clone(), (m.calls, m.tok.out, m.cost))).collect(),
                },
            );
        }
        let kept: HashMap<&str, serde_json::Value> = self.cleared.iter().filter_map(|(id, c)| Some((*id, serde_json::to_value(c).ok()?))).collect();
        prefs::set("radar.cleared", serde_json::json!(kept));
        cx.notify();
    }

    fn panel_menu(&mut self, id: &'static str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let with = |key: &str, act: fn(&mut Home, &'static str, &mut Context<Home>)| {
            let this = this.clone();
            menu::Item::new(t(key), move |_, cx| {
                let _ = this.update(cx, |h, cx| act(h, id, cx));
            })
        };
        let mut items = Vec::new();
        if id == "p-notes" {
            items.push(menu::Item::new(t("app.menu.notesAi"), orbiterm_ui_notes::open_ai));
            items.push(menu::Item::Separator);
        }
        if CLEARABLE.contains(&id) {
            items.push(with("app.menu.clear", |h, id, cx| h.clear(id, true, cx)));
            if self.cleared(id, cx).is_some() {
                items.push(with("app.menu.restore", |h, id, cx| h.clear(id, false, cx)));
            }
            items.push(menu::Item::Separator);
        }
        items.push(with("app.menu.hide", |h, id, cx| h.layout.update(cx, |l, cx| l.hide(id, true, cx))));
        let menu = menu::Menu::open(items, at, window, cx);
        menu.update(cx, |m, _| m.panel_look());
        let gone = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    fn pick_range(&mut self, range: &str, cx: &mut Context<Self>) {
        if self.range != range {
            self.range = range.to_owned();
            self.history = None;
            self.asked = 0.0;
            prefs::set("spend.range", range);
            cx.notify();
        }
    }

    /// The spend of the days before, asked of the engine when it is shown and once a minute after that; every few seconds
    /// while the transcripts are read the first time.
    fn ask_history(&mut self, cx: &mut Context<Self>) {
        let every = if self.history.as_ref().is_some_and(|h| h["reading"] == true) { 4000.0 } else { 60_000.0 };
        if self.asking || now_ms() - self.asked < every {
            return;
        }
        (self.asking, self.asked) = (true, now_ms());
        let (engine, range) = (self.hub.read(cx).engine.clone(), self.range.clone());
        cx.spawn(async move |this, cx| {
            let asked = range.clone();
            let got = cx.background_spawn(async move { engine.spend_history(&asked) }).await;
            let _ = this.update(cx, |this, cx| {
                this.asking = false;
                if this.range == range {
                    this.history = Some(got);
                    cx.notify();
                } else {
                    this.asked = 0.0;
                }
            });
        })
        .detach();
    }

    /// A panel's frame: its strip is the handle it is moved by.
    fn frame(&self, id: &'static str, area: Area, tag: String, alert: Option<&'static str>, meta: impl IntoElement, body: impl IntoElement, cx: &mut Context<Self>) -> AnyElement {
        let name = SharedString::from(tag.clone());
        // Its number for a theme of numbered tracks: the map is 00, the chats 01, a note's strip has its writer's words.
        let layout = self.layout.read(cx);
        let track = [Area::Right, Area::Bottom].into_iter().flat_map(|a| layout.shown(a)).filter(|p| *p != "p-notes" && !self.moves(p)).position(|p| p == id).map(|at| at + 2);
        let hand = orbiterm_ui::hand::own();
        // The ranges have a row of their own there, as wide as all of them need.
        let (meta, ranges) = if hand && id == "p-spend" { (div().into_any_element(), Some(meta.into_any_element())) } else { (meta.into_any_element(), None) };
        let strip = div()
            .id("strip")
            .tooltip(ui::tip(t(if id == "p-spend" { "app.spend.head" } else { "layout.move.title" })))
            .when(!self.column, |d| d.cursor_grab().on_drag(PanelDrag(id), self.ghost(id, name, cx)));
        let hide = self.hide_button(id, cx);
        let strip = if hand {
            let header = orbiterm_ui::hand::Header::new(tag).tone(panels::tone(id, alert)).meta(meta).tools(vec![hide.into_any_element()]);
            if area == Area::Bottom { header.close_letters() } else { header }.into_strip(strip)
        } else {
            strip
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .h(cpx(19.0))
                .gap(cpx(8.0))
                .overflow_hidden()
                .border_b_1()
                .border_color(shape::header_rule())
                .children(shape::header_ground())
                // In a narrow panel the note (the spend's range too) gives way to the name.
                .child(panels::tag(tag, track).when_some(alert, |d, k| d.bg(c(if k == "red" { "red" } else { k }))))
                .child(div().flex().flex_1().min_w(cpx(if id == "p-spend" { 4.0 } else { 0.0 })).overflow_hidden().child(div().flex().ml_auto().min_w_0().child(meta)))
                .child(hide.ml(cpx(-4.0)).mr(cpx(1.0)))
                .child(ui::motion::sweep())
        };
        let panel = panels::box_lined(alert.map(|k| if k == "red" { ca("red", 0.7) } else { c(k) }))
            .id(id)
            .group(id)
            // #p-call.hot
            .when(alert == Some("warn") && !hand, |d| d.child(panels::alarm()))
            .child(strip)
            .children(ranges.map(|ranges| div().flex_none().px(cpx(8.0)).pt(cpx(3.0)).child(ranges)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.panel_menu(id, ev.position, window, cx)))
            .child(div().flex_1().min_h_0().overflow_hidden().child(body));
        self.placed(id, area, panel, cx)
    }

    /// `.pl-btn`: in the strip's row, it keeps its room; there when the pointer is over the panel (the group `id`).
    fn hide_button(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("hide")
            .flex_none()
            .w(cpx(19.0))
            .h(cpx(19.0))
            .text_center()
            .text_size(cpx(13.0))
            .line_height(cpx(19.0))
            .font_weight(FontWeight::BOLD)
            .text_color(c("dim"))
            .cursor_pointer()
            .opacity(0.0)
            .transition(ui::motion::ms(120).only(&[Fading::Opacity]))
            .group_hover(id, |s| s.opacity(1.0))
            .hover(|s| s.text_color(c("accent-soft")))
            .tooltip(ui::tip(t("layout.hide.title")))
            .child("–")
            .on_click(cx.listener(move |this, _, _, cx| this.layout.update(cx, |l, cx| l.hide(id, true, cx))))
    }

    /// The panel at its size in the column or the row, and where it was drawn is kept.
    fn placed(&self, id: &'static str, area: Area, panel: Stateful<Div>, cx: &mut Context<Self>) -> AnyElement {
        let share = self.layout.read(cx).share(id, area);
        let this = cx.weak_entity();
        let panel = if area == Area::Bottom { panel.min_w(cpx(120.0)).min_h_0() } else { panel.min_w_0().min_h(cpx(moving::SMALLEST)) };
        let mut panel = panel.child(
            canvas(
                move |bounds, _, cx| {
                    let _ = this.update(cx, |h, _| h.drawn.insert(id, bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset(px(-moving::frame_of(id))),
        );
        if self.column {
            panel = panel.flex_none().w_full().h(column::high(area));
        } else if share > 0.0 {
            // A frame's two pixels are taken before the room is shared out; the note's frame is inside its view.
            panel = panel.flex_basis(px(2.0 - 2.0 * moving::frame_of(id)));
            panel.style().flex_grow = Some(share);
            panel.style().flex_shrink = Some(1.0);
        } else {
            panel = panel.flex_none();
        }
        panel.into_any_element()
    }

    /// The pinned note, which draws its own frame and strip.
    fn note(&mut self, area: Area, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = "p-notes";
        let view = self.notes.get_or_insert_with(|| orbiterm_ui_notes::panel(window, cx)).clone();
        let name = SharedString::from(t("app.panel.notes"));
        let panel = div()
            .id(id)
            .group(id)
            .relative()
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.panel_menu(id, ev.position, window, cx)))
            // The strip is the handle it is moved by: it lies under the strip's own buttons.
            .child(div().id("notes-handle").absolute().top_0().left_0().w_full().h(cpx(20.0)).tooltip(ui::tip(t("layout.move.title"))).when(!self.column, |d| d.cursor_grab().on_drag(PanelDrag(id), self.ghost(id, name, cx))))
            // The note's text is measured in CSS pixels and rem, not in the dashboard's em; its strip goes back to it.
            .child(ui::scope::base(view))
            .child(self.hide_button(id, cx).absolute().map(|b| match ui::shape::hand() {
                ui::shape::Hand::Usual => b.top(cpx(1.0)).right(cpx(2.0)),
                ui::shape::Hand::Characters => b.top(cpx(1.0)).right(cpx(12.0)),
                ui::shape::Hand::Blocks => b.top(cpx(7.0)).right(cpx(8.0)),
            }));
        self.placed(id, area, panel, cx)
    }
}

impl Home {
    /// The map with the right column beside it and the bottom row under it, and the lines that size them.
    fn wide(&self, map: AnyElement, [right_view, bottom_view]: [Entity<areas::AreaView>; 2], window: &Window, cx: &mut Context<Self>) -> Div {
        let screen = window.viewport_size();
        let (right_w, bottom_h) = {
            let l = self.layout.read(cx);
            (l.right_width(screen), l.bottom_height(screen))
        };
        let (right, bottom) = (self.has(Area::Right, cx), self.has(Area::Bottom, cx));
        let this = cx.weak_entity();
        let tip = |key: &str| format!("{} · {}", t(key), t("layout.grid.reset"));
        let right_line = right.then(|| self.line(LineDrag::Right, tip("layout.grid.right"), cx));
        let bottom_line = bottom.then(|| self.line(LineDrag::Bottom, tip("layout.grid.bottom"), cx));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().flex_1().min_w_0().h_full().child(map))
                    .children(right_line)
                    .children(right.then(|| div().flex_none().w(right_w).h_full().child(areas::cached(&right_view)))),
            )
            .children(bottom_line)
            .children(bottom.then(|| div().flex_none().h(bottom_h).w_full().child(areas::cached(&bottom_view))))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = this.update(cx, |h, _| h.body = bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
    }
}

/// The panels cleared before a restart; `cleared` drops the ones of another day.
fn kept_clearings() -> HashMap<&'static str, Cleared> {
    let kept = prefs::get("radar.cleared").unwrap_or_default();
    CLEARABLE.into_iter().filter_map(|id| Some((id, serde_json::from_value(kept.get(id)?.clone()).ok()?))).collect()
}

fn at_least(p: Pixels) -> Pixels {
    p.max(cpx(0.0))
}

/// What a panel shows for a real text: the text, or in streamer mode a made-up one.
fn shown(kind: &str, real: &str) -> String {
    if streamer::on() { streamer::fake(kind, real) } else { real.to_owned() }
}

/// A session's name as the panels write it, in its colour.
fn who(hub: &Hub, id: &str, agent: bool) -> Div {
    let name = hub.session_name(id);
    let name = panels::session_shown(&name);
    one_line(if agent { format!("{name} ⤷") } else { name }).text_color(hub.hue(id))
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            (self.drop, self.moving) = (None, None);
        }
        self.window = Some(window.window_handle());
        self.column = ui::scope::one_column(window.viewport_size().width);
        let views = self
            .areas
            .get_or_insert_with(|| {
                let (home, me) = (cx.weak_entity(), cx.entity());
                [Area::Right, Area::Bottom].map(|area| areas::AreaView::new(home.clone(), area, &me, cx))
            })
            .clone();
        let map = self.map(window, cx).into_any_element();
        let body = if self.column { self.stacked(map, views, window, cx) } else { self.wide(map, views, window, cx) };
        ui::scope::fs(div()
            .track_focus(&self.focus)
            .key_context("Home")
            // Not while something is written: a field keeps the key for itself.
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if this.focus.is_focused(window) && k.key_char.as_deref().unwrap_or(&k.key) == "?" && !k.modifiers.platform && !k.modifiers.control {
                    cx.stop_propagation();
                    orbiterm_ui_settings::open_cheatsheet(window, cx);
                }
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(cpx(GAP))
            .text_size(em(1.0))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<LineDrag>, window, cx| this.drag_line(ev, window, cx)))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<PanelDrag>, window, cx| this.drag_panel(ev, window, cx)))
            .on_drop(cx.listener(|this, drag: &PanelDrag, _, cx| {
                if let Some((area, before)) = this.drop.take() {
                    this.layout.update(cx, |l, cx| l.place(drag.0, area, before, cx));
                }
            }))
            .child(body)
            .children(self.menu.as_ref().map(|(m, _)| m.clone())))
    }
}
