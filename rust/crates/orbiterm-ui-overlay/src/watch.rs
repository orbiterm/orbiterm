//! The watchers (MemoryWatch.swift): every few seconds one process snapshot feeds the runaway finder, the memory reading, Clean Up's
//! list and the memory line on the map. At rest it is one snapshot per round, nothing else; slower still while the app is in the
//! background, and nothing is drawn (`danger`, `memory_line`) until something is found.

use crate::cleanup_page::GIB;
use crate::danger::Alarm;
use crate::memory_line::{Dismissed, Line, MemoryLine};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::proc;
use orbiterm_engine::cleanup::Cleanup;
use orbiterm_engine::memory::{self, MemState, Strip, StripInput};
use orbiterm_engine::runaways::{Item, Left, Runaways};
use parking_lot::{Condvar, Mutex};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the rounds found, for the app's `CleanupHost` (`runaways()`, `leftovers()`, `memory()`).
#[derive(Default)]
pub struct Found {
    pub runaways: Vec<Item>,
    pub left: Vec<Left>,
    pub memory: MemState,
}

/// What the rounds' thread waits on between two rounds.
struct Bell {
    state: Mutex<Asked>,
    ring: Condvar,
}

struct Asked {
    /// The `Watch` the rounds are for: an older one's thread ends when it sees another.
    watch: u64,
    active: bool,
    now: bool,
}

static BELL: Bell = Bell { state: Mutex::new(Asked { watch: 0, active: true, now: false }), ring: Condvar::new() };

/// A round now, from any thread: Clean Up opened or closed or finished, its settings or the language
/// changed, the system says memory is tight.
pub fn look_now() {
    BELL.state.lock().now = true;
    BELL.ring.notify_all();
}

/// The Mac says when its memory pressure changes (Windows doesn't: its rounds find it).
#[cfg(target_os = "macos")]
fn hear_pressure() {
    use std::ffi::c_void;
    #[repr(C)]
    struct Kind {
        _opaque: [u8; 0],
    }
    unsafe extern "C" {
        static _dispatch_source_type_memorypressure: Kind;
        fn dispatch_get_global_queue(class: isize, flags: usize) -> *mut c_void;
        fn dispatch_source_create(kind: *const Kind, handle: usize, mask: usize, queue: *mut c_void) -> *mut c_void;
        fn dispatch_source_set_event_handler_f(source: *mut c_void, handler: extern "C" fn(*mut c_void));
        fn dispatch_resume(source: *mut c_void);
    }
    extern "C" fn changed(_: *mut c_void) {
        look_now();
    }
    const UTILITY: isize = 0x11;
    const NORMAL_WARN_CRITICAL: usize = 1 | 2 | 4;
    // One for the whole run: without a `Watch` its ring wakes nobody.
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let source = dispatch_source_create(&raw const _dispatch_source_type_memorypressure, 0, NORMAL_WARN_CRITICAL, dispatch_get_global_queue(UTILITY, 0));
        if !source.is_null() {
            dispatch_source_set_event_handler_f(source, changed);
            dispatch_resume(source);
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn hear_pressure() {}

enum Note {
    Runaways(Vec<Item>),
    Strip(Option<Line>),
}

/// The running watchers. Drop it to stop them.
pub struct Watch {
    alarm: Entity<Alarm>,
    line: Entity<MemoryLine>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        BELL.state.lock().watch += 1;
        BELL.ring.notify_all();
    }
}

impl Watch {
    /// Starts the rounds. `found`: what they fill in; the app's `CleanupHost` keeps a clone and answers `runaways()`,
    /// `leftovers()` and `memory()` from it on any thread. `hosted(pid)`: the process is one a session of the app hosts
    /// (never a leftover).
    pub fn start(cleanup: Option<Arc<Cleanup>>, found: Arc<Mutex<Found>>, hosted: impl Fn(i32) -> bool + Send + Sync + 'static, cx: &mut App) -> Watch {
        let strip = Arc::new(Mutex::new(Strip::default()));
        let (tx, rx) = async_channel::unbounded::<Note>();
        let (alarm, line) = (cx.new(|_| Alarm::default()), cx.new(|_| MemoryLine::default()));
        let (card, strip_view) = (alarm.downgrade(), line.downgrade());
        let (dm, ds) = (found.clone(), strip.clone());
        // The x on the line: it is gone now and stays away until it gets worse.
        cx.subscribe(&line, move |_, _: &Dismissed, _| {
            let mem = dm.lock().memory;
            ds.lock().dismiss(&mem);
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Ok(note) = rx.recv().await {
                let told = match note {
                    Note::Runaways(items) => card.update(cx, |a, cx| a.set_runaways(items, cx)),
                    Note::Strip(s) => strip_view.update(cx, |l, cx| l.set(s, cx)),
                };
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
        hear_pressure();
        let mine = {
            let mut s = BELL.state.lock();
            s.watch += 1;
            s.watch
        };
        BELL.ring.notify_all();
        std::thread::Builder::new().name("orbiterm-watch".into()).spawn(move || rounds(mine, cleanup, &found, &strip, &hosted, &tx)).ok();
        Watch { alarm, line }
    }

    /// The app is in front (rounds every 5 s, the trackpad heard for the Ring) or not (every 30 s, not heard).
    pub fn set_active(&self, on: bool) {
        BELL.state.lock().active = on;
        BELL.ring.notify_all();
        crate::triggers::set_active(on);
    }

    /// The view the app puts over its main window: the danger card.
    pub fn view(&self) -> Entity<Alarm> {
        self.alarm.clone()
    }

    /// The view the app puts over its map: the memory line.
    pub fn line(&self) -> Entity<MemoryLine> {
        self.line.clone()
    }
}

fn rounds(mine: u64, cleanup: Option<Arc<Cleanup>>, found: &Mutex<Found>, strip: &Mutex<Strip>, hosted: &dyn Fn(i32) -> bool, tx: &async_channel::Sender<Note>) {
    let mut runaways = Runaways::new(orbiterm_model::session::prefix());
    let (born, mut last_others, mut last_strip) = (Instant::now(), None::<Instant>, None);
    loop {
        let began = Instant::now();
        let snap = proc::snapshot();
        if let Some(c) = &cleanup {
            runaways.live_sessions = c.live_sessions();
        }
        let changed = runaways.sample(&snap, hosted);
        let mem = memory::read();
        {
            let mut f = found.lock();
            f.runaways = runaways.found.clone();
            f.left = runaways.left.clone();
            f.memory = mem;
        }
        if changed {
            let _ = tx.try_send(Note::Runaways(runaways.found.clone()));
        }
        // LOOK_O: only for the throwaway pictures, goes again.
        let look = std::env::var_os("LOOK_O").is_some();
        if let Some(c) = cleanup.as_ref().filter(|_| !look) {
            let open = c.view_open();
            let others = open || last_others.is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
            if others {
                last_others = Some(began);
            }
            c.round(snap, others);
            let input = StripInput { suggest: orbiterm_engine::cleanup::suggest(), swap_gb: orbiterm_engine::cleanup::swap_gb() as u64, reclaimable: c.reclaimable() };
            let shown = {
                let mut strip = strip.lock();
                strip.decide(born.elapsed().as_secs_f64(), &mem, input);
                strip.shown && !open
            };
            // To a tenth of a GB: it is told, and drawn, only when that changes.
            let tenth = |b: u64| (b as f64 / GIB * 10.0).round() / 10.0 * GIB;
            let view = shown.then(|| Line { out: mem.level >= 4, swap: tenth(mem.swap), reclaim: tenth(input.reclaimable) });
            if view != last_strip {
                last_strip = view;
                let _ = tx.try_send(Note::Strip(view));
            }
            c.push_list(false);
        }
        let mut s = BELL.state.lock();
        loop {
            if s.watch != mine {
                return;
            }
            let next = began + Duration::from_secs(if s.active { 5 } else { 30 });
            if std::mem::take(&mut s.now) || Instant::now() >= next {
                break;
            }
            BELL.ring.wait_until(&mut s, next);
        }
    }
}
