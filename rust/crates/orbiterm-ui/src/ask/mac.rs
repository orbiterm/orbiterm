//! The Mac's own question box.

use super::{Asked, Look};
use crate::system::{dark, from_loop, string, view};
use async_channel::Sender;
use block2::RcBlock;
use gpui::Window;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

type Object = Retained<AnyObject>;

/// NSAlertFirstButtonReturn: the first button's answer, the others' follow it.
const FIRST: isize = 1000;

/// Shows it; `tell` gets the button's place.
pub fn show(q: Asked, window: &Window, tell: Sender<Option<usize>>) {
    let view = if q.sheet { view(window) } else { None };
    from_loop(move || unsafe {
        let Some(alert) = build(&q) else { return };
        let answer = |r: isize| usize::try_from(r - FIRST).ok();
        let Some(view) = view else {
            let r: isize = msg_send![&*alert, runModal];
            let _ = tell.try_send(answer(r));
            return;
        };
        // Closed meanwhile.
        let host: Option<Object> = msg_send![&*view, window];
        let Some(host) = host else { return };
        let done = RcBlock::new(move |r: isize| {
            let _ = tell.try_send(answer(r));
        });
        let _: () = msg_send![&*alert, beginSheetModalForWindow: &*host, completionHandler: &*done];
    });
}

/// The box as AppKit has it: the first button is the one Return takes.
pub fn build(q: &Asked) -> Option<Object> {
    unsafe {
        let alert: Object = msg_send![class!(NSAlert), new];
        // NSAlertStyleWarning is what an alert has when nobody says anything, as today's questions do.
        let _: () = msg_send![&*alert, setAlertStyle: usize::from(q.look == Look::Info)];
        let _: () = msg_send![&*alert, setMessageText: &*string(&q.title)?];
        let _: () = msg_send![&*alert, setInformativeText: &*string(&q.text)?];
        for (i, label) in q.buttons.iter().enumerate() {
            let button: Object = msg_send![&*alert, addButtonWithTitle: &*string(label)?];
            if q.red && i == 0 {
                let _: () = msg_send![&*button, setHasDestructiveAction: true];
            }
            // AppKit knows Cancel by its English name only.
            if i > 0 && q.esc == Some(i) {
                let _: () = msg_send![&*button, setKeyEquivalent: &*string("\u{1b}")?];
            }
        }
        let panel: Object = msg_send![&*alert, window];
        if let Some(dark) = dark() {
            let _: () = msg_send![&*panel, setAppearance: &*dark];
        }
        Some(alert)
    }
}
