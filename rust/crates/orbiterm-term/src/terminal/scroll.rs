//! Scrolling: the wheel, the keys and menus.
use super::*;

#[derive(Debug, PartialEq)]
pub enum ScrollTarget {
    Lines(isize),
    Pages(f64),
    Top,
    Bottom,
}

/// The mouse wheel's reports to a program: `lines` up, or down when negative.
pub(super) fn wheel_reports(vt: &mut Vt, lines: i32, mods: Modifiers, x: f32, y: f32, size: (u32, u32, f32, f32)) -> Vec<u8> {
    let button = if lines > 0 { GHOSTTY_MOUSE_BUTTON_FOUR } else { GHOSTTY_MOUSE_BUTTON_FIVE };
    (0..lines.unsigned_abs()).flat_map(|_| vt.encode_mouse(GHOSTTY_MOUSE_ACTION_PRESS, Some(button), mouse_mods(mods), x, y, size, false)).collect()
}

/// Where a turn of the wheel goes: through the history, or to the program, as mouse reports or arrow keys.
#[derive(Clone, Copy, PartialEq, Default)]
enum Way {
    #[default]
    History,
    Reports,
    Keys,
}

/// The wheel, as SwiftTerm and xterm.js follow it.
pub(super) struct Wheel {
    way: Way,
    /// What it turned beyond the last whole line.
    rest: f32,
    /// The Mac's: how many reports or keys may go now, and since when that is so.
    may: f32,
    since: Instant,
}

/// So many reports or keys at most in one go, and in a second.
const BURST: f32 = 6.0;
const A_SECOND: f32 = 100.0;
/// xterm.js on Windows: what a line of a turn is in the browser's pixels, how many of them make a wheel's notch rather than a
/// touchpad's, and how much faster it goes with Alt.
const LINE: f32 = 100.0 / 3.0;
const NOTCH: f32 = 50.0;
const FAST: f32 = 5.0;

impl Wheel {
    pub(super) fn new() -> Wheel {
        Wheel { way: Way::default(), rest: 0.0, may: BURST, since: Instant::now() }
    }

    /// Whole lines, up when positive. A turn that adds up to less waits for the next one.
    fn lines(&mut self, delta: ScrollDelta, way: Way, high: f32, fast: bool) -> i32 {
        if std::mem::replace(&mut self.way, way) != way {
            self.rest = 0.0;
        }
        self.rest += match delta {
            ScrollDelta::Lines(p) if !cfg!(windows) => {
                self.rest = 0.0;
                return if p.y.abs() < 0.5 { p.y.signum() as i32 } else { p.y.round() as i32 };
            }
            ScrollDelta::Pixels(p) if !cfg!(windows) => f32::from(p.y) / high,
            _ => {
                let turn = turned(delta);
                turn / high * if turn.abs() < NOTCH { 0.3 } else { 1.0 } * if fast { FAST } else { 1.0 }
            }
        };
        let lines = self.rest.trunc();
        self.rest -= lines;
        lines as i32
    }

    /// How many of them go to the program: a notch is one report, whatever it scrolls; xterm.js sends one of either.
    fn granted(&mut self, lines: i32, way: Way, notch: bool) -> i32 {
        if cfg!(windows) {
            return lines.signum();
        }
        let now = Instant::now();
        self.may = (self.may + (now - std::mem::replace(&mut self.since, now)).as_secs_f32() * A_SECOND).min(BURST);
        let wanted = if way == Way::Reports && notch { 1.0 } else { (lines.unsigned_abs() as f32).min(BURST) };
        let granted = wanted.min(self.may.floor());
        self.may -= granted;
        granted as i32 * lines.signum()
    }
}

/// How far the wheel turned, in the browser's pixels.
fn turned(delta: ScrollDelta) -> f32 {
    match delta {
        ScrollDelta::Lines(p) => p.y * LINE,
        ScrollDelta::Pixels(p) => p.y.into(),
    }
}

impl TerminalView {
    pub(super) fn scroll(&mut self, ev: &ScrollEvent, _w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        // The Mac scrolls the terminal's own history for any program but an AI's (main's terminal hands the wheel to AIs only).
        let program_wheel = !cfg!(target_os = "macos") || self.ai_front();
        let (mods, delta) = (ev.modifiers, ev.delta);
        let still = match delta {
            ScrollDelta::Lines(p) => p.y == 0.0,
            ScrollDelta::Pixels(p) => p.y == px(0.0),
        };
        // Shift turns it sideways on Windows, where there is nowhere to go.
        if still || (cfg!(windows) && mods.shift) {
            return;
        }
        let mut g = self.grid.borrow_mut();
        let own = !cfg!(windows) && (mods.shift || mods.alt);
        let way = if !own && program_wheel && g.vt.mouse_tracking() {
            Way::Reports
        } else if !g.vt.alt_screen() {
            Way::History
        } else if own || !(cfg!(windows) || g.vt.alternate_scroll()) {
            self.wheel.rest = 0.0;
            return;
        } else {
            Way::Keys
        };
        let high = f32::from(g.cell.height).max(1.0);
        if cfg!(windows) && way == Way::History {
            g.turn_bar(turned(delta) / 2.0 * if mods.alt { FAST } else { 1.0 } / high);
            drop(g);
            return cx.notify();
        }
        let lines = self.wheel.lines(delta, way, high, mods.alt || mods.control);
        if lines == 0 {
            return;
        }
        if way == Way::History {
            g.vt.scroll_viewport(-(lines as isize));
            g.bar.wheel();
            drop(g);
            return cx.notify();
        }
        let lines = self.wheel.granted(lines, way, matches!(delta, ScrollDelta::Lines(_)));
        let out = if way == Way::Reports {
            let ((x, y), size) = mouse_at(&g, ev.position);
            wheel_reports(&mut g.vt, lines, mods, x, y, size)
        } else {
            let key = if lines > 0 { GHOSTTY_KEY_ARROW_UP } else { GHOSTTY_KEY_ARROW_DOWN };
            (0..lines.unsigned_abs()).flat_map(|_| g.vt.encode_key(GHOSTTY_KEY_ACTION_PRESS, key, 0, 0, None, None)).collect()
        };
        self.send_pointer_input(&g, &out, true);
    }

    pub fn scroll_history(&mut self, target: ScrollTarget, cx: &mut Context<Self>) {
        // An AI's full-screen view keeps its own history (the terminal's is empty there): it gets its scroll keys, the wheel at
        // the middle of the screen, Page Up and Down, Ctrl+Home and Ctrl+End.
        if self.ai_view() {
            let wheel = |this: &Self, lines: i32| {
                let mut g = this.grid.borrow_mut();
                let at = (f32::from(g.vt.cols / 2) + 0.5, f32::from(g.vt.rows / 2) + 0.5);
                let size = (g.vt.cols as u32, g.vt.rows as u32, 1.0, 1.0);
                wheel_reports(&mut g.vt, lines, Modifiers::default(), at.0, at.1, size)
            };
            let bytes = match target {
                ScrollTarget::Lines(n) => wheel(self, -(n.clamp(-5, 5) as i32)),
                ScrollTarget::Pages(p) => if p < 0.0 { b"\x1b[5~".to_vec() } else { b"\x1b[6~".to_vec() },
                ScrollTarget::Top => b"\x1b[1;5H".to_vec(),
                ScrollTarget::Bottom => b"\x1b[1;5F".to_vec(),
            };
            self.send(&bytes);
            return;
        }
        let mut g = self.grid.borrow_mut();
        let rows = g.vt.rows;

        match target {
            ScrollTarget::Lines(lines) => g.vt.scroll_viewport(lines),
            ScrollTarget::Pages(pages) => g.vt.scroll_viewport((pages * f64::from(rows)).round() as isize),
            ScrollTarget::Top => g.vt.scroll_to_top(),
            ScrollTarget::Bottom => g.vt.scroll_to_bottom(),
        }
        drop(g);
        cx.notify();
    }
}
