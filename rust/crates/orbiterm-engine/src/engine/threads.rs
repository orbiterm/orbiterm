//! Threads that stay out of the user's way.
use super::*;

/// How much the system should hurry a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Priority {
    /// The user waits for it.
    First,
    /// Work of the app's own accord.
    Utility,
    /// Long work nobody waits for (the ledger's gigabytes): the slow cores, and the disk after everyone else.
    Background,
}

/// Sets the calling thread's priority.
#[cfg(target_os = "macos")]
pub(super) fn set_priority(p: Priority) {
    use libc::qos_class_t::{QOS_CLASS_BACKGROUND, QOS_CLASS_USER_INITIATED, QOS_CLASS_UTILITY};
    let class = match p {
        Priority::First => QOS_CLASS_USER_INITIATED,
        Priority::Utility => QOS_CLASS_UTILITY,
        Priority::Background => QOS_CLASS_BACKGROUND,
    };
    // SAFETY: changes the calling thread's class, nothing else.
    let r = unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
    if r != 0 {
        tracing::warn!("cannot set a thread's priority: {r}");
    }
}

#[cfg(windows)]
pub(super) fn set_priority(p: Priority) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut core::ffi::c_void;
        fn SetThreadPriority(thread: *mut core::ffi::c_void, priority: i32) -> i32;
    }
    let level = match p {
        Priority::First => 0,
        Priority::Utility => -1,           // THREAD_PRIORITY_BELOW_NORMAL
        Priority::Background => 0x0001_0000, // THREAD_MODE_BACKGROUND_BEGIN
    };
    // SAFETY: the calling thread's own pseudo handle, and a documented level.
    if unsafe { SetThreadPriority(GetCurrentThread(), level) } == 0 {
        tracing::warn!("cannot set a thread's priority: {}", std::io::Error::last_os_error());
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(super) fn set_priority(_: Priority) {}

/// Gives the memory freed so far back to the system now: the Mac's allocator keeps it for a minute or so otherwise.
pub(super) fn give_back() {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut core::ffi::c_void, goal: usize) -> usize;
        }
        // SAFETY: no zone means all of them, a goal of 0 as much as there is.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    }
}

/// A thread for slow work that must not hold the engine's.
pub(super) fn spawn_low(name: &str, priority: Priority, f: impl FnOnce() + Send + 'static) {
    let run = move || {
        set_priority(priority);
        f();
    };
    if let Err(e) = thread::Builder::new().name(format!("orbiterm-{name}")).spawn(run) {
        tracing::warn!("cannot start the {name} thread: {e}");
    }
}
