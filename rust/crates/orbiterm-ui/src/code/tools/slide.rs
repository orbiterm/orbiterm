//! Monaco's scroll bars, and the mouse on them and on the minimap: a slider is dragged; a press beside it goes there. They are to be
//! seen while the mouse is over the editor, and for a moment when it scrolls.
use super::edge::{DOWN, Laid, SIDE, Scene, Seen};
use super::*;
use crate::hand;
use std::time::{Duration, Instant};

/// A slider's way: how long that is, the slider's size and place in it, and how far it goes for one pixel of the text.
#[derive(Clone, Copy)]
pub(super) struct Bar {
    pub(super) track: f64,
    size: f64,
    at: f64,
    ratio: f64,
}

impl Bar {
    pub(super) fn down(s: &Seen) -> Option<Bar> {
        Self::new(s.down.view, 0.0, s.down.whole, s.down.top)
    }

    /// The vertical one has the corner.
    pub(super) fn side(s: &Seen) -> Option<Bar> {
        Self::new(s.text_right() - s.gutter, DOWN, s.whole, s.left)
    }

    fn new(view: f64, corner: f64, whole: f64, at: f64) -> Option<Bar> {
        let (view, whole, at) = (view.round(), whole.round(), at.round());
        if whole <= view {
            return None;
        }
        let track = (view - corner).max(0.0);
        let size = (view * track / whole).floor().max(20.0);
        let ratio = (track - size) / (whole - view);
        Some(Bar { track, size, at: (at * ratio).round(), ratio })
    }

    fn has(&self, at: f64) -> bool {
        (self.at..self.at + self.size).contains(&at)
    }
}

/// An opacity that goes from nothing to all and back, evenly: which way, from what, since when.
#[derive(Default)]
pub(super) struct Fade(Cell<(bool, f32, Option<Instant>)>);

impl Fade {
    /// `out`: how many seconds it takes to go; it comes in a tenth of one.
    pub(super) fn to(&self, on: bool, out: f32) {
        if self.0.get().0 != on {
            self.0.set((on, self.now(out).0, Some(Instant::now())));
        }
    }

    /// The opacity, and whether it is on its way.
    pub(super) fn now(&self, out: f32) -> (f32, bool) {
        let (on, from, since) = self.0.get();
        let end = f32::from(u8::from(on));
        let part = since.map_or(1.0, |t| t.elapsed().as_secs_f32() / if on { 0.1 } else { out });
        if part >= 1.0 { (end, false) } else { (from + (end - from) * part, true) }
    }
}

/// How long the bars take to go.
const GONE: f32 = 0.8;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part {
    Mini,
    Down,
    Side,
}

/// Where the mouse is: over the editor, over the minimap, on which slider.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Over {
    pub(super) editor: bool,
    pub(super) mini: bool,
    pub(super) slider: Option<Part>,
}

/// A slider held: from where the mouse took it, what the text's place was, and at which places across it the mouse is still near.
#[derive(Clone, Copy)]
pub(super) struct Hold {
    pub(super) part: Part,
    start: f64,
    zero: f64,
    ratio: f64,
    was: f64,
    near: [f64; 3],
}

impl Hold {
    fn to(&self, along: f64, across: f64) -> f64 {
        // Windows' scroll bars go back when the mouse leaves them far at the side.
        if cfg!(windows) && self.near.iter().all(|at| (across - at).abs() > 140.0) {
            return self.was;
        }
        (self.zero + (along - self.start) / self.ratio).round()
    }
}

impl Scene {
    pub(super) fn held(&self, part: Part) -> bool {
        self.edge.hold.get().is_some_and(|h| h.part == part)
    }

    /// The text has moved: the bars are to be seen, and half a second after the last time they go, unless the mouse is there.
    pub(super) fn scrolled(&self, s: &Seen, cx: &mut App) {
        let at = (s.down.top, s.left);
        if self.edge.was.replace(Some(at)).is_none_or(|was| was == at) {
            return;
        }
        self.edge.bars.to(true, GONE);
        let (edge, id) = (Rc::downgrade(&self.edge), self.id);
        self.edge.hide.replace(Some(cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let Some(edge) = edge.upgrade().filter(|e| !e.over.get().editor && e.hold.get().is_none()) else { return };
            edge.bars.to(false, GONE);
            cx.update(|cx| cx.notify(id));
        })));
    }

    pub(super) fn paint_bars(&self, l: &Laid, window: &mut Window) {
        let s = &l.seen;
        let (shown, moving) = self.edge.bars.now(GONE);
        if moving {
            window.request_animation_frame();
        }
        if shown <= 0.0 {
            return;
        }
        let color = |part: Part| {
            let color = match (self.held(part), self.edge.over.get().slider == Some(part)) {
                (false, false) if hand::own() => ca("rule", 0.38),
                _ if hand::own() => hand::on().opacity(0.6),
                (true, _) => c("accent").opacity(1.0 / 3.0),
                (_, true) => c("code-fg").opacity(0.2),
                _ => c("code-fg").opacity(0.122),
            };
            color.opacity(shown)
        };
        let mut slider = |at: Bounds<Pixels>, part: Part| {
            if hand::own() { hand::paint_stripes(at, color(part), window) } else { window.paint_quad(fill(at, color(part))) }
        };
        if let Some(b) = l.side {
            slider(s.place(s.gutter + b.at, s.down.view - SIDE, b.size, SIDE), Part::Side);
        }
        if let Some(b) = l.down {
            slider(s.place(s.wide - DOWN, b.at, DOWN, b.size), Part::Down);
        }
    }

    /// Along the slider's way and across it.
    fn at(part: Part, s: &Seen, mouse: Point<Pixels>) -> (f64, f64) {
        let css = |v: Pixels| f64::from(f32::from(v)) / s.zoom;
        let at = mouse - s.bounds.origin;
        if part == Part::Side { (css(at.x) - s.gutter, css(at.y)) } else { (css(at.y), css(at.x)) }
    }

    fn over(&self, l: &Laid, window: &Window) -> Over {
        let part = l.parts.iter().rev().find(|(_, hit)| hit.is_hovered(window)).map(|(part, _)| *part);
        let slider = part.filter(|part| {
            let along = Self::at(*part, &l.seen, window.mouse_position()).0;
            match part {
                Part::Mini => l.layout.slider.is_some_and(|(top, h)| (top..top + h).contains(&along)),
                Part::Down => l.down.is_some_and(|b| b.has(along)),
                Part::Side => l.side.is_some_and(|b| b.has(along)),
            }
        });
        Over { editor: part.is_some() || l.all.is_hovered(window), mini: part == Some(Part::Mini), slider }
    }

    /// The bars and the minimap's slider come and go with the mouse.
    fn look(&self, over: Over, cx: &mut App) {
        let was = self.edge.over.replace(over);
        self.edge.bars.to(over.editor || self.held(Part::Down) || self.held(Part::Side), GONE);
        self.edge.mini.slider.to(over.mini || self.held(Part::Mini), 0.1);
        if was != over {
            cx.notify(self.id);
        }
    }

    fn scroll(&self, part: Part, s: &Seen, to: f64, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            let y = state.scroll_y_f64();
            if part == Part::Side {
                let to = to.clamp(0.0, (s.whole - (s.text_right() - s.gutter)).max(0.0));
                state.set_scroll_offset(point(px((-to * s.zoom) as f32), px(y as f32)), cx);
                state.set_scroll_y_f64(y, cx);
            } else {
                state.set_scroll_y_f64(-to.clamp(0.0, s.down.whole - s.down.view) * s.zoom, cx);
            }
        });
    }

    fn press(&self, l: &Laid, part: Part, mouse: Point<Pixels>, slider: bool, cx: &mut App) {
        let s = &l.seen;
        let (along, across) = Self::at(part, s, mouse);
        if part == Part::Mini {
            if slider {
                let left = s.text_right() - DOWN;
                self.edge.hold.set(Some(Hold { part, start: along, zero: s.down.top, ratio: l.layout.ratio, was: s.down.top, near: [across, left, left + s.mini] }));
            } else {
                // The row comes to the middle.
                let row = (along * s.dpr / super::super::minimap::Grid::new(s.dpr).row() as f64) as usize + l.layout.rows.start;
                let row = row.min(s.down.rows - 1);
                self.scroll(part, s, s.y(row) + s.down.line / 2.0 - s.down.view / 2.0, cx);
            }
            return;
        }
        let Some(bar) = (if part == Part::Down { l.down } else { l.side }) else { return };
        let (mut at, mut was) = (bar.at, if part == Part::Down { s.down.top } else { s.left });
        if !slider {
            let most = (bar.track - bar.size) / bar.ratio;
            was = ((along - bar.size / 2.0) / bar.ratio).round().clamp(0.0, most);
            at = (was * bar.ratio).round();
            self.scroll(part, s, was, cx);
        }
        self.edge.hold.set(Some(Hold { part, start: along, zero: at / bar.ratio, ratio: bar.ratio, was, near: [across; 3] }));
    }

    pub(super) fn listen(self: &Rc<Self>, laid: &Rc<Laid>, window: &mut Window) {
        let (me, l) = (self.clone(), laid.clone());
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            let part = l.parts.iter().rev().find(|(_, hit)| hit.is_hovered(window)).map(|p| p.0);
            if let Some(part) = part.filter(|_| phase == DispatchPhase::Bubble && ev.button == MouseButton::Left) {
                let over = me.over(&l, window);
                me.press(&l, part, ev.position, over.slider == Some(part), cx);
                cx.notify(me.id);
            }
        });
        let (me, l) = (self.clone(), laid.clone());
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            match me.edge.hold.get() {
                Some(hold) if ev.pressed_button == Some(MouseButton::Left) => {
                    let (along, across) = Self::at(hold.part, &l.seen, ev.position);
                    me.scroll(hold.part, &l.seen, hold.to(along, across), cx);
                }
                Some(_) => me.edge.hold.set(None),
                None => {}
            }
            me.look(me.over(&l, window), cx);
        });
        let (me, l) = (self.clone(), laid.clone());
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left && me.edge.hold.take().is_some() {
                me.look(me.over(&l, window), cx);
                cx.notify(me.id);
            }
        });
        let me = self.clone();
        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && me.edge.hold.get().is_none() {
                me.look(Over::default(), cx);
            }
        });
    }
}
