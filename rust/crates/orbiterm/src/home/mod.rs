//! The dashboard, the first tab: what the sessions search, read, write and spend, and which of them waits for you. The orbit
//! map's place is in the middle; the panels around it are moved, hidden and sized by the user (`layout`).

mod areas;
pub mod layout;
pub(crate) mod panels;
mod ticker;
pub use ticker::Ticker;

use crate::hub::{Hub, HubEvent};
use crate::pages::Page;
use crate::ui::{self, c, ca, em, icons, menu, one_line};
use crate::ui::scope::cpx;
use crate::workspace::HOME;
use gpui::prelude::*;
use gpui::*;
use layout::{Area, Layout};
use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_model::streamer;
use orbiterm_ui::{modes, party, shape};
use orbiterm_ui_community::welcome::tips;
use orbiterm_ui_notes::NotePanel;
use orbiterm_ui_profile::wrapped;
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;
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
const SMALLEST: f32 = 60.0;

/// The strip of a panel being moved.
struct PanelDrag(&'static str);
/// The line between two panels, or beside the right column or the bottom row.
#[derive(Clone, Copy)]
enum LineDrag {
    Between(Area, &'static str, &'static str),
    Right,
    Bottom,
}

struct Ghost(SharedString);
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(cpx(220.0)).h(cpx(90.0)).border_1().border_color(c("accent")).bg(ca("panel", 0.85)).font_family(ui::mono()).child(panels::tag(self.0.clone(), None))
    }
}

/// Drawn under the pointer while a line is dragged: nothing.
struct Nothing;
impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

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
    /// The log follows its last line until the user scrolls up.
    follow: bool,
    /// Where each panel was drawn last.
    drawn: HashMap<&'static str, Bounds<Pixels>>,
    body: Bounds<Pixels>,
    /// Where the panel being moved would go: before this one, or at the area's end.
    drop: Option<(Area, Option<&'static str>)>,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    notes: Option<Entity<NotePanel>>,
    /// The year's story, under the first panel while it waits to be watched.
    story: Entity<wrapped::EntryCard>,
    /// The right column and the bottom row, each a view that draws itself only when the dashboard changed.
    areas: Option<[Entity<areas::AreaView>; 2]>,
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

/// The log, a little way up from its end, or down to it.
pub fn scroll_log(cx: &mut App) {
    with_home(cx, |h, cx| {
        h.follow = !h.follow;
        let lines = h.hub.read(cx).log.len();
        if !h.follow && lines > 0 {
            h.log.scroll_to_item(lines.saturating_sub(12), ScrollStrategy::Bottom);
        }
        cx.notify();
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

    fn icon(&self) -> &'static str {
        icons::DASHBOARD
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
        // The clocks and ages. Nothing is drawn while another tab is in front.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let gone = this.update(cx, |this: &mut Self, cx| {
                    if cx.active_window().is_some() && this.hub.read(cx).sessions().iter().any(|s| s.live) {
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
            drawn: HashMap::new(),
            body: Bounds::default(),
            drop: None,
            menu: None,
            notes: None,
            story,
            areas: None,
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

    fn drag_line(&mut self, ev: &DragMoveEvent<LineDrag>, window: &mut Window, cx: &mut Context<Self>) {
        let (at, screen, body) = (ev.event.position, window.viewport_size(), self.body);
        match *ev.drag(cx) {
            LineDrag::Right => {
                let w = (body.right() - at.x - px(GAP / 2.0)).min(body.size.width - cpx(320.0)).max(cpx(200.0));
                self.layout.update(cx, |l, cx| l.set_right_width(Some(w), screen, cx));
            }
            LineDrag::Bottom => {
                let h = (body.bottom() - at.y - px(GAP / 2.0)).min(body.size.height - cpx(160.0)).max(cpx(90.0));
                self.layout.update(cx, |l, cx| l.set_bottom_height(Some(h), screen, cx));
            }
            LineDrag::Between(area, a, b) => {
                let along = |b: &Bounds<Pixels>| if area == Area::Right { (b.top(), b.size.height, at.y) } else { (b.left(), b.size.width, at.x) };
                let (Some(first), Some(second)) = (self.drawn.get(a).map(along), self.drawn.get(b).map(along)) else { return };
                let both = f32::from(first.1 + second.1);
                let to = f32::from(at_least(first.2 - first.0)).clamp(SMALLEST.min(both / 2.0), (both - SMALLEST).max(both / 2.0));
                let shown = self.layout.read(cx).shown(area);
                let sizes: Vec<(&'static str, f64)> = shown
                    .into_iter()
                    .filter_map(|id| {
                        let now = f32::from(along(self.drawn.get(id)?).1);
                        Some((id, f64::from(if id == a { to } else if id == b { both - to } else { now })))
                    })
                    .collect();
                self.layout.update(cx, |l, cx| l.size(&sizes, cx));
            }
        }
    }

    /// The column or the row under the pointer, else the nearer one, and the panel the moved one would come before.
    fn drag_panel(&mut self, ev: &DragMoveEvent<PanelDrag>, window: &mut Window, cx: &mut Context<Self>) {
        let (at, id) = (ev.event.position, ev.drag(cx).0);
        let screen = window.viewport_size();
        let l = self.layout.read(cx);
        let bottom = self.body.bottom() - l.bottom_height(screen);
        let right = self.body.right() - l.right_width(screen);
        let area = if at.y > bottom || (at.x < right && at.y - self.body.top() > (bottom - self.body.top()) * 0.5) { Area::Bottom } else { Area::Right };
        let before = l.shown(area).into_iter().filter(|p| *p != id).find(|p| {
            self.drawn.get(p).is_some_and(|b| if area == Area::Right { at.y < b.center().y } else { at.x < b.center().x })
        });
        if self.drop != Some((area, before)) {
            self.drop = Some((area, before));
            cx.notify();
        }
    }

    /// A panel's frame: its strip is the handle it is moved by.
    fn frame(&self, id: &'static str, area: Area, tag: String, alert: Option<&'static str>, meta: impl IntoElement, body: impl IntoElement, cx: &mut Context<Self>) -> AnyElement {
        let name = SharedString::from(tag.clone());
        let hot = self.drop.is_some_and(|(a, before)| a == area && before == Some(id));
        // Its number for a theme of numbered tracks: the map is 00, the chats 01, a note's strip has its writer's words.
        let layout = self.layout.read(cx);
        let track = [Area::Right, Area::Bottom].into_iter().flat_map(|a| layout.shown(a)).filter(|p| *p != "p-notes").position(|p| p == id).map(|at| at + 2);
        let panel = panels::box_()
            .id(id)
            .group(id)
            .min_w(px(if area == Area::Bottom { 120.0 } else { 0.0 }))
            .when_some(alert, |d, k| d.border_color(if k == "red" { ca("red", 0.7) } else { c(k) }))
            .when(hot, |d| d.border_color(c("accent")).border_dashed())
            .when(alert == Some("warn"), |d| {
                // #p-call.hot: the frame's glow breathes once a second.
                d.child(ui::motion::looping(Duration::from_secs(1), |k| {
                    let peak = 1.0 - (2.0 * k - 1.0).abs();
                    div().absolute().inset_0().shadow(vec![BoxShadow::new(cpx(0.0), cpx(0.0), c("warn").opacity(peak)).spread_radius(cpx(1.0)), BoxShadow::new(cpx(0.0), cpx(0.0), c("warn").opacity(0.45 * peak)).blur_radius(cpx(20.0))]).into_any_element()
                }))
            })
            .child(
                div()
                    .id("strip")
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
                    .cursor_grab()
                    .tooltip(ui::tip(t("layout.move.title")))
                    .on_drag(PanelDrag(id), move |_, _, _, cx| cx.new(|_| Ghost(name.clone())))
                    // In a narrow panel the note (the spend's range too) gives way to the name.
                    .child(panels::tag(tag, track).when_some(alert, |d, k| d.bg(c(if k == "red" { "red" } else { k }))))
                    .child(div().flex().flex_1().min_w_0().overflow_hidden().pr(cpx(7.0)).child(div().flex().ml_auto().min_w_0().child(meta)))
                    // `.pl-btn`: in the strip's row, it keeps its room; there when the pointer is over the panel.
                    .child(
                        div()
                            .id("hide")
                            .flex_none()
                            .w(cpx(19.0))
                            .h(cpx(19.0))
                            .ml(cpx(-4.0))
                            .mr(cpx(1.0))
                            .text_center()
                            .text_size(cpx(13.0))
                            .line_height(cpx(19.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c("dim"))
                            .cursor_pointer()
                            .opacity(0.0)
                            .group_hover(id, |s| s.opacity(1.0))
                            .hover(|s| s.text_color(c("accent-soft")))
                            .tooltip(ui::tip(t("layout.hide.title")))
                            .child("–")
                            .on_click(cx.listener(move |this, _, _, cx| this.layout.update(cx, |l, cx| l.hide(id, true, cx)))),
                    ),
            )
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.panel_menu(id, ev.position, window, cx)))
            .child(div().flex_1().min_h_0().overflow_hidden().child(body));
        self.placed(id, area, panel, cx)
    }

    /// The panel at its size in the column or the row, and where it was drawn is kept.
    fn placed(&self, id: &'static str, area: Area, panel: Stateful<Div>, cx: &mut Context<Self>) -> AnyElement {
        let share = self.layout.read(cx).share(id, area);
        let this = cx.weak_entity();
        let mut panel = panel.child(
            canvas(
                move |bounds, _, cx| {
                    let _ = this.update(cx, |h, _| h.drawn.insert(id, bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        if share > 0.0 {
            panel = panel.flex_basis(relative(0.0));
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
        let hot = self.drop.is_some_and(|(a, before)| a == area && before == Some(id));
        let panel = div()
            .id(id)
            .relative()
            .min_w(px(if area == Area::Bottom { 120.0 } else { 0.0 }))
            .min_h_0()
            .when(hot, |d| d.border_1().border_color(c("accent")).border_dashed())
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.panel_menu(id, ev.position, window, cx)))
            // The note's text is measured in CSS pixels and rem, not in the dashboard's em; its strip goes back to it.
            .child(ui::scope::base(view))
            // Its name at the left of the strip is the handle it is moved by.
            .child(div().id("notes-handle").absolute().top_0().left_0().w(em(3.6)).h(cpx(19.0)).cursor_grab().tooltip(ui::tip(t("layout.move.title"))).on_drag(PanelDrag(id), move |_, _, _, cx| cx.new(|_| Ghost(name.clone()))));
        self.placed(id, area, panel, cx)
    }

    fn line(&self, what: LineDrag, tip: String, cx: &mut Context<Self>) -> AnyElement {
        let flat = matches!(what, LineDrag::Bottom | LineDrag::Between(Area::Right, ..));
        let name = match what {
            LineDrag::Between(_, a, b) => format!("line-{a}-{b}"),
            LineDrag::Right => "line-right".into(),
            LineDrag::Bottom => "line-bottom".into(),
        };
        div()
            .id(SharedString::from(name.clone()))
            .group(SharedString::from(name.clone()))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .map(|d| if flat { d.h(cpx(GAP)).w_full().cursor_row_resize() } else { d.w(cpx(GAP)).h_full().cursor_col_resize() })
            .tooltip(ui::tip(tip))
            .on_drag(what, |_, _, _, cx| cx.new(|_| Nothing))
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if ev.click_count() == 2 {
                    let screen = window.viewport_size();
                    this.layout.update(cx, |l, cx| match what {
                        LineDrag::Between(area, ..) => l.even(area, cx),
                        LineDrag::Right => l.set_right_width(None, screen, cx),
                        LineDrag::Bottom => l.set_bottom_height(None, screen, cx),
                    });
                }
            }))
            .child(
                div()
                    .map(|d| if flat { d.h(cpx(2.0)).w_full() } else { d.w(cpx(2.0)).h_full() })
                    .bg(ca("accent", 0.75))
                    .invisible()
                    .group_hover(SharedString::from(name), |s| s.visible()),
            )
            .into_any_element()
    }

    /// Whether the column or the row has anything to draw: a panel, or the place where one would be dropped.
    fn has(&self, area: Area, cx: &App) -> bool {
        !self.layout.read(cx).shown(area).is_empty() || self.drop.is_some()
    }

    fn area(&mut self, area: Area, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let shown: Vec<&'static str> = self.layout.read(cx).shown(area).into_iter().collect();
        if shown.is_empty() && self.drop.is_none() {
            return None;
        }
        let mut out = div().flex().min_w_0().min_h_0().size_full().when(area == Area::Right, |d| d.flex_col());
        let mut story = (area == Area::Right && wrapped::EntryCard::shown(cx)).then(|| div().flex_none().pt(cpx(GAP)).child(ui::scope::base(self.story.clone())));
        let under = if shown.contains(&"p-research") { Some("p-research") } else { shown.first().copied() };
        for (i, id) in shown.iter().enumerate() {
            if i > 0 {
                out = out.child(self.line(LineDrag::Between(area, shown[i - 1], id), t("layout.sash.title"), cx));
            }
            out = out.child(if *id == "p-notes" { self.note(area, window, cx) } else { self.panel(id, area, cx) });
            if under == Some(*id) {
                out = out.children(story.take());
            }
        }
        if self.drop == Some((area, None)) {
            out = out.child(div().flex_none().map(|d| if area == Area::Right { d.h(cpx(60.0)).w_full().mt(cpx(GAP)) } else { d.w(cpx(60.0)).h_full().ml(cpx(GAP)) }).border_1().border_dashed().border_color(c("accent")).bg(ca("accent", 0.07)));
        }
        Some(out)
    }

    /// The map with its name, its switches and its legend.
    fn map(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = orbiterm_map::map::embedded(window, cx);
        crate::map::watch(cx);
        let mode = |id: &'static str, on: bool, label: String, why: Option<String>, lit: &'static str, change: Rc<dyn Fn(bool, &mut App)>| {
            let click = change.clone();
            // `.pwr-sw`: 20 x 11 with a 7 px knob that slides 9 px.
            let rail = div()
                .relative()
                .flex_none()
                .w(cpx(20.0))
                .h(cpx(11.0))
                .rounded(cpx(6.0))
                .border_1()
                .border_color(if on { c(if lit == "magenta" { "magenta" } else { "green" }) } else { ca("accent", 0.4) })
                .bg(black().opacity(0.4))
                .child(
                    div()
                        .absolute()
                        .top(cpx(1.0))
                        .left(cpx(if on { 10.0 } else { 1.0 }))
                        .size(cpx(7.0))
                        .rounded_full()
                        .bg(if on { c(lit) } else { c("dim") })
                        .when(on, |d| d.shadow(vec![BoxShadow::new(cpx(0.0), cpx(0.0), ca(lit, 0.7)).blur_radius(cpx(5.0))])),
                );
            div()
                .id(id)
                .relative()
                .flex()
                .items_center()
                .gap(cpx(6.0))
                .cursor_pointer()
                .text_color(if on && id != "power" { c("txt") } else { shape::meta_color().unwrap_or_else(|| c("dim")) })
                .hover(|s| s.text_color(c("txt")))
                .aria_label(label.clone())
                .child(label)
                .children(why.map(|w| div().text_color(c("amber")).child(w)))
                .child(rail)
                .on_click(move |_, _, cx| click(!on, cx))
        };
        let party = mode("party", party::on(), t("app.map.party.label"), None, "magenta", Rc::new(|on, cx| {
            party::set(on, cx);
            cx.refresh_windows();
        }));
        let party = party.tooltip(ui::tip(t("app.map.party.title")));
        let names = mode("streamer", modes::streamer_wanted(), t("app.map.streamer.label"), None, "green", Rc::new(|on, cx| {
            tips::used("streamer", cx);
            modes::set_streamer(on, cx);
            cx.refresh_windows();
        }));
        let names = names.tooltip(ui::tip(t("app.map.streamer.title")));
        // Power save: on by itself it says why; what it changes is shown under it, on the map.
        let save = view.read(cx).power_save();
        let why = save.automatic.then(|| {
            if save.low_power { tp("app.power.auto.saver", &[("saver", &orbiterm_cloud::platform::saver().to_lowercase())]) } else { tp("app.power.auto.battery", &[("n", &save.battery.unwrap_or(0).to_string())]) }
        });
        let (switched, shown) = (view.clone(), view.clone());
        let saver = mode("power", save.on, t("app.map.pwr"), why, "green", Rc::new(move |on, cx| switched.update(cx, |v, cx| v.set_power_save(on, cx))));
        let saver = saver.on_hover(move |over, _, cx| shown.update(cx, |v, cx| v.show_power_save(*over, cx)));
        let count = self.hub.read(cx).state.as_ref().map(|s| {
            let k = &s.totals;
            tp("app.map.meta", &[("live", &k.live.to_string()), ("agents", &k.running_agents.to_string()), ("sessions", &k.sessions_today.to_string())])
        });
        panels::box_()
            .size_full()
            .child(
                // The legend lies over the map's bottom left, left of the minimap and its buttons.
                div().relative().flex_1().min_h_0().child(view).child(
                    div()
                        .absolute()
                        .left(cpx(8.0))
                        .right(cpx(176.0))
                        .bottom(cpx(6.0))
                        .flex()
                        .gap(cpx(12.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(em(0.86))
                        .text_color(c("dim"))
                        .children([(0xf88008u32, "app.legend.working"), (0x00e5ff, "app.legend.turn"), (0xff2e63, "app.legend.needs"), (0x9d6bff, "app.legend.sub")].map(|(hex, key)| {
                            div().flex_none().flex().items_center().gap(cpx(4.0)).child(div().w(cpx(7.0)).h(cpx(7.0)).bg(gpui::rgb(hex))).child(t(key))
                        }))
                        .child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(c("dim2")).child(t("app.legend.hint"))),
                ),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(cpx(19.0))
                    .flex()
                    .items_center()
                    .children(shape::header_ground())
                    .child(shape::map_tag(t("app.panel.map"), Some(0)).h(cpx(19.0)))
                    .children(count.map(|n| one_line(n).pl(em(0.7)).text_color(shape::meta_color().unwrap_or_else(|| c("dim")))))
            )
            // The switches lie at the map's top right, the streamer's under the other two.
            .child(
                div()
                    .occlude()
                    .absolute()
                    .top_0()
                    .right(cpx(8.0))
                    .flex()
                    .flex_col()
                    .items_end()
                    .text_size(em(0.86))
                    .child(div().flex().gap(cpx(16.0)).child(party.h(cpx(19.0))).child(saver.h(cpx(19.0))))
                    .child(names.h(cpx(19.0)).child(tips::anchor("streamer"))),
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
    let name = if streamer::on() && !panels::TOOLS.contains(&name.as_str()) { streamer::project(&name) } else { name };
    one_line(if agent { format!("{name} ⤷") } else { name }).text_color(hub.hue(id))
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.drop = None;
        }
        let screen = window.viewport_size();
        let (right_w, bottom_h) = {
            let l = self.layout.read(cx);
            (l.right_width(screen), l.bottom_height(screen))
        };
        let (right, bottom) = (self.has(Area::Right, cx), self.has(Area::Bottom, cx));
        let [right_view, bottom_view] = self
            .areas
            .get_or_insert_with(|| {
                let (home, me) = (cx.weak_entity(), cx.entity());
                [Area::Right, Area::Bottom].map(|area| areas::AreaView::new(home.clone(), area, &me, cx))
            })
            .clone();
        let map = self.map(window, cx).into_any_element();
        let this = cx.weak_entity();
        let tip = |key: &str| format!("{} · {}", t(key), t("layout.grid.reset"));
        let right_line = right.then(|| self.line(LineDrag::Right, tip("layout.grid.right"), cx));
        let bottom_line = bottom.then(|| self.line(LineDrag::Bottom, tip("layout.grid.bottom"), cx));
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
            .child(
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
                    ),
            )
            .children(self.menu.as_ref().map(|(m, _)| m.clone())))
    }
}
