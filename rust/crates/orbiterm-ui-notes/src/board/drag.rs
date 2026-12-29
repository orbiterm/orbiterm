//! Moving a tile: where each one sits, sliding to a new place, carrying it, dropping it.
use super::*;

/// The note in the hand.
pub(super) struct Lift {
    pub(super) id: String,
    /// Its place among the others now, and the one the pointer rests over.
    pub(super) at: usize,
    pub(super) over: usize,
    pub(super) wait: Option<Task<()>>,
    /// Scrolls while it is held at the list's edge.
    pub(super) edge: Option<Task<()>>,
    pub(super) pointer: Point<Pixels>,
}

#[derive(Clone)]
pub(super) struct Carried {
    pub(super) tile: Rc<Tile>,
    pub(super) side: f32,
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let glow = |color: Hsla, y: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), px(y)), blur_radius: px(blur), spread_radius: px(0.0), inset: false };
        page(&self.tile, self.side * 1.04, None, Vec::new(), Vec::new(), None, cx)
            .bg(ca("bg", 1.0))
            .border_color(c("accent"))
            .shadow(vec![glow(black().opacity(0.6), 22.0, 54.0), glow(ca("accent", 0.35), 0.0, 24.0)])
            .font_family(orbiterm_ui::mono())
            .text_size(pt(12.5))
    }
}

impl NotesBoard {
    /// A note to a place among all of them; the others slide over.
    pub(super) fn move_to(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        let Some(from) = self.notes.iter().position(|n| n.note.id == id).filter(|f| *f != to) else { return };
        let was = self.shown();
        let n = self.notes.remove(from);
        let to = to.min(self.notes.len());
        self.notes.insert(to, n);
        self.slide(&was, cx);
        let (other, after) = if to > 0 { (&self.notes[to - 1], true) } else { (&self.notes[1], false) };
        if let Some(lib) = state::library(cx) {
            lib.move_note(id, &other.note.id, after);
        }
        cx.notify();
    }

    pub(super) fn place(&self, i: usize, cx: &App) -> Point<f32> {
        let (cols, side, _) = self.grid;
        let i = i + self.lead(cx);
        let step = side + self.gap;
        point((i % cols) as f32 * step, (i / cols) as f32 * step)
    }

    /// What is drawn elsewhere now sets out from where it was.
    pub(super) fn slide(&mut self, was: &[Rc<Tile>], cx: &App) {
        let now = Instant::now();
        let held = self.lift.as_ref().map(|l| l.id.clone());
        for (i, n) in self.shown().iter().enumerate() {
            let id = &n.note.id;
            let Some(old) = was.iter().position(|w| w.note.id == *id).filter(|o| *o != i && held.as_ref() != Some(id)) else { continue };
            let left = self.offset(id);
            let from = self.place(old, cx) - self.place(i, cx);
            self.slides.insert(id.clone(), (point(from.x + left.x, from.y + left.y), now));
        }
    }

    /// How far from its place a tile is drawn now.
    pub(super) fn offset(&self, id: &str) -> Point<f32> {
        let Some((from, since)) = self.slides.get(id) else { return Point::default() };
        let k = 1.0 - (since.elapsed().as_secs_f32() / SLIDE).min(1.0);
        let k = k * k * k;
        point(from.x * k, from.y * k)
    }

    pub(super) fn carry(&mut self, id: &str, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if self.scope.is_some() || self.found.is_some() {
            return;
        }
        let Some(from) = self.notes.iter().position(|n| n.note.id == id) else { return };
        let lift = self.lift.get_or_insert_with(|| Lift { id: id.to_owned(), at: from, over: from, wait: None, edge: None, pointer });
        lift.pointer = pointer;
        let over = self.under(pointer, cx);
        let lift = self.lift.as_mut().expect("just set");
        if over != lift.over {
            lift.over = over;
            lift.wait = (over != lift.at).then(|| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(DWELL).await;
                    let _ = this.update(cx, |b, cx| {
                        let was = b.shown();
                        if let Some(l) = &mut b.lift {
                            l.at = l.over;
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

    /// The place under the pointer, among the notes.
    pub(super) fn under(&self, p: Point<Pixels>, cx: &App) -> usize {
        let (cols, side, area) = self.grid;
        let step = side + self.gap;
        let top = self.list.0.borrow().base_handle.offset().y;
        let x = (f32::from(p.x - area.origin.x) / step).clamp(0.0, cols as f32 - 1.0) as usize;
        let y = (f32::from(p.y - area.origin.y - top) / step).max(0.0) as usize;
        (y * cols + x).saturating_sub(self.lead(cx)).min(self.notes.len().saturating_sub(1))
    }

    /// At the list's edge the board scrolls under the note in the hand.
    pub(super) fn edge(&mut self, cx: &mut Context<Self>) {
        let area = self.grid.2;
        let Some(l) = &mut self.lift else { return };
        let room = px(40.0);
        let by = if l.pointer.y < area.top() + room { area.top() + room - l.pointer.y } else if l.pointer.y > area.bottom() - room { area.bottom() - room - l.pointer.y } else { px(0.0) };
        if by == px(0.0) {
            l.edge = None;
        } else if l.edge.is_none() {
            l.edge = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(16)).await;
                    let on = this.update(cx, |b, cx| {
                        let Some(p) = b.lift.as_ref().map(|l| l.pointer) else { return false };
                        let area = b.grid.2;
                        let by = if p.y < area.center().y { (area.top() + room - p.y).max(px(0.0)) } else { (area.bottom() - room - p.y).min(px(0.0)) };
                        let handle = b.list.0.borrow().base_handle.clone();
                        let was = handle.offset();
                        let y = (was.y + by * 0.3).clamp(-handle.max_offset().y, px(0.0));
                        handle.set_offset(point(was.x, y));
                        cx.notify();
                        y != was.y
                    });
                    if !on.unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
    }

    /// The note in the hand was let go: it stays where the board made room for it.
    pub(super) fn put_down(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.lift.take() else { return };
        self.move_to(&l.id, l.at, cx);
        cx.notify();
    }
}
