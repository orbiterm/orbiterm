//! The other terminals of the computer: the one a chat runs in comes to the front, and the iTerm2 tab a chat was copied from
//! ends with its copy.

use gpui::{App, EntityId, Global};
use orbiterm_base::proc::{self, Pid};
use std::collections::HashMap;

/// Where a copied chat's original still runs.
#[derive(Clone)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct Original {
    tty: String,
    claude: proc::Seen,
}

/// The copies in the app's terminals, by terminal.
#[derive(Default)]
struct Copies(HashMap<EntityId, Original>);
impl Global for Copies {}

/// The original of a chat about to be copied; None when its terminal isn't iTerm2's.
pub fn original(pid: Pid) -> Option<Original> {
    Some(Original { tty: iterm_tab(pid)?, claude: proc::seen(pid)? })
}

pub fn copied(terminal: EntityId, from: Original, cx: &mut App) {
    cx.default_global::<Copies>().0.insert(terminal, from);
}

/// The original of the copy in a terminal, as long as its Claude still runs there.
pub fn original_of(terminal: EntityId, cx: &App) -> Option<Pid> {
    let from = cx.try_global::<Copies>()?.0.get(&terminal)?;
    from.claude.alive().then_some(from.claude.pid)
}

/// The copy was ended: its original goes with it. `end`: false when it ended by itself.
pub fn copy_gone(terminal: EntityId, end: bool, cx: &mut App) {
    if !cx.has_global::<Copies>() {
        return;
    }
    if let Some(from) = cx.global_mut::<Copies>().0.remove(&terminal).filter(|from| end && from.claude.alive()) {
        let hub = crate::hub::Hub::global(cx);
        let hub = hub.read(cx);
        if let Some(b) = hub.chats.briefs.values().find(|b| b.pid == Some(from.claude.pid)) {
            hub.engine.dismiss(&b.id, b.pid);
        }
        std::thread::spawn(move || end_original(&from));
    }
}

// ---------- the Mac ----------

#[cfg(target_os = "macos")]
fn iterm_tab(pid: Pid) -> Option<String> {
    let tty = proc::info(pid)?.tty?;
    let mut cur = pid;
    for _ in 0..6 {
        cur = proc::parent(cur).filter(|p| *p > 1)?;
        if proc::name(cur).is_some_and(|n| n.starts_with("iTerm")) {
            return Some(tty);
        }
    }
    None
}

/// Runs an AppleScript that gets the terminal's name as its argument.
#[cfg(target_os = "macos")]
fn script(text: &str, tty: &str) {
    use std::process::{Command, Stdio};
    let done = Command::new("/usr/bin/osascript").args(["-e", text, tty]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if let Err(e) = done {
        tracing::warn!("cannot ask the other terminal: {e}");
    }
}

/// The running app with this id: its bundle identifier.
#[cfg(target_os = "macos")]
fn app(pid: Pid, activate: bool) -> Option<String> {
    use objc2::{class, msg_send, runtime::AnyObject};
    objc2::rc::autoreleasepool(|_| unsafe {
        let app: *mut AnyObject = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid];
        if app.is_null() {
            return None;
        }
        let id: *mut AnyObject = msg_send![app, bundleIdentifier];
        if id.is_null() {
            return None;
        }
        if activate {
            // All its windows, over ours.
            let _: bool = msg_send![app, activateWithOptions: 3usize];
        }
        let text: *const std::ffi::c_char = msg_send![id, UTF8String];
        (!text.is_null()).then(|| std::ffi::CStr::from_ptr(text).to_string_lossy().into_owned())
    })
}

/// Whether the app a process runs under is the one in front: any app above it, as VS Code and iTerm2 run their shells under helpers.
/// With no app to be told (tmux) it counts as in front: no notice is better than a wrong one.
#[cfg(target_os = "macos")]
pub fn in_front(pid: Pid) -> bool {
    use objc2::{class, msg_send, runtime::AnyObject};
    let front: Pid = objc2::rc::autoreleasepool(|_| unsafe {
        let space: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: *mut AnyObject = msg_send![space, frontmostApplication];
        if app.is_null() { 0 } else { msg_send![app, processIdentifier] }
    });
    let (mut cur, mut known) = (pid, false);
    for _ in 0..24 {
        let Some(parent) = proc::parent(cur).filter(|p| *p > 1) else { break };
        if parent == front {
            return true;
        }
        known |= app(parent, false).is_some();
        cur = parent;
    }
    !known
}

/// Tells whenever another app comes to the front, for as long as the app runs.
#[cfg(target_os = "macos")]
pub fn watch_front(tx: async_channel::Sender<()>) {
    use objc2::{class, msg_send, runtime::AnyObject};
    let told = block2::RcBlock::new(move |_: *mut AnyObject| _ = tx.try_send(()));
    unsafe {
        let name: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: c"NSWorkspaceDidActivateApplicationNotification".as_ptr()];
        let space: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let center: *mut AnyObject = msg_send![space, notificationCenter];
        let nothing = std::ptr::null_mut::<AnyObject>();
        let _: *mut AnyObject = msg_send![center, addObserverForName: name, object: nothing, queue: nothing, usingBlock: &*told];
    }
}

/// Brings the terminal a process runs in to the front: its iTerm2 session or its Terminal tab, or else the app it runs under
/// (Warp, Ghostty, VS Code…).
#[cfg(target_os = "macos")]
pub fn show(pid: Pid) {
    let Some(tty) = proc::info(pid).and_then(|i| i.tty) else { return };
    let mut cur = pid;
    for _ in 0..12 {
        let Some(parent) = proc::parent(cur).filter(|p| *p > 1) else { return };
        cur = parent;
        let Some(id) = app(cur, true) else { continue };
        let text = match id.as_str() {
            "com.googlecode.iterm2" => ITERM_SHOW,
            "com.apple.Terminal" => TERMINAL_SHOW,
            _ => return,
        };
        std::thread::spawn(move || script(text, &tty));
        return;
    }
}

/// Claude is asked to end, so it exits cleanly, and then its iTerm2 session closes. After 5 s the close goes ahead anyway: the
/// hangup ends whatever still runs there. Never starts iTerm2.
#[cfg(target_os = "macos")]
fn end_original(from: &Original) {
    proc::end_one(from.claude.pid, false);
    for step in 0..50 {
        if !from.claude.alive() {
            break;
        }
        if step == 25 {
            proc::end_one(from.claude.pid, false);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if proc::all().into_iter().any(|p| proc::name(p).as_deref() == Some("iTerm2")) {
        script(ITERM_CLOSE, &from.tty);
    }
}

#[cfg(target_os = "macos")]
const ITERM_SHOW: &str = r#"on run argv
    tell application "iTerm2"
        repeat with w in windows
            repeat with t in tabs of w
                repeat with s in sessions of t
                    if tty of s is (item 1 of argv) then
                        select w
                        select t
                        select s
                        activate
                        return
                    end if
                end repeat
            end repeat
        end repeat
    end tell
end run"#;

#[cfg(target_os = "macos")]
const TERMINAL_SHOW: &str = r#"on run argv
    tell application "Terminal"
        repeat with w in windows
            repeat with t in tabs of w
                if tty of t is (item 1 of argv) then
                    set selected of t to true
                    set index of w to 1
                    activate
                    return
                end if
            end repeat
        end repeat
    end tell
end run"#;

#[cfg(target_os = "macos")]
const ITERM_CLOSE: &str = r#"on run argv
    tell application "iTerm2"
        repeat with w in windows
            repeat with t in tabs of w
                repeat with s in sessions of t
                    if tty of s is (item 1 of argv) then
                        close s
                        return
                    end if
                end repeat
            end repeat
        end repeat
    end tell
end run"#;

// ---------- Windows ----------

#[cfg(not(target_os = "macos"))]
fn iterm_tab(_: Pid) -> Option<String> {
    None
}

#[cfg(not(target_os = "macos"))]
fn end_original(_: &Original) {}

/// Which terminal is in front isn't told on Windows: a chat in another app's counts as looked at.
#[cfg(not(target_os = "macos"))]
pub fn in_front(_: Pid) -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
pub fn watch_front(_: async_channel::Sender<()>) {}

/// The window of the process, or of the first of its parents that has one on the screen: Windows Terminal's, VS Code's or a
/// console's. Explorer ends the search: it started the shell, and would bring the desktop.
#[cfg(not(target_os = "macos"))]
pub fn show(pid: Pid) {
    let mut cur = pid;
    for _ in 0..12 {
        if proc::name(cur).is_some_and(|n| n.eq_ignore_ascii_case("explorer")) {
            return;
        }
        #[cfg(windows)]
        if crate::single::show(cur as u32) {
            return;
        }
        match proc::parent(cur).filter(|p| *p > 0 && *p != cur) {
            Some(p) => cur = p,
            None => return,
        }
    }
}
