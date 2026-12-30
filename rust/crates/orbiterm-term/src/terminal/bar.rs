//! The bar of the terminal's history, as the old apps' terminals have it. On the Mac it is SwiftTerm's: the system's thin knob, there
//! while the person scrolls and a second and a half longer. On Windows it is xterm's, as wide as the room it has beside the text: there
//! while the pointer is over the terminal, and half a second after the text has moved, whoever moved it.
use super::*;

/// Its sizes and times. The Mac's were measured on an `NSScroller`.
struct Look {
    room: f32,
    /// The knob's width and least length, and what is free beside it and at its ends.
    knob: f32,
    least: f32,
    edge: f32,
    stays: Duration,
    comes: Duration,
    goes: Duration,
}

const LOOK: Look = if cfg!(windows) {
    let (stays, comes, goes) = (Duration::from_millis(500), Duration::from_millis(100), Duration::from_millis(800));
    Look { room: 14.0, knob: 14.0, least: 20.0, edge: 0.0, stays, comes, goes }
} else {
    let (stays, comes, goes) = (Duration::from_millis(1500), Duration::ZERO, Duration::from_millis(250));
    Look { room: 15.0, knob: 4.0, least: 26.0, edge: 3.0, stays, comes, goes }
};

/// What xterm keeps free for it at the right of the text.
pub(super) const BAR_ROOM: f32 = LOOK.room;
/// xterm: so far beside the bar, a held knob goes back to where it was.
const ASTRAY: f32 = 140.0;
/// The Mac's: how soon a held press beside the knob goes a page further, and then each time.
const AGAIN: [Duration; 2] = [Duration::from_millis(500), Duration::from_millis(50)];

#[derive(Default)]
pub(super) struct Bar {
    /// Where it is on the screen, while it shows.
    lane: Option<Lane>,
    held: Option<Held>,
    /// Windows: the pointer is over the terminal, and over the knob.
    over: bool,
    lit: bool,
    /// It stays till then, with nobody at it.
    until: Option<Instant>,
    fade: Fade,
    /// The history's rows, the first one shown and how many are, when it was drawn last.
    seen: (u64, u64, u64),
    /// xterm leaves the knob between two rows: the row that is shown for it, and the place.
    between: Option<(u64, f64)>,
    watched: bool,
}

#[derive(Clone, Copy)]
struct Lane {
    room: Bounds<Pixels>,
    knob: Bounds<Pixels>,
    /// Where the knob's way begins and how far it goes, for so many rows.
    start: Pixels,
    travel: Pixels,
    rows: u64,
}

enum Held {
    /// How far down the knob it is held; where the pointer was, and the place then.
    Knob { grab: Pixels, x: Pixels, from: f64 },
    /// The Mac's, pressed beside the knob: a page up or down, over and over until the knob is there.
    Beside { up: bool, y: Pixels, _again: Task<()> },
}

/// How strong it is drawn: from where to where, since when and for how long.
#[derive(Default, Clone, Copy, PartialEq)]
struct Fade {
    from: f32,
    to: f32,
    since: Option<Instant>,
    lasts: Duration,
}

impl Fade {
    /// What is left of it.
    fn left(&self, now: Instant) -> Duration {
        self.since.map_or(Duration::ZERO, |since| self.lasts.saturating_sub(now.saturating_duration_since(since)))
    }

    fn strength(&self, now: Instant) -> f32 {
        let left = self.left(now);
        if left.is_zero() { self.to } else { self.to + (self.from - self.to) * left.div_duration_f32(self.lasts) }
    }
}

impl Bar {
    fn stay(&mut self, now: Instant) {
        self.until = Some(now + LOOK.stays);
    }

    /// Where it stands while `row` is the first one shown.
    fn place(&self, row: u64) -> f64 {
        self.between.filter(|(at, _)| *at == row).map_or(row as f64, |(_, at)| at)
    }

    /// The wheel was turned: the Mac's shows even where there is nowhere to go.
    pub(super) fn wheel(&mut self) {
        if !cfg!(windows) {
            self.stay(Instant::now());
        }
    }

    /// Lets it come, stay or go, as it should now. Says when to look again.
    fn turn(&mut self, now: Instant, still: bool) -> Option<Duration> {
        let kept = self.over || self.held.is_some();
        let rest = self.until.map_or(Duration::ZERO, |until| until.saturating_duration_since(now));
        let to = if kept || !rest.is_zero() { 1.0 } else { 0.0 };
        if to != self.fade.to {
            let from = self.fade.strength(now);
            let whole = if to == 1.0 { LOOK.comes } else if still { Duration::ZERO } else { LOOK.goes };
            self.fade = Fade { from, to, since: Some(now), lasts: whole.mul_f32((to - from).abs()) };
        }
        let left = self.fade.left(now);
        if !left.is_zero() {
            return Some(left);
        }
        self.fade = Fade { from: to, to, ..Fade::default() };
        (!kept && !rest.is_zero()).then_some(rest)
    }
}

impl Grid {
    /// Finds its place for this frame, in the terminal's `bounds`. Says when to look again.
    pub(super) fn lay_bar(&mut self, bounds: Bounds<Pixels>, still: bool) -> Option<Duration> {
        let (now, sb, by_person) = (Instant::now(), self.vt.scrollbar(), self.vt.take_moved());
        let seen = std::mem::replace(&mut self.bar.seen, (sb.total, sb.offset, sb.len));
        let moved = if cfg!(windows) { seen != self.bar.seen } else { by_person };
        let rows = if self.vt.alt_screen() { 0 } else { sb.total.saturating_sub(sb.len) };
        self.bar.lane = None;
        if rows == 0 {
            // Nothing to scroll: it is gone at once.
            self.bar = Bar { seen: self.bar.seen, over: self.bar.over, watched: self.bar.watched, ..Bar::default() };
            return None;
        }
        if moved {
            self.bar.stay(now);
        }
        let wait = self.bar.turn(now, still);
        if self.bar.fade.strength(now) == 0.0 && wait.is_none() {
            return None;
        }

        let [_, top, right, _] = pad();
        let room = if cfg!(windows) {
            let place = point(bounds.right() - px(right), bounds.top() + px(top));
            Bounds::new(place, size(px(LOOK.room), self.cell.height * f32::from(self.vt.rows)))
        } else {
            Bounds::new(point(bounds.right() - px(LOOK.room), bounds.top()), size(px(LOOK.room), bounds.size.height))
        };
        let way = f32::from(room.size.height) - LOOK.edge * 2.0;
        let part = sb.len as f32 / sb.total as f32;
        let long = if cfg!(windows) { (way * part).floor() } else { (way * part.max(0.01)).round() }.max(LOOK.least);
        if long > way {
            return wait;
        }
        let at = self.bar.place(sb.offset);
        let down = (way - long) * (at / rows as f64) as f32;
        let down = if cfg!(windows) { down.round() } else { down };
        let start = room.top() + px(LOOK.edge);
        let place = point(room.right() - px(LOOK.edge + LOOK.knob), start + px(down));
        let knob = Bounds::new(place, size(px(LOOK.knob), px(long)));
        self.bar.lane = Some(Lane { room, knob, start, travel: px(way - long), rows });
        wait
    }

    /// Where the pointer is the bar's: xterm's no longer while it goes.
    pub(super) fn bar_room(&self) -> Option<Bounds<Pixels>> {
        self.bar.lane.filter(|_| !cfg!(windows) || self.bar.fade.to == 1.0).map(|lane| lane.room)
    }

    pub(super) fn paint_bar(&self, window: &mut Window, cx: &App) {
        let (bar, now) = (&self.bar, Instant::now());
        let Some(lane) = bar.lane else { return };
        let color = if !cfg!(windows) {
            white().opacity(0.55)
        } else {
            hsla(vt::theme().fg).opacity(if bar.held.is_some() { 0.5 } else if bar.lit { 0.4 } else { 0.2 })
        };
        let round = if cfg!(windows) { px(0.0) } else { lane.knob.size.width / 2.0 };
        let knob = fill(lane.knob, color).corner_radii(round);
        let Some(since) = bar.fade.since.filter(|_| !bar.fade.left(now).is_zero()) else { return window.paint_quad(knob) };
        let began = cx.animation_time().saturating_sub(now.saturating_duration_since(since));
        let of = |strength| Transformation::default().with_alpha(strength);
        let way = TimedTransformation::once(began, bar.fade.lasts).from(of(bar.fade.from)).to(of(bar.fade.to));
        window.with_timed(way, lane.room, |window| window.paint_quad(knob));
    }

    /// xterm's wheel: so many rows up, which needn't be whole.
    pub(super) fn turn_bar(&mut self, rows: f32) {
        let sb = self.vt.scrollbar();
        let at = self.bar.place(sb.offset) - f64::from(rows);
        self.go_to(at.clamp(0.0, sb.total.saturating_sub(sb.len) as f64));
    }

    fn go_to(&mut self, at: f64) {
        let row = if cfg!(windows) { at.round() } else { at.floor() };
        self.bar.between = cfg!(windows).then_some((row as u64, at));
        self.vt.scroll_to_row(row as usize);
    }

    /// The pointer that holds the bar is at `at`.
    fn hold_bar(&mut self, at: Point<Pixels>) {
        let Some(lane) = self.bar.lane else { return };
        match &mut self.bar.held {
            Some(Held::Knob { x, from, .. }) if cfg!(windows) && f32::from((at.x - *x).abs()) > ASTRAY => {
                let from = *from;
                self.go_to(from);
            }
            Some(Held::Knob { grab, .. }) => {
                let part = ((at.y - *grab - lane.start) / lane.travel.max(px(0.01))).clamp(0.0, 1.0);
                self.go_to(f64::from(part) * lane.rows as f64);
            }
            Some(Held::Beside { y, .. }) => *y = at.y,
            None => {}
        }
    }

    /// A page towards the pointer, if the knob isn't there yet.
    fn page_bar(&mut self) {
        let (Some(Held::Beside { up, y, .. }), Some(lane)) = (&self.bar.held, self.bar.lane) else { return };
        let page = self.vt.rows as isize;
        if *up && *y < lane.knob.top() {
            self.vt.scroll_viewport(-page);
        } else if !*up && *y >= lane.knob.bottom() {
            self.vt.scroll_viewport(page);
        }
    }
}

impl TerminalView {
    /// The left button went down: true when that is the bar's.
    pub(super) fn press_bar(&mut self, ev: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        let mut g = self.grid.borrow_mut();
        let Some(mut lane) = g.bar.lane.filter(|_| g.bar_room().is_some_and(|room| room.contains(&ev.position))) else { return false };
        let y = ev.position.y;
        let on_knob = y >= lane.knob.top() && y < lane.knob.bottom();
        if !on_knob && !cfg!(windows) && !ev.modifiers.alt {
            g.bar.held = Some(Held::Beside { up: y < lane.knob.top(), y, _again: Self::page_again(cx) });
            g.page_bar();
        } else {
            if !on_knob {
                // The knob's middle comes to the pointer.
                let top = (y - lane.knob.size.height / 2.0 - lane.start).clamp(px(0.0), lane.travel);
                g.go_to(f64::from(top / lane.travel.max(px(0.01))) * lane.rows as f64);
                lane.knob.origin.y = lane.start + top;
            }
            let from = g.bar.place(g.vt.scrollbar().offset);
            g.bar.held = Some(Held::Knob { grab: y - lane.knob.top(), x: ev.position.x, from });
        }
        drop(g);
        cx.notify();
        true
    }

    fn page_again(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let [first, next] = AGAIN;
            let mut wait = first;
            loop {
                cx.background_executor().timer(wait).await;
                wait = next;
                let on = this.update(cx, |this, cx| {
                    this.grid.borrow_mut().page_bar();
                    cx.notify();
                });
                if on.is_err() {
                    break;
                }
            }
        })
    }

    /// The pointer moved: true while it holds the bar.
    pub(super) fn drag_bar(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        if self.grid.borrow().bar.held.is_none() {
            return false;
        }
        if ev.pressed_button != Some(MouseButton::Left) {
            return self.let_bar_go(cx);
        }
        self.grid.borrow_mut().hold_bar(ev.position);
        cx.notify();
        true
    }

    /// The button came up: true when it held the bar.
    pub(super) fn let_bar_go(&mut self, cx: &mut Context<Self>) -> bool {
        let bar = &mut self.grid.borrow_mut().bar;
        let held = bar.held.take().is_some();
        if held {
            // xterm's goes at once when the pointer isn't over the terminal any more.
            if cfg!(windows) { bar.until = None } else { bar.stay(Instant::now()) }
            cx.notify();
        }
        held
    }

    /// Windows: the pointer came over the terminal, left it, or moved in it.
    pub(super) fn bar_pointer(&mut self, over: bool, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if !cfg!(windows) {
            return;
        }
        let mut g = self.grid.borrow_mut();
        let lit = at.is_some_and(|at| g.bar_room().is_some() && g.bar.lane.is_some_and(|lane| lane.knob.contains(&at)));
        if (over, lit) != (g.bar.over, g.bar.lit) {
            if !over {
                g.bar.until = None;
            }
            (g.bar.over, g.bar.lit) = (over, lit);
            cx.notify();
        }
    }

    /// While it comes, stays for a time or goes, one timer waits for the next step.
    pub(super) fn watch_bar(&mut self, wait: Duration, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.grid.borrow_mut().bar.watched, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut wait = wait;
            loop {
                cx.background_executor().timer(wait).await;
                let next = this.update(cx, |this, cx| {
                    let bar = &mut this.grid.borrow_mut().bar;
                    let before = bar.fade;
                    let next = bar.turn(Instant::now(), cx.reduce_motion());
                    bar.watched = next.is_some();
                    if bar.fade != before {
                        cx.notify();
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
}
