//! What she stands on, as the screen has it: the app's windows, the other programs' and the terminals.
use super::*;

/// The x-ranges of `[x0, x1]` that the rectangles covering height `y` leave uncovered.
pub(super) fn visible_segments(x0: f64, x1: f64, y: f64, occ: &[Rect]) -> Vec<(f64, f64)> {
    let mut segs = vec![(x0, x1)];
    for r in occ.iter().filter(|r| r.y <= y && y < r.max_y()) {
        let (a, b) = (r.x, r.max_x());
        let mut next = Vec::new();
        for s in segs {
            if b <= s.0 || a >= s.1 {
                next.push(s);
                continue;
            }
            if a > s.0 {
                next.push((s.0, a));
            }
            if b < s.1 {
                next.push((b, s.1));
            }
        }
        segs = next;
    }
    segs
}

impl Overlay {
    /// The panel over the visible part of a screen (no menu bar, no Dock, no taskbar), her page with it. True if anything changed.
    pub(super) fn stand_on(&mut self, s: &Screen, cx: &mut Context<Self>) -> bool {
        let Some(panel) = self.panel.clone() else { return false };
        self.screen = Some(s.id);
        let rescaled = std::mem::replace(&mut self.scale, s.scale) != s.scale;
        if !panel.set_frame(s.visible) && !rescaled {
            return false;
        }
        self.resized(cx);
        self.fit_page();
        true
    }

    /// The lists are of the panel's place: with another one they are sent again.
    pub(super) fn forget_lists(&mut self) {
        self.last_platforms.clear();
        self.last_terminals.clear();
    }

    pub(super) fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.poll.is_some() {
            return;
        }
        // The window list has no news to listen to: a look every second, only while she is up.
        self.poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        if !self.shown || self.asleep {
            return;
        }
        self.apply_frame(cx);
        self.poll_windows(cx);
        self.push_terminals();
    }

    pub(super) fn poll_windows(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let skip = self.panel.as_ref().map_or(0, |p| p.number());
        self.dash = self.main_now(cx);
        self.windows = sys::windows(skip, self.scale);
        self.refresh_platforms();
    }

    /// Something of the main window's (points from its top left) in the page's points.
    pub(super) fn in_page(&self, r: Rect) -> Option<Rect> {
        let (d, view) = (self.dash?, self.view()?);
        Some(view.rect(&Rect { x: d.frame.x + r.x * d.scale, y: d.frame.y + r.y * d.scale, w: r.w * d.scale, h: r.h * d.scale }))
    }

    /// Other apps' windows in front of window `number`, in the page's points; None if it is not on the screen.
    pub(super) fn occluders(&self, number: Option<i64>, view: &View) -> Option<Vec<Rect>> {
        let number = number?;
        let at = self.windows.iter().position(|w| w.number == number)?;
        Some(self.windows[..at].iter().filter(|w| !w.own).map(|w| view.rect(&w.rect)).collect())
    }

    /// Whether the main window can be seen on her screen.
    pub(super) fn dash_here(&self, view: &View) -> bool {
        !sys::app_hidden() && self.dash.is_some_and(|d| d.visible && d.frame.shared(&view.frame) > 0.0)
    }

    /// The terminals she can stand on and press the X of. Their frames are the main window's, as the app tells them; the window
    /// list says whether each is on the screen, and the other windows in front of it hide its title bar.
    pub(super) fn push_terminals(&mut self) {
        let (true, Some(view)) = (self.loaded && self.shown, self.view()) else { return };
        let (page_w, page_h) = view.size();
        let mut list: Vec<Value> = Vec::new();
        if let Some(dash) = self.dash {
            let dash_occ = self.occluders(Some(dash.number), &view);
            // Her X press parks the keyboard on the main window first: not while it is minimised or hidden.
            let can_park = !sys::app_hidden() && dash.visible;
            for t in &self.raw_terminals {
                let Some(mut t) = t.as_object().cloned() else { continue };
                if !can_park {
                    t.insert("canClose".into(), false.into());
                    for k in ["cx", "cy", "cw", "ch"] {
                        t.remove(k);
                    }
                }
                let n = |t: &serde_json::Map<String, Value>, k: &str| t.get(k).and_then(Value::as_f64);
                let (Some(x), Some(y), Some(w)) = (n(&t, "x"), n(&t, "y"), n(&t, "w")) else { continue };
                let Some(Rect { x: px, y: py, w, .. }) = self.in_page(Rect { x, y, w, h: 0.0 }) else { continue };
                let mid = px + w / 2.0;
                if !(0.0..=page_w).contains(&mid) || !(-40.0..=page_h).contains(&py) {
                    continue;
                }
                let wn = t.remove("wn").and_then(|v| v.as_i64());
                // A pinned terminal floats over every other app: nothing covers its title bar.
                let floating = t.remove("floating").and_then(|v| v.as_bool()) == Some(true);
                let own = self.occluders(wn, &view);
                let Some(occ) = own.or_else(|| if floating { Some(Vec::new()) } else { dash_occ.clone() }) else { continue };
                let segs = visible_segments(px, px + w, py + 6.0, &occ);
                let Some(best) = segs.into_iter().max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0))).filter(|b| b.1 - b.0 >= 60.0) else { continue };
                t.insert("x".into(), (best.0.round() as i64).into());
                t.insert("y".into(), (py.round() as i64).into());
                t.insert("w".into(), (((best.1 - best.0).round()) as i64).into());
                if let (Some(x), Some(y), Some(w), Some(h)) = (n(&t, "cx"), n(&t, "cy"), n(&t, "cw"), n(&t, "ch"))
                    && let Some(r) = self.in_page(Rect { x, y, w, h })
                {
                    t.insert("close".into(), whole(&r));
                }
                for k in ["cx", "cy", "cw", "ch"] {
                    t.remove(k);
                }
                list.push(Value::Object(t));
            }
        }
        let msg = json!({ "type": "terminals", "list": list });
        let text = msg.to_string();
        if text == self.last_terminals {
            return;
        }
        self.last_terminals = text;
        self.send(msg);
    }

    /// The places she can stand: the top edge of each window of the other apps, minus what the windows in front of it cover, and
    /// the app's own surfaces where the user can see them. Each piece at least 48 points wide.
    pub(super) fn refresh_platforms(&mut self) {
        let (true, Some(view)) = (self.loaded && self.shown, self.view()) else { return };
        let (w_all, h_all) = view.size();
        let mut platforms: Vec<Value> = Vec::new();
        let mut nav: Vec<Value> = Vec::new();
        let emit = |out: &mut Vec<Value>, id: &str, x: f64, y: f64, w: f64, h: f64, occ: &[Rect], extra: Option<(i64, i64)>| {
            if !(0.0..=h_all).contains(&y) {
                return;
            }
            let pieces = visible_segments(x.max(0.0), w_all.min(x + w), y, occ).into_iter().filter(|s| s.1 - s.0 >= 48.0);
            for (k, s) in pieces.enumerate() {
                let mut piece = json!({ "id": if k == 0 { id.to_owned() } else { format!("{id}#{k}") }, "x": s.0.round() as i64, "y": y.round() as i64, "w": (s.1 - s.0).round() as i64, "h": h.round() as i64 });
                if let Some((wx, wy)) = extra {
                    piece["wid"] = id.into();
                    piece["wx"] = wx.into();
                    piece["wy"] = wy.into();
                }
                out.push(piece);
            }
        };
        let mut count = 0;
        for (i, win) in self.windows.iter().enumerate().filter(|(_, w)| !w.own) {
            if win.rect.shared(&view.frame) <= 0.0 || count >= 24 {
                continue;
            }
            let occ: Vec<Rect> = self.windows[..i].iter().map(|o| view.rect(&o.rect)).collect();
            let l = view.rect(&win.rect);
            let before = platforms.len();
            emit(&mut platforms, &format!("win:{}", win.number), l.x, l.y, l.w, 0.0, &occ, Some((l.x.round() as i64, l.y.round() as i64)));
            if platforms.len() > before {
                count += 1;
            }
        }
        if self.dash_here(&view)
            && let Some(occ) = self.occluders(self.dash.map(|d| d.number), &view)
        {
            let place = |p: &Value| {
                let n = |k: &str| p.get(k).and_then(Value::as_f64);
                let r = Rect { x: n("x")?, y: n("y")?, w: n("w")?, h: n("h")? };
                (r.w > 0.0 && r.h > 0.0).then(|| self.in_page(r)).flatten()
            };
            for p in &self.raw_panels {
                if let Some(r) = place(p) {
                    emit(&mut platforms, p.get("id").and_then(Value::as_str).unwrap_or(""), r.x, r.y, r.w, r.h, &occ, None);
                }
            }
            // Tapping tabs and the like is for the app in front only: she never brings it to the front from behind.
            if sys::app_active() {
                for t in &self.raw_nav {
                    let (Some(id), Some(r)) = (t.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()), place(t)) else { continue };
                    if occ.iter().any(|o| o.contains(r.x + r.w / 2.0, r.y + r.h / 2.0)) {
                        continue;
                    }
                    let mut target = whole(&r);
                    target["id"] = id.into();
                    nav.push(target);
                }
            }
        }
        let msg = json!({ "type": "platforms", "list": platforms, "nav": nav });
        let text = msg.to_string();
        if text == self.last_platforms {
            return;
        }
        self.last_platforms = text;
        self.send(msg);
    }
}
