//! The marks at the right edge, where the scroll bar comes over them: how far down in the text everything that is marked stands
//! (Monaco's overview ruler).
use super::edge::{DOWN, Lane, Laid, Scene};
use super::*;

impl Scene {
    pub(super) fn paint_marks(&self, l: &Laid, window: &mut Window, cx: &App) {
        let s = &l.seen;
        let whole = |css: f64| (css * s.dpr).floor();
        let (wide, tall) = (whole(DOWN), whole(s.down.view));
        let share = tall / s.down.whole;
        // The first pixel is the border's.
        let half = ((wide - 1.0) / 2.0).floor();
        let lane = |lane: Lane| match lane {
            Lane::Left => (1.0, half),
            Lane::Right => (1.0 + half, wide - 1.0 - half),
            Lane::Full => (1.0, wide - 1.0),
        };
        let paint = |at: (f64, f64), from: f64, to: f64, color: Hsla, window: &mut Window| {
            let css = |v: f64| v / s.dpr;
            window.paint_quad(fill(s.place(s.wide - DOWN + css(at.0), css(from), css(at.1), css(to - from)), color));
        };
        // What touches is one.
        let join = |parts: &mut dyn Iterator<Item = (f64, f64)>, at: (f64, f64), color: Hsla, window: &mut Window| {
            let mut open: Option<(f64, f64)> = None;
            for (from, to) in parts {
                match &mut open {
                    Some(o) if from <= o.1 + 1.0 => o.1 = o.1.max(to),
                    _ => {
                        if let Some(o) = open.replace((from, to)) {
                            paint(at, o.0, o.1, color, window);
                        }
                    }
                }
            }
            if let Some(o) = open {
                paint(at, o.0, o.1, color, window);
            }
        };
        let (least, half) = (whole(6.0), (whole(6.0) / 2.0).floor());
        for (m, spots) in self.marks.iter().zip(l.spots.iter()) {
            let Some((at, color)) = m.beside else { continue };
            let mut parts = spots.iter().map(|spot| {
                let (from, to) = ((s.y(spot.0.row) * share).floor(), ((s.y(spot.1.row) + s.down.line) * share).floor());
                if to - from >= least {
                    return (from, to);
                }
                let middle = ((from + to) / 2.0).floor().max(half);
                let middle = if middle + half > tall { tall - half } else { middle };
                (middle - half, middle + half)
            });
            join(&mut parts, lane(at), color, window);
        }
        let (high, half) = (whole(2.0), (whole(2.0) / 2.0).floor());
        let state = self.state.read(cx);
        let mut rows: Vec<usize> = self.heads.iter().map(|at| super::edge::spot(state, &(*at..*at)).0.row).collect();
        rows.sort_unstable();
        let mut parts = rows.into_iter().map(|row| {
            let at = (s.y(row) * share).floor().max(half);
            let at = if at + half > tall { tall - half } else { at };
            (at - half, at - half + high)
        });
        join(&mut parts, lane(Lane::Full), c("code-cursor").opacity(0.7), window);
    }
}
