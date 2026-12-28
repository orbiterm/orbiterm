//! Power save for the map: what the user chose, and what a low battery or the system's own saver asks. Same rules as the Swift
//! app's `PowerSaver`: it is on when chosen, or by itself (`powerSaveAuto`, default on) while the battery is under 20 % or the
//! system's saver is on; turning it off by hand while it is on by itself keeps it off until the battery is no longer low.

use orbiterm_base::prefs;
use serde_json::{Value, json};

#[cfg(target_os = "macos")]
use crate::native_mac::{battery, low_power};
#[cfg(windows)]
use crate::native_win::{battery, low_power};

/// Below this charge (%) on battery power it comes on by itself.
const THRESHOLD: u8 = 20;

#[derive(Default)]
pub struct Power {
    dismissed: bool,
    last: Option<Value>,
}

impl Power {
    fn read(&mut self) -> Value {
        let chosen = prefs::bool("powerSave", false);
        let auto = prefs::bool("powerSaveAuto", true);
        let (low_mode, charge) = (low_power(), battery());
        let low = low_mode || charge.is_some_and(|b| b < THRESHOLD);
        if !low {
            self.dismissed = false;
        }
        let automatic = auto && low && !self.dismissed;
        let mut v = json!({
            "on": chosen || automatic, "chosen": chosen, "auto": auto, "automatic": automatic,
            "lowPower": low_mode, "battery": charge.unwrap_or(100), "threshold": THRESHOLD,
        });
        if cfg!(windows) {
            v["saver"] = "Battery Saver".into();
        }
        v
    }

    /// The state as the page takes it, only when it differs from what was given last (`force`: whatever it is).
    pub fn json(&mut self, force: bool) -> Option<Value> {
        let now = self.read();
        if !force && self.last.as_ref() == Some(&now) {
            return None;
        }
        self.last = Some(now.clone());
        Some(now)
    }

    /// The switch on the map was clicked.
    pub fn set(&mut self, on: bool) {
        if !on && self.read()["automatic"].as_bool().unwrap_or(false) {
            self.dismissed = true;
        }
        prefs::set("powerSave", on);
    }
}
