//! Windows' own question box: the task dialog Electron's `showMessageBox` puts up, with the same settings.

use super::{Asked, Look};
use crate::system::{hwnd, wide};
use async_channel::Sender;
use gpui::Window;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, S_OK, WPARAM};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_INFORMATION_ICON, TD_WARNING_ICON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_CALLBACK_TIMER, TDF_SIZE_TO_CONTENT, TDN_TIMER,
    TaskDialogIndirect,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_CLOSE};

/// The first button's id: the ones below are the system's own.
const FIRST: i32 = 100;

/// Shows it; `tell` gets the button's place. On a thread of its own: the box turns its own event loop.
pub fn show(q: Asked, window: &Window, tell: Sender<Option<usize>>) {
    let owner = if q.free { None } else { hwnd(window) }.map_or(0, |h| h as usize);
    let asked = std::thread::Builder::new().name("question".into()).spawn(move || {
        let _ = tell.try_send(run(&q, owner as HWND));
    });
    if let Err(e) = asked {
        tracing::warn!("no question box: {e}");
    }
}

fn run(q: &Asked, owner: HWND) -> Option<usize> {
    let name = wide("Orbiterm");
    let (title, text) = (wide(&q.title), wide(&q.text));
    let labels: Vec<Vec<u16>> = q.buttons.iter().map(|b| wide(b)).collect();
    let buttons: Vec<TASKDIALOG_BUTTON> = labels.iter().zip(FIRST..).map(|(l, id)| TASKDIALOG_BUTTON { nButtonID: id, pszButtonText: l.as_ptr() }).collect();
    // A message alone isn't set in large letters.
    let (large, small) = if q.text.is_empty() { (null(), title.as_ptr()) } else { (title.as_ptr(), text.as_ptr()) };
    let mut picked = 0;
    // SAFETY: Win32's own functions; every text and the buttons live until the box is closed.
    unsafe {
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: owner,
            hInstance: GetModuleHandleW(null()),
            dwFlags: TDF_SIZE_TO_CONTENT | TDF_ALLOW_DIALOG_CANCELLATION | if owner.is_null() { 0 } else { TDF_CALLBACK_TIMER },
            pszWindowTitle: name.as_ptr(),
            Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: if q.look == Look::Warning { TD_WARNING_ICON } else { TD_INFORMATION_ICON } },
            pszMainInstruction: large,
            pszContent: small,
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            nDefaultButton: if q.enter > 0 { FIRST + q.enter as i32 } else { 0 },
            pfCallback: Some(watch),
            lpCallbackData: owner as isize,
            ..Default::default()
        };
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        TaskDialogIndirect(&config, &mut picked, null_mut(), null_mut());
        if com >= 0 {
            CoUninitialize();
        }
    }
    // Esc and the × give the system's own Cancel.
    usize::try_from(picked - FIRST).ok().filter(|i| *i < q.buttons.len())
}

/// The window it was asked for is gone: so is the question.
unsafe extern "system" fn watch(own: HWND, what: u32, _: WPARAM, _: LPARAM, owner: isize) -> i32 {
    if what == TDN_TIMER as u32 && unsafe { IsWindow(owner as HWND) } == 0 {
        unsafe { PostMessageW(own, WM_CLOSE, 0, 0) };
    }
    S_OK
}
