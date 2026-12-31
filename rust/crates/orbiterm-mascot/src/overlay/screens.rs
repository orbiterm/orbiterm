//! The screens: which one she is on, their edges, and how she goes over to the next.
use super::*;

impl Overlay {
    pub(super) fn screen_of(&self) -> Option<Screen> {
        let id = self.screen?;
        sys::screens().into_iter().find(|s| s.id == id)
    }

    /// Her first screen: the main window's, if it is on the screen; else the one under the cursor; else the main one.
    pub(super) fn initial_screen(&self, cx: &App) -> Option<i64> {
        let screens = sys::screens();
        let at = |x: f64, y: f64| screens.iter().find(|s| s.frame.contains(x, y)).map(|s| s.id);
        if let Some(Main { frame, visible: true, .. }) = self.main_now(cx)
            && let Some(id) = at(frame.x + frame.w / 2.0, frame.y + frame.h / 2.0)
        {
            return Some(id);
        }
        let (mx, my) = sys::mouse();
        at(mx, my).or_else(sys::main_screen).or(screens.first().map(|s| s.id))
    }

    /// Screens that touch `s` on its left (dir -1) or right (dir 1) edge.
    pub(super) fn neighbours(all: &[Screen], s: &Screen, dir: i32) -> Vec<Screen> {
        all.iter()
            .copied()
            .filter(|o| o.id != s.id)
            .filter(|o| (if dir < 0 { (o.frame.max_x() - s.frame.x).abs() } else { (o.frame.x - s.frame.max_x()).abs() }) <= 2.0)
            .collect()
    }

    /// Vertical ranges (the page's points) where a neighbour meets this screen's left or right edge.
    pub(super) fn edge_ranges(all: &[Screen], s: &Screen, dir: i32) -> Vec<[i64; 2]> {
        let own = s.visible;
        let page = |y: f64| ((y - own.y) / s.scale).round() as i64;
        Self::neighbours(all, s, dir)
            .iter()
            .filter_map(|o| {
                let (top, bottom) = (own.y.max(o.frame.y), own.max_y().min(o.frame.max_y()));
                (bottom - top >= 120.0 * s.scale).then(|| [page(top), page(bottom)])
            })
            .collect()
    }

    pub(super) fn send_screen(&mut self) {
        let (Some(s), Some(view)) = (self.screen_of(), self.view()) else { return };
        if !self.loaded {
            return;
        }
        let (w, h) = view.size();
        let all = sys::screens();
        let msg = json!({
            "type": "screen", "w": w.round() as i64, "h": h.round() as i64,
            "edges": { "left": Self::edge_ranges(&all, &s, -1), "right": Self::edge_ranges(&all, &s, 1) },
        });
        self.send(msg);
    }

    /// Her page asked to step past a left or right edge: the panel moves to the neighbour and the page is told where she arrives.
    pub(super) fn cross_screen(&mut self, dir: i32, y: f64, cx: &mut Context<Self>) {
        if !self.shown || !(dir == -1 || dir == 1) || !y.is_finite() {
            return;
        }
        let (Some(view), Some(cur)) = (self.view(), self.screen_of()) else { return };
        let at = view.frame.y + y * view.scale;
        let cands = Self::neighbours(&sys::screens(), &cur, dir);
        let near = |s: &Screen| (at.clamp(s.visible.y, s.visible.max_y()) - at).abs();
        let Some(target) = cands.into_iter().min_by(|a, b| near(a).total_cmp(&near(b))) else { return };
        let arrive = (at.clamp(target.visible.y, target.visible.max_y()) - target.visible.y) / target.scale;
        self.forget_lists();
        self.stand_on(&target, cx);
        self.send_screen();
        self.send(json!({ "type": "arrive", "dir": dir, "y": arrive.round() as i64 }));
        self.poll_windows(cx);
        self.push_terminals();
    }

    pub(super) fn screens_changed(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || self.panel.is_none() {
            return;
        }
        if self.screen_of().is_none() {
            // Her screen is gone: back to the main one.
            self.screen = sys::main_screen().or_else(|| sys::screens().first().map(|s| s.id));
            self.forget_lists();
        }
        if !self.apply_frame(cx) {
            self.send_screen();
        }
        self.poll_windows(cx);
        self.push_terminals();
    }

    /// The desktop's place of a point of the page; None outside of it.
    pub(super) fn on_desktop(&self, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        self.view()?.desktop(x, y)
    }
}
