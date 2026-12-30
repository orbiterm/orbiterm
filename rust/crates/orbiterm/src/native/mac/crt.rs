//! The old TV's power switch (ChatWindow.swift, runPowerOn and runPowerOff): a terminal window's picture opens from a point to a line
//! to the full window as it shows, and goes back to a dot as it goes, with a flash over it and a glowing line across it.

use super::{Pair, Rect, Size, ns_string, ns_window, rust_string};
use gpui::Window;
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

/// The name of the layers that are only there for the effect.
const OURS: &str = "orbiterm-crt";

#[repr(C)]
pub(super) struct CGColor([u8; 0]);
// SAFETY: only ever pointed to, by the name the Mac gives it.
unsafe impl RefEncode for CGColor {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGColor", &[]));
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Transform([[f64; 4]; 4]);
// SAFETY: laid out as CATransform3D, sixteen numbers.
unsafe impl Encode for Transform {
    const ENCODING: Encoding = Encoding::Struct("CATransform3D", &[f64::ENCODING; 16]);
}

/// The colours the light has: the theme's accent, its pale and its soft one.
type Glow = [[f64; 3]; 3];

pub(super) unsafe fn colour(c: [f64; 3], alpha: f64) -> *mut CGColor {
    unsafe {
        let ns: *mut AnyObject = msg_send![class!(NSColor), colorWithSRGBRed: c[0], green: c[1], blue: c[2], alpha: alpha];
        msg_send![ns, CGColor]
    }
}

pub(super) unsafe fn list(things: impl Iterator<Item = *mut AnyObject>) -> *mut AnyObject {
    unsafe {
        let list: *mut AnyObject = msg_send![class!(NSMutableArray), array];
        for t in things {
            let _: () = msg_send![list, addObject: t];
        }
        list
    }
}

unsafe fn numbers(values: &[f64]) -> *mut AnyObject {
    unsafe { list(values.iter().map(|v| msg_send![class!(NSNumber), numberWithDouble: *v])) }
}

unsafe fn keyframes(layer: *mut AnyObject, path: &str, values: *mut AnyObject, times: &[f64], seconds: f64, ease: &str, key: &str) {
    unsafe {
        let a: *mut AnyObject = msg_send![class!(CAKeyframeAnimation), animationWithKeyPath: ns_string(path)];
        let timing: *mut AnyObject = msg_send![class!(CAMediaTimingFunction), functionWithName: ns_string(ease)];
        let _: () = msg_send![a, setValues: values];
        let _: () = msg_send![a, setKeyTimes: numbers(times)];
        let _: () = msg_send![a, setDuration: seconds];
        let _: () = msg_send![a, setTimingFunction: timing];
        let _: () = msg_send![a, setFillMode: ns_string("forwards")];
        let _: () = msg_send![a, setRemovedOnCompletion: false];
        let _: () = msg_send![layer, addAnimation: a, forKey: ns_string(key)];
    }
}

/// A layer of the effect, unseen until it is animated, above what is in `on`.
unsafe fn sheet(kind: &objc2::runtime::AnyClass, frame: Rect, on: *mut AnyObject) -> *mut AnyObject {
    unsafe {
        let layer: *mut AnyObject = msg_send![kind, layer];
        let _: () = msg_send![layer, setFrame: frame];
        let _: () = msg_send![layer, setOpacity: 0.0f32];
        let _: () = msg_send![layer, setName: ns_string(OURS)];
        let _: () = msg_send![on, addSublayer: layer];
        layer
    }
}

unsafe fn shine(layer: *mut AnyObject, c: [f64; 3], radius: f64) {
    unsafe {
        let _: () = msg_send![layer, setShadowColor: colour(c, 1.0)];
        let _: () = msg_send![layer, setShadowRadius: radius];
        let _: () = msg_send![layer, setShadowOpacity: 1.0f32];
        let _: () = msg_send![layer, setShadowOffset: Size(0.0, 0.0)];
    }
}

/// The layer of the window's content and the one around it, which the effect doesn't squeeze.
pub(super) unsafe fn layers(window: *mut AnyObject) -> Option<(*mut AnyObject, *mut AnyObject, *mut AnyObject)> {
    unsafe {
        let content: *mut AnyObject = msg_send![window, contentView];
        if content.is_null() {
            return None;
        }
        let frame: *mut AnyObject = msg_send![content, superview];
        if frame.is_null() {
            return None;
        }
        let (picture, around): (*mut AnyObject, *mut AnyObject) = (msg_send![content, layer], msg_send![frame, layer]);
        (!picture.is_null() && !around.is_null()).then_some((content, picture, around))
    }
}

/// The red, yellow and green button.
unsafe fn lights(window: *mut AnyObject, hidden: bool) {
    for kind in 0usize..3 {
        unsafe {
            let button: *mut AnyObject = msg_send![window, standardWindowButton: kind];
            if !button.is_null() {
                let _: () = msg_send![button, setHidden: hidden];
            }
        }
    }
}

/// Starts it; `crt_over` ends it.
pub fn crt(window: &Window, on: bool, [accent, pale, soft]: Glow) {
    crt_over(window);
    // SAFETY: the main thread's, on views and layers of a window that lives; what is made here is kept by what it is added to.
    unsafe {
        let Some(w) = ns_window(window) else { return };
        let Some((content, picture, around)) = layers(w) else { return };
        let area: Rect = msg_send![content, frame];
        let (width, height) = ((area.1).0, (area.1).1);
        let (x, middle) = ((area.0).0, (area.0).1 + height / 2.0);
        lights(w, true);
        // The flash is squeezed with the picture, the line and the dot are not.
        let flash = sheet(class!(CALayer), Rect(Pair(0.0, 0.0), area.1), picture);
        let _: () = msg_send![flash, setBackgroundColor: colour([1.0, 0.953, 0.878], 1.0)];
        let _: () = msg_send![flash, setZPosition: 1000.0f64];
        let line = sheet(class!(CAGradientLayer), Rect(Pair(x, middle - 1.5), Size(width, 3.0)), around);
        let _: () = msg_send![line, setStartPoint: Pair(0.0, 0.5)];
        let _: () = msg_send![line, setEndPoint: Pair(1.0, 0.5)];
        let blend = [(accent, 0.0), (pale, 1.0), ([1.0; 3], 1.0), (pale, 1.0), (accent, 0.0)];
        let _: () = msg_send![line, setColors: list(blend.into_iter().map(|(c, a)| colour(c, a).cast()))];
        shine(line, accent, 10.0);
        // About the middle: a view's layer turns and scales about its corner.
        let anchor: Pair = msg_send![picture, anchorPoint];
        let (mx, my) = (width * (0.5 - anchor.0), height * (0.5 - anchor.1));
        let squeeze = |(sx, sy): (f64, f64)| -> *mut AnyObject {
            let t = Transform([[sx, 0.0, 0.0, 0.0], [0.0, sy, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [mx * (1.0 - sx), my * (1.0 - sy), 0.0, 1.0]]);
            msg_send![class!(NSValue), valueWithCATransform3D: t]
        };
        if on {
            let steps = [(0.003, 0.003), (0.03, 0.003), (1.0, 0.006), (1.0, 1.035), (1.0, 0.988), (1.0, 1.0)];
            let times = [0.0, 0.1, 0.36, 0.62, 0.78, 1.0];
            keyframes(picture, "sublayerTransform", list(steps.into_iter().map(squeeze)), &times, 0.7, "easeOut", OURS);
            keyframes(flash, "opacity", numbers(&[0.95, 0.95, 0.85, 0.35, 0.1, 0.0]), &times, 0.7, "easeOut", OURS);
            keyframes(line, "transform.scale.x", numbers(&[0.003, 0.03, 1.0, 1.0]), &[0.0, 0.1, 0.36, 1.0], 0.7, "easeOut", OURS);
            keyframes(line, "opacity", numbers(&[1.0, 1.0, 1.0, 0.0, 0.0]), &[0.0, 0.1, 0.36, 0.55, 1.0], 0.7, "easeOut", "crt-o");
        } else {
            let steps = [(1.0, 1.0), (1.0, 0.006), (0.004, 0.004), (0.0001, 0.002)];
            let times = [0.0, 0.38, 0.7, 1.0];
            keyframes(picture, "sublayerTransform", list(steps.into_iter().map(squeeze)), &times, 0.55, "easeIn", OURS);
            keyframes(flash, "opacity", numbers(&[0.0, 0.9, 1.0, 1.0]), &times, 0.55, "easeIn", OURS);
            keyframes(line, "transform.scale.x", numbers(&[1.0, 1.0, 0.004, 0.0001]), &times, 0.55, "easeIn", OURS);
            keyframes(line, "opacity", numbers(&[0.0, 0.9, 1.0, 0.0]), &times, 0.55, "easeIn", "crt-o");
            let dot = sheet(class!(CALayer), Rect(Pair(x + width / 2.0 - 4.0, middle - 4.0), Size(8.0, 8.0)), around);
            let _: () = msg_send![dot, setBackgroundColor: colour([1.0; 3], 1.0)];
            let _: () = msg_send![dot, setCornerRadius: 4.0f64];
            shine(dot, soft, 14.0);
            keyframes(dot, "opacity", numbers(&[0.0, 0.0, 1.0, 0.6]), &[0.0, 0.6, 0.75, 1.0], 0.55, "easeOut", OURS);
        }
    }
}

/// The picture is whole again, what lay over it is gone and the window's buttons are back.
pub fn crt_over(window: &Window) {
    // SAFETY: as above; only layers of this file's are taken away.
    unsafe {
        let Some(w) = ns_window(window) else { return };
        let Some((_, picture, around)) = layers(w) else { return };
        let _: () = msg_send![picture, removeAnimationForKey: ns_string(OURS)];
        for on in [picture, around] {
            let all: *mut AnyObject = msg_send![on, sublayers];
            let count: usize = if all.is_null() { 0 } else { msg_send![all, count] };
            let all: Vec<*mut AnyObject> = (0..count).map(|i| msg_send![all, objectAtIndex: i]).collect();
            for l in all {
                if rust_string(msg_send![l, name]) == OURS {
                    let _: () = msg_send![l, removeFromSuperlayer];
                }
            }
        }
        lights(w, false);
        let _: () = msg_send![w, invalidateShadow];
    }
}
