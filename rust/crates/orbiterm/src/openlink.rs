//! A link clicked in a terminal, whose text may show anything (SafeOpen.swift): a web page or a mail opens, a folder or a
//! document opens in its app, what would start something is shown in its folder, and another app's link asks first.

use crate::ui::ask::{self, Kind, Look};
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
        // Windows opens web pages and nothing else: no mail, no other app's link, no question.
        Action::Ask if cfg!(windows) => {}
        Action::Ask => ask_first(url, window, cx),
        _ if safeopen::web(url) => {
            if !cfg!(windows) || ["http://", "https://"].iter().any(|p| url.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p))) {
                cx.open_url(url);
            }
        }
        _ => {
            if let Some(path) = safeopen::file_path(url) {
                file(&path, cx);
            }
        }
    }
}

fn file(path: &Path, cx: &mut App) {
    if !path.exists() {
        return;
    }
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
    ask::system(Look::Plain).ask(tp("system.safeopen.title", &[("app", &app)]), fmt::clip(url, 300), buttons, window, cx, move |answer, _, cx| {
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

#[cfg(not(target_os = "macos"))]
fn app_for(_: &str) -> Option<String> {
    None
}
