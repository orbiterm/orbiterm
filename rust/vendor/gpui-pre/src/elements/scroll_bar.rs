//! ORBITERM: the scroll bars of everything that scrolls (`div` with `overflow: scroll`, `list`, `uniform_list`), in one place:
//! where they lie, when they show, fade and widen, what a press and a drag on them do. How they look comes from the app
//! ([`ScrollBars`]); without it there are none.
//!
//! Over what scrolls (AppKit's overlay bars) a bar shows while its box moves and goes by itself. Else it stays and takes its
//! room from the box: a frame in which a box gets or loses that room is drawn again before anybody sees it (`Window::draw`).

use super::{
    scroll_motion::{Glide, Way},
    scroll_stretch::Stretch,
};
use crate::{
    Along, App, Axis, Bounds, ContentMask, CursorStyle, DispatchPhase, EntityId, Global, Hitbox, HitboxBehavior, HitboxId, Hsla, ListState,
    Modifiers, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollDelta,
    ScrollEvent, Size, Style, TimedTransformation, TouchPhase, Transformation, Window, fill, point, px, size,
};
use scheduler::Instant;
use smallvec::SmallVec;
use std::{cell::RefCell, rc::Rc, time::Duration};

/// How long a bar stays after the last move, how long it fades and how long it takes to widen (measured on AppKit's).
const HOLD: Duration = Duration::from_millis(500);
const FADE: Duration = Duration::from_millis(250);
const WIDEN: Duration = Duration::from_millis(125);

/// What a box says about its bars: css's `scrollbar-width` and `scrollbar-color`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollBar {
    /// It scrolls without any.
    None,
    /// It has them; without a colour they are the system's own.
    Shown {
        /// `scrollbar-width: thin`.
        thin: bool,
        /// `scrollbar-color`, with nothing under the thumb.
        color: Option<Hsla>,
    },
}

/// How the bars look. The app sets it at its start.
#[derive(Clone, Copy)]
pub struct ScrollBars {
    /// Over what scrolls and only while it does, or always there with a room of their own. `None`: as the system says.
    pub over: Option<bool>,
    /// They behave as Chromium's on Windows, else as AppKit's.
    pub chromium: bool,
    /// The bars of a box that says nothing.
    pub usual: fn() -> ScrollBar,
    /// Their sizes.
    pub shape: fn(thin: bool, over: bool) -> ScrollBarShape,
    /// The thumb of a bar without a colour of its own.
    pub thumb: Hsla,
    /// What lies under that thumb, where it shows.
    pub track: Hsla,
    /// The thumb's colour under the pointer and while it is held.
    pub lit: fn(Hsla) -> Hsla,
    /// The thumb in stripes across it: how long each is, and how far it is from one to the next.
    pub stripes: fn() -> Option<(Pixels, Pixels)>,
}

impl Global for ScrollBars {}

/// The sizes of a bar.
#[derive(Clone, Copy, Debug)]
pub struct ScrollBarShape {
    /// What it takes from the box; over it, where the pointer finds it.
    pub room: Pixels,
    /// The thumb's thickness.
    pub thumb: Pixels,
    /// The thumb once the pointer has been on the bar.
    pub wide: Pixels,
    /// Between thumb and box, beside the bar.
    pub edge: Pixels,
    /// The same at its two ends.
    pub end: Pixels,
    /// The thumb's least length.
    pub least: Pixels,
    /// The length of the buttons with an arrow.
    pub arrow: Pixels,
}

/// What a scrolling element remembers from frame to frame.
#[derive(Default, Debug)]
pub(crate) struct ScrollState {
    id: usize,
    view: Option<EntityId>,
    chromium: bool,
    /// The box less its rooms, and how far it scrolls each way.
    length: Size<Pixels>,
    max: Point<Pixels>,
    bars: [Bar; 2],
    /// Where the box was in the last frame: what has moved since shows its bar.
    seen: Option<Point<Pixels>>,
    /// What the bars take, `x` beside the box and `y` under it.
    room: Point<Pixels>,
    /// The box and what is beyond it when a room was given back: if it was asked for again, it stays.
    given_back: Option<(Size<Pixels>, Point<Pixels>)>,
    drag: Option<Drag>,
    press: Option<Press>,
    presses: usize,
    watched: bool,
    pub(crate) glide: Option<Glide>,
    stretch: Stretch,
}

#[derive(Default, Debug, Clone, Copy)]
struct Bar {
    /// Shown, and moved last then.
    moved: Option<Instant>,
    fading: Option<Instant>,
    wide: Option<Instant>,
    over: bool,
    lit: bool,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    axis: Axis,
    /// Where on the thumb it is held.
    grab: Pixels,
    from: Pixels,
    at: Pixels,
}

#[derive(Debug, Clone, Copy)]
struct Press {
    id: usize,
    by: Pixels,
    arrow: bool,
}

/// What a scrolling element tells of itself in its prepaint.
pub(crate) struct Scrolled {
    /// Its name in the `ScrollChain`.
    pub(crate) id: usize,
    pub(crate) hitbox: HitboxId,
    /// Inside the border.
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) axes: Point<bool>,
    /// How much longer the content is than the place for it; below zero when it fits.
    pub(crate) beyond: Point<Pixels>,
    pub(crate) at: Point<Pixels>,
    /// Whether it has moved since the last frame.
    pub(crate) moved: Point<bool>,
}

/// What the bars move.
#[derive(Clone)]
pub(crate) enum ScrollTarget {
    Offset(Rc<RefCell<Point<Pixels>>>),
    List(ListState),
}

impl ScrollTarget {
    fn place(&self) -> Point<Pixels> {
        match self {
            Self::Offset(offset) => *offset.borrow(),
            Self::List(list) => point(px(0.0), -list.estimated_top()),
        }
    }

    fn at(&self, axis: Axis) -> Pixels {
        -self.place().along(axis)
    }

    fn go(&self, axis: Axis, to: Pixels, window: &mut Window, cx: &mut App) {
        match self {
            Self::Offset(offset) => {
                let place = offset.borrow().apply_along(axis, |_| -to);
                *offset.borrow_mut() = place;
            }
            Self::List(list) => list.go_to_estimated(to, window, cx),
        }
    }
}

/// The bars of one frame, from prepaint to paint.
pub(crate) struct Bars {
    state: Rc<RefCell<ScrollState>>,
    hitbox: HitboxId,
    parts: SmallVec<[Part; 2]>,
}

#[derive(Clone)]
struct Part {
    axis: Axis,
    hitbox: Hitbox,
    /// The way of the thumb, all across the bar.
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    back: Bounds<Pixels>,
    color: Hsla,
    track_color: Hsla,
    stripes: Option<(Pixels, Pixels)>,
    travel: Pixels,
    max: Pixels,
    view: Pixels,
    arrow: Pixels,
    fading: Option<Instant>,
    /// Goes by itself when nothing moves.
    over: bool,
}

pub(crate) fn inside_border(bounds: Bounds<Pixels>, style: &Style, window: &Window) -> Bounds<Pixels> {
    let border = style.border_widths.to_pixels(window.rem_size());
    Bounds::from_corners(
        bounds.origin + point(border.left, border.top),
        bounds.bottom_right() - point(border.right, border.bottom),
    )
}

/// A piece of a bar at the right (or lower) edge of `bounds`.
fn piece(axis: Axis, bounds: Bounds<Pixels>, edge: Pixels, width: Pixels, start: Pixels, length: Pixels) -> Bounds<Pixels> {
    match axis {
        Axis::Vertical => Bounds::new(
            point(bounds.right() - edge - width, bounds.top() + start),
            size(width, length),
        ),
        Axis::Horizontal => Bounds::new(
            point(bounds.left() + start, bounds.bottom() - edge - width),
            size(length, width),
        ),
    }
}

impl ScrollState {
    pub(crate) fn room(&self) -> Point<Pixels> {
        self.room
    }

    /// What is in the box isn't drawn under a bar that has its room.
    pub(crate) fn mask(&self, bounds: Bounds<Pixels>) -> Option<ContentMask<Pixels>> {
        let size = bounds.size - size(self.room.x, self.room.y);
        (self.room != Point::default()).then(|| ContentMask { bounds: Bounds::new(bounds.origin, size) })
    }

    /// Which ways the box has moved since the last time.
    pub(crate) fn moved_to(&mut self, place: Point<Pixels>) -> Point<bool> {
        let last = self.seen.replace(place).unwrap_or(place);
        point(last.x != place.x, last.y != place.y)
    }

    pub(crate) fn chromium(&self) -> bool {
        self.chromium
    }

    pub(crate) fn length(&self) -> Size<Pixels> {
        self.length
    }

    pub(crate) fn max(&self) -> Point<Pixels> {
        self.max
    }

    /// How far beside its place the box is drawn in this frame.
    pub(crate) fn stretched(&mut self, window: &Window) -> Point<Pixels> {
        self.stretch.now(window)
    }

    /// Sends the box `by` further than it was going, there on a way or at once under reduced motion. False when that is nowhere else.
    pub(crate) fn send(
        this: &Rc<RefCell<Self>>,
        target: &ScrollTarget,
        by: Point<Pixels>,
        way: Way,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let mut state = this.borrow_mut();
        let place = target.place();
        let aim = state.glide.map_or(place, |glide| glide.to);
        let to = (aim + by).max(&-state.max).min(&Point::default());
        let axis = if by.x == px(0.0) { Axis::Vertical } else { Axis::Horizontal };
        if (to - aim).along(axis).abs() < px(0.01) {
            return false;
        }
        if cx.reduce_motion() {
            state.glide = None;
            drop(state);
            target.go(axis, -to.along(axis), window, cx);
        } else {
            state.glide = Some(Glide::new(place, to, way, state.chromium, state.glide));
            drop(state);
        }
        this.borrow().draw_anew(cx);
        true
    }

    pub(crate) fn send_to(&mut self, place: Point<Pixels>, to: Point<Pixels>, way: Way, cx: &mut App) {
        self.glide = Some(Glide::new(place, to, way, self.chromium, self.glide));
        self.draw_anew(cx);
    }

    /// What is above the view has got another height: the box stays on what it shows, and on its way.
    pub(crate) fn shift(&mut self, by: Point<Pixels>) {
        if let Some(seen) = &mut self.seen {
            *seen += by;
        }
        if let Some(glide) = &mut self.glide {
            glide.shift(by);
        }
    }

    pub(crate) fn draw_anew(&self, cx: &mut App) {
        if let Some(view) = self.view {
            cx.notify(view);
        }
    }

    /// A turn of the wheel by `by`, when it isn't one that moves the box there at once (`None`): on Windows a notch sends it on
    /// its way, on the Mac fingers pull it past its end. Else whether it moves.
    pub(crate) fn turn(
        this: &Rc<RefCell<Self>>,
        event: &ScrollEvent,
        by: Point<Pixels>,
        target: &ScrollTarget,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<bool> {
        let is_notch = matches!(event.delta, ScrollDelta::Lines(_));
        let mut state = this.borrow_mut();
        if state.chromium {
            drop(state);
            return (is_notch && !cx.reduce_motion()).then(|| Self::send(this, target, by, Way::Step, window, cx));
        }
        if is_notch {
            return None;
        }
        let pulls = match event.touch_phase {
            TouchPhase::Started => state.stretch.begin(),
            TouchPhase::Moved => window.scroll_chain.is_held_by(state.id),
            TouchPhase::Ended | TouchPhase::Cancelled => false,
        };
        let moves = if pulls {
            let (max, fingers) = (state.max, window.scroll_chain.fingers_on(state.id));
            state.stretch.pull(by, target.place(), max, fingers)
        } else if event.touch_phase == TouchPhase::Ended {
            state.stretch.let_go().then_some(true)
        } else {
            None
        };
        if moves == Some(true) {
            state.draw_anew(cx);
        }
        moves
    }

    /// A box on its way somewhere: `place` is where it is in this frame. Whoever else moves it ends that.
    pub(crate) fn advance(&mut self, place: &mut Point<Pixels>, window: &Window) {
        let Some(glide) = &mut self.glide else { return };
        if *place != glide.last {
            self.glide = None;
            return;
        }
        let (to, _, there) = glide.step();
        *place = to;
        if there {
            self.glide = None;
        } else {
            window.request_animation_frame();
        }
    }

    /// The same for a list, whose rows make up its height while it goes: how far it goes in this frame, and what part that is of
    /// the way that was left.
    pub(crate) fn advance_by(&mut self, window: &Window) -> Option<(Pixels, f32)> {
        let glide = self.glide.as_mut()?;
        let left = (glide.to - glide.last).y;
        let (_, by, there) = glide.step();
        if there {
            self.glide = None;
        } else {
            window.request_animation_frame();
        }
        Some((by.y, if there || left == px(0.0) { 1.0 } else { by.y / left }))
    }

    /// Fingers laid on the trackpad show the bars of the box under the pointer.
    pub(crate) fn touched(&mut self) {
        for axis in [Axis::Vertical, Axis::Horizontal] {
            if self.max.along(axis) > px(0.0) {
                let bar = &mut self.bars[axis as usize];
                (bar.moved, bar.fading) = (Some(Instant::now()), None);
            }
        }
    }

    /// Whether the rooms of the last frame are right; if not, the frame is drawn again with these.
    fn make_room(&mut self, wants: Point<Pixels>, size: Size<Pixels>, beyond: Point<Pixels>) -> bool {
        let mut wants = wants;
        if self.room.x > wants.x || self.room.y > wants.y {
            if self.given_back == Some((size, beyond)) {
                wants = wants.max(&self.room);
            } else {
                self.given_back = Some((size, beyond));
            }
        } else if wants == Point::default() {
            self.given_back = None;
        }
        std::mem::replace(&mut self.room, wants) != wants
    }

    /// What is to do about the bars now, and when to look again. `None`: all are gone.
    fn look_again(&mut self, window: &Window, now: Instant) -> (bool, Option<Duration>) {
        let busy = self.drag.is_some() || self.press.is_some() || window.scroll_chain.fingers_on(self.id);
        let (mut changed, mut next) = (false, None::<Duration>);
        for bar in &mut self.bars {
            let Some(moved) = bar.moved else { continue };
            let wait = if let Some(since) = bar.fading {
                if now - since >= FADE {
                    *bar = Bar::default();
                    changed = true;
                    continue;
                }
                FADE - (now - since)
            } else if busy || bar.over {
                bar.moved = Some(now);
                HOLD
            } else if now - moved >= HOLD {
                bar.fading = Some(now);
                changed = true;
                FADE
            } else {
                HOLD - (now - moved)
            };
            next = Some(next.map_or(wait, |next| next.min(wait)));
        }
        self.watched = next.is_some();
        (changed, next)
    }

    /// While a bar shows, one timer waits for its end.
    fn watch(this: &Rc<RefCell<Self>>, window: &Window, cx: &App) {
        if std::mem::replace(&mut this.borrow_mut().watched, true) {
            return;
        }
        let state = Rc::downgrade(this);
        window
            .spawn(cx, async move |cx| {
                let mut wait = HOLD;
                loop {
                    cx.background_executor().timer(wait).await;
                    let next = cx.update(|window, cx| {
                        let state = state.upgrade()?;
                        let (changed, next) = state.borrow_mut().look_again(window, Instant::now());
                        let view = state.borrow().view;
                        if changed && let Some(view) = view {
                            cx.notify(view);
                        }
                        next
                    });
                    match next {
                        Ok(Some(next)) => wait = next,
                        _ => break,
                    }
                }
            })
            .detach();
    }

    pub(crate) fn prepaint(
        this: &Rc<RefCell<Self>>,
        own: Option<ScrollBar>,
        scrolled: Scrolled,
        window: &mut Window,
        cx: &App,
    ) -> Option<Bars> {
        let look = cx.try_global::<ScrollBars>().copied();
        let look = look.and_then(|look| match own.unwrap_or_else(look.usual) {
            ScrollBar::None => None,
            ScrollBar::Shown { thin, color } => Some((look, thin, color)),
        });
        let mut state = this.borrow_mut();
        let state = &mut *state;
        let Scrolled { id, hitbox, bounds, axes, beyond, at, moved } = scrolled;
        let view = window.current_view();
        (state.id, state.view) = (id, Some(view));
        let reach = |axis| if axes.along(axis) && beyond.along(axis) >= px(1.0) { beyond.along(axis) } else { px(0.0) };
        state.max = point(reach(Axis::Horizontal), reach(Axis::Vertical));
        state.length = bounds.size;
        let stretch = state.stretch.now(window);

        let mut parts = SmallVec::new();
        let mut wants = Point::default();
        if let Some((look, thin, color)) = look {
            state.chromium = look.chromium;
            let over = look.over.unwrap_or_else(|| cx.should_auto_hide_scrollbars());
            let shape = (look.shape)(thin, over);
            let is_long = |axis| state.max.along(axis) > px(0.0);
            if !over {
                wants = point(
                    if is_long(Axis::Vertical) { shape.room } else { px(0.0) },
                    if is_long(Axis::Horizontal) { shape.room } else { px(0.0) },
                );
            }
            state.length = bounds.size - size(wants.x, wants.y);
            let now = Instant::now();
            for axis in [Axis::Vertical, Axis::Horizontal] {
                let bar = &mut state.bars[axis as usize];
                if state.max.along(axis) <= px(0.0) {
                    *bar = Bar::default();
                    continue;
                }
                if over {
                    if moved.along(axis) || stretch.along(axis) != px(0.0) {
                        (bar.moved, bar.fading) = (Some(now), None);
                    }
                    if bar.moved.is_none() {
                        continue;
                    }
                }
                let bar = *bar;

                let ends = shape.end + shape.arrow;
                let across = if axis == Axis::Vertical { wants.y } else { wants.x };
                let (view_length, max) = (bounds.size.along(axis), beyond.along(axis));
                let way = view_length - across - ends * 2.0;
                let view_length = view_length - across;
                let shown = view_length - stretch.along(axis).abs();
                let length = (way * (shown / (view_length + max))).round().max(shape.least);
                let travel = way - length;
                if travel < px(0.0) {
                    continue;
                }
                let drag = state.drag.filter(|drag| drag.axis == axis);
                let at = drag.map_or(at.along(axis), |drag| drag.at).clamp(px(0.0), max);
                let start = ends + (travel * (at / max)).round();

                let wide = bar.wide.map_or(0.0, |since| ((now - since).as_secs_f32() / WIDEN.as_secs_f32()).min(1.0));
                if wide > 0.0 && wide < 1.0 {
                    window.request_animation_frame();
                }
                let width = shape.thumb + (shape.wide - shape.thumb) * wide;
                let thumb_color = color.unwrap_or(look.thumb);
                let track_color = if color.is_some() { crate::transparent_black() } else { look.track };
                let own_place = piece(axis, bounds, px(0.0), shape.room, px(0.0), view_length);
                parts.push(Part {
                    axis,
                    hitbox: window.insert_hitbox(own_place, HitboxBehavior::BlockMouseWithin(hitbox)),
                    track: piece(axis, bounds, px(0.0), shape.room, ends, way),
                    thumb: piece(axis, bounds, shape.edge, width, start, length),
                    back: piece(axis, bounds, shape.edge, width, shape.end, view_length - shape.end * 2.0),
                    color: if bar.lit || drag.is_some() { (look.lit)(thumb_color) } else { thumb_color },
                    track_color: if over { track_color.opacity(wide) } else { track_color },
                    stripes: (look.stripes)(),
                    travel,
                    max,
                    view: view_length,
                    arrow: shape.arrow,
                    fading: bar.fading,
                    over,
                });
            }
        }
        if state.make_room(wants, bounds.size, beyond) {
            window.scroll_rooms_changed.push(view);
        }
        if parts.is_empty() {
            return None;
        }
        Some(Bars { state: this.clone(), hitbox, parts })
    }
}

impl Bars {
    pub(crate) fn paint(self, target: ScrollTarget, window: &mut Window, cx: &mut App) {
        if self.parts.iter().any(|part| part.over) {
            ScrollState::watch(&self.state, window, cx);
        }
        for part in self.parts {
            part.paint(window, cx);
            window.set_cursor_style(CursorStyle::Arrow, &part.hitbox);
            part.listen_press(&self.state, &target, window);
            part.listen_move(&self.state, &target, self.hitbox, window);
        }
    }
}

impl Part {
    fn paint(&self, window: &mut Window, cx: &App) {
        let fade = self.fading.map(|since| {
            Box::new(TimedTransformation::once(since - cx.synced_animation_epoch, FADE).to(Transformation::default().with_alpha(0.0)))
        });
        if let Some((long, step)) = self.stripes {
            let (from, to) = (self.thumb.origin.along(self.axis), self.thumb.bottom_right().along(self.axis));
            let mut at = from;
            while at < to {
                let mut stripe = self.thumb;
                if self.axis == Axis::Vertical {
                    (stripe.origin.y, stripe.size.height) = (at, long.min(to - at));
                } else {
                    (stripe.origin.x, stripe.size.width) = (at, long.min(to - at));
                }
                window.paint_quad_with_fade(fill(stripe, self.color), fade.clone());
                at += step;
            }
            return;
        }
        for (bounds, color) in [(self.back, self.track_color), (self.thumb, self.color)] {
            let radius = bounds.size.width.min(bounds.size.height) / 2.0;
            window.paint_quad_with_fade(fill(bounds, color).corner_radii(radius), fade.clone());
        }
        if self.arrow > px(0.0) {
            self.paint_arrow(-1.0, window);
            self.paint_arrow(1.0, window);
        }
    }

    /// Chromium's triangle: 6 px wide and 4 long, a pixel off the button's middle towards the end.
    fn paint_arrow(&self, way: f32, window: &mut Window) {
        let bar = self.hitbox.bounds;
        let half = self.arrow / 2.0 - px(1.0);
        let middle = if way < 0.0 { bar.origin.along(self.axis) + half } else { bar.bottom_right().along(self.axis) - half };
        let across = self.axis.invert();
        let center = bar.center().along(across);
        let at = |along: f32, side: f32| {
            let (along, side) = (middle + px(along * way), center + px(side));
            if self.axis == Axis::Vertical { point(side, along) } else { point(along, side) }
        };
        let mut path = PathBuilder::fill();
        path.move_to(at(2.0, 0.0));
        path.line_to(at(-2.0, 3.0));
        path.line_to(at(-2.0, -3.0));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, self.color);
        }
    }

    fn listen_press(&self, state: &Rc<RefCell<ScrollState>>, target: &ScrollTarget, window: &mut Window) {
        let (part, state, target) = (self.clone(), state.clone(), target.clone());
        let view = window.current_view();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !part.hitbox.is_hovered(window) {
                return;
            }
            cx.stop_propagation();
            if event.button != MouseButton::Left {
                return;
            }
            window.capture_pointer(part.hitbox.id);
            window.scroll_chain.bar_is_held = true;
            let axis = part.axis;
            let place = event.position.along(axis);
            let chromium = state.borrow().chromium;
            let on_track = place >= part.track.origin.along(axis) && place < part.track.bottom_right().along(axis);
            let on_thumb = part.is_on_thumb(place);
            if on_thumb || (on_track && jumps(event.modifiers, chromium)) {
                let (start, length) = (part.thumb.origin.along(axis), part.thumb.size.along(axis));
                let from = target.at(axis);
                let grab = if on_thumb { place - start } else { length / 2.0 };
                let mut drag = Drag { axis, grab, from, at: from };
                if !on_thumb {
                    part.drag(&mut drag, event.position, chromium);
                    target.go(axis, drag.at, window, cx);
                }
                let mut state = state.borrow_mut();
                (state.glide, state.drag) = (None, Some(drag));
            } else {
                let by = if on_track || part.arrow <= px(0.0) { page(part.view, chromium) } else { px(40.0) };
                let back = place < part.thumb.origin.along(axis);
                let id = state.borrow().presses + 1;
                let press = Press { id, by: if back { -by } else { by }, arrow: !on_track };
                {
                    let mut state = state.borrow_mut();
                    (state.presses, state.press) = (id, Some(press));
                }
                part.step(press, &state, &target, window, cx);
                part.repeat(press, &state, &target, window, cx);
            }
            cx.notify(view);
        });
    }

    fn listen_move(&self, state: &Rc<RefCell<ScrollState>>, target: &ScrollTarget, own: HitboxId, window: &mut Window) {
        let view = window.current_view();
        let (part, it, target) = (self.clone(), state.clone(), target.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let mut state = it.borrow_mut();
            if event.pressed_button.is_none() && (state.drag.take().is_some() | state.press.take().is_some()) {
                window.release_pointer();
                window.scroll_chain.bar_is_held = false;
            }
            if let Some(mut drag) = state.drag.filter(|drag| drag.axis == part.axis) {
                part.drag(&mut drag, event.position, state.chromium);
                state.drag = Some(drag);
                drop(state);
                target.go(part.axis, drag.at, window, cx);
                cx.stop_propagation();
                cx.notify(view);
                return;
            }
            let over = part.hitbox.is_hovered(window);
            let lit = over && part.is_on_thumb(event.position.along(part.axis));
            let bar = &mut state.bars[part.axis as usize];
            if bar.fading.is_some() {
                return;
            }
            let mut changes = std::mem::replace(&mut bar.lit, lit) != lit;
            if part.over {
                bar.over = over;
                if own.is_hovered(window) {
                    bar.moved = Some(Instant::now());
                }
                if over && bar.wide.is_none() {
                    bar.wide = Some(Instant::now());
                    changes = true;
                }
            }
            if changes {
                cx.notify(view);
            }
        });

        let (it, axis) = (state.clone(), self.axis);
        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
            let bar = &mut it.borrow_mut().bars[axis as usize];
            if phase == DispatchPhase::Capture && (std::mem::take(&mut bar.over) || std::mem::take(&mut bar.lit)) {
                bar.lit = false;
                cx.notify(view);
            }
        });

        let it = state.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            let mut state = it.borrow_mut();
            if phase == DispatchPhase::Capture && (state.drag.is_some() || state.press.is_some()) {
                (state.drag, state.press) = (None, None);
                cx.stop_propagation();
                cx.notify(view);
            }
        });
    }

    fn is_on_thumb(&self, place: Pixels) -> bool {
        place >= self.thumb.origin.along(self.axis) && place < self.thumb.bottom_right().along(self.axis)
    }

    /// Where a held thumb brings the box. On Windows it goes back to where it was while the pointer is far beside the bar.
    fn drag(&self, drag: &mut Drag, pointer: Point<Pixels>, chromium: bool) {
        let across = self.axis.invert();
        let aside = pointer.along(across);
        let reach = px(8.0 * 15.0);
        let bar = self.hitbox.bounds;
        if chromium && (aside < bar.origin.along(across) - reach || aside >= bar.bottom_right().along(across) + reach) {
            drag.at = drag.from;
        } else if self.travel > px(0.0) {
            let start = pointer.along(self.axis) - drag.grab - self.track.origin.along(self.axis);
            drag.at = self.max * (start / self.travel).clamp(0.0, 1.0);
        }
    }

    fn step(&self, press: Press, state: &Rc<RefCell<ScrollState>>, target: &ScrollTarget, window: &mut Window, cx: &mut App) {
        let by = Point::default().apply_along(self.axis, |_| -press.by);
        ScrollState::send(state, target, by, Way::Step, window, cx);
    }

    /// The button stays down: on and on, on the track until the thumb is under the pointer.
    fn repeat(
        &self,
        press: Press,
        state: &Rc<RefCell<ScrollState>>,
        target: &ScrollTarget,
        window: &Window,
        cx: &App,
    ) {
        let (first, next) = if state.borrow().chromium { (250, 50) } else { (500, 50) };
        let (part, state, target) = (self.clone(), Rc::downgrade(state), target.clone());
        window
            .spawn(cx, async move |cx| {
                let mut wait = first;
                loop {
                    cx.background_executor().timer(Duration::from_millis(wait)).await;
                    wait = next;
                    let goes_on = cx.update(|window, cx| {
                        let Some(state) = state.upgrade().filter(|state| state.borrow().press.is_some_and(|it| it.id == press.id))
                        else {
                            return false;
                        };
                        let aim = state.borrow().glide.map_or(target.at(part.axis), |glide| -glide.to.along(part.axis));
                        let start = part.track.origin.along(part.axis) + part.travel * (aim / part.max);
                        let pointer = window.mouse_position().along(part.axis);
                        let is_beyond = if press.by < px(0.0) { pointer < start } else { pointer >= start + part.thumb.size.along(part.axis) };
                        if press.arrow || is_beyond {
                            part.step(press, &state, &target, window, cx);
                        }
                        true
                    });
                    if !goes_on.unwrap_or(false) {
                        break;
                    }
                }
            })
            .detach();
    }
}

/// A press beside the thumb brings it under the pointer at once: Option there, Shift here.
fn jumps(modifiers: Modifiers, chromium: bool) -> bool {
    if chromium { modifiers.shift } else { modifiers.alt }
}

/// How far a press beside the thumb goes, and Page Up and Down.
pub(crate) fn page(view: Pixels, chromium: bool) -> Pixels {
    if chromium { (view * 0.875).floor() } else { (view * 0.8).max(view - px(40.0)) }
}
