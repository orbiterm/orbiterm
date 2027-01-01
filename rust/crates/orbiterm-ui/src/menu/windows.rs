//! Windows' own menu.

use super::{Item, More, Place};
use crate::system::{hwnd, wide};
use async_channel::Sender;
use gpui::{App, Window};
use std::ptr::null;
use std::time::Duration;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, IsWindow, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu,
};

/// Opens the menu; `tell` gets the picked one's place among those that can be picked.
pub fn pop(items: &[Item], place: Place, window: &Window, cx: &App, tell: Sender<Option<usize>>) {
    let Some(owner) = hwnd(window) else { return };
    let k = window.scale_factor();
    let mut spot = POINT { x: (f32::from(place.at.x) * k).round() as i32, y: (f32::from(place.at.y) * k).round() as i32 };
    let side = if place.right { TPM_RIGHTALIGN } else { 0 };
    let menu = Built(fill(items, &mut 0));
    // From a task, so nothing of GPUI is held while the menu turns its own event loop; GPUI's tasks and pictures go on in it by the
    // owner's timer (WM_ENTERMENULOOP).
    cx.spawn(async move |cx| {
        // The whole of it: named by its handle alone, the menu would be gone at the end of `pop`.
        let menu = menu;
        // Windows' menus come as the button goes up: opened before, the menu would keep the end of the press from GPUI.
        while down() {
            cx.background_executor().timer(Duration::from_millis(10)).await;
        }
        // SAFETY: Win32's own functions on a window of this thread, looked at first.
        let picked = unsafe {
            if IsWindow(owner) == 0 {
                return;
            }
            ClientToScreen(owner, &mut spot);
            // Without it the menu stays when the user clicks elsewhere.
            SetForegroundWindow(owner);
            TrackPopupMenu(menu.0, TPM_RETURNCMD | TPM_RIGHTBUTTON | side, spot.x, spot.y, 0, owner, null())
        };
        let _ = tell.try_send(usize::try_from(picked).ok().and_then(|n| n.checked_sub(1)));
    })
    .detach();
}

fn down() -> bool {
    // As GPUI has heard of it, not as the button is this instant.
    unsafe { [VK_LBUTTON, VK_RBUTTON].iter().any(|k| GetKeyState(i32::from(*k)) < 0) }
}

struct Built(HMENU);

impl Drop for Built {
    fn drop(&mut self) {
        // With its submenus.
        unsafe { DestroyMenu(self.0) };
    }
}

fn fill(items: &[Item], n: &mut usize) -> HMENU {
    let menu = unsafe { CreatePopupMenu() };
    let add = |flags: u32, id: usize, text: &str| {
        let text = wide(text);
        unsafe { AppendMenuW(menu, flags, id, text.as_ptr()) };
    };
    for item in items {
        match item {
            Item::Separator => add(MF_SEPARATOR, 0, ""),
            Item::Head(label) => add(MF_STRING | MF_GRAYED, 0, &plain(label)),
            Item::Off { label, more, .. } => add(MF_STRING | MF_GRAYED, 0, &dimmed(label, more)),
            Item::Under { label, items, .. } => add(MF_POPUP | MF_STRING, fill(items, n) as usize, &plain(label)),
            Item::Action { label, more, .. } => {
                *n += 1;
                add(MF_STRING, *n, &keyed(label, more));
            }
            Item::Choice { label, detail, on, more, .. } => {
                *n += 1;
                add(if *on { MF_STRING | MF_CHECKED } else { MF_STRING }, *n, &keyed(label, more));
                // These menus have no second line: it is a dimmed one of its own.
                if !detail.is_empty() {
                    add(MF_STRING | MF_GRAYED, 0, &format!("      {}", plain(detail)));
                }
            }
        }
    }
    menu
}

/// "&" would underline the next letter, a tab begins the column of the keys.
fn plain(text: &str) -> String {
    text.replace('&', "&&").replace('\t', " ")
}

/// The label with its key.
fn keyed(label: &str, more: &More) -> String {
    let text = plain(label);
    if more.keys.is_empty() { text } else { format!("{text}\t{}", more.keys) }
}

/// The same with why it can't be chosen: Windows' menus have no tooltips.
fn dimmed(label: &str, more: &More) -> String {
    let why = more.why.trim().trim_end_matches('.');
    if why.is_empty() { keyed(label, more) } else { keyed(&format!("{label}  ({why})"), more) }
}
