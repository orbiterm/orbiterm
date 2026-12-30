//! What differs between the Mac and Windows underneath the server code: the machine's id, the seconds since the last
//! input, and a file only this user can open.

/// The machine's own id: the Mac's hardware UUID (IOPlatformUUID, as DeviceID in Cloud.swift reads it) or Windows'
/// MachineGuid (as cloud.js machineId reads it). Empty when there is none.
pub fn machine_id() -> String {
    imp::machine_id()
}

/// The system as the heartbeat reports it: "Version 15.1 (Build 24B83)" (ProcessInfo.operatingSystemVersionString) or
/// "Windows 11 Pro (10.0.26100)" (cloud.js systemVersion). Read from the system, no program is started for it.
pub fn os_version() -> String {
    imp::os_version()
}

/// Seconds since the last key, mouse or trackpad input anywhere on this computer (Social.idleSeconds on the Mac,
/// powerMonitor.getSystemIdleTime on Windows). 0 when it can't be told.
pub fn idle_seconds() -> f64 {
    imp::idle_seconds()
}

/// What this system calls its battery saver.
pub fn saver() -> &'static str {
    if cfg!(target_os = "macos") {
        return "Low Power Mode";
    }
    // "Windows 11 Pro (10.0.26100)": it has a new name since that build.
    static BUILD: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let build = *BUILD.get_or_init(|| os_version().trim_end_matches(')').rsplit('.').next().and_then(|n| n.parse().ok()).unwrap_or(0));
    if build >= 26100 { "Energy Saver" } else { "Battery Saver" }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CString, c_char, c_void};

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
        fn IORegistryEntryCreateCFProperty(entry: u32, key: *const c_void, alloc: *const c_void, options: u32) -> *const c_void;
        fn IOObjectRelease(object: u32) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(alloc: *const c_void, c: *const c_char, encoding: u32) -> *const c_void;
        fn CFRelease(cf: *const c_void);
        fn CFGetTypeID(cf: *const c_void) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFNumberGetValue(number: *const c_void, kind: i32, out: *mut c_void) -> bool;
        fn CFStringGetCString(s: *const c_void, buffer: *mut c_char, size: isize, encoding: u32) -> bool;
    }
    const UTF8: u32 = 0x0800_0100;
    const SINT64: i32 = 4;

    /// One property of a service in the I/O registry, as the raw CF object (the caller releases it), or null.
    fn property(service: &str, key: &str) -> *const c_void {
        let (Ok(s), Ok(k)) = (CString::new(service), CString::new(key)) else { return std::ptr::null() };
        // SAFETY: plain IOKit/CoreFoundation calls on strings made here; every object made is released below.
        unsafe {
            let matching = IOServiceMatching(s.as_ptr());
            if matching.is_null() {
                return std::ptr::null();
            }
            // The main port 0 is kIOMainPortDefault; the call takes the matching dictionary over.
            let entry = IOServiceGetMatchingService(0, matching);
            if entry == 0 {
                return std::ptr::null();
            }
            let name = CFStringCreateWithCString(std::ptr::null(), k.as_ptr(), UTF8);
            let value = if name.is_null() { std::ptr::null() } else { IORegistryEntryCreateCFProperty(entry, name, std::ptr::null(), 0) };
            if !name.is_null() {
                CFRelease(name);
            }
            IOObjectRelease(entry);
            value
        }
    }

    pub fn machine_id() -> String {
        let v = property("IOPlatformExpertDevice", "IOPlatformUUID");
        if v.is_null() {
            return String::new();
        }
        // SAFETY: `v` is a live CF object; its type is checked before it is read as a string.
        unsafe {
            let mut out = String::new();
            if CFGetTypeID(v) == CFStringGetTypeID() {
                let mut buf = [0 as c_char; 128];
                if CFStringGetCString(v, buf.as_mut_ptr(), buf.len() as isize, UTF8) {
                    out = std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
                }
            }
            CFRelease(v);
            out
        }
    }

    fn sysctl(name: &str) -> Option<String> {
        let name = CString::new(name).ok()?;
        let mut buf = [0u8; 64];
        let mut len = buf.len();
        // SAFETY: the buffer's own size is given; what comes back is read as text up to its first NUL.
        let ok = unsafe { libc::sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) } == 0;
        let text = String::from_utf8_lossy(&buf[..len.min(buf.len())]).trim_end_matches('\0').trim().to_owned();
        (ok && !text.is_empty()).then_some(text)
    }

    pub fn os_version() -> String {
        match (sysctl("kern.osproductversion"), sysctl("kern.osversion")) {
            (Some(v), Some(b)) => format!("Version {v} (Build {b})"),
            (Some(v), None) => format!("Version {v}"),
            _ => "macOS".to_owned(),
        }
    }

    pub fn idle_seconds() -> f64 {
        let v = property("IOHIDSystem", "HIDIdleTime");
        if v.is_null() {
            return 0.0;
        }
        // SAFETY: as above, for a number (nanoseconds).
        unsafe {
            let mut nanos: i64 = 0;
            let ok = CFGetTypeID(v) == CFNumberGetTypeID() && CFNumberGetValue(v, SINT64, (&raw mut nanos).cast());
            CFRelease(v);
            if ok { nanos as f64 / 1e9 } else { 0.0 }
        }
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_SZ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW};
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// A text value under HKEY_LOCAL_MACHINE, from the 64-bit view of the registry first (a 32-bit process would read
    /// WOW6432Node), then the plain one, as cloud.js does.
    fn registry(path: &str, name: &str) -> Option<String> {
        for view in [KEY_WOW64_64KEY, 0] {
            // SAFETY: registry calls with buffers sized here; the key is closed again.
            unsafe {
                let mut key = std::ptr::null_mut();
                if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(path).as_ptr(), 0, KEY_READ | view, &mut key) != 0 {
                    continue;
                }
                let mut buf = [0u16; 128];
                let mut len = (buf.len() * 2) as u32;
                let mut kind = 0u32;
                let rc = RegQueryValueExW(key, wide(name).as_ptr(), std::ptr::null(), &mut kind, buf.as_mut_ptr().cast(), &mut len);
                RegCloseKey(key);
                if rc == 0 && kind == REG_SZ {
                    let n = (len as usize / 2).min(buf.len());
                    let text = String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').trim().to_owned();
                    if !text.is_empty() {
                        return Some(text);
                    }
                }
            }
        }
        None
    }

    pub fn machine_id() -> String {
        registry("SOFTWARE\\Microsoft\\Cryptography", "MachineGuid").unwrap_or_default()
    }

    pub fn os_version() -> String {
        const AT: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
        let build = registry(AT, "CurrentBuildNumber").and_then(|b| b.parse::<u32>().ok()).unwrap_or(0);
        let mut name = registry(AT, "ProductName").unwrap_or_else(|| "Windows 10".to_owned());
        // Windows 11 still calls itself Windows 10 there; its builds start at 22000.
        if build >= 22000
            && let Some(rest) = name.strip_prefix("Windows 10") {
                name = format!("Windows 11{rest}");
            }
        if build == 0 { name } else { format!("{name} (10.0.{build})") }
    }

    pub fn idle_seconds() -> f64 {
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: `info` is sized as the call asks.
        unsafe {
            if GetLastInputInfo(&mut info) == 0 {
                return 0.0;
            }
            f64::from(GetTickCount().wrapping_sub(info.dwTime)) / 1000.0
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    pub fn machine_id() -> String {
        std::fs::read_to_string("/etc/machine-id").map(|s| s.trim().to_owned()).unwrap_or_default()
    }
    pub fn os_version() -> String {
        std::fs::read_to_string("/proc/version").map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join(" ")).unwrap_or_else(|_| "Linux".into())
    }
    pub fn idle_seconds() -> f64 {
        0.0
    }
}
