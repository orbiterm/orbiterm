//! The Mac's side of Viktoria: the panel she is in, the screens, the windows she walks on, the mouse, and the cursor she sulks at.

use async_channel::Sender;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSEventMask, NSFloatingWindowLevel, NSPanel, NSScreen, NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::ffi::c_void;
use std::ptr::NonNull;
use wry::raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};

/// A rectangle, `x`/`y` from the bottom left of the global AppKit space (the screens', not a window's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn max_x(&self) -> f64 {
        self.x + self.w
    }
    pub fn max_y(&self) -> f64 {
        self.y + self.h
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.max_x() && y >= self.y && y < self.max_y()
    }
    fn of(r: CGRect) -> Rect {
        Rect { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height }
    }
}

/// One of the screens.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub id: u32,
    pub frame: Rect,
    /// Without the menu bar and the Dock.
    pub visible: Rect,
}

fn mtm() -> Option<MainThreadMarker> {
    MainThreadMarker::new()
}

pub fn screens() -> Vec<Screen> {
    let Some(mtm) = mtm() else { return Vec::new() };
    NSScreen::screens(mtm)
        .iter()
        .filter_map(|s| {
            let number = s.deviceDescription().objectForKey(&NSString::from_str("NSScreenNumber"))?.downcast_ref::<NSNumber>()?.as_u32();
            Some(Screen { id: number, frame: Rect::of(s.frame()), visible: Rect::of(s.visibleFrame()) })
        })
        .collect()
}

/// The main screen's id.
pub fn main_screen() -> Option<u32> {
    let s = NSScreen::mainScreen(mtm()?)?;
    s.deviceDescription().objectForKey(&NSString::from_str("NSScreenNumber"))?.downcast_ref::<NSNumber>().map(|n| n.as_u32())
}

/// Where the cursor is, in the global AppKit space.
pub fn mouse() -> (f64, f64) {
    let p = NSEvent::mouseLocation();
    (p.x, p.y)
}

pub fn button_down() -> bool {
    NSEvent::pressedMouseButtons() != 0
}

/// Height of the primary screen: the AppKit space is flipped against CoreGraphics' by it.
pub fn primary_height() -> f64 {
    screens().first().map_or(0.0, |s| s.frame.h)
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

/// The cursor to a point of the CoreGraphics space (top left of the primary screen).
pub fn warp(x: f64, y: f64) {
    // SAFETY: a plain call.
    unsafe { CGWarpMouseCursorPosition(CGPoint { x, y }) };
}

/// A window of the screen, in CoreGraphics' space.
#[derive(Clone, Copy, Debug)]
pub struct Win {
    pub number: i64,
    pub own: bool,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The windows on the screen, front to back: bounds only, no titles, so no permission is asked. Only the ordinary ones (layer 0,
/// not see-through, at least 160 x 80), never `skip`.
pub fn windows(skip: i64) -> Vec<Win> {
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
            out.push(Win { number: number as i64, own: pid == me, x, y, w, h });
        }
        CFRelease(list);
        out
    }
}

/// The panel's content view as the object wry puts the web view into.
pub struct Content(NonNull<c_void>);

impl HasWindowHandle for Content {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the view lives as long as the `Panel` that holds this.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AppKit(AppKitWindowHandle::new(self.0))) })
    }
}

/// She is in a borderless panel that never takes the keyboard, over every Space and full-screen app, see-through, and that
/// lets every click through except where she is.
pub struct Panel {
    panel: Retained<NSPanel>,
    view: Retained<NSView>,
}

impl Panel {
    pub fn new(frame: Rect) -> Option<Panel> {
        let mtm = mtm()?;
        let rect = CGRect { origin: CGPoint { x: frame.x, y: frame.y }, size: CGSize { width: frame.w, height: frame.h } };
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc::<NSPanel>(),
            rect,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            true,
        );
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        // SAFETY: the panel is kept by us, not by closing.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setIgnoresMouseEvents(true);
        panel.setLevel(NSFloatingWindowLevel - 1);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        let view = panel.contentView()?;
        Some(Panel { panel, view })
    }

    pub fn content(&self) -> Content {
        Content(NonNull::from(&*self.view).cast())
    }

    pub fn frame(&self) -> Rect {
        Rect::of(self.panel.frame())
    }

    /// Over exactly `visible`; true if it had to move.
    pub fn set_frame(&self, visible: Rect) -> bool {
        if self.frame() == visible {
            return false;
        }
        let rect = CGRect { origin: CGPoint { x: visible.x, y: visible.y }, size: CGSize { width: visible.w, height: visible.h } };
        self.panel.setFrame_display(rect, true);
        true
    }

    pub fn show(&self) {
        // For trying her without a window on the screen.
        if std::env::var_os("ORBITERM_HIDDEN").is_some() {
            return;
        }
        self.panel.orderFrontRegardless();
    }

    pub fn hide(&self) {
        self.panel.orderOut(None);
    }

    pub fn number(&self) -> i64 {
        self.panel.windowNumber() as i64
    }

    pub fn set_click_through(&self, on: bool) {
        if self.panel.ignoresMouseEvents() != on {
            self.panel.setIgnoresMouseEvents(on);
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.panel.setContentView(None);
        self.panel.close();
    }
}

/// Moves and releases of the mouse, anywhere (a local monitor sees our own windows, a global one the other apps').
pub struct Mouse {
    tokens: Vec<Retained<AnyObject>>,
}

impl Mouse {
    pub fn new(tx: Sender<()>) -> Mouse {
        let mask = NSEventMask::MouseMoved | NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
        let mut tokens = Vec::new();
        let local_tx = tx.clone();
        let local = RcBlock::new(move |e: NonNull<NSEvent>| -> *mut NSEvent {
            let _ = local_tx.try_send(());
            e.as_ptr()
        });
        // SAFETY: the blocks only send on a channel; the local one hands the event back.
        if let Some(t) = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) } {
            tokens.push(t);
        }
        let global = RcBlock::new(move |_: NonNull<NSEvent>| {
            let _ = tx.try_send(());
        });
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

/// Whether Orbiterm is the app in front.
pub fn app_active() -> bool {
    mtm().is_some_and(|m| objc2_app_kit::NSApplication::sharedApplication(m).isActive())
}

pub fn app_hidden() -> bool {
    mtm().is_some_and(|m| objc2_app_kit::NSApplication::sharedApplication(m).isHidden())
}

/// The window number of the window a GPUI view (the pointer of its handle) is in, and whether it is on the screen.
pub fn window_state(view: usize) -> Option<(i64, bool)> {
    // SAFETY: the pointer is the NSView of a live window, read on the main thread.
    let view: &NSView = unsafe { (view as *const NSView).as_ref()? };
    let w = view.window()?;
    Some((w.windowNumber() as i64, w.isVisible() && !w.isMiniaturized()))
}
