//! The pointer on the map: pressing, dragging, the wheel, the drone's menu, and what a tip is about.
use super::*;

impl MapView {
    pub(super) fn local(&self, p: Point<Pixels>) -> Vec2 {
        let b = self.bounds.get();
        Vec2::new(f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y)) / zoom()
    }
    fn viewport(&self) -> Vec2 {
        Vec2::new(self.size.0, self.size.1)
    }
    pub(super) fn on_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (m, now, title) = (self.local(e.position), self.now(), self.title.take());
        self.world.note_input(now, false);
        // As three's controls: with a modifier the left and the right button change places.
        let other = e.modifiers.control || e.modifiers.platform || e.modifiers.shift;
        let drag = match e.button {
            MouseButton::Left if !e.modifiers.alt && self.world.pointer_down(m, title.as_deref(), now) => None,
            MouseButton::Left => Some(if other { Drag::Pan } else { Drag::Rotate }),
            MouseButton::Right => match self.world.pick(m, title.as_deref()) {
                Some(Hover::Drone(sid, aid)) => return self.drone_menu(sid, aid, e.position, window, cx),
                _ => Some(if other { Drag::Rotate } else { Drag::Pan }),
            },
            MouseButton::Middle => Some(Drag::Dolly),
            _ => return,
        };
        if let Some(drag) = drag {
            self.world.flight = None;
            self.controls.drag_start(drag, m);
        }
        self.hold = Some(Hold::Map(m, title));
        self.tip = None;
        self.poke();
        cx.notify();
    }
    pub(super) fn on_move(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title.take();
        // The button came up where nobody told us.
        if e.pressed_button.is_none() {
            self.let_go(true);
        }
        if let Some(Hold::Mini) = self.hold {
            return self.mini_jump(e.position, cx);
        }
        let (m, now, held) = (self.local(e.position), self.now(), self.hold.is_some());
        let taken = self.world.pointer_move(m, held, title.as_deref(), now);
        if !taken
            && held
            && let Ok(d) = &self.drawing
        {
            self.controls.drag_move(&d.stage.camera, m, self.viewport());
        }
        self.refresh_tip();
        self.wake();
        self.drain(window, cx);
        cx.notify();
    }
    fn let_go(&mut self, cancel: bool) -> Option<Hold> {
        let hold = self.hold.take()?;
        let now = self.now();
        self.world.pointer_up(cancel, now);
        self.controls.drag_end();
        Some(hold)
    }
    pub(super) fn on_up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hold) = self.let_go(false) else { return };
        if let Hold::Map(from, title) = hold {
            let (m, now) = (self.local(e.position), self.now());
            if e.button == MouseButton::Left && e.click_count == 2 && m.distance(from) <= 4.0 {
                self.world.double_click(m, title.as_deref(), now);
            }
        }
        self.poke();
        self.drain(window, cx);
        cx.notify();
    }
    pub(super) fn on_leave(&mut self, cx: &mut Context<Self>) {
        self.world.pointer_leave();
        self.tip = None;
        cx.notify();
    }
    pub(super) fn on_wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        // In the web's pixels: a step of a wheel is 40 a line on the Mac, 100 for its three lines on Windows.
        let dy = match e.delta {
            ScrollDelta::Pixels(p) => -f32::from(p.y),
            ScrollDelta::Lines(l) => -l.y * if cfg!(windows) { 100.0 / 3.0 } else { 40.0 },
        };
        let m = self.local(e.position);
        self.world.note_input(self.now(), false);
        self.world.flight = None;
        self.tip = None;
        if let Ok(d) = &self.drawing {
            self.controls.wheel(&d.stage.camera, dy, m, self.viewport());
        }
        self.poke();
        cx.notify();
    }
    pub(super) fn on_pinch(&mut self, e: &PinchEvent, cx: &mut Context<Self>) {
        let now = self.now();
        self.world.pinch(e.delta, now);
        self.wake();
        cx.notify();
    }
    /// A right click on a subagent: "Dismiss" takes it off the map (only the picture; nothing is stopped).
    fn drone_menu(&mut self, sid: String, aid: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.tip = None;
        let me = cx.weak_entity();
        let dismiss = Item::new(i18n::t("orbit.dismiss"), move |_, cx| {
            me.update(cx, |this, _| {
                let now = this.now();
                this.world.dismiss_drone(&sid, &aid, now);
                this.wake();
            })
            .ok();
        });
        let menu = Menu::open(vec![dismiss], at, window, cx);
        let gone = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }
    pub(super) fn refresh_tip(&mut self) {
        let (Some(h), Some(m), None) = (self.world.hover.clone(), self.world.mouse, &self.world.press) else {
            self.tip = None;
            return;
        };
        let now_wall = orbiterm_base::now_ms();
        let w = &self.world;
        let tip = match h {
            Hover::Session(sid) => w.si(&sid).map(|i| tips::session(&w.sessions[i].s.raw, &w.pal.colors, now_wall)),
            Hover::Drone(sid, aid) => w.si(&sid).and_then(|i| w.sessions[i].drones.iter().find(|d| d.ag.id == aid).map(|d| tips::agent(&d.ag.raw, &w.sessions[i].s.name, &w.pal.colors, now_wall))),
            Hover::Station(i) => {
                let st = w.state.as_ref();
                let last = st.and_then(|s| s.last_by_cat.get(CATS[i]));
                let who = last.and_then(|l| w.si(&l.s)).map_or("", |i| w.sessions[i].s.name.as_str());
                Some(tips::station(i, &w.pal.colors, w.stations[i].count, w.stations[i].live, last.map(|l| (l.l.as_str(), who, l.t)), now_wall))
            }
            Hover::Ship(id) => w.ships.iter().find(|s| s.id == id).map(|s| tips::terminal(&s.t.cmd, &s.t.cwd, s.t.running, s.t.cpu, s.t.left)),
            Hover::Box(k) => w.boxes.iter().find(|b| b.k == k).map(|b| tips::runaway(&b.r.name, b.r.cpu, &b.r.cmd)),
        };
        self.tip = tip.map(|t| (t, m));
    }
}

/// While a button is held the pointer is followed over the whole window, and out of it.
pub(super) fn follow_pointer(view: Entity<MapView>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let up = view.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    cx.stop_propagation();
                    view.update(cx, |v, cx| v.on_move(e, window, cx));
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    up.update(cx, |v, cx| v.on_up(e, window, cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}
