//! The Mac's own menu.

use super::{Item, More, Picture, Place};
use crate::system::{Rect, Size, Spot, dark, from_loop, string, view};
use async_channel::Sender;
use block2::RcBlock;
use gpui::{App, Window};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use std::cell::Cell;

type Object = Retained<AnyObject>;

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "OrbitermMenuPick"]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<Option<usize>>]
    pub struct Pick;

    impl Pick {
        #[unsafe(method(pick:))]
        fn pick(&self, item: &AnyObject) {
            let tag: isize = unsafe { msg_send![item, tag] };
            self.ivars().set(usize::try_from(tag).ok());
        }
    }
);

/// Opens the menu; `tell` gets the picked one's place among those that can be picked.
pub fn pop(items: &[Item], place: Place, window: &Window, _: &App, tell: Sender<Option<usize>>) {
    let (Some(view), Some((menu, pick))) = (view(window), build(items)) else { return };
    from_loop(move || unsafe {
        // Closed meanwhile.
        let host: Option<Object> = msg_send![&*view, window];
        let Some(host) = host else { return };
        let bounds: Rect = msg_send![&*view, bounds];
        let flipped: bool = msg_send![&*view, isFlipped];
        let (x, y) = (f64::from(f32::from(place.at.x)), f64::from(f32::from(place.at.y)));
        let size: Size = msg_send![&*menu, size];
        let spot = Spot(if place.right { x - size.0 } else { x }, if flipped { y } else { bounds.1.1 - y });
        let held: usize = msg_send![class!(NSEvent), pressedMouseButtons];
        let _: bool = msg_send![&*menu, popUpMenuPositioningItem: Option::<&AnyObject>::None, atLocation: spot, inView: &*view];
        let _ = tell.try_send(pick.ivars().get());
        let_go(held, &view, &host);
    });
}

/// The menu kept the end of the press that opened it to itself: the view hears of it, or the button stays down for GPUI.
unsafe fn let_go(held: usize, view: &AnyObject, window: &AnyObject) {
    // NSEventTypeLeftMouseUp and NSEventTypeRightMouseUp.
    for (button, kind) in [(1usize, 2usize), (2, 4)] {
        if held & button == 0 {
            continue;
        }
        unsafe {
            let at: Spot = msg_send![window, mouseLocationOutsideOfEventStream];
            let info: Object = msg_send![class!(NSProcessInfo), processInfo];
            let now: f64 = msg_send![&*info, systemUptime];
            let number: isize = msg_send![window, windowNumber];
            let up: Option<Object> = msg_send![class!(NSEvent), mouseEventWithType: kind, location: at, modifierFlags: 0usize, timestamp: now, windowNumber: number, context: Option::<&AnyObject>::None, eventNumber: 0isize, clickCount: 1isize, pressure: 0.0f32];
            let Some(up) = up else { continue };
            if button == 1 {
                let _: () = msg_send![view, mouseUp: &*up];
            } else {
                let _: () = msg_send![view, rightMouseUp: &*up];
            }
        }
    }
}

/// The menu as AppKit has it, and the one that hears what is picked (a menu's items don't hold it).
pub fn build(items: &[Item]) -> Option<(Object, Retained<Pick>)> {
    let made = Pick::alloc(MainThreadMarker::new()?).set_ivars(Cell::new(None));
    let pick: Retained<Pick> = unsafe { msg_send![super(made), init] };
    let menu = fill(items, &pick, &mut 0)?;
    unsafe {
        if let Some(dark) = dark() {
            let _: () = msg_send![&*menu, setAppearance: &*dark];
        }
    }
    Some((menu, pick))
}

fn fill(items: &[Item], pick: &Pick, n: &mut isize) -> Option<Object> {
    unsafe {
        let menu: Object = msg_send![class!(NSMenu), new];
        let _: () = msg_send![&*menu, setAutoenablesItems: false];
        for item in items {
            let made: Object = match item {
                Item::Separator => msg_send![class!(NSMenuItem), separatorItem],
                Item::Head(label) => head(label)?,
                Item::Off { label, more, .. } => {
                    let row = row(label, None)?;
                    dress(&row, more);
                    let _: () = msg_send![&*row, setEnabled: false];
                    row
                }
                Item::Under { label, items, .. } => {
                    let (row, list) = (row(label, None)?, fill(items, pick, n)?);
                    let _: () = msg_send![&*row, setSubmenu: &*list];
                    row
                }
                Item::Action { label, more, .. } | Item::Choice { label, more, .. } => {
                    let row = row(label, Some(sel!(pick:)))?;
                    let _: () = msg_send![&*row, setTarget: pick];
                    let _: () = msg_send![&*row, setTag: *n];
                    *n += 1;
                    dress(&row, more);
                    if let Item::Choice { detail, on, .. } = item {
                        let _: () = msg_send![&*row, setState: isize::from(*on)];
                        under(&row, detail);
                    }
                    row
                }
            };
            let _: () = msg_send![&*menu, addItem: &*made];
        }
        Some(menu)
    }
}

fn row(label: &str, action: Option<Sel>) -> Option<Object> {
    unsafe {
        let made: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
        msg_send![made, initWithTitle: &*string(label)?, action: action, keyEquivalent: &*string("")?]
    }
}

/// The list's title: macOS 14 has a look for it.
fn head(label: &str) -> Option<Object> {
    unsafe {
        let title = string(label)?;
        if msg_send![class!(NSMenuItem), respondsToSelector: sel!(sectionHeaderWithTitle:)] {
            return msg_send![class!(NSMenuItem), sectionHeaderWithTitle: &*title];
        }
        let row = row(label, None)?;
        let _: () = msg_send![&*row, setEnabled: false];
        Some(row)
    }
}

/// What there is to know of a choice, under its name (macOS 14.4) or in its tooltip.
fn under(row: &AnyObject, detail: &str) {
    let Some(text) = string(detail).filter(|_| !detail.is_empty()) else { return };
    unsafe {
        if msg_send![row, respondsToSelector: sel!(setSubtitle:)] {
            let _: () = msg_send![row, setSubtitle: &*text];
        } else {
            let _: () = msg_send![row, setToolTip: &*text];
        }
    }
}

fn dress(row: &AnyObject, more: &More) {
    unsafe {
        if let Some((key, mask)) = keys(&more.keys)
            && let Some(key) = string(&key)
        {
            let _: () = msg_send![row, setKeyEquivalent: &*key];
            let _: () = msg_send![row, setKeyEquivalentModifierMask: mask];
        }
        if !more.why.is_empty()
            && let Some(why) = string(&more.why)
        {
            let _: () = msg_send![row, setToolTip: &*why];
        }
        if let Some(image) = more.picture.as_ref().and_then(picture) {
            let _: () = msg_send![row, setImage: &*image];
        }
    }
}

/// "⇧⌘P" as AppKit takes it: the key by itself, and its modifiers.
fn keys(text: &str) -> Option<(String, usize)> {
    let mut mask = 0;
    let mut rest = text.chars().peekable();
    while let Some(flag) = rest.peek().and_then(|c| match c {
        '⇧' => Some(1usize << 17),
        '⌃' => Some(1 << 18),
        '⌥' => Some(1 << 19),
        '⌘' => Some(1 << 20),
        _ => None,
    }) {
        mask |= flag;
        rest.next();
    }
    let key: String = rest.collect();
    (key.chars().count() == 1).then(|| (key.to_lowercase(), mask))
}

fn picture(of: &Picture) -> Option<Object> {
    match of {
        Picture::Symbol(name) => unsafe { msg_send![class!(NSImage), imageWithSystemSymbolName: &*string(name)?, accessibilityDescription: Option::<&AnyObject>::None] },
        Picture::Disc { initial, color } => disc(initial, *color),
    }
}

/// An account's letter on its colour, 16 pt.
fn disc(initial: &str, (r, g, b): (u8, u8, u8)) -> Option<Object> {
    let letter = string(initial)?;
    let paint = move |all: Rect| -> Bool {
        unsafe {
            let side = |n: u8| f64::from(n) / 255.0;
            let fill: Object = msg_send![class!(NSColor), colorWithCalibratedRed: side(r), green: side(g), blue: side(b), alpha: 1.0f64];
            let _: () = msg_send![&*fill, setFill];
            let inside = Rect(Spot(all.0.0 + 0.5, all.0.1 + 0.5), Size(all.1.0 - 1.0, all.1.1 - 1.0));
            let round: Object = msg_send![class!(NSBezierPath), bezierPathWithOvalInRect: inside];
            let _: () = msg_send![&*round, fill];
            // NSFontWeightHeavy.
            let font: Object = msg_send![class!(NSFont), systemFontOfSize: 9.5f64, weight: 0.56f64];
            let ink: Object = msg_send![class!(NSColor), colorWithCalibratedRed: 0.1f64, green: 0.05f64, blue: 0.0f64, alpha: 1.0f64];
            let look: Object = msg_send![class!(NSMutableDictionary), new];
            for (name, value) in [("NSFont", &font), ("NSColor", &ink)] {
                let Some(name) = string(name) else { return Bool::NO };
                let _: () = msg_send![&*look, setObject: &**value, forKey: &*name];
            }
            let size: Size = msg_send![&*letter, sizeWithAttributes: &*look];
            let at = Spot((all.1.0 - size.0) / 2.0, (all.1.1 - size.1) / 2.0);
            let _: () = msg_send![&*letter, drawAtPoint: at, withAttributes: &*look];
        }
        Bool::YES
    };
    let paint = RcBlock::new(paint);
    unsafe { msg_send![class!(NSImage), imageWithSize: Size(16.0, 16.0), flipped: false, drawingHandler: &*paint] }
}
