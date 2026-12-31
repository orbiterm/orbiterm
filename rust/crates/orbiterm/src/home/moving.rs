//! The panels laid out by hand: a panel moved by its strip, and the lines between the parts that size them.

use super::*;
use orbiterm_ui::hand;

pub(super) const SMALLEST: f32 = 60.0;

/// The line round a panel that is outside of what its parts are measured from; the note draws its own inside.
pub(super) fn frame_of(id: &str) -> f32 {
    if id == "p-notes" { 0.0 } else { 1.0 }
}

/// The strip of a panel being moved.
pub(super) struct PanelDrag(pub &'static str);
/// The line between two panels, or beside the right column or the bottom row.
#[derive(Clone, Copy)]
pub(super) enum LineDrag {
    Between(Area, &'static str, &'static str),
    Right,
    Bottom,
}

/// The moved panel under the pointer: a pane of its size, up to 320 by 160, with its name; `inset` keeps it near the pointer.
pub(super) struct Ghost {
    name: SharedString,
    size: Size<Pixels>,
    inset: Point<Pixels>,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let light = |y: f32, color: Hsla, blur: f32| BoxShadow::new(px(0.0), cpx(y), color).blur_radius(cpx(blur));
        ui::scope::fs(
            div().child(
                div()
                    .ml(self.inset.x)
                    .mt(self.inset.y)
                    .w(self.size.width)
                    .h(self.size.height)
                    .border_1()
                    .border_color(hand::either(c("accent"), hand::on()))
                    .bg(hand::over_page(ca("panel", 0.85)))
                    .shadow(vec![light(12.0, black().opacity(0.55), 40.0), light(0.0, ca("accent", 0.3), 24.0)])
                    .opacity(hand::either(0.92, 1.0))
                    .font_family(ui::mono())
                    .text_size(em(1.0))
                    .flex()
                    .items_start()
                    .child(div().h(cpx(19.0)).child(panels::tag(self.name.clone(), None))),
            ),
        )
    }
}

/// Drawn under the pointer while a line is dragged: nothing.
struct Nothing;
impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The light on a line to drag: it comes and goes a moment after the pointer (.12 s, .15 s later), so that one passing by lights none.
#[derive(IntoElement)]
pub(crate) struct Light {
    pub id: SharedString,
    /// Whether the line lies.
    pub flat: bool,
}

#[derive(Default)]
struct Lit {
    over: bool,
    on: bool,
    held: bool,
}

impl RenderOnce for Light {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| Lit::default());
        let dragged = cx.has_active_drag();
        let on = state.update(cx, |l, _| {
            if l.held && !dragged {
                (l.on, l.held) = (false, false);
            }
            l.on
        });
        let watched = state.downgrade();
        let flat = self.flat;
        div()
            .id(self.id.clone())
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .on_hover(move |over, _, cx| {
                let (over, dragged) = (*over, cx.has_active_drag());
                let _ = watched.update(cx, |l, cx| {
                    l.over = over;
                    l.held |= dragged && l.on;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                        let _ = this.update(cx, |l: &mut Lit, cx| {
                            if l.over == over && !l.held && l.on != over {
                                l.on = over;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                });
            })
            .child(ui::motion::toward((ElementId::from(self.id), "light"), if on { 1.0 } else { 0.0 }, Duration::from_millis(120), move |k| {
                div()
                    .map(|d| if flat { d.h(cpx(2.0)).w_full() } else { d.w(cpx(2.0)).h_full() })
                    .when(k > 0.0, |d| d.bg(c("accent")).opacity(0.75 * k).shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.6)).blur_radius(cpx(8.0))]))
                    .into_any_element()
            }))
    }
}

impl Home {
    pub(super) fn moves(&self, id: &str) -> bool {
        self.moving.as_ref().is_some_and(|(moved, _)| *moved == id)
    }

    /// What `on_drag` draws under the pointer for the panel `id`.
    pub(super) fn ghost(&self, id: &'static str, name: SharedString, cx: &Context<Self>) -> impl Fn(&PanelDrag, Point<Pixels>, &mut Window, &mut App) -> Entity<Ghost> + 'static {
        let home = cx.weak_entity();
        move |_, at, _, cx| {
            let real = home.upgrade().and_then(|h| h.read(cx).drawn.get(id).map(|b| b.size)).unwrap_or_default();
            let size = size(real.width.min(cpx(320.0)), real.height.min(cpx(160.0)));
            // Its corner is that of the panel, unless that is too far from the pointer.
            let held = |at: Pixels, most: f32| at - (at + px(frame_of(id))).min(cpx(most));
            let inset = point(held(at.x, 300.0), held(at.y, 12.0));
            cx.new(|_| Ghost { name: name.clone(), size, inset })
        }
    }

    pub(super) fn drag_line(&mut self, ev: &DragMoveEvent<LineDrag>, window: &mut Window, cx: &mut Context<Self>) {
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
                let along = |b: &Bounds<Pixels>| if area == Area::Right { (b.top(), b.size.height, at.y - self.held.y) } else { (b.left(), b.size.width, at.x - self.held.x) };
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
    pub(super) fn drag_panel(&mut self, ev: &DragMoveEvent<PanelDrag>, window: &mut Window, cx: &mut Context<Self>) {
        let (at, id) = (ev.event.position, ev.drag(cx).0);
        if self.moving.is_none() {
            let home = cx.weak_entity();
            let leave = cx.intercept_keystrokes(move |ev, window, cx| {
                if ev.keystroke.key == "escape" && cx.stop_active_drag(window) {
                    cx.stop_propagation();
                    let _ = home.update(cx, |h, cx| {
                        h.drop = None;
                        cx.notify();
                    });
                }
            });
            self.moving = Some((id, leave));
            cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
            cx.notify();
        }
        let screen = window.viewport_size();
        let l = self.layout.read(cx);
        let gap = cpx(GAP);
        let (right, bottom) = (self.body.right() - l.right_width(screen), self.body.bottom() - l.bottom_height(screen));
        // How far the pointer is from each of the two.
        let far = |b: Bounds<Pixels>| {
            let away = |at: Pixels, from: Pixels, to: Pixels| f32::from(at_least(from - at).max(at - to));
            away(at.x, b.left(), b.right()).hypot(away(at.y, b.top(), b.bottom()))
        };
        let column = Bounds::from_corners(point(right, self.body.top()), point(self.body.right(), bottom - gap));
        let row = Bounds::from_corners(point(self.body.left(), bottom), self.body.bottom_right());
        let area = if far(row) < far(column) { Area::Bottom } else { Area::Right };
        let before = l.shown(area).into_iter().filter(|p| *p != id).find(|p| {
            self.drawn.get(p).is_some_and(|b| if area == Area::Right { at.y < b.center().y } else { at.x < b.center().x })
        });
        if self.drop != Some((area, before)) {
            self.drop = Some((area, before));
            cx.notify();
        }
    }

    pub(super) fn line(&self, what: LineDrag, tip: String, cx: &mut Context<Self>) -> AnyElement {
        let flat = matches!(what, LineDrag::Bottom | LineDrag::Between(Area::Right, ..));
        let name = SharedString::from(match what {
            LineDrag::Between(_, a, b) => format!("line-{a}-{b}"),
            LineDrag::Right => "line-right".into(),
            LineDrag::Bottom => "line-bottom".into(),
        });
        let room = div().id(name.clone()).relative().flex_none().map(|d| if flat { d.h(cpx(GAP)).w_full() } else { d.w(cpx(GAP)).h_full() });
        // The lines between the panels are away while one of them moves.
        if self.moving.is_some() && matches!(what, LineDrag::Between(..)) {
            return room.into_any_element();
        }
        room.map(|d| if flat { d.cursor_row_resize() } else { d.cursor_col_resize() })
            .tooltip(ui::tip(tip))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                if let LineDrag::Between(_, a, _) = what
                    && let Some(first) = this.drawn.get(a)
                {
                    this.held = ev.position - first.bottom_right();
                }
            }))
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
            .child(Light { id: SharedString::from(format!("{name}-light")), flat })
            .into_any_element()
    }

    /// Whether the column or the row has anything to draw: a panel, or the place where one would be dropped.
    pub(super) fn has(&self, area: Area, cx: &App) -> bool {
        !self.layout.read(cx).shown(area).is_empty() || self.drop.is_some()
    }

    /// The column or the row with its panels; while one moves, its place among them.
    pub(super) fn area(&mut self, area: Area, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let shown = self.layout.read(cx).shown(area);
        if self.drop.is_none() && shown.iter().all(|id| self.moves(id)) {
            return None;
        }
        let mut out = div().relative().flex().min_w_0().min_h_0().size_full().when(area == Area::Right || self.column, |d| d.flex_col());
        let column = self.column;
        let mut story = (area == Area::Right && wrapped::EntryCard::shown(cx)).then(|| div().flex_none().pt(cpx(GAP)).when(column, |d| d.pb(cpx(GAP))).child(ui::scope::base(self.story.clone())));
        let under = if shown.contains(&"p-research") { Some("p-research") } else { shown.first().copied() };
        let hole = || {
            let glow = BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.12)).blur_radius(cpx(22.0)).inset();
            let mut hole = div().flex_basis(relative(0.0)).min_w(cpx(SMALLEST)).min_h(cpx(SMALLEST)).mx(cpx(1.0)).border_1().border_dashed().border_color(hand::either(c("accent"), hand::on())).bg(hand::touch(0.07)).shadow(vec![glow]);
            hole.style().flex_grow = Some(1.0);
            hole
        };
        let drop = self.drop.filter(|(a, _)| *a == area);
        for (i, id) in shown.iter().enumerate() {
            if i > 0 && !column {
                out = out.child(self.line(LineDrag::Between(area, shown[i - 1], id), t("layout.sash.title"), cx));
            }
            if drop == Some((area, Some(*id))) {
                out = out.child(hole());
            }
            // The one on its way leaves the gap beside its place behind.
            if !self.moves(id) {
                out = out.child(if *id == "p-notes" { self.note(area, window, cx) } else { self.panel(id, area, cx) });
            }
            if under == Some(*id) {
                out = out.children(story.take());
            }
        }
        if drop == Some((area, None)) {
            out = out.child(hole());
        }
        // Where a moved panel can go is outlined, stronger where it would go now.
        let edge = self.moving.is_some().then(|| div().absolute().inset(cpx(-3.0)).border_1().border_dashed().border_color(hand::rim(if drop.is_some() { 0.55 } else { 0.18 })));
        Some(out.children(edge))
    }
}
