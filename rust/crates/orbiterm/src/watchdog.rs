//! Watches the window's thread while the app is in front. When it stops answering for a few seconds, a sample of what the app is
//! doing goes to the logs, one for each hang, so the cause can be seen instead of guessed.

use gpui::*;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SILENT: Duration = Duration::from_secs(5);

struct Beat {
    front: AtomicBool,
    last: Mutex<Instant>,
}

struct Watching {
    beat: Arc<Beat>,
    /// Stopped while the app isn't in front.
    watcher: Option<std::thread::Thread>,
    /// Only one beats at a time: going behind and coming back within its second would leave the old one going on too.
    beating: Option<Task<()>>,
}
impl Global for Watching {}

/// `front`: whether one of the app's windows is. Behind others the system slows the app down, which looks like a hang.
pub fn set_front(front: bool, cx: &mut App) {
    if let Some(w) = cx.try_global::<Watching>() {
        *w.beat.last.lock() = Instant::now();
        if !w.beat.front.swap(front, Ordering::Relaxed) && front {
            if let Some(watcher) = &w.watcher {
                watcher.unpark();
            }
            let beating = beat(cx);
            cx.global_mut::<Watching>().beating = Some(beating);
        }
    }
}

pub fn init(cx: &mut App) {
    let beat = Arc::new(Beat { front: AtomicBool::new(false), last: Mutex::new(Instant::now()) });
    let watched = beat.clone();
    let watcher = std::thread::Builder::new().name("watchdog".into()).spawn(move || {
        let mut told = false;
        let mut woke = Instant::now();
        loop {
            if !beat.front.load(Ordering::Relaxed) {
                std::thread::park();
                (told, woke) = (false, Instant::now());
                continue;
            }
            std::thread::sleep(Duration::from_secs(1));
            // The computer slept, or this thread was held up as well: no news of the other one.
            let slept = woke.elapsed() > Duration::from_secs(3);
            woke = Instant::now();
            if slept {
                *beat.last.lock() = woke;
            }
            let silent = beat.last.lock().elapsed();
            if silent < SILENT || !beat.front.load(Ordering::Relaxed) {
                told = false;
            } else if !told {
                told = true;
                report(silent);
            }
        }
    });
    cx.set_global(Watching { beat: watched, watcher: watcher.ok().map(|w| w.thread().clone()), beating: None });
}

/// Once a second while the app is in front.
fn beat(cx: &App) -> Task<()> {
    cx.spawn(async move |cx| {
        while cx.update(|cx| {
            let w = &cx.global::<Watching>().beat;
            *w.last.lock() = Instant::now();
            w.front.load(Ordering::Relaxed)
        }) {
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    })
}

fn report(silent: Duration) {
    tracing::error!("the window's thread has not answered for {:.1} s", silent.as_secs_f32());
    #[cfg(target_os = "macos")]
    sample();
}

#[cfg(target_os = "macos")]
fn sample() {
    use std::process::{Command, Stdio};
    let dir = orbiterm_base::paths::home().join("Library/Logs/Orbiterm");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join(format!("hang-{}.txt", chrono::Local::now().format("%Y-%m-%dT%H-%M-%S")));
    let me = std::process::id().to_string();
    let Ok(mut child) = Command::new("/usr/bin/sample").args([&me, "3", "-file"]).arg(&file).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return };
    for _ in 0..15 {
        std::thread::sleep(Duration::from_secs(1));
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    // The ten newest stay.
    let mut all: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("hang-"))).collect();
    all.sort();
    let extra = all.len().saturating_sub(10);
    for old in &all[..extra] {
        let _ = std::fs::remove_file(old);
    }
}
