//! Her window on the screen: made, moved, drawn and taken down.
use super::*;

/// What lives while she is up: the figure, what draws it and the behaviour that steers it.
pub(super) struct Stage {
    pub(super) brain: Brain,
    pub(super) fig: Figure,
    pub(super) draw: Draw,
    pub(super) started: Instant,
    pub(super) last: Instant,
    pub(super) fresh: bool,
    /// The page size and scale the picture was made for.
    pub(super) applied: (f32, f32, f32),
}

impl Overlay {
    pub(super) fn hide_panel(&mut self, cx: &mut Context<Self>) {
        self.release_cursor();
        let on = Self::enabled(cx);
        if !on {
            self.appeared = false;
        }
        if self.shown {
            self.shown = false;
            if let Some(p) = &self.panel {
                p.hide();
            }
            self.sync_active(cx);
        }
        self.dragging = false;
        self.crossed = false;
        self.drag_watch = None;
        if let Some(p) = &self.panel {
            p.set_click_through(true);
        }
        self.mouse = None;
        self.poll = None;
        if !on {
            self.tear_down(cx);
        }
    }

    /// Switched off: the window, the figure and the GPU's pictures are freed, not just hidden.
    pub(super) fn tear_down(&mut self, cx: &mut Context<Self>) {
        self.reset_pointer();
        self.page += 1;
        self.making = None;
        self.frames = None;
        self.framing = false;
        self.stage = None;
        self.face = None;
        self.outbox.borrow_mut().clear();
        self.notes = None;
        self.mouse = None;
        self.panel = None;
        if let Some(handle) = self.window.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        self.loaded = false;
        self.asleep = false;
        self.status.clear();
        self.last_terminals.clear();
        self.last_platforms.clear();
        self.last_idle = -1.0;
    }

    pub(super) fn make_panel(&mut self, cx: &mut Context<Self>) {
        let screens = sys::screens();
        let screen = self.initial_screen(cx).and_then(|id| screens.iter().find(|s| s.id == id).copied()).or_else(|| screens.first().copied());
        let Some(s) = screen else { return };
        self.screen = Some(s.id);
        self.scale = s.scale;
        let size = size(px((s.visible.w / s.scale) as f32), px((s.visible.h / s.scale) as f32));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.0), px(0.0)), size))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let this = cx.weak_entity();
        let calls = Calls {
            down: {
                let this = this.clone();
                Rc::new(move |x, y, cx| {
                    let _ = this.update(cx, |o, cx| o.press(x, y, cx));
                })
            },
            up: {
                let this = this.clone();
                Rc::new(move |cx| {
                    let _ = this.update(cx, |o, cx| o.release(cx));
                })
            },
            moved: {
                let this = this.clone();
                Rc::new(move |x, y, cx| {
                    let _ = this.update(cx, |o, _| o.pointer_at(x, y));
                })
            },
            refit: Rc::new(move |cx| {
                let _ = this.update(cx, |o, _| o.fit_page());
            }),
        };
        let ratio = self.ratio.clone();
        let made: Rc<RefCell<Option<Panel>>> = Rc::new(RefCell::new(None));
        let hold = made.clone();
        let opened = cx.open_window(options, move |window, cx| {
            *hold.borrow_mut() = Panel::of(window);
            cx.new(|_| Face::new(ratio, calls))
        });
        let (Ok(handle), Some(panel)) = (opened, made.borrow_mut().take()) else {
            tracing::error!("Viktoria's window could not be opened");
            self.gave_up = true;
            return;
        };
        self.window = Some(handle.into());
        self.face = handle.entity(cx).ok();
        panel.set_frame(s.visible);
        self.resized(cx);
        let inbox = self.inbox.clone();
        self.notes = Some(Notes::new(
            &panel,
            Arc::new(move |note| {
                let _ = inbox.try_send(Incoming::Note(note));
            }),
        ));
        self.panel = Some(Rc::new(panel));
        self.make_stage(Duration::ZERO, cx);
    }

    /// Her figure, a new one if there was one, after `wait`. It is read and built off the main thread.
    pub(super) fn make_stage(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.clone() else { return };
        self.loaded = false;
        self.reset_pointer();
        self.stage = None;
        self.frames = None;
        self.framing = false;
        self.page += 1;
        let page = self.page;
        let Some(view) = self.view() else { return };
        let (w, h) = view.size();
        let (w, h) = (w as f32, h as f32);
        let ratio = (panel.backing() as f32).min(2.0);
        self.ratio.set(ratio);
        self.making = Some(cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            let path = asset::pak();
            let made = cx
                .background_executor()
                .spawn(async move {
                    let make = || {
                        let bytes = std::fs::read(path)?;
                        let pak = crate::pak::read(&bytes)?;
                        let mut fig = Figure::new(&pak)?;
                        fig.set_page(w, h);
                        let draw = Draw::new(&mut fig, ratio)?;
                        anyhow::Ok((fig, draw))
                    };
                    // A model with something missing in it must not take the app down at every start.
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(make)).unwrap_or_else(|_| Err(anyhow::anyhow!("her model made no sense")))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.page == page {
                    this.take_stage(made, (w, h, ratio), cx);
                }
            });
        }));
    }

    pub(super) fn take_stage(&mut self, made: anyhow::Result<(Figure, Draw)>, applied: (f32, f32, f32), cx: &mut Context<Self>) {
        match made {
            Ok((fig, draw)) => {
                let mut fig = fig;
                fig.set_measure(crate::face::measurer(cx.text_system().clone()));
                let brain = Brain::new(Self::greeting(), applied.0, applied.1);
                let screen = draw.screen.clone();
                let now = Instant::now();
                self.stage = Some(Stage { brain, fig, draw, started: now, last: now, fresh: true, applied });
                if let Some(face) = &self.face {
                    face.update(cx, |f, cx| f.set_screen(screen, cx));
                }
                // Her first words to the app ("ready") come out now; her model is up once they are answered.
                self.pump(cx);
                if let Some(st) = &mut self.stage {
                    st.brain.loaded(&mut st.fig);
                }
                self.pump(cx);
                self.fit_page();
                self.start_frames(cx);
            }
            Err(e) => {
                tracing::error!("Viktoria could not be made: {e:#}");
                asset::load_failed(cx);
                self.gave_up = true;
                self.hide_panel(cx);
                self.tear_down(cx);
            }
        }
    }

    /// Gives what waits in the outbox to her behaviour, and takes what it tells in turn.
    pub(super) fn pump(&mut self, cx: &mut Context<Self>) {
        for _ in 0..8 {
            let events: Vec<Value> = std::mem::take(&mut *self.outbox.borrow_mut());
            let Some(st) = &mut self.stage else {
                return;
            };
            for e in &events {
                st.brain.on_event(e, &mut st.fig);
            }
            let posts = st.brain.take_posts();
            if posts.is_empty() && events.is_empty() {
                return;
            }
            for p in &posts {
                self.message(p, cx);
            }
        }
    }

    /// Frames come while she is up and the display is on, 30 a second (10 asleep); not a tick otherwise.
    pub(super) fn start_frames(&mut self, cx: &mut Context<Self>) {
        if self.framing || !self.shown || self.asleep || self.stage.is_none() {
            return;
        }
        if let Some(st) = &mut self.stage {
            st.last = Instant::now();
            st.fresh = true;
        }
        self.framing = true;
        self.frames = Some(cx.spawn(async move |this, cx| {
            loop {
                let wait = this.update(cx, |this, cx| this.frame(cx));
                match wait {
                    Ok(Some(d)) => cx.background_executor().timer(d).await,
                    Ok(None) => {
                        let _ = this.update(cx, |this, _| this.framing = false);
                        break;
                    }
                    Err(_) => break,
                }
            }
        }));
    }

    /// One frame; how long to the next, or None to stop.
    pub(super) fn frame(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        if !self.shown || self.asleep {
            return None;
        }
        self.pump(cx);
        // The graphics driver went away under her (an update, a card taken out): made again on the new one.
        if self.stage.as_ref()?.draw.gpu.is_lost() {
            self.make_stage(Duration::from_secs(2), cx);
            return None;
        }
        let st = self.stage.as_mut()?;
        let now = Instant::now();
        let dt = if st.fresh { 0.0 } else { (now - st.last).as_secs_f32().min(0.1) };
        st.fresh = false;
        st.last = now;
        st.brain.step(dt, &mut st.fig);
        st.draw.render(&st.fig, st.started.elapsed().as_secs_f32());
        let view = st.brain.view();
        let rect = st.draw.rect();
        let interval = st.brain.frame_interval();
        if let Some(face) = &self.face {
            face.update(cx, |f, cx| f.show(view, rect, dt, cx));
        }
        self.pump(cx);
        Some(Duration::from_secs_f32(interval))
    }

    /// Her time on the page's clock, in seconds.
    pub(super) fn clock(&self) -> f64 {
        self.stage.as_ref().map_or(0.0, |s| s.started.elapsed().as_secs_f64())
    }

    /// Where her page is now.
    pub(super) fn view(&self) -> Option<View> {
        Some(View { frame: self.panel.as_ref()?.frame(), scale: self.scale })
    }

    /// GPUI can't hear of the new size while the app is busy with this: it looks again after it.
    pub(super) fn resized(&self, cx: &mut Context<Self>) {
        let Some(handle) = self.window else { return };
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| window.bounds_changed(cx));
        });
    }

    /// Her picture is as large as the panel, and as sharp as the screen it is on.
    pub(super) fn fit_page(&mut self) {
        let (Some(view), Some(panel)) = (self.view(), self.panel.clone()) else { return };
        let (w, h) = view.size();
        let (w, h, ratio) = (w as f32, h as f32, (panel.backing() as f32).min(2.0));
        self.ratio.set(ratio);
        let Some(st) = &mut self.stage else { return };
        if st.applied == (w, h, ratio) {
            return;
        }
        st.applied = (w, h, ratio);
        if let Err(e) = st.draw.resize(w, h, ratio) {
            tracing::warn!("Viktoria's picture could not change size: {e:#}");
        }
        st.fig.set_page(w, h);
        st.brain.set_page_size(w, h);
    }

    /// Keeps the panel over her screen. True if it moved.
    pub(super) fn apply_frame(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.screen_of().or_else(|| sys::screens().first().copied()) else { return false };
        let moved = self.stand_on(&s, cx);
        if moved {
            self.send_screen();
        }
        moved
    }

    /// While she sulks, before the hold, the cursor's place goes to her about 30 times a second so her leap can steer.
    pub(super) fn start_stream(&mut self, cx: &mut Context<Self>) {
        self.stream = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                if !this.update(cx, |this, _| this.stream_tick()).unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    pub(super) fn stream_tick(&self) -> bool {
        let on = self.shown && !self.held && self.last_sulk.is_some_and(|t| t.elapsed() <= Duration::from_secs(6));
        if on {
            self.send_cursor("cursorAt");
        }
        on
    }
}
