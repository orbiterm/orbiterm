//! Whether this computer has a network, told when it changes: the live line opens again at once instead of at its next try.

/// Calls `changed` with whether there is a network, on a thread of the system's, each time that may have changed.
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
        changed(flags & REACHABLE != 0 && flags & CONNECTION_REQUIRED == 0);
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
            let mut context = Context { version: 0, info: Box::into_raw(Box::new(changed)).cast(), retain: None, release: None, describe: None };
            SCNetworkReachabilitySetCallback(target, told, &mut context);
            SCNetworkReachabilitySetDispatchQueue(target, dispatch_queue_create(c"orbiterm.network".as_ptr(), std::ptr::null()));
        }
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::NetworkManagement::IpHelper::NotifyNetworkConnectivityHintChange;
    use windows_sys::Win32::Networking::WinSock::{NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityLevelHintLocalAccess, NetworkConnectivityLevelHintNone};

    type Changed = Box<dyn Fn(bool) + Send + Sync>;

    unsafe extern "system" fn told(info: *const c_void, hint: NL_NETWORK_CONNECTIVITY_HINT) {
        // SAFETY: `info` is the box `watch` leaked.
        let changed = unsafe { &*(info as *const Changed) };
        let level = hint.ConnectivityLevel;
        changed(level != NetworkConnectivityLevelHintNone && level != NetworkConnectivityLevelHintLocalAccess);
    }

    pub fn watch(changed: Changed) {
        let info = Box::into_raw(Box::new(changed));
        let mut handle: HANDLE = std::ptr::null_mut();
        // SAFETY: the box and the registration last as long as the app.
        unsafe { NotifyNetworkConnectivityHintChange(Some(told), info.cast(), false, &mut handle) };
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod sys {
    pub fn watch(_: Box<dyn Fn(bool) + Send + Sync>) {}
}
