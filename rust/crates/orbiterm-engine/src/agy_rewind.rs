//! Esc Esc in an idle Antigravity chat with an empty prompt types `/rewind` (agy has the command but no key for it; its
//! own Esc Esc only clears the prompt). The second Esc is swallowed. This is the pure part: the UI decides which Esc
//! counts (a plain Esc, no modifiers, in a terminal that isn't Esc-closing) and sends "/rewind\r" when this says so.

/// The state between two Esc presses.
#[derive(Debug)]
pub struct AgyRewind {
    last_esc: f64,
    last_view: Option<u64>,
}

impl Default for AgyRewind {
    fn default() -> Self {
        AgyRewind { last_esc: -1.0, last_view: None }
    }
}

impl AgyRewind {
    /// An Esc the UI says may count, in terminal `view`, at `now` seconds (any steady clock). `ready`: agy is ready for a
    /// rewind (text in the prompt, a panel, a running turn all say no). Returns true when this Esc is the second one: it is
    /// swallowed and `/rewind` is typed.
    pub fn on_esc(&mut self, now: f64, view: u64, ready: bool, double_click_interval: f64) -> bool {
        if !ready {
            self.last_esc = -1.0;
            return false;
        }
        let second = self.last_esc >= 0.0 && self.last_view == Some(view) && now - self.last_esc <= double_click_interval;
        self.last_view = Some(view);
        // Every second Esc starts over, swallowed or not: a third one never rewinds.
        self.last_esc = if second { -1.0 } else { now };
        second
    }

    /// An Esc that doesn't count (modifiers, another window, Esc closing the terminal): the chain starts over.
    pub fn reset(&mut self) {
        self.last_esc = -1.0;
    }
}
