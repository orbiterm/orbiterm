//! The Mac's side of the map window: whether it can be seen, and the battery.

use async_channel::Sender;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSView, NSWindow, NSWindowOcclusionState, NSWorkspace};
use objc2_foundation::{NSArray, NSDictionary, NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol, NSProcessInfo, NSString};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;

/// What the window shows of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    /// On the screen: not minimised, not hidden, not fully covered.
    pub visible: bool,
    /// The app is the one in front.
    pub focused: bool,
}

/// Tells `tx` when the window of `view` is shown, hidden, covered or minimised, or the app goes to the front or behind.
pub struct Watch {
    center: Retained<NSNotificationCenter>,
    tokens: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

const WINDOW: [&str; 8] = [
    "NSWindowDidBecomeKeyNotification",
    "NSWindowDidResignKeyNotification",
    "NSWindowDidChangeOcclusionStateNotification",
    "NSWindowDidMiniaturizeNotification",
    "NSWindowDidDeminiaturizeNotification",
    "NSWindowDidExposeNotification",
    "NSWindowDidChangeScreenNotification",
    "NSWindowWillCloseNotification",
];
const APP: [&str; 4] = ["NSApplicationDidBecomeActiveNotification", "NSApplicationDidResignActiveNotification", "NSApplicationDidHideNotification", "NSApplicationDidUnhideNotification"];

/// The `NSWindow` a GPUI view (the pointer of its window handle) is in.
fn window_of(view: *mut c_void) -> Option<Retained<NSWindow>> {
    // SAFETY: the pointer is the NSView of a live GPUI window, read on the main thread.
    let view: &NSView = unsafe { (view as *const NSView).as_ref()? };
    view.window()
}

/// What the window shows now: seen when it is on the screen and any pixel of it shows; focused when it is the key window.
pub fn seen(view: *mut c_void) -> Seen {
    let Some(window) = window_of(view) else { return Seen { visible: false, focused: false } };
    let hidden = MainThreadMarker::new().is_some_and(|m| NSApplication::sharedApplication(m).isHidden());
    let visible = window.isVisible() && !window.isMiniaturized() && !hidden && window.occlusionState().contains(NSWindowOcclusionState::Visible);
    Seen { visible, focused: window.isKeyWindow() }
}

impl Watch {
    pub fn new(view: *mut c_void, tx: Sender<()>) -> Watch {
        let center = NSNotificationCenter::defaultCenter();
        let mut tokens = Vec::new();
        let window = window_of(view);
        let mut add = |name: &str, object: Option<&AnyObject>| {
            let tx = tx.clone();
            let block = RcBlock::new(move |_: NonNull<NSNotification>| {
                let _ = tx.try_send(());
            });
            // SAFETY: the block only sends on a channel, which may be done from any thread.
            let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&NSString::from_str(name)), object, None, &block) };
            tokens.push(token);
        };
        if let Some(w) = &window {
            let object: &AnyObject = w;
            for name in WINDOW {
                add(name, Some(object));
            }
        }
        for name in APP {
            add(name, None);
        }
        Watch { center, tokens }
    }
}

/// Tells of the named system notifications (the app's, or the workspace's: sleep, wake, a new front app), each as what it means.
pub struct Names {
    center: Retained<NSNotificationCenter>,
    tokens: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Names {
    pub fn new<T: Copy + Send + Sync + 'static>(workspace: bool, names: &[(&str, T)], tell: &Arc<dyn Fn(T) + Send + Sync>) -> Names {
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
            // SAFETY: the tokens are the observers made above.
            unsafe { self.center.removeObserver(observer(&t)) };
        }
    }
}

/// A token of `addObserver…` as the object `removeObserver` takes.
fn observer(token: &Retained<ProtocolObject<dyn NSObjectProtocol>>) -> &AnyObject {
    // SAFETY: a protocol object is the object itself.
    unsafe { &*(Retained::as_ptr(token) as *const AnyObject) }
}

impl Drop for Watch {
    fn drop(&mut self) {
        for t in self.tokens.drain(..) {
            // SAFETY: the tokens are the observers made above.
            unsafe { self.center.removeObserver(observer(&t)) };
        }
    }
}

// ---------- the battery ----------

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> *const c_void;
    fn IOPSCopyPowerSourcesList(info: *const c_void) -> *const c_void;
    fn IOPSGetPowerSourceDescription(info: *const c_void, source: *const c_void) -> *const c_void;
    fn IOPSGetProvidingPowerSourceType(info: *const c_void) -> *const c_void;
    fn IOPSNotificationCreateRunLoopSource(callback: extern "C" fn(*mut c_void), context: *mut c_void) -> *mut c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRemoveSource(rl: *mut c_void, source: *mut c_void, mode: *const c_void);
    static kCFRunLoopCommonModes: *const c_void;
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
                    && max > 0 {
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

/// Tells `tx` when the power source or the battery's charge changes, and when Low Power Mode goes on or off.
pub struct PowerWatch {
    source: *mut c_void,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    center: Retained<NSNotificationCenter>,
    context: *mut Sender<()>,
}

extern "C" fn power_changed(context: *mut c_void) {
    // SAFETY: the context is the boxed sender of the `PowerWatch`, alive until the source is removed.
    if let Some(tx) = unsafe { (context as *const Sender<()>).as_ref() } {
        let _ = tx.try_send(());
    }
}

impl PowerWatch {
    pub fn new(tx: Sender<()>) -> PowerWatch {
        let context = Box::into_raw(Box::new(tx.clone()));
        // SAFETY: a run loop source on the main loop, removed again in `drop` before the context goes.
        let source = unsafe { IOPSNotificationCreateRunLoopSource(power_changed, context.cast()) };
        if !source.is_null() {
            unsafe { CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes) };
        }
        let center = NSNotificationCenter::defaultCenter();
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            let _ = tx.try_send(());
        });
        // SAFETY: the block only sends on a channel.
        let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&NSString::from_str("NSProcessInfoPowerStateDidChangeNotification")), None, None, &block) };
        PowerWatch { source, token, center, context }
    }
}

impl Drop for PowerWatch {
    fn drop(&mut self) {
        // SAFETY: undoes `new`.
        unsafe {
            self.center.removeObserver(observer(&self.token));
            if !self.source.is_null() {
                CFRunLoopRemoveSource(CFRunLoopGetMain(), self.source, kCFRunLoopCommonModes);
                CFRelease(self.source);
            }
            drop(Box::from_raw(self.context));
        }
    }
}
