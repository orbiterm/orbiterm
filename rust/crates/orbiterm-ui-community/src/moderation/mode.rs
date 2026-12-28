//! Moderation mode: an admin's switch. Off by default, off at every app start (never saved), off again after 15 idle minutes.

use gpui::*;
use orbiterm_base::now_ms;
use std::time::Duration;

const IDLE_MS: f64 = 15.0 * 60_000.0;

pub struct ModeEvent;

pub struct Mode {
    pub on: bool,
    /// The last time it was turned off was the idle limit's doing: the switch says so.
    pub timed_out: bool,
    last_touch: f64,
    /// A request is on its way (any person's): one at a time, and the mode is not idle meanwhile.
    pub(super) sending: bool,
    idle: Option<Task<()>>,
}

impl EventEmitter<ModeEvent> for Mode {}

struct Current(Entity<Mode>);
impl Global for Current {}

impl Mode {
    /// The one mode of the app, made on first use.
    pub fn global(cx: &mut App) -> Entity<Mode> {
        if let Some(c) = cx.try_global::<Current>() {
            return c.0.clone();
        }
        let m = cx.new(|_| Mode { on: false, timed_out: false, last_touch: 0.0, sending: false, idle: None });
        cx.set_global(Current(m.clone()));
        m
    }

    pub fn turn_on(&mut self, cx: &mut Context<Self>) {
        self.on = true;
        self.timed_out = false;
        self.touch(cx);
        cx.emit(ModeEvent);
        cx.notify();
    }

    pub fn turn_off(&mut self, by_idle: bool, cx: &mut Context<Self>) {
        self.on = false;
        self.timed_out = by_idle;
        self.idle = None;
        cx.emit(ModeEvent);
        cx.notify();
    }

    /// Something was done in the console: the idle clock starts again. Idle is measured on the wall clock, so a sleep counts.
    pub fn touch(&mut self, cx: &mut Context<Self>) {
        self.last_touch = now_ms();
        if self.on {
            self.arm(IDLE_MS, cx);
        }
    }

    fn arm(&mut self, wait_ms: f64, cx: &mut Context<Self>) {
        self.idle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait_ms.max(1000.0) as u64)).await;
            let _ = this.update(cx, |m, cx| m.check(cx));
        }));
    }

    pub(super) fn set_sending(&mut self, on: bool, cx: &mut Context<Self>) {
        self.sending = on;
        cx.notify();
    }

    /// Looks at the idle clock: when its timer ends, and when the app comes to the front (a timer stands still in sleep).
    pub(super) fn check(&mut self, cx: &mut Context<Self>) {
        if !self.on {
            return;
        }
        if self.sending {
            return self.touch(cx);
        }
        let left = self.last_touch + IDLE_MS - now_ms();
        if left > 1000.0 { self.arm(left, cx) } else { self.turn_off(true, cx) }
    }
}
