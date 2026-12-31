//! The Mac's pasteboard.

use super::{ns_string, rust_string};
use crate::native::clipboard::Found;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

const TEXT: &str = "public.utf8-plain-text";

type Object = Retained<AnyObject>;
/// Each item's types and their data. Not NSPasteboardItems: one of those can be written only once.
pub type Items = Vec<Vec<(Object, Object)>>;

fn board() -> Option<Object> {
    // SAFETY: AppKit's own method, which takes nothing.
    unsafe { msg_send![class!(NSPasteboard), generalPasteboard] }
}

pub fn changes() -> isize {
    // SAFETY: as above.
    board().map_or(0, |board| unsafe { msg_send![&*board, changeCount] })
}

/// The objects of an NSArray.
fn all(array: Option<Object>) -> Vec<Object> {
    let Some(array) = array else { return Vec::new() };
    // SAFETY: an NSArray, asked within its length.
    unsafe {
        let n: usize = msg_send![&*array, count];
        (0..n).filter_map(|i| msg_send![&*array, objectAtIndex: i]).collect()
    }
}

fn is(kind: &AnyObject, name: &str) -> bool {
    // SAFETY: two strings.
    unsafe { msg_send![kind, isEqualToString: ns_string(name)] }
}

/// One look at it, and its change. Items that give no data away (another program only promised it) are left out.
pub fn take(only_text: bool) -> (isize, Found) {
    let before = changes();
    // SAFETY: AppKit's own methods, on the items of this one look.
    let found = unsafe {
        let items: Option<Object> = board().and_then(|board| msg_send![&*board, pasteboardItems]);
        let Some(items) = items else { return (before, Found::Busy) };
        let items: Vec<(Object, Vec<Object>)> = all(Some(items)).into_iter().map(|item| (item.clone(), all(msg_send![&*item, types]))).collect();
        if items.iter().flat_map(|i| &i.1).any(|kind| is(kind, "org.nspasteboard.ConcealedType")) {
            return (before, Found::Secret);
        }
        let there = !items.is_empty();
        let data = |(item, kinds): (Object, Vec<Object>)| -> Vec<(Object, Object)> {
            let kinds = kinds.into_iter().filter(|kind| !only_text || is(kind, TEXT));
            kinds.filter_map(|kind| Some((kind.clone(), msg_send![&*item, dataForType: &*kind]))).filter_map(|(kind, data): (Object, Option<Object>)| Some((kind, data?))).collect()
        };
        let items: Items = items.into_iter().map(data).filter(|i| !i.is_empty()).collect();
        if there && items.is_empty() && !only_text { Found::Busy } else { Found::Items(items) }
    };
    // Changed while it was read: what was read may be of two copies.
    (before, if changes() == before { found } else { Found::Busy })
}

pub fn text(items: &Items) -> Option<String> {
    let (_, data) = items.iter().flatten().find(|(kind, _)| is(kind, TEXT))?;
    // SAFETY: a new string of the data's bytes, given back at the end of this.
    let text = unsafe {
        const UTF8: usize = 4;
        let new: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSString), alloc];
        let string: Option<Object> = msg_send![new, initWithData: &**data, encoding: UTF8];
        rust_string(Retained::as_ptr(&string?).cast_mut())
    };
    (!text.is_empty()).then_some(text)
}

/// False: it isn't all there.
pub fn put(items: &Items) -> bool {
    let Some(board) = board() else { return false };
    // SAFETY: AppKit's own methods, with items made for this one time.
    unsafe {
        let list: Option<Object> = msg_send![class!(NSMutableArray), array];
        let Some(list) = list else { return false };
        for kinds in items {
            let item: Option<Object> = msg_send![class!(NSPasteboardItem), new];
            let Some(item) = item else { return false };
            for (kind, data) in kinds {
                let _: bool = msg_send![&*item, setData: &**data, forType: &**kind];
            }
            let _: () = msg_send![&*list, addObject: &*item];
        }
        let _: isize = msg_send![&*board, clearContents];
        items.is_empty() || msg_send![&*board, writeObjects: &*list]
    }
}
