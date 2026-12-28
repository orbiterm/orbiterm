//! While Claude is connected to the app (mcp.rs), a sign beside the clock: what it may do, and a click to turn it off.

use crate::mcp;
use gpui::*;
use orbiterm_base::t;

struct Tray(Option<system::Item>);
impl Global for Tray {}

/// As the mode is now: "off", "read" or "write".
pub fn follow(mode: &str, cx: &mut App) {
    if !cx.has_global::<Tray>() {
        let (off, asked) = async_channel::unbounded();
        system::on_off(off);
        cx.spawn(async move |cx| {
            while asked.recv().await.is_ok() {
                cx.update(|cx| mcp::set_mode("off", cx));
            }
        })
        .detach();
        cx.set_global(Tray(None));
    }
    let typing = mode == "write";
    let old = cx.global_mut::<Tray>().0.take();
    let item = (mode != "off" && std::env::var_os("ORBITERM_HIDDEN").is_none())
        .then(|| system::Item::shown(old, typing, &t(if typing { "system.mcp.tray.type" } else { "system.mcp.tray.see" }), &t("system.mcp.tray.off")))
        .flatten();
    cx.global_mut::<Tray>().0 = item;
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{DefinedClass, MainThreadOnly, class, define_class, msg_send, sel};
    use std::cell::OnceCell;

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "OrbitermTrayTarget"]
        #[thread_kind = MainThreadOnly]
        #[ivars = async_channel::Sender<()>]
        struct Target;

        impl Target {
            #[unsafe(method(turnOff:))]
            fn turn_off(&self, _: *mut AnyObject) {
                let _ = self.ivars().try_send(());
            }
        }
    );

    thread_local! {
        static TARGET: OnceCell<Retained<Target>> = const { OnceCell::new() };
    }

    pub fn on_off(tell: async_channel::Sender<()>) {
        let Some(main) = objc2::MainThreadMarker::new() else { return };
        TARGET.with(|t| {
            let made: Retained<Target> = unsafe { msg_send![super(Target::alloc(main).set_ivars(tell)), init] };
            let _ = t.set(made);
        });
    }

    fn string(text: &str) -> Option<Retained<AnyObject>> {
        let text = std::ffi::CString::new(text).ok()?;
        unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    pub struct Item(Retained<AnyObject>);

    impl Item {
        pub fn shown(old: Option<Item>, typing: bool, says: &str, off: &str) -> Option<Item> {
            let item = old.or_else(|| unsafe {
                let bar: Option<Retained<AnyObject>> = msg_send![class!(NSStatusBar), systemStatusBar];
                // As wide as what it shows.
                let made: Option<Retained<AnyObject>> = msg_send![&*bar?, statusItemWithLength: -1.0f64];
                made.map(Item)
            })?;
            let target = TARGET.with(|t| t.get().cloned())?;
            unsafe {
                let says = string(says)?;
                let empty = string("")?;
                let name = string(if typing { "link.circle.fill" } else { "link.circle" })?;
                let image: Option<Retained<AnyObject>> = msg_send![class!(NSImage), imageWithSystemSymbolName: &*name, accessibilityDescription: &*says];
                let button: Option<Retained<AnyObject>> = msg_send![&*item.0, button];
                if let (Some(button), Some(image)) = (button, image) {
                    let _: () = msg_send![&*button, setImage: &*image];
                    let _: () = msg_send![&*button, setToolTip: &*says];
                }
                let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
                let head: Option<Retained<AnyObject>> = msg_send![&*menu, addItemWithTitle: &*says, action: Option::<objc2::runtime::Sel>::None, keyEquivalent: &*empty];
                if let Some(head) = head {
                    let _: () = msg_send![&*head, setEnabled: false];
                }
                let line: Retained<AnyObject> = msg_send![class!(NSMenuItem), separatorItem];
                let _: () = msg_send![&*menu, addItem: &*line];
                let label = string(off)?;
                let last: Option<Retained<AnyObject>> = msg_send![&*menu, addItemWithTitle: &*label, action: Some(sel!(turnOff:)), keyEquivalent: &*empty];
                if let Some(last) = last {
                    let _: () = msg_send![&*last, setTarget: &*target];
                }
                let _: () = msg_send![&*item.0, setMenu: &*menu];
            }
            Some(item)
        }
    }

    impl Drop for Item {
        fn drop(&mut self) {
            unsafe {
                let bar: Option<Retained<AnyObject>> = msg_send![class!(NSStatusBar), systemStatusBar];
                if let Some(bar) = bar {
                    let _: () = msg_send![&*bar, removeStatusItem: &*self.0];
                }
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use std::cell::{OnceCell, RefCell};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, GetCursorPos, IDI_APPLICATION, LoadIconW, MF_GRAYED, MF_SEPARATOR, MF_STRING, RegisterClassW,
        RegisterWindowMessageW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TrackPopupMenu, WM_APP, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
    };

    const CLICKED: u32 = WM_APP + 1;
    const OFF: usize = 1;

    struct Shown {
        says: Vec<u16>,
        off: Vec<u16>,
    }

    thread_local! {
        static TELL: OnceCell<async_channel::Sender<()>> = const { OnceCell::new() };
        static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
        static OWN: OnceCell<HWND> = const { OnceCell::new() };
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub fn on_off(tell: async_channel::Sender<()>) {
        TELL.with(|t| _ = t.set(tell));
    }

    fn data(own: HWND) -> NOTIFYICONDATAW {
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = own;
        d.uID = 1;
        d
    }

    /// The sign itself; again when Explorer started anew and forgot it.
    fn put(own: HWND, how: u32) {
        SHOWN.with(|s| {
            let s = s.borrow();
            let Some(shown) = s.as_ref() else { return };
            let mut d = data(own);
            d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            d.uCallbackMessage = CLICKED;
            unsafe {
                // The program's own icon is its first one.
                let app = LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as *const u16);
                d.hIcon = if app.is_null() { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) } else { app };
                for (to, from) in d.szTip.iter_mut().zip(shown.says.iter().take(127)) {
                    *to = *from;
                }
                if Shell_NotifyIconW(how, &d) == 0 && how == NIM_MODIFY {
                    Shell_NotifyIconW(NIM_ADD, &d);
                }
            }
        });
    }

    fn menu(own: HWND) {
        let Some((says, off)) = SHOWN.with(|s| s.borrow().as_ref().map(|s| (s.says.clone(), s.off.clone()))) else { return };
        let picked = unsafe {
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, says.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, OFF, off.as_ptr());
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            // Without it the menu stays when the user clicks elsewhere.
            SetForegroundWindow(own);
            let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_BOTTOMALIGN, at.x, at.y, 0, own, std::ptr::null());
            DestroyMenu(menu);
            picked
        };
        if picked as usize == OFF {
            TELL.with(|t| _ = t.get().map(|t| t.try_send(())));
        }
    }

    unsafe extern "system" fn hear(own: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        thread_local! {
            static ANEW: u32 = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        }
        if message == CLICKED {
            if matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                menu(own);
            }
            return 0;
        }
        if message == ANEW.with(|a| *a) {
            put(own, NIM_ADD);
        }
        unsafe { DefWindowProcW(own, message, w, l) }
    }

    /// A window nobody sees, for the sign's clicks.
    fn own() -> HWND {
        OWN.with(|o| {
            *o.get_or_init(|| unsafe {
                let name = wide("OrbitermTray");
                let mut class: WNDCLASSW = std::mem::zeroed();
                class.lpfnWndProc = Some(hear);
                class.hInstance = GetModuleHandleW(std::ptr::null());
                class.lpszClassName = name.as_ptr();
                RegisterClassW(&class);
                CreateWindowExW(0, name.as_ptr(), name.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), class.hInstance, std::ptr::null())
            })
        })
    }

    pub struct Item(HWND);

    impl Item {
        pub fn shown(old: Option<Item>, _typing: bool, says: &str, off: &str) -> Option<Item> {
            let window = old.as_ref().map_or_else(own, |i| i.0);
            if window.is_null() {
                return None;
            }
            SHOWN.with(|s| *s.borrow_mut() = Some(Shown { says: wide(says), off: wide(off) }));
            put(window, if old.is_some() { NIM_MODIFY } else { NIM_ADD });
            Some(old.unwrap_or(Item(window)))
        }
    }

    impl Drop for Item {
        fn drop(&mut self) {
            SHOWN.with(|s| s.borrow_mut().take());
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &data(self.0));
            }
        }
    }
}
