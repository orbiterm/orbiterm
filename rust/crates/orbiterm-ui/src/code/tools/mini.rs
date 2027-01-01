//! The minimap beside the text: the rows' picture, the marks on them and the slider.
use super::super::minimap::{Grid, LEFT, Layout, Small, picture};
use super::edge::{DOWN, Laid, Scene, Seen, Spot};
use super::slide::{Fade, Part};
use super::*;
use std::sync::Arc;

/// Its letters and marks are shown at nine tenths.
const SHOWN: f32 = 0.9;
/// Rows kept drawn above and below those shown, so that a little scrolling draws nothing again.
const MORE: usize = 60;

struct Drawn {
    key: u64,
    first: usize,
    rows: Vec<Small>,
    picture: Option<Arc<RenderImage>>,
}

#[derive(Default)]
pub(super) struct Mini {
    pub(super) slider: Fade,
    last: RefCell<Option<Layout>>,
    drawn: RefCell<Option<Drawn>>,
}

impl Mini {
    pub(super) fn layout(&self, s: &Seen, grid: Grid) -> Layout {
        let layout = Layout::new(&s.down, grid, self.last.borrow().as_ref());
        self.last.replace(Some(layout.clone()));
        layout
    }
}

impl Scene {
    pub(super) fn paint_mini(&self, l: &Laid, window: &mut Window, cx: &App) {
        let (s, grid) = (&l.seen, Grid::new(l.seen.dpr));
        let width = (s.dpr * s.mini).floor() as usize;
        let (left, rows) = (s.text_right() - DOWN, &l.layout.rows);
        self.draw_rows(rows, grid, width, window, cx);
        // Its pixels in css's.
        let at = |x: usize, y: usize, w: usize, h: usize| {
            let css = |v: usize| v as f64 / s.dpr;
            s.place(left + css(x), css(y), css(w), css(h))
        };
        window.with_content_mask(Some(ContentMask { bounds: s.place(left, 0.0, s.mini, s.down.view) }), |window| {
            if let Some(d) = &*self.edge.mini.drawn.borrow()
                && let Some(picture) = &d.picture
            {
                let tall = d.rows.len() * grid.row();
                let mut b = at(0, 0, width, tall);
                b.origin.y -= at(0, 0, 0, (rows.start - d.first) * grid.row()).size.height;
                let _ = window.paint_image(b, b, Corners::default(), picture.clone(), 0, false);
                self.paint_places(l, &d.rows, d.first, grid, width, &|x, row, w, color: Hsla, window: &mut Window| {
                    window.paint_quad(fill(at(x, (row - rows.start) * grid.row(), w, grid.row()), color.opacity(SHOWN)));
                }, window, cx);
            }
            let (shown, moving) = self.edge.mini.slider.now(0.1);
            if let Some((top, height)) = l.layout.slider.filter(|_| shown > 0.0) {
                let color = match (self.held(Part::Mini), self.edge.over.get().slider == Some(Part::Mini)) {
                    (true, _) => c("accent").opacity(0.167),
                    (_, true) => c("code-fg").opacity(0.1),
                    _ => c("code-fg").opacity(0.078),
                };
                window.paint_quad(fill(s.place(left, top, s.mini, height), color.opacity(shown)));
            }
            if moving {
                window.request_animation_frame();
            }
        });
    }

    /// The picture of the rows shown, made again when the text, its colours or the width have changed, or the text has gone past
    /// what was drawn.
    fn draw_rows(&self, rows: &Range<usize>, grid: Grid, width: usize, window: &mut Window, cx: &App) {
        let map = self.state.read(cx).display_map();
        let key = {
            let mut h = DefaultHasher::new();
            (self.key, map.version(), width, grid.letter).hash(&mut h);
            h.finish()
        };
        let mut drawn = self.edge.mini.drawn.borrow_mut();
        if drawn.as_ref().is_some_and(|d| d.key == key && d.first <= rows.start && rows.end <= d.first + d.rows.len()) {
            return;
        }
        let first = rows.start.saturating_sub(MORE);
        let small = Small::rows(map, first..(rows.end + MORE).min(map.display_row_count()), &self.cells, self.tab);
        let picture = picture(&small, grid, width, c("code-fg"), self.tab);
        if let Some(old) = drawn.replace(Drawn { key, first, rows: small, picture }).and_then(|d| d.picture) {
            let _ = window.drop_image(old);
        }
    }

    /// The selections and the marks: first over the whole row at half their strength, one of them on a row; then where they are.
    fn paint_places(&self, l: &Laid, small: &[Small], first: usize, grid: Grid, width: usize, paint: &dyn Fn(usize, usize, usize, Hsla, &mut Window), window: &mut Window, cx: &App) {
        let (rows, state) = (&l.layout.rows, self.state.read(cx));
        let selected = c("selection").opacity(1.0 / 3.0);
        let mut taken = vec![false; rows.len()];
        let within = |s: &Spot| s.0.row.max(rows.start)..(s.1.row + 1).min(rows.end);
        let sel: Vec<Spot> = self.sel.iter().map(|r| super::edge::spot(state, r)).collect();
        for s in &sel {
            let on = within(s);
            for row in on.clone() {
                taken[row - rows.start] = true;
            }
            for row in on.start..on.end.saturating_sub(1) {
                paint(LEFT, row, width, selected.opacity(0.5), window);
            }
        }
        let marks = || self.marks.iter().zip(l.spots.iter()).filter_map(|(m, spots)| m.small.map(|small| (small, spots)));
        let mut order: Vec<_> = marks().collect();
        order.reverse();
        for ((color, _), spots) in order {
            for row in spots.iter().flat_map(within) {
                if !std::mem::replace(&mut taken[row - rows.start], true) {
                    paint(LEFT, row, width, color.opacity(0.5), window);
                }
            }
        }
        let exact = |s: &Spot, color: Hsla, window: &mut Window| {
            for row in within(s) {
                let Some(line) = small.get(row - first) else { continue };
                let from = if row == s.0.row { line.x(s.0.col, grid, width, self.tab) } else { LEFT };
                let to = line.x(if row == s.1.row { s.1.col } else { usize::MAX }, grid, width, self.tab);
                if to > from {
                    paint(from, row, to - from, color, window);
                }
            }
        };
        for s in &sel {
            exact(s, selected, window);
        }
        for ((color, times), spots) in marks() {
            for s in spots {
                for _ in 0..times {
                    exact(s, color, window);
                }
            }
        }
    }
}
