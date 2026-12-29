//! The Mac's side of Viktoria: the panel she is in, the screens, the windows she walks on, the mouse, and the cursor she sulks at.
//! AppKit's space has its `y` up from the bottom of the primary screen; everything that leaves here is turned over (`place`).

use super::place::{Main, Note, Rect, Screen, Win};
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{NSApplication, NSColor, NSEvent, NSEventMask, NSFloatingWindowLevel, NSPanel, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior, NSWorkspace};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSDictionary, NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;

fn mtm() -> Option<MainThreadMarker> {
    MainThreadMarker::new()
}

/// Height of the primary screen: the two spaces are each other's mirror across it.
fn primary_height() -> f64 {
    mtm().and_then(|m| NSScreen::screens(m).firstObject()).map_or(0.0, |s| s.frame().size.height)
}

fn from_appkit(r: CGRect, primary: f64) -> Rect {
    Rect { x: r.origin.x, y: primary - r.origin.y - r.size.height, w: r.size.width, h: r.size.height }
}

fn to_appkit(r: Rect, primary: f64) -> CGRect {
    CGRect { origin: CGPoint { x: r.x, y: primary - r.max_y() }, size: CGSize { width: r.w, height: r.h } }
}

fn screen_number(s: &NSScreen) -> Option<i64> {
    s.deviceDescription().objectForKey(&NSString::from_str("NSScreenNumber"))?.downcast_ref::<NSNumber>().map(|n| i64::from(n.as_u32()))
}

pub fn screens() -> Vec<Screen> {
    let Some(mtm) = mtm() else { return Vec::new() };
    let all = NSScreen::screens(mtm);
    let primary = all.firstObject().map_or(0.0, |s| s.frame().size.height);
    all.iter()
        .filter_map(|s| Some(Screen { id: screen_number(&s)?, frame: from_appkit(s.frame(), primary), visible: from_appkit(s.visibleFrame(), primary), scale: 1.0 }))
        .collect()
}

/// The main screen's id: the one with the keyboard's window.
pub fn main_screen() -> Option<i64> {
    screen_number(&*NSScreen::mainScreen(mtm()?)?)
}

/// Where the cursor is.
pub fn mouse() -> (f64, f64) {
    let p = NSEvent::mouseLocation();
    (p.x, primary_height() - p.y)
}

pub fn button_down() -> bool {
    NSEvent::pressedMouseButtons() != 0
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWarpMouseCursorPosition(p: CGPoint) -> i32;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}

/// Puts the cursor there.
pub fn warp(x: f64, y: f64) {
    // SAFETY: a plain call.
    unsafe { CGWarpMouseCursorPosition(CGPoint { x, y }) };
}

/// The windows on the screen, front to back: bounds only, no titles, so no permission is asked. Only the ordinary ones (layer 0,
/// not see-through, at least 160 x 80), never `skip`.
pub fn windows(skip: i64, _scale: f64) -> Vec<Win> {
    // SAFETY: the list is copied (+1) and released below; its dictionaries are only read.
    unsafe {
        let list = CGWindowListCopyWindowInfo(1 | 16, 0);
        if list.is_null() {
            return Vec::new();
        }
        let array: &NSArray<NSDictionary<NSString, AnyObject>> = &*(list as *const NSArray<NSDictionary<NSString, AnyObject>>);
        let me = i64::from(std::process::id());
        let mut out = Vec::new();
        for d in array.iter() {
            let num = |key: &str| d.objectForKey(&NSString::from_str(key)).and_then(|v| v.downcast_ref::<NSNumber>().map(|n| n.as_f64()));
            let (Some(layer), Some(number)) = (num("kCGWindowLayer"), num("kCGWindowNumber")) else { continue };
            if layer != 0.0 || num("kCGWindowAlpha").unwrap_or(1.0) <= 0.0 || number as i64 == skip {
                continue;
            }
            let Some(b) = d.objectForKey(&NSString::from_str("kCGWindowBounds")) else { continue };
            let b: &NSDictionary<NSString, AnyObject> = &*(Retained::as_ptr(&b) as *const NSDictionary<NSString, AnyObject>);
            let side = |k: &str| b.objectForKey(&NSString::from_str(k)).and_then(|v| v.downcast_ref::<NSNumber>().map(|n| n.as_f64()));
            let (Some(x), Some(y), Some(w), Some(h)) = (side("X"), side("Y"), side("Width"), side("Height")) else { continue };
            if w < 160.0 || h < 80.0 {
                continue;
            }
            let pid = num("kCGWindowOwnerPID").unwrap_or(-1.0) as i64;
            out.push(Win { number: number as i64, own: pid == me, rect: Rect { x, y, w, h } });
        }
        CFRelease(list);
        out
    }
}

/// She is in a GPUI window that never takes the keyboard, over every Space and full-screen app, see-through, and that lets every
/// click through except where she is.
pub struct Panel {
    window: Retained<NSWindow>,
}

impl Panel {
    /// Makes GPUI's window hers: the system's side of it.
    pub fn of(window: &gpui::Window) -> Option<Panel> {
        mtm()?;
        let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        // SAFETY: the view is the window's own, alive while the window is; read on the main thread.
        let view: &NSView = unsafe { h.ns_view.as_ptr().cast::<NSView>().as_ref()? };
        let win = view.window()?;
        win.setOpaque(false);
        win.setBackgroundColor(Some(&NSColor::clearColor()));
        win.setHasShadow(false);
        win.setHidesOnDeactivate(false);
        // ⌘H does not hide her with the app.
        win.setCanHide(false);
        win.setIgnoresMouseEvents(true);
        // GPUI's panels may become the key window: a click on her would take the keyboard from where the user types.
        if let Some(panel) = win.downcast_ref::<NSPanel>() {
            panel.setBecomesKeyOnlyIfNeeded(true);
        }
        win.setLevel(NSFloatingWindowLevel - 1);
        win.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        Some(Panel { window: win })
    }

    pub fn frame(&self) -> Rect {
        from_appkit(self.window.frame(), primary_height())
    }

    /// Over exactly `frame`; true if it had to move.
    pub fn set_frame(&self, frame: Rect) -> bool {
        let rect = to_appkit(frame, primary_height());
        if self.window.frame() == rect {
            return false;
        }
        self.window.setFrame_display(rect, true);
        true
    }

    pub fn show(&self) {
        // For trying her without a window on the screen.
        if std::env::var_os("ORBITERM_HIDDEN").is_some() {
            return;
        }
        self.window.orderFrontRegardless();
    }

    pub fn hide(&self) {
        self.window.orderOut(None);
    }

    pub fn number(&self) -> i64 {
        self.window.windowNumber() as i64
    }

    pub fn set_click_through(&self, on: bool) {
        if self.window.ignoresMouseEvents() != on {
            self.window.setIgnoresMouseEvents(on);
        }
    }

    /// Whether clicks go through her window now.
    pub fn through(&self) -> bool {
        self.window.ignoresMouseEvents()
    }

    /// How many device pixels are in a point of her window now.
    pub fn backing(&self) -> f64 {
        self.window.backingScaleFactor()
    }
}

/// Moves and releases of the mouse, anywhere (a local monitor sees our own windows, a global one the other apps').
pub struct Mouse {
    tokens: Vec<Retained<AnyObject>>,
}

impl Mouse {
    /// `tell` is called at each of them, on the main thread.
    pub fn new(tell: Arc<dyn Fn() + Send + Sync>) -> Mouse {
        let mask = NSEventMask::MouseMoved | NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
        let mut tokens = Vec::new();
        let here = tell.clone();
        let local = RcBlock::new(move |e: NonNull<NSEvent>| -> *mut NSEvent {
            here();
            e.as_ptr()
        });
        // SAFETY: the blocks only call `tell`; the local one hands the event back.
        if let Some(t) = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) } {
            tokens.push(t);
        }
        let global = RcBlock::new(move |_: NonNull<NSEvent>| tell());
        if let Some(t) = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global) {
            tokens.push(t);
        }
        Mouse { tokens }
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        for t in self.tokens.drain(..) {
            // SAFETY: the tokens are the monitors made in `new`.
            unsafe { NSEvent::removeMonitor(&t) };
        }
    }
}

/// The system's news, for as long as this is kept.
pub struct Notes {
    _names: [Names; 2],
}

impl Notes {
    pub fn new(_panel: &Panel, tell: Arc<dyn Fn(Note) + Send + Sync>) -> Notes {
        let app = [
            ("NSApplicationDidBecomeActiveNotification", Note::Active(true)),
            ("NSApplicationDidResignActiveNotification", Note::Active(false)),
            ("NSApplicationWillTerminateNotification", Note::Active(false)),
            ("NSApplicationDidHideNotification", Note::Hidden),
            ("NSApplicationDidUnhideNotification", Note::Hidden),
            ("NSApplicationDidChangeScreenParametersNotification", Note::Screens),
        ];
        let workspace = [
            ("NSWorkspaceDidActivateApplicationNotification", Note::Front),
            ("NSWorkspaceScreensDidSleepNotification", Note::Awake(false)),
            ("NSWorkspaceScreensDidWakeNotification", Note::Awake(true)),
        ];
        Notes { _names: [Names::new(false, &app, &tell), Names::new(true, &workspace, &tell)] }
    }
}

/// Whether Orbiterm is the app in front.
pub fn app_active() -> bool {
    mtm().is_some_and(|m| NSApplication::sharedApplication(m).isActive())
}

pub fn app_hidden() -> bool {
    mtm().is_some_and(|m| NSApplication::sharedApplication(m).isHidden())
}

/// The window a GPUI view (the pointer of its handle) is in, as the view's own place on the desktop. The view must be alive.
pub fn main_window(view: usize) -> Option<Main> {
    // SAFETY: the pointer is the NSView of a live window (the caller's word), read on the main thread.
    let view: &NSView = unsafe { (view as *const NSView).as_ref()? };
    let w = view.window()?;
    let frame = w.convertRectToScreen(view.convertRect_toView(view.bounds(), None));
    Some(Main { frame: from_appkit(frame, primary_height()), number: w.windowNumber() as i64, visible: w.isVisible() && !w.isMiniaturized(), scale: 1.0 })
}

/// Tells of the named system notifications (the app's, or the workspace's: sleep, wake, a new front app), each as what it means.
struct Names {
    center: Retained<NSNotificationCenter>,
    tokens: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Names {
    fn new<T: Copy + Send + Sync + 'static>(workspace: bool, names: &[(&str, T)], tell: &Arc<dyn Fn(T) + Send + Sync>) -> Names {
        let center = if workspace { NSWorkspace::sharedWorkspace().notificationCenter() } else { NSNotificationCenter::defaultCenter() };
        let tokens = names
            .iter()
            .map(|(name, news)| {
                let (tell, news) = (tell.clone(), *news);
                let block = RcBlock::new(move |_: NonNull<NSNotification>| tell(news));
                // SAFETY: the block only calls `tell`, which any thread may.
                unsafe { center.addObserverForName_object_queue_usingBlock(Some(&NSString::from_str(name)), None, None, &block) }
            })
            .collect();
        Names { center, tokens }
    }
}

impl Drop for Names {
    fn drop(&mut self) {
        for t in self.tokens.drain(..) {
            // SAFETY: the tokens are the observers made above; a protocol object is the object itself.
            unsafe { self.center.removeObserver(&*(Retained::as_ptr(&t) as *const AnyObject)) };
        }
    }
}
