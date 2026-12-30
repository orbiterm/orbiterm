//! A frame clock for a GPUI view: ticks it in the window's own frames, at a rate, only while told to.
use gpui::{App, Context, Subscription, WeakEntity, Window, WindowVisibility};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A display's frame this many seconds too early for the rate is taken: no display is exactly at 60 a second.
const EARLY: f32 = 0.002;
/// So many seconds before the next tick is due the display's frames are waited for. The rest is slept (Windows' timers
/// may be 16 ms late).
const NEAR: f32 = 0.02;

/// Ticks a view at `fps` while `active` says so and the window is visible. Drop it to stop.
pub struct FrameClock {
    _task: gpui::Task<()>,
    _visibility: Subscription,
    wake: async_channel::Sender<()>,
    step: Rc<Cell<f32>>,
}

impl FrameClock {
    /// Calls `tick(view, window, dt_seconds, cx)` in at most `fps` of the display's frames a second while `active(view)`
    /// is true, so that what it changes is drawn in the same frame; does nothing at all while it is false, and while the
    /// window is hidden, covered or minimized. Call [`FrameClock::wake`] when `active` may have become true; becoming
    /// visible wakes it by itself.
    pub fn start<V: 'static>(
        window: &mut Window,
        cx: &mut Context<V>,
        fps: f32,
        active: impl Fn(&V) -> bool + 'static,
        tick: impl Fn(&mut V, &mut Window, f32, &mut Context<V>) + 'static,
    ) -> FrameClock {
        let (wake, woken) = async_channel::bounded::<()>(1);
        let vis_tx = wake.clone();
        let visibility = window.observe_window_visibility(move |_, _, _| {
            let _ = vis_tx.try_send(());
        });
        let step = Rc::new(Cell::new(1.0 / fps));
        let beat = Rc::new(Beat {
            view: cx.weak_entity(),
            active,
            tick,
            step: step.clone(),
            every: Cell::new(1.0 / 60.0),
            frame: Cell::new(None),
            ticked: Cell::new(None),
            age: Cell::new(0.0),
            waiting: Cell::new(false),
        });
        let _ = wake.try_send(());
        let task = cx.spawn_in(window, async move |_, cx| {
            while woken.recv().await.is_ok() {
                let asked = cx.update(|window, _| {
                    if !beat.waiting.get() {
                        beat.ask(window);
                    }
                });
                if asked.is_err() {
                    return;
                }
            }
        });
        FrameClock { _task: task, _visibility: visibility, wake, step }
    }
    /// Another rate from the next frame on.
    pub fn set_fps(&self, fps: f32) {
        self.step.set(1.0 / fps);
    }
    /// Wake the clock when `active` may have become true again.
    pub fn wake(&self) {
        let _ = self.wake.try_send(());
    }
}

/// The running side of a [`FrameClock`], held by its task: what waits for a frame holds it weakly.
struct Beat<V, A, T> {
    view: WeakEntity<V>,
    active: A,
    tick: T,
    step: Rc<Cell<f32>>,
    /// How far apart the display's frames are. Evened out: a busy thread gets one late, and the next is not early then.
    every: Cell<f32>,
    /// The display's frame before, unless there was a pause since.
    frame: Cell<Option<Instant>>,
    ticked: Cell<Option<Instant>>,
    /// How long ago that was, counted in even frames (or more, when some were missed).
    age: Cell<f32>,
    /// A frame is asked for, or slept towards.
    waiting: Cell<bool>,
}

impl<V, A, T> Beat<V, A, T>
where
    V: 'static,
    A: Fn(&V) -> bool + 'static,
    T: Fn(&mut V, &mut Window, f32, &mut Context<V>) + 'static,
{
    fn ask(self: &Rc<Self>, window: &mut Window) {
        self.waiting.set(true);
        let me = Rc::downgrade(self);
        window.on_next_frame(move |window, cx| {
            if let Some(me) = me.upgrade() {
                me.frame(window, cx);
            }
        });
    }

    fn frame(self: &Rc<Self>, window: &mut Window, cx: &mut App) {
        let (now, step) = (Instant::now(), self.step.get());
        let since = |at: Instant| (now - at).as_secs_f32();
        let gone = self.ticked.get().map_or(step, since);
        let age = match self.frame.replace(Some(now)) {
            Some(before) => {
                let every = self.every.get();
                self.every.set(every + (since(before).min(0.05) - every) * 0.05);
                (self.age.get() + self.every.get()).max(gone)
            }
            None => gone,
        };
        self.age.set(age);
        if age + EARLY < step {
            return self.ask(window);
        }
        let ran = window.visibility() == WindowVisibility::Visible
            && self
                .view
                .update(cx, |v, cx| {
                    let run = (self.active)(v);
                    if run {
                        (self.tick)(v, window, gone.min(0.25), cx);
                    }
                    run
                })
                .unwrap_or(false);
        self.age.set(0.0);
        self.ticked.set(ran.then_some(now));
        self.waiting.set(ran);
        let far = self.step.get() - NEAR;
        if ran && far <= 0.0 {
            return self.ask(window);
        }
        self.frame.set(None);
        if !ran {
            // Only a wake-up gets it going again.
            return;
        }
        let me = Rc::downgrade(self);
        window
            .spawn(cx, async move |cx| {
                cx.background_executor().timer(Duration::from_secs_f32(far)).await;
                let _ = cx.update(|window, _| {
                    if let Some(me) = me.upgrade() {
                        me.ask(window);
                    }
                });
            })
            .detach();
    }
}
