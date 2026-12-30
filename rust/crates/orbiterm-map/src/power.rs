//! Power save for the map: what the user chose, and what a low battery or the system's own saver asks. It is on when chosen,
//! or by itself (`powerSaveAuto`, default on) while the battery is under 20 % or the system's saver is on; turning it off by
//! hand while it is on by itself keeps it off until the battery is no longer low.

use orbiterm_base::prefs;

#[cfg(target_os = "macos")]
use mac::{battery, low_power};
#[cfg(windows)]
use win::{battery, low_power};

/// Below this charge (%) on battery power it comes on by itself.
pub const THRESHOLD: u8 = 20;

/// Power save as it is now, and why.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Save {
    pub on: bool,
    /// It came on by itself.
    pub automatic: bool,
    /// It may (Settings).
    pub auto: bool,
    /// The system's saver is on.
    pub low_power: bool,
    /// The charge (%) while on battery power.
    pub battery: Option<u8>,
}

#[derive(Default)]
pub struct Power {
    dismissed: bool,
}

impl Power {
    pub fn read(&mut self) -> Save {
        let auto = prefs::bool("powerSaveAuto", true);
        let (low_power, battery) = (low_power(), battery());
        let low = low_power || battery.is_some_and(|b| b < THRESHOLD);
        if !low {
            self.dismissed = false;
        }
        let automatic = auto && low && !self.dismissed;
        Save { on: automatic || prefs::bool("powerSave", false), automatic, auto, low_power, battery }
    }

    /// The switch on the map was clicked.
    pub fn set(&mut self, on: bool) {
        if !on && self.read().automatic {
            self.dismissed = true;
        }
        prefs::set("powerSave", on);
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSProcessInfo, NSString};
    use std::ffi::c_void;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        fn IOPSCopyPowerSourcesList(info: *const c_void) -> *const c_void;
        fn IOPSGetPowerSourceDescription(info: *const c_void, source: *const c_void) -> *const c_void;
        fn IOPSGetProvidingPowerSourceType(info: *const c_void) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    /// The internal battery's charge (%) while the Mac runs on it; None on the adapter or without a battery.
    pub fn battery() -> Option<u8> {
        // SAFETY: IOKit's copy functions give +1 objects (released below); the dictionaries are toll-free bridged and only read.
        unsafe {
            let info = IOPSCopyPowerSourcesInfo();
            if info.is_null() {
                return None;
            }
            let found = (|| {
                let kind = (IOPSGetProvidingPowerSourceType(info) as *const NSString).as_ref()?;
                if kind.to_string() != "Battery Power" {
                    return None;
                }
                let list = IOPSCopyPowerSourcesList(info);
                if list.is_null() {
                    return None;
                }
                let sources: &NSArray<AnyObject> = &*(list as *const NSArray<AnyObject>);
                let mut charge = None;
                for source in sources.iter() {
                    let d = IOPSGetPowerSourceDescription(info, &*source as *const AnyObject as *const c_void) as *const NSDictionary<NSString, AnyObject>;
                    let Some(d) = d.as_ref() else { continue };
                    let get = |key: &str| d.objectForKey(&NSString::from_str(key));
                    if get("Type").is_none_or(|t| t.downcast_ref::<NSString>().is_none_or(|t| t.to_string() != "InternalBattery")) {
                        continue;
                    }
                    let number = |key: &str| get(key).and_then(|v| v.downcast_ref::<NSNumber>().map(|n| n.as_i64()));
                    if let (Some(now), Some(max)) = (number("Current Capacity"), number("Max Capacity"))
                        && max > 0
                    {
                        charge = Some((now * 100 / max).clamp(0, 100) as u8);
                        break;
                    }
                }
                CFRelease(list);
                charge
            })();
            CFRelease(info);
            found
        }
    }

    /// Low Power Mode.
    pub fn low_power() -> bool {
        NSProcessInfo::processInfo().isLowPowerModeEnabled()
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    fn status() -> Option<SYSTEM_POWER_STATUS> {
        // SAFETY: fills a plain struct.
        let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        (unsafe { GetSystemPowerStatus(&mut s) } != 0).then_some(s)
    }
    /// The battery's charge (%) while on battery power.
    pub fn battery() -> Option<u8> {
        let s = status()?;
        (s.ACLineStatus == 0 && s.BatteryLifePercent <= 100).then_some(s.BatteryLifePercent)
    }
    /// Battery Saver.
    pub fn low_power() -> bool {
        status().is_some_and(|s| s.SystemStatusFlag == 1)
    }
}
