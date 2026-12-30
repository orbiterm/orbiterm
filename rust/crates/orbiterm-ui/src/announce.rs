//! What a screen reader (VoiceOver, Narrator) says by itself: news that only a colour or a small note shows otherwise.

use gpui::App;

/// `soon`: it may wait for what is being said to end; else it comes next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Soon,
    Next,
}

/// Said once, in the window the user is in. Nothing happens without a screen reader.
pub fn announce(text: impl Into<String>, weight: Weight, cx: &App) {
    let text = text.into();
    if text.is_empty() {
        return;
    }
    // After this update: the system may ask the window something before it comes back.
    cx.spawn(async move |_| sys::say(&text, weight)).detach();
}

#[cfg(target_os = "macos")]
mod sys {
    use super::Weight;
    use objc2::{class, msg_send, runtime::AnyObject};
    use std::ffi::CString;

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSAccessibilityAnnouncementRequestedNotification: *mut AnyObject;
        static NSAccessibilityAnnouncementKey: *mut AnyObject;
        static NSAccessibilityPriorityKey: *mut AnyObject;
        fn NSAccessibilityPostNotificationWithUserInfo(element: *mut AnyObject, notification: *mut AnyObject, info: *mut AnyObject);
    }

    pub fn say(text: &str, weight: Weight) {
        let Ok(text) = CString::new(text.replace('\0', "")) else { return };
        // SAFETY: on the main thread; the constants are AppKit's own, the objects live as long as the pool.
        objc2::rc::autoreleasepool(|_| unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let mut window: *mut AnyObject = msg_send![app, keyWindow];
            if window.is_null() {
                window = msg_send![app, mainWindow];
            }
            if window.is_null() {
                return;
            }
            let text: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()];
            // NSAccessibilityPriorityLevel: low 10, medium 50.
            let level: isize = if weight == Weight::Next { 50 } else { 10 };
            let level: *mut AnyObject = msg_send![class!(NSNumber), numberWithInteger: level];
            let info: *mut AnyObject = msg_send![class!(NSMutableDictionary), dictionary];
            let _: () = msg_send![info, setObject: text, forKey: NSAccessibilityAnnouncementKey];
            let _: () = msg_send![info, setObject: level, forKey: NSAccessibilityPriorityKey];
            NSAccessibilityPostNotificationWithUserInfo(window, NSAccessibilityAnnouncementRequestedNotification, info);
        });
    }
}

#[cfg(windows)]
mod sys {
    use super::Weight;
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{SysAllocString, SysFreeString};
    use windows_sys::Win32::UI::Accessibility::{NotificationKind_Other, NotificationProcessing_All, NotificationProcessing_ImportantAll, UiaClientsAreListening, UiaHostProviderFromHwnd, UiaRaiseNotificationEvent};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;

    pub fn say(text: &str, weight: Weight) {
        // SAFETY: on the window's thread; what the system hands out is let go of here.
        unsafe {
            let window = GetActiveWindow();
            if window.is_null() || UiaClientsAreListening() == 0 {
                return;
            }
            let mut provider: *mut c_void = std::ptr::null_mut();
            if UiaHostProviderFromHwnd(window, &mut provider) < 0 || provider.is_null() {
                return;
            }
            let bstr = |s: &str| SysAllocString(s.encode_utf16().filter(|c| *c != 0).chain([0]).collect::<Vec<u16>>().as_ptr());
            let (said, id) = (bstr(text), bstr("orbiterm"));
            let how = if weight == Weight::Next { NotificationProcessing_ImportantAll } else { NotificationProcessing_All };
            UiaRaiseNotificationEvent(provider, NotificationKind_Other, how, said, id);
            SysFreeString(said);
            SysFreeString(id);
            // IUnknown's third entry.
            let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*(*provider.cast::<*const usize>()).add(2));
            release(provider);
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod sys {
    pub fn say(_: &str, _: super::Weight) {}
}
