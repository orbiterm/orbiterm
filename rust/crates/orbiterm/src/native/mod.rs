//! What the system is asked for beside GPUI: a window kept above the others, the Dock's number and bounce, the taskbar's number
//! and flash, the menus the Mac names for its own use, the About box. Hidden runs (`ORBITERM_HIDDEN`) show and bounce nothing.

use gpui::*;
use orbiterm_base::paths::hidden;
pub use orbiterm_ui::display::{place, screens};

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::calibrated;
#[cfg(target_os = "macos")]
use mac as system;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as system;

/// To the front with the keys, and the app with it unless only the window is meant. A hidden run shows nothing.
pub fn to_front(window: &Window, app: bool, cx: &App) {
    if hidden() {
        return;
    }
    if app {
        cx.activate(true);
    }
    window.activate_window();
}

/// A window of terminals is made. The Mac's is a panel that behaves as a window; Windows' is 90% opaque as a whole (main.js
/// WINDOW_OPACITY), where the Mac's is see-through behind solid text.
pub fn terminal(window: &Window) {
    #[cfg(target_os = "macos")]
    system::terminal(window);
    #[cfg(windows)]
    orbiterm_ui::system::see_through(window);
}

/// The Mac's ⌃fn with an arrow, F, C or R tiles a window of terminals. False: the key is for something else.
pub fn tile(ev: &KeyDownEvent, window: &Window, cx: &App) -> bool {
    #[cfg(target_os = "macos")]
    return system::tile(ev, window, cx);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (ev, window, cx);
        false
    }
}

/// ⇧⌘↩ with one terminal in the tab: the Mac's window fills the screen, and goes back. Windows' does nothing then.
pub fn fill(window: &Window, cx: &App) {
    #[cfg(target_os = "macos")]
    system::fill(window, cx);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, cx);
}

/// The old TV's power switch as a window shows (`on`) or goes: the Mac only, as main has it (Windows' terminal windows have none).
/// `glow`: the theme's accent, its pale and its soft one.
pub fn crt(window: &Window, on: bool, glow: [[f64; 3]; 3]) {
    #[cfg(target_os = "macos")]
    system::crt(window, on, glow);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, on, glow);
}

/// The edge of a window of terminals, the Mac's (NeonBorderView): the colours that go round it once in `turn` seconds (0: they stand),
/// and the light of the thin line in it that comes and goes.
#[derive(Clone, PartialEq)]
pub struct Edge {
    pub ring: Vec<[f64; 3]>,
    pub turn: f64,
    pub light: [f64; 3],
    /// Only one line that stands, without a light, round square corners.
    pub plain: bool,
}

impl Edge {
    pub fn of(status: &str) -> Edge {
        if orbiterm_ui::hand::own() {
            let color = part(if matches!(status, "busy" | "waiting") { "accent" } else { "rule" });
            return Edge { ring: vec![color; 2], turn: 0.0, light: color, plain: true };
        }
        let (ring, turn, light): (&[&str], f64, &str) = match status {
            // One that waits for the user looks as the turn it is in: the corner's notice says it.
            "busy" | "waiting" => (&["accent", "amber", "warn", "accent"], 3.2, "accent"),
            "idle" | "terminal" => (&["cyan", "idle-deep", "violet", "cyan"], 9.0, "cyan"),
            _ => (&["dim2", "ended-deep", "dim2"], 0.0, "dim2"),
        };
        Edge { ring: ring.iter().map(|token| part(token)).collect(), turn, light: part(light), plain: false }
    }
}

/// A colour of the theme for the system's own layers.
pub fn part(token: &str) -> [f64; 3] {
    let c = orbiterm_ui::c(token).to_rgb();
    [c.r, c.g, c.b].map(f64::from)
}

/// Draws it round the window as large as that is now; `anew`: in other colours than before. False: the window hasn't been on the screen
/// yet and has nothing to draw it on. On Windows the system frames the window.
pub fn edge(window: &Window, edge: &Edge, anew: bool) -> bool {
    #[cfg(target_os = "macos")]
    return system::edge(window, edge, anew);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, edge, anew);
        true
    }
}

/// The effect of a window that showed is over.
pub fn crt_over(window: &Window) {
    #[cfg(target_os = "macos")]
    system::crt_over(window);
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// A window above every other app's, or an ordinary one again.
pub fn pin(window: &Window, on: bool) {
    system::pin(window, on);
}

/// How many chats need the user: the Dock's icon (the Mac), the number on the taskbar button of `window` (Windows).
pub fn badge(window: Option<&Window>, n: usize) {
    #[cfg(target_os = "macos")]
    system::badge(window, n);
    #[cfg(windows)]
    system::badge(window, n, &orbiterm_base::tp("window.badge.waiting", &[("count", &n.to_string())]));
}

/// Calls the user once: the Dock's icon jumps, the taskbar button of `window` flashes until it has the keys.
pub fn attend(window: Option<&Window>) {
    system::attend(window);
}

/// The system's beep.
pub fn beep() {
    if !hidden() {
        system::beep();
    }
}

/// The user came back: what flashes stops.
pub fn stop_attending(window: Option<&Window>) {
    system::stop_attending(window);
}

/// After the menus were set: the Mac's own names for two of them.
pub fn name_menus(window: &str, help: &str) {
    #[cfg(target_os = "macos")]
    system::name_menus(window, help);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, help);
}

pub fn bring_all_to_front() {
    system::bring_all_to_front();
}

#[cfg(target_os = "macos")]
pub fn about() {
    system::about(crate::server::VERSION, crate::server::build());
}

/// Whether the key that is being handled is one held down, sent again.
#[cfg(target_os = "macos")]
pub fn repeats() -> bool {
    system::repeats()
}

/// Whether the left button is down, wherever the pointer is.
pub fn left_down() -> bool {
    system::left_down()
}

/// Whether Shift is down. While Windows moves a window the keys don't come to it, so the keyboard is asked.
pub fn shift_down(window: &Window) -> bool {
    #[cfg(windows)]
    if system::shift_down() {
        return true;
    }
    window.modifiers().shift
}

/// Where a window goes back to when it is neither maximised nor full screen, counted as `place` counts, and which of them it is.
pub fn kept_place(window: &Window) -> WindowBounds {
    let shift = place(window).origin - window.bounds().origin;
    let moved = |b: Bounds<Pixels>| Bounds::new(b.origin + shift, b.size);
    match window.window_bounds() {
        WindowBounds::Windowed(b) => WindowBounds::Windowed(moved(b)),
        WindowBounds::Maximized(b) => WindowBounds::Maximized(moved(b)),
        WindowBounds::Fullscreen(b) => WindowBounds::Fullscreen(moved(b)),
    }
}

/// What the system knows a window by.
pub fn number(window: &Window) -> Option<isize> {
    system::number(window)
}

/// The number of the window seen at a place of the screen, ours or another app's; `through`: as if this one weren't there.
pub fn seen(window: &Window, at: Point<Pixels>, through: bool) -> Option<isize> {
    system::seen(window, at, through)
}

/// Whether the dashboard can carry windows now: on the screen, not in the Dock.
pub fn rideable(main: &Window) -> bool {
    system::rideable(main)
}

/// `window` rides above `main`: its child on the Mac, its owned window on Windows.
pub fn ride(window: &Window, main: &Window) -> bool {
    system::ride(window, main)
}

/// `window` lets go of the dashboard, where it stands.
pub fn release(window: &Window) {
    system::release(window);
}

/// Windows tells each minimize, restore, show and hide of a terminal's window (by its number), to be counted towards a loop.
pub fn watch_changes(tx: async_channel::Sender<isize>) {
    system::watch_changes(tx);
}

/// `window` goes from the screen without being closed (`aside`), which GPUI can only do to the whole app, or comes back as it was,
/// without taking the keys.
pub fn away(window: &Window, aside: bool) {
    system::away(window, aside);
}

/// To the Dock or the taskbar.
pub fn minimize(window: &Window) {
    // Or Windows makes it a bar on the desktop.
    #[cfg(windows)]
    system::release(window);
    window.minimize_window();
}

pub fn minimized(window: &Window) -> bool {
    system::minimized(window)
}

/// The display the pointer is on (Windows, whose terminal windows come up there while the dashboard is away).
pub fn pointer_display(cx: &App) -> Option<std::rc::Rc<dyn PlatformDisplay>> {
    #[cfg(windows)]
    return cx.find_display(DisplayId::new(system::pointer_display()?));
    #[cfg(not(windows))]
    {
        let _ = cx;
        None
    }
}

/// The window goes for good: nothing of it is kept count of.
pub fn gone(window: &Window) {
    system::gone(window);
}

/// A window that let go of the dashboard for a minimize and has not come back to it yet. Only the Mac keeps count.
pub fn loose(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    return system::loose(window);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        false
    }
}

/// The windows of the screen in the order they are seen, front to back: each with its number, and whether it may stand between a
/// terminal and the dashboard (this app's, or another app's on another display). None where nothing says (Windows).
pub fn stack(main: &Window) -> Option<Vec<(isize, bool)>> {
    #[cfg(target_os = "macos")]
    return system::stack(main);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = main;
        None
    }
}

/// Tells when the dashboard, or a window that let go of it for a minimize, is back from the Dock.
pub fn watch_minimize(main: &Window, back: async_channel::Sender<()>) {
    system::watch_minimize(main, back);
}

/// The pointer in the screen's points as GPUI has them.
pub fn pointer(window: &Window) -> Option<Point<Pixels>> {
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        system::pointer()
    }
    #[cfg(windows)]
    {
        system::pointer(window.scale_factor())
    }
}
