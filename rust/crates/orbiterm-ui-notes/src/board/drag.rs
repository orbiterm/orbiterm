//! Moving a tile: where each one sits, sliding to a new place, carrying it, dropping it.
use super::*;

/// A spring as the earlier page has them: how long, how much bounce.
#[derive(Clone, Copy)]
pub(super) struct Spring(f32, f32);

/// The notes stepping aside, the note let go, the note picked up.
const MAKE_ROOM: Spring = Spring(0.36, 0.12);
const SETTLE: Spring = Spring(0.34, 0.18);
const LIFT: Spring = Spring(0.25, 0.2);

impl Spring {
    /// How far it is after `t` seconds (0 to 1, a little past it at a bounce). `v`: how fast it was going already, in the whole
    /// way a second.
    fn at(self, t: f32, v: f32) -> f32 {
        let w = std::f32::consts::TAU / self.0;
        let z = 1.0 - self.1;
        let wd = w * (1.0 - z * z).max(1e-6).sqrt();
        1.0 - (-z * w * t).exp() * ((wd * t).cos() + (z * w - v) / wd * (wd * t).sin())
    }

    /// When it is within a thousandth of its end.
    fn rests(self, v: f32) -> f32 {
        let zw = (1.0 - self.1) * std::f32::consts::TAU / self.0;
        ((1000.0 * (1.0 - v / zw).abs().max(1.0)).ln() / zw).min(1.6)
    }
}

/// A tile on its way to its place.
pub(super) struct Slide {
    /// How far from its place it set out.
    from: Point<f32>,
    since: Instant,
    spring: Spring,
    speed: f32,
    /// It is the note let go: it comes down over the others.
    landing: bool,
}

impl Slide {
    fn to(from: Point<f32>, spring: Spring) -> Self {
        Slide { from, since: Instant::now(), spring, speed: 0.0, landing: false }
    }

    /// How much of the way is left, and how fast that goes, a second.
    fn left(&self) -> (f32, f32) {
        let t = self.since.elapsed().as_secs_f32();
        let at = |t: f32| 1.0 - self.spring.at(t.max(0.0), self.speed);
        (at(t), (at(t + 0.002) - at(t - 0.002)) / 0.004)
    }

    pub(super) fn going(&self) -> bool {
        self.since.elapsed().as_secs_f32() < self.spring.rests(self.speed)
    }
}

/// The note in the hand.
pub(super) struct Lift {
    pub(super) id: String,
    /// Its place among the others now, and the one the pointer rests over.
    pub(super) at: usize,
    over: Option<usize>,
    wait: Option<Task<()>>,
    /// Scrolls while it is held at the list's edge.
    edge: Option<Task<()>>,
    pointer: Point<Pixels>,
    /// Where on it it was taken.
    grab: Point<Pixels>,
}

#[derive(Clone)]
pub(super) struct Carried {
    pub(super) tile: Rc<Tile>,
    pub(super) side: f32,
    /// Where on it it was taken, known once it is.
    pub(super) grab: Rc<Cell<Point<Pixels>>>,
    pub(super) since: Instant,
}

/// How much larger a note in the hand is.
const LARGER: f32 = 0.04;

impl Render for Carried {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.since.elapsed().as_secs_f32();
        let up = if cx.reduce_motion() || t >= LIFT.rests(0.0) { 1.0 } else { LIFT.at(t, 0.0) };
        if up != 1.0 {
            window.request_animation_frame();
        }
        let size = 1.0 + LARGER * up;
        let deep = up.clamp(0.0, 1.0);
        let grown = self.side * size;
        let em = f32::from(orbiterm_ui::scope::em_size(window.viewport_size().width));
        let tile = page(&self.tile, grown, em * size, None, Vec::new(), Vec::new(), cx)
            .absolute()
            .left(px((self.side - grown) / 2.0))
            .top(px((self.side - grown) / 2.0))
            .bg(ca("bg", 1.0))
            .border_color(c("accent"))
            .shadow(carried_light(deep))
            .font_family(orbiterm_ui::mono())
            .text_size(px(em * size))
            .text_color(c("txt"));
        orbiterm_ui::scope::fs(tile)
    }
}

/// The shadow under a note in the hand and the light around it.
fn carried_light(k: f32) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(22.0 * k), black().opacity(0.6 * k)).blur_radius(px(54.0 * k)),
        BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.35 * k)).blur_radius(px(24.0 * k)),
    ]
}

impl NotesBoard {
    /// A note to a place among all of them; the others slide over.
    pub(super) fn move_to(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        let was = self.shown();
        self.reorder(id, to, cx);
        self.slide(&was, cx);
        cx.notify();
    }

    fn reorder(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        let Some(from) = self.notes.iter().position(|n| n.note.id == id).filter(|f| *f != to) else { return };
        let n = self.notes.remove(from);
        let to = to.min(self.notes.len());
        self.notes.insert(to, n);
        let (other, after) = if to > 0 { (&self.notes[to - 1], true) } else { (&self.notes[1], false) };
        if let Some(lib) = state::library(cx) {
            lib.move_note(id, &other.note.id, after);
        }
    }

    fn place(&self, i: usize, cx: &App) -> Point<f32> {
        let (cols, side, _) = self.grid;
        let i = i + self.lead(cx);
        let step = side + self.gap;
        point((i % cols) as f32 * step, (i / cols) as f32 * step)
    }

    /// What is drawn elsewhere now sets out from where it was, as fast as it was going.
    pub(super) fn slide(&mut self, was: &[Rc<Tile>], cx: &App) {
        let held = self.lift.as_ref().map(|l| l.id.clone());
        for (i, n) in self.shown().iter().enumerate() {
            let id = &n.note.id;
            let Some(old) = was.iter().position(|w| w.note.id == *id).filter(|o| *o != i && held.as_ref() != Some(id)) else { continue };
            let before = self.slides.get(id).filter(|s| s.going());
            let left = before.map_or(Point::default(), Slide::offset);
            let from = self.place(old, cx) - self.place(i, cx) + left;
            let far = from.x * from.x + from.y * from.y;
            let speed = before.filter(|_| far >= 1.0).map_or(0.0, |s| -(s.from.x * from.x + s.from.y * from.y) * s.left().1 / far);
            self.slides.insert(id.clone(), Slide { speed, ..Slide::to(from, MAKE_ROOM) });
        }
    }

    /// How far from its place a tile is drawn now, how much of the way a note let go still has, and whether it is one.
    pub(super) fn sliding(&self, id: &str) -> (Point<f32>, Option<f32>) {
        self.slides.get(id).filter(|s| s.going()).map_or((Point::default(), None), |s| (s.offset(), s.landing.then(|| s.left().0)))
    }

    pub(super) fn carry(&mut self, note: &Carried, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if self.scope.is_some() || self.found.is_some() {
            return;
        }
        let id = &note.tile.note.id;
        let Some(from) = self.notes.iter().position(|n| n.note.id == *id) else { return };
        let grab = note.grab.get();
        let lift = self.lift.get_or_insert_with(|| Lift { id: id.clone(), at: from, over: None, wait: None, edge: None, pointer, grab });
        lift.pointer = pointer;
        let over = self.under(pointer, cx);
        let lift = self.lift.as_mut().expect("just set");
        if over != lift.over {
            lift.over = over;
            lift.wait = over.filter(|o| *o != lift.at).map(|to| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(DWELL).await;
                    let _ = this.update(cx, |b, cx| {
                        let was = b.shown();
                        if let Some(l) = &mut b.lift {
                            l.at = to;
                        }
                        b.slide(&was, cx);
                        cx.notify();
                    });
                })
            });
        }
        self.edge(cx);
        cx.notify();
    }

    /// A point of the window among the squares; None off the board.
    fn on_grid(&self, p: Point<Pixels>) -> Option<Point<f32>> {
        let area = self.grid.2;
        let top = self.list.0.borrow().base_handle.offset().y;
        area.contains(&p).then(|| point(f32::from(p.x - area.origin.x), f32::from(p.y - area.origin.y - top)))
    }

    /// The place under the pointer, among the notes. One is taken over its middle and keeps the pointer out to its edges, so
    /// it doesn't flicker between two; the new-note square is the first place.
    fn under(&self, p: Point<Pixels>, cx: &App) -> Option<usize> {
        let p = self.on_grid(p)?;
        let side = self.grid.1;
        let inside = |at: Point<f32>, m: f32| p.x >= at.x + side * m && p.x <= at.x + side * (1.0 - m) && p.y >= at.y + side * m && p.y <= at.y + side * (1.0 - m);
        let first = inside(Point::default(), 0.0);
        let now = self.lift.as_ref().and_then(|l| l.over);
        if now.is_some_and(|i| inside(self.place(i, cx), 0.0) || i == 0 && first) {
            return now;
        }
        (0..self.notes.len()).find(|i| inside(self.place(*i, cx), 0.12)).or(first.then_some(0))
    }

    /// The place a note let go here goes to: the one under it or the nearest, past the last note the last one; None off the
    /// board, where it stays where room was made for it.
    fn drop_at(&self, at: usize, p: Point<Pixels>, cx: &App) -> Option<usize> {
        if let Some(to) = self.under(p, cx) {
            return Some(to);
        }
        let p = self.on_grid(p)?;
        let side = self.grid.1;
        let off = |s: Point<f32>| (s.x - p.x).max(p.x - s.x - side).max(0.0).hypot((s.y - p.y).max(p.y - s.y - side).max(0.0));
        let last = self.notes.len().checked_sub(1)?;
        // (The place with room made for it wins over another as near.)
        let near = (0..=last).map(|i| (off(self.place(i, cx)) - if i == at { 16.0 } else { 0.0 }, i)).chain([(off(Point::default()), 0)]).min_by(|a, b| a.0.total_cmp(&b.0))?;
        if near.0 <= side / 2.0 {
            return Some(near.1);
        }
        let end = self.place(last, cx);
        (p.y > end.y + side || p.y >= end.y && p.x > end.x + side).then_some(last)
    }

    /// At the list's edge the board scrolls under the note in the hand, faster the nearer the edge.
    fn edge(&mut self, cx: &mut Context<Self>) {
        const ROOM: f32 = 40.0;
        // How deep in the edge it is: -1 at the top to 1 at the foot.
        let depth = |area: Bounds<Pixels>, y: Pixels| {
            let (up, down) = (f32::from(area.top() - y) + ROOM, f32::from(y - area.bottom()) + ROOM);
            if up > 0.0 { -(up / ROOM).min(1.0) } else { (down / ROOM).clamp(0.0, 1.0) }
        };
        let area = self.grid.2;
        let Some(l) = &mut self.lift else { return };
        if depth(area, l.pointer.y) == 0.0 {
            l.edge = None;
        } else if l.edge.is_none() {
            l.edge = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(16)).await;
                    let on = this.update(cx, |b, cx| {
                        let Some(p) = b.lift.as_ref().map(|l| l.pointer) else { return false };
                        let by = depth(b.grid.2, p.y);
                        let handle = b.list.0.borrow().base_handle.clone();
                        let was = handle.offset();
                        let step = by.signum() * ((80.0 + 1000.0 * by.abs()) * 0.016).round();
                        let y = (was.y - px(step)).clamp(-handle.max_offset().y, px(0.0));
                        handle.set_offset(point(was.x, y));
                        cx.notify();
                        by != 0.0 && y != was.y
                    });
                    if !on.unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
    }

    /// The note in the hand was let go, or put back (`cancel`): it comes down into its place.
    pub(super) fn put_down(&mut self, cancel: bool, cx: &mut Context<Self>) {
        let was = self.shown();
        let Some(l) = self.lift.take() else { return };
        if !cancel {
            let to = self.drop_at(l.at, l.pointer, cx).unwrap_or(l.at);
            self.reorder(&l.id, to, cx);
        }
        self.slide(&was, cx);
        if let Some(i) = self.notes.iter().position(|n| n.note.id == l.id) {
            let (area, place) = (self.grid.2, self.place(i, cx));
            let top = self.list.0.borrow().base_handle.offset().y;
            let from = point(f32::from(l.pointer.x - l.grab.x - area.origin.x) - place.x, f32::from(l.pointer.y - l.grab.y - area.origin.y - top) - place.y);
            self.slides.insert(l.id, Slide { landing: true, ..Slide::to(from, SETTLE) });
        }
        if cx.reduce_motion() {
            self.slides.clear();
        }
        cx.notify();
    }
}

impl Slide {
    fn offset(&self) -> Point<f32> {
        let k = self.left().0;
        point(self.from.x * k, self.from.y * k)
    }
}

/// The look of a note coming down, `left` of its way still to go: as in the hand, less and less.
pub(super) fn landing(tile: Stateful<Div>, side: f32, left: f32) -> Deferred {
    let k = left.clamp(0.0, 1.0);
    let grown = side * (1.0 + LARGER * k);
    deferred(div().size(px(side)).relative().child(tile.absolute().size(px(grown)).bg(ca("bg", 1.0)).border_color(orbiterm_ui::mix(shape::frame(), c("accent"), k)).shadow(carried_light(k)).ml(px((side - grown) / 2.0)).mt(px((side - grown) / 2.0))))
}
