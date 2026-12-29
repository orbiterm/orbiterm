//! Whether this computer has a network, told when it changes: the live line opens again at once instead of at its next try.

/// Calls `changed` with whether there is a network, on a thread of the system's, each time that may have changed; at once when
/// there is none.
pub fn watch(changed: impl Fn(bool) + Send + Sync + 'static) {
    sys::watch(Box::new(changed));
}

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::c_void;

    #[repr(C)]
    struct Context {
        version: isize,
        info: *mut c_void,
        retain: Option<extern "C" fn(*const c_void) -> *const c_void>,
        release: Option<extern "C" fn(*const c_void)>,
        describe: Option<extern "C" fn(*const c_void) -> *const c_void>,
    }

    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCNetworkReachabilityCreateWithAddress(allocator: *const c_void, address: *const libc::sockaddr) -> *mut c_void;
        fn SCNetworkReachabilitySetCallback(target: *mut c_void, callback: extern "C" fn(*mut c_void, u32, *mut c_void), context: *mut Context) -> u8;
        fn SCNetworkReachabilitySetDispatchQueue(target: *mut c_void, queue: *mut c_void) -> u8;
        fn SCNetworkReachabilityGetFlags(target: *mut c_void, flags: *mut u32) -> u8;
    }
    unsafe extern "C" {
        fn dispatch_queue_create(label: *const libc::c_char, attributes: *const c_void) -> *mut c_void;
    }
    const REACHABLE: u32 = 1 << 1;
    const CONNECTION_REQUIRED: u32 = 1 << 2;

    type Changed = Box<dyn Fn(bool) + Send + Sync>;

    extern "C" fn told(_: *mut c_void, flags: u32, info: *mut c_void) {
        // SAFETY: `info` is the box `watch` leaked.
        let changed = unsafe { &*(info as *const Changed) };
        changed(up(flags));
    }

    fn up(flags: u32) -> bool {
        flags & REACHABLE != 0 && flags & CONNECTION_REQUIRED == 0
    }

    /// The default route: 0.0.0.0. It is watched for as long as the app runs.
    pub fn watch(changed: Changed) {
        // SAFETY: a zeroed address with its length and family is 0.0.0.0; the target, the queue and the box are never freed.
        unsafe {
            let mut address: libc::sockaddr_in = std::mem::zeroed();
            address.sin_len = size_of::<libc::sockaddr_in>() as u8;
            address.sin_family = libc::AF_INET as u8;
            let target = SCNetworkReachabilityCreateWithAddress(std::ptr::null(), (&raw const address).cast());
            if target.is_null() {
                return;
            }
            let mut flags = 0;
            if SCNetworkReachabilityGetFlags(target, &mut flags) != 0 && !up(flags) {
                changed(false);
            }
            let mut context = Context { version: 0, info: Box::into_raw(Box::new(changed)).cast(), retain: None, release: None, describe: None };
            SCNetworkReachabilitySetCallback(target, told, &mut context);
            SCNetworkReachabilitySetDispatchQueue(target, dispatch_queue_create(c"orbiterm.network".as_ptr(), std::ptr::null()));
        }
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{HANDLE, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestInterfaceEx, MIB_IPFORWARD_ROW2, MIB_NOTIFICATION_TYPE, NotifyRouteChange2};
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};

    struct Watch {
        up: AtomicBool,
        changed: Box<dyn Fn(bool) + Send + Sync>,
    }

    /// Whether there is a way out of this computer: a route to an address of the internet, which nothing is sent to.
    fn up() -> bool {
        // SAFETY: both addresses are zeroed but for what is set here, and as long as their family says.
        unsafe {
            let mut v4: SOCKADDR_IN = std::mem::zeroed();
            v4.sin_family = AF_INET;
            v4.sin_addr.S_un.S_addr = u32::from_ne_bytes([1, 1, 1, 1]);
            let mut v6: SOCKADDR_IN6 = std::mem::zeroed();
            v6.sin6_family = AF_INET6;
            v6.sin6_addr.u.Byte[0] = 0x20;
            let mut card = 0;
            GetBestInterfaceEx((&raw const v4).cast(), &mut card) == NO_ERROR || GetBestInterfaceEx((&raw const v6).cast(), &mut card) == NO_ERROR
        }
    }

    unsafe extern "system" fn told(watch: *const c_void, _: *const MIB_IPFORWARD_ROW2, _: MIB_NOTIFICATION_TYPE) {
        // SAFETY: `watch` is the box leaked below.
        let watch = unsafe { &*(watch as *const Watch) };
        let up = up();
        // A network that comes or goes changes many routes.
        if watch.up.swap(up, Ordering::Relaxed) != up {
            (watch.changed)(up);
        }
    }

    /// (NotifyNetworkConnectivityHintChange says it in one call, but an app that imports it doesn't start on a Windows 10
    /// older than version 2004.)
    pub fn watch(changed: Box<dyn Fn(bool) + Send + Sync>) {
        let up = up();
        if !up {
            changed(false);
        }
        let watch = Box::into_raw(Box::new(Watch { up: AtomicBool::new(up), changed }));
        let mut handle: HANDLE = std::ptr::null_mut();
        // SAFETY: the box and the registration last as long as the app.
        unsafe { NotifyRouteChange2(AF_UNSPEC, Some(told), watch.cast(), false, &mut handle) };
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod sys {
    pub fn watch(_: Box<dyn Fn(bool) + Send + Sync>) {}
}
