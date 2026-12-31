//! The env panel's one resting thread ("env"): it sleeps until a timer is due or a watched file or folder changed. Its jobs are
//! short; anything that waits for the network, for git or for a disk goes to a thread of its own (`EnvSync::work`).

use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

type Job = Box<dyn FnOnce() + Send>;

/// Whose timer, and which: a timer set again under the same key replaces the one that waits.
pub(crate) type Key = (u64, &'static str);

/// A number for the owner of timers (a model, or the sync itself).
pub(crate) fn owner() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

struct Inner {
    timers: Mutex<HashMap<Key, (Instant, Job)>>,
    /// What runs when a watched path changed.
    changed: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    stop: AtomicBool,
    running: AtomicBool,
    watch: sys::Watch,
}

#[derive(Clone)]
pub(crate) struct Clock {
    inner: Arc<Inner>,
}

impl Clock {
    pub fn new() -> Clock {
        Clock {
            inner: Arc::new(Inner {
                timers: Mutex::new(HashMap::new()),
                changed: Mutex::new(None),
                stop: AtomicBool::new(false),
                running: AtomicBool::new(false),
                watch: sys::Watch::new(),
            }),
        }
    }

    /// Runs `f` on the env thread after `wait`, in the place of a timer that waits under the same key.
    pub fn set(&self, key: Key, wait: Duration, f: impl FnOnce() + Send + 'static) {
        if self.inner.stop.load(Ordering::Acquire) {
            return;
        }
        self.inner.timers.lock().insert(key, (Instant::now() + wait, Box::new(f)));
        self.run();
        self.inner.watch.wake();
    }

    /// The same, but a timer under the key that is due sooner stays as it is.
    pub fn set_sooner(&self, key: Key, wait: Duration, f: impl FnOnce() + Send + 'static) {
        let due = Instant::now() + wait;
        if self.inner.timers.lock().get(&key).is_none_or(|t| t.0 > due) {
            self.set(key, wait, f);
        }
    }

    pub fn waits(&self, key: Key) -> bool {
        self.inner.timers.lock().contains_key(&key)
    }

    pub fn cancel(&self, key: Key) {
        self.inner.timers.lock().remove(&key);
    }

    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.inner.changed.lock() = Some(Arc::new(f));
        self.run();
    }

    /// The files and folders to hear from, in the place of the ones before. False when not all of them could be watched.
    pub fn watch(&self, files: &[PathBuf], dirs: &[PathBuf]) -> bool {
        self.inner.watch.set(files, dirs)
    }

    /// Ends the thread; no timer runs after this. Never waits for it (it may be this very thread that drops the last owner).
    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::Release);
        self.inner.timers.lock().clear();
        *self.inner.changed.lock() = None;
        self.inner.watch.set(&[], &[]);
        self.inner.watch.wake();
    }

    fn run(&self) {
        if self.inner.running.swap(true, Ordering::AcqRel) {
            return;
        }
        let inner = self.inner.clone();
        if let Err(e) = std::thread::Builder::new().name("env".into()).spawn(move || Self::turn(&inner)) {
            tracing::error!("the env thread did not start: {e}");
            // The next timer tries again.
            self.inner.running.store(false, Ordering::Release);
        }
    }

    fn turn(inner: &Inner) {
        while !inner.stop.load(Ordering::Acquire) {
            let next = inner.timers.lock().values().map(|t| t.0).min();
            let wait = next.map(|t| t.saturating_duration_since(Instant::now()));
            if wait.is_none_or(|w| !w.is_zero()) && inner.watch.wait(wait) {
                let f = inner.changed.lock().clone();
                if let Some(f) = f {
                    f();
                }
            }
            let now = Instant::now();
            let due: Vec<Job> = {
                let mut t = inner.timers.lock();
                let mut keys: Vec<(Instant, Key)> = t.iter().filter(|(_, (at, _))| *at <= now).map(|(k, (at, _))| (*at, *k)).collect();
                keys.sort();
                keys.into_iter().filter_map(|(_, k)| t.remove(&k)).map(|t| t.1).collect()
            };
            for f in due {
                if inner.stop.load(Ordering::Acquire) {
                    return;
                }
                f();
            }
        }
    }
}

/// kqueue: no thread of its own, and nothing to hear from the rest of a busy project (FSEvents watches whole trees). A file's own
/// descriptor tells of writes in place, its folder's of a new file put in its place, made or removed.
#[cfg(target_os = "macos")]
mod sys {
    use parking_lot::Mutex;
    use std::collections::HashMap;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::time::Duration;

    /// The most descriptors held for watching (an app started from the Dock may hold 256 in all).
    const MOST: usize = 64;

    /// A descriptor, and the device and inode it is of.
    type Held = (OwnedFd, (i32, u64));

    pub struct Watch {
        kq: Option<OwnedFd>,
        held: Mutex<HashMap<PathBuf, Held>>,
    }

    fn event(ident: usize, filter: i16, flags: u16, fflags: u32) -> libc::kevent {
        libc::kevent { ident, filter, flags, fflags, data: 0, udata: std::ptr::null_mut() }
    }

    impl Watch {
        pub fn new() -> Watch {
            // SAFETY: a plain system call; the descriptor is owned by the struct from here on.
            let fd = unsafe { libc::kqueue() };
            let kq = (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) });
            let w = Watch { kq, held: Mutex::new(HashMap::new()) };
            match &w.kq {
                Some(kq) => {
                    // SAFETY: the descriptor is open (made above).
                    unsafe { libc::fcntl(kq.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
                    w.change(event(1, libc::EVFILT_USER, libc::EV_ADD | libc::EV_CLEAR, 0));
                }
                None => tracing::error!("no kqueue for the env files: {}", std::io::Error::last_os_error()),
            }
            w
        }

        fn change(&self, e: libc::kevent) -> bool {
            let Some(kq) = &self.kq else { return false };
            // SAFETY: one initialized change goes in, nothing comes out.
            unsafe { libc::kevent(kq.as_raw_fd(), &e, 1, std::ptr::null_mut(), 0, std::ptr::null()) == 0 }
        }

        pub fn wake(&self) {
            self.change(event(1, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER));
        }

        /// Sleeps until something happens or `limit` passed. True when a watched path changed.
        pub fn wait(&self, limit: Option<Duration>) -> bool {
            let Some(kq) = &self.kq else {
                std::thread::sleep(limit.unwrap_or(Duration::from_secs(1)).min(Duration::from_millis(500)));
                return false;
            };
            let time = limit.map(|d| libc::timespec { tv_sec: d.as_secs().min(86_400) as i64, tv_nsec: i64::from(d.subsec_nanos()) });
            let mut out = [event(0, 0, 0, 0); 32];
            // SAFETY: `out` has room for the 32 events asked for; the timeout lives through the call.
            let n = unsafe {
                libc::kevent(kq.as_raw_fd(), std::ptr::null(), 0, out.as_mut_ptr(), out.len() as i32, time.as_ref().map_or(std::ptr::null(), |t| t as *const _))
            };
            n > 0 && out[..n as usize].iter().any(|e| e.filter == libc::EVFILT_VNODE)
        }

        pub fn set(&self, files: &[PathBuf], dirs: &[PathBuf]) -> bool {
            let mut held = self.held.lock();
            // The folders first: without them a file saved by a program that writes a new one and renames it is never heard of.
            let want: Vec<&PathBuf> = dirs.iter().chain(files).collect();
            held.retain(|p, _| want.contains(&p));
            let mut all = self.kq.is_some();
            for p in want {
                let now = std::fs::metadata(p).ok().map(|m| {
                    use std::os::unix::fs::MetadataExt;
                    (m.dev() as i32, m.ino())
                });
                if let Some(h) = held.get(p) {
                    if Some(h.1) == now {
                        continue;
                    }
                    held.remove(p);
                }
                let Some(id) = now else {
                    all = false;
                    continue;
                };
                if held.len() >= MOST {
                    all = false;
                    continue;
                }
                let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { continue };
                // O_EVTONLY: for events only, it keeps no disk from being ejected.
                // SAFETY: a C string that lives through the call; the descriptor is owned right away.
                let fd = unsafe { libc::open(c.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC) };
                if fd < 0 {
                    all = false;
                    continue;
                }
                let fd = unsafe { OwnedFd::from_raw_fd(fd) };
                let notes = libc::NOTE_WRITE | libc::NOTE_EXTEND | libc::NOTE_ATTRIB | libc::NOTE_DELETE | libc::NOTE_RENAME | libc::NOTE_REVOKE;
                if self.change(event(fd.as_raw_fd() as usize, libc::EVFILT_VNODE, libc::EV_ADD | libc::EV_CLEAR, notes)) {
                    held.insert(p.clone(), (fd, id));
                } else {
                    all = false;
                }
            }
            all
        }
    }
}

/// The system's own watch through `notify` (one thread of its own): the folders, which tell of their files too.
#[cfg(not(target_os = "macos"))]
mod sys {
    use notify::{RecommendedWatcher, RecursiveMode, Watcher};
    use parking_lot::{Condvar, Mutex};
    use std::collections::HashSet;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[derive(Default)]
    struct Bell {
        /// (woken, a watched path changed)
        rung: Mutex<(bool, bool)>,
        cond: Condvar,
        /// Something was removed, maybe a watched folder (its watch ends with it): the next `set` starts them all again.
        stale: AtomicBool,
    }

    pub struct Watch {
        bell: Arc<Bell>,
        held: Mutex<(Option<RecommendedWatcher>, HashSet<PathBuf>)>,
    }

    impl Watch {
        pub fn new() -> Watch {
            Watch { bell: Arc::default(), held: Mutex::new((None, HashSet::new())) }
        }

        pub fn wake(&self) {
            self.bell.rung.lock().0 = true;
            self.bell.cond.notify_one();
        }

        /// Sleeps until something happens or `limit` passed. True when a watched path changed.
        pub fn wait(&self, limit: Option<Duration>) -> bool {
            let mut r = self.bell.rung.lock();
            if !r.0 {
                match limit {
                    Some(d) => {
                        self.bell.cond.wait_for(&mut r, d);
                    }
                    None => self.bell.cond.wait(&mut r),
                }
            }
            std::mem::take(&mut *r).1
        }

        pub fn set(&self, _files: &[PathBuf], dirs: &[PathBuf]) -> bool {
            let mut held = self.held.lock();
            if dirs.is_empty() {
                *held = (None, HashSet::new());
                return true;
            }
            if held.0.is_none() {
                let bell = self.bell.clone();
                match notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
                    match &e {
                        // Reading a file is no change.
                        Ok(e) if e.kind.is_access() => return,
                        Ok(e) if !e.kind.is_remove() => {}
                        _ => bell.stale.store(true, Ordering::Release),
                    }
                    *bell.rung.lock() = (true, true);
                    bell.cond.notify_one();
                }) {
                    Ok(w) => held.0 = Some(w),
                    Err(e) => {
                        tracing::warn!("the env files can't be watched: {e}");
                        return false;
                    }
                }
            }
            let (Some(w), have) = &mut *held else { return false };
            let stale = self.bell.stale.swap(false, Ordering::AcqRel);
            let gone: Vec<PathBuf> = have.iter().filter(|p| stale || !dirs.contains(p) || !p.is_dir()).cloned().collect();
            for p in gone {
                // An error here says it was not watched any more.
                let _ = w.unwatch(&p);
                have.remove(&p);
            }
            let mut all = true;
            for p in dirs {
                if have.contains(p) {
                    continue;
                }
                match w.watch(p, RecursiveMode::NonRecursive) {
                    Ok(()) => {
                        have.insert(p.clone());
                    }
                    Err(e) => {
                        tracing::debug!("a folder of an env file can't be watched: {:?}", e.kind);
                        all = false;
                    }
                }
            }
            all
        }
    }
}
