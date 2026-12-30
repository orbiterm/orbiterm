//! The user's pointer on her: press, drag, let go, and her holding on to it.
use super::*;

impl Overlay {
    /// The primary button went down in her window.
    pub(super) fn press(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let t = self.clock();
        if let Some(st) = &mut self.stage {
            st.brain.pointer_down(x, y, t, &mut st.fig);
        }
        self.pump(cx);
    }

    /// The pointer is over her window while she is held: she follows it.
    pub(super) fn pointer_at(&mut self, x: f32, y: f32) {
        let t = self.clock();
        if let Some(st) = &mut self.stage {
            st.brain.pointer_move(x, y, t);
        }
    }

    /// The button is up (or was seen up): she is let go.
    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(st) = &mut self.stage {
            st.brain.pointer_up(&mut st.fig);
        }
        self.pump(cx);
    }

    /// The cursor in the page's points.
    pub(super) fn cursor(&self) -> Option<(f64, f64)> {
        Some(self.view()?.point(sys::mouse()))
    }

    pub(super) fn watch_mouse(&mut self, cx: &mut Context<Self>) {
        if self.mouse.is_some() {
            return;
        }
        // The moves come as a flood: room for one only, so a burst is one look, at most 60 a second.
        let (tx, rx) = async_channel::bounded::<()>(1);
        self.mouse = Some(Mouse::new(Arc::new(move || {
            let _ = tx.try_send(());
        })));
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.mouse_event(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(16)).await;
            }
        })
        .detach();
    }

    pub(super) fn mouse_event(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.check_drag_screen(cx);
            if let (false, Some((x, y)), t) = (unseen(), self.cursor(), self.clock()) {
                if let Some(st) = &mut self.stage {
                    st.brain.pointer_move(x as f32, y as f32, t);
                }
            }
            if !held_down() {
                if self.crossed {
                    self.end_crossed_drag(cx);
                } else {
                    self.release(cx);
                }
            }
        }
        self.update_hit_test();
    }

    /// While she is held, the screen under the cursor decides where the panel is.
    pub(super) fn check_drag_screen(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let (mx, my) = sys::mouse();
        let Some(s) = sys::screens().into_iter().find(|s| s.frame.contains(mx, my)) else { return };
        if Some(s.id) == self.screen {
            return;
        }
        self.crossed = true;
        self.forget_lists();
        self.stand_on(&s, cx);
        self.send_screen();
        self.send_cursor("dragArrive");
        self.poll_windows(cx);
        self.push_terminals();
    }

    pub(super) fn send_cursor(&self, kind: &str) {
        if let Some((x, y)) = self.cursor() {
            self.send(json!({ "type": kind, "x": x.round() as i64, "y": y.round() as i64 }));
        }
    }

    /// The window may not get the button release after it moved under the cursor: she is dropped at the cursor.
    pub(super) fn end_crossed_drag(&mut self, cx: &mut Context<Self>) {
        self.send_cursor("dragEnd");
        self.pump(cx);
        self.end_drag_state();
    }

    /// The app's own drag ends, whatever the page says: while it believes in one the panel takes every click on its screen.
    pub(super) fn end_drag_state(&mut self) {
        self.dragging = false;
        self.crossed = false;
        self.stop_drag_watch();
        if self.shown {
            self.update_hit_test();
        } else if let Some(p) = &self.panel {
            p.set_click_through(true);
        }
    }

    /// Her page is gone or new: nothing it held is held any more.
    pub(super) fn reset_pointer(&mut self) {
        self.dragging = false;
        self.crossed = false;
        self.hit = None;
        self.stop_drag_watch();
        self.release_cursor();
        if let Some(p) = &self.panel {
            p.set_click_through(true);
        }
    }

    pub(super) fn start_drag_watch(&mut self, cx: &mut Context<Self>) {
        self.drag_watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                if this.update(cx, |this, cx| this.drag_tick(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    pub(super) fn stop_drag_watch(&mut self) {
        self.drag_watch = None;
    }

    /// While the app believes she is held: a held one that is gone, or too long, or whose button is up, is let go.
    pub(super) fn drag_tick(&mut self, cx: &mut Context<Self>) {
        if !self.dragging {
            return self.stop_drag_watch();
        }
        if !self.shown || self.panel.is_none() || self.stage.is_none() {
            return self.end_drag_state();
        }
        if self.drag_since.elapsed() > DRAG_MAX {
            return self.end_crossed_drag(cx);
        }
        if !held_down() {
            self.release(cx);
        }
    }

    pub(super) fn update_hit_test(&mut self) {
        let (true, Some(panel)) = (self.shown, &self.panel) else { return };
        if self.dragging {
            panel.set_click_through(false);
            return;
        }
        let inside = self.cursor().is_some_and(|(x, y)| self.takes_click(x, y));
        panel.set_click_through(!inside);
    }

    /// Whether a click at this point of the page is hers: on her, within 8 points around her, or anywhere while she is held.
    pub(super) fn takes_click(&self, x: f64, y: f64) -> bool {
        if self.dragging {
            return true;
        }
        self.hit.is_some_and(|r| x >= r.x - 8.0 && x < r.max_x() + 8.0 && y >= r.y - 8.0 && y < r.max_y() + 8.0)
    }

    /// The user opened the theme chooser or Settings' appearance (a real click, not hers): by the mischief level's odds she runs to
    /// the cursor.
    pub(super) fn sulk(&mut self, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || !self.loaded || !self.shown || !sys::app_active() || self.asleep || self.held {
            return;
        }
        let odds = SULK_ODDS[crate::mischief() as usize];
        if odds <= 0.0 || !chance(odds) {
            return;
        }
        let now = Instant::now();
        if self.last_hold.is_some_and(|t| now - t < SULK_GAP) || self.last_sulk.is_some_and(|t| now - t < SULK_GAP) {
            return;
        }
        // Only when the cursor is on her screen.
        let (mx, my) = sys::mouse();
        if !self.view().is_some_and(|v| v.frame.contains(mx, my)) {
            return;
        }
        self.last_sulk = Some(now);
        self.start_stream(cx);
        self.send_cursor("grabCursor");
    }

    /// She reached the cursor: it is kept at her hand for 1 to 3 s by warping it back about 60 times a second. The system cursor is
    /// never frozen, so nothing stays stuck if the app dies. It ends at 3 s, when a mouse button goes down, and when the app goes
    /// to the background, hides her, sleeps or quits.
    pub(super) fn begin_hold(&mut self, hand: (f64, f64), ms: f64, cx: &mut Context<Self>) {
        if !Self::enabled(cx) || !self.shown || !sys::app_active() || self.asleep || self.held || sys::button_down() {
            return;
        }
        let now = Instant::now();
        // A stale request is dropped.
        if self.last_sulk.is_none_or(|t| now - t > Duration::from_secs(6)) || self.last_hold.is_some_and(|t| now - t < SULK_GAP) {
            return;
        }
        let Some(first) = self.on_desktop(hand) else { return };
        self.last_hold = Some(now);
        self.held = true;
        self.stream = None;
        self.hold_target = hand;
        let duration = Duration::from_secs_f64((ms / 1000.0).clamp(1.0, 3.0));
        sys::warp(first.0, first.1);
        self.hold = Some(cx.spawn(async move |this, cx| {
            let started = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let keep = this.update(cx, |t, _| {
                    if !t.held {
                        return false;
                    }
                    // A second, independent hard limit of 3 s. The app going behind is told as news too, this doesn't wait for it.
                    if started.elapsed() >= duration.min(Duration::from_secs(3)) || sys::button_down() || !sys::app_active() {
                        t.release_cursor();
                        return false;
                    }
                    if let Some((x, y)) = t.on_desktop(t.hold_target) {
                        sys::warp(x, y);
                    }
                    true
                });
                if !keep.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// Gives the real cursor back. Safe to call any time, any number of times.
    pub(super) fn release_cursor(&mut self) {
        self.hold = None;
        self.stream = None;
        self.held = false;
    }
}
