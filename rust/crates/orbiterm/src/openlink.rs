//! A link clicked in a terminal, whose text may show anything (SafeOpen.swift): a web page or a mail opens, a folder or a
//! document opens in its app, what would start something is shown in its folder, and another app's link asks first.

use crate::ui::ask::{self, Kind};
use crate::ui::fmt;
use gpui::{App, Window};
use orbiterm_base::{t, tp};
use orbiterm_cloud::safeopen::{self, Action};
use orbiterm_term::links::Target;
use std::path::Path;

pub fn open(target: &Target, window: &mut Window, cx: &mut App) {
    let url = match target {
        Target::File(path) => return file(path, cx),
        Target::Url(url) => url,
    };
    match safeopen::decide_url(url) {
        Action::Ask => ask_first(url, window, cx),
        _ if safeopen::web(url) => cx.open_url(url),
        _ => {
            if let Some(path) = safeopen::file_path(url) {
                file(&path, cx);
            }
        }
    }
}

fn file(path: &Path, cx: &mut App) {
    if safeopen::decide_file(path) == Action::Open {
        cx.open_with_system(path);
    } else {
        cx.reveal_path(path);
    }
}

/// Nothing on this computer opens it: nothing happens.
fn ask_first(url: &str, window: &mut Window, cx: &mut App) {
    let Some(app) = app_for(url) else { return };
    let buttons = vec![(t("common.cancel"), Kind::Plain), (t("common.open"), Kind::Main)];
    let link = url.to_owned();
    ask::ask(tp("system.safeopen.title", &[("app", &app)]), fmt::clip(url, 300), buttons, window, cx, move |answer, _, cx| {
        if answer == Some(1) {
            cx.open_url(&link);
        }
    });
}

/// The name of the app that opens such links.
#[cfg(target_os = "macos")]
fn app_for(url: &str) -> Option<String> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::ffi::{CStr, CString, c_char};
    let url = CString::new(url).ok()?;
    // SAFETY: Foundation's and NSWorkspace's own methods, with the types they take and return.
    unsafe {
        let text: Option<Retained<AnyObject>> = msg_send![class!(NSString), stringWithUTF8String: url.as_ptr()];
        let link: Option<Retained<AnyObject>> = msg_send![class!(NSURL), URLWithString: &*text?];
        let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Option<Retained<AnyObject>> = msg_send![&*workspace, URLForApplicationToOpenURL: &*link?];
        let path: Option<Retained<AnyObject>> = msg_send![&*app?, path];
        let path: *const c_char = msg_send![&*path?, UTF8String];
        let path = CStr::from_ptr(path).to_str().ok()?;
        Some(Path::new(path).file_stem()?.to_string_lossy().into_owned())
    }
}

#[cfg(windows)]
fn app_for(url: &str) -> Option<String> {
    use windows_sys::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW};
    let scheme: Vec<u16> = url.split(':').next()?.encode_utf16().chain([0]).collect();
    let mut out = [0u16; 260];
    let mut n = out.len() as u32;
    // SAFETY: `out` is `n` characters long, and all of them live through the call.
    let r = unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, scheme.as_ptr(), std::ptr::null(), out.as_mut_ptr(), &mut n) };
    (r == 0 && n > 1).then(|| String::from_utf16_lossy(&out[..n as usize - 1]))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn app_for(_: &str) -> Option<String> {
    None
}
