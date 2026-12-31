//! The edge of a window of terminals (ChatWindow.swift, NeonBorderView): a ring whose colours go round it, and a thin line in it whose
//! light comes and goes. It is in layers of the system's over the picture, which moves them by itself: drawn with the window it would
//! have the whole of it drawn anew for every step.

use super::crt::{CGColor, colour, layers, list};
use super::{Pair, Rect, Size, ns_string, ns_window, rust_string};
use crate::native::Edge;
use gpui::Window;
use objc2::encode::{Encoding, RefEncode};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

/// The name of its layers.
const OURS: &str = "orbiterm-edge";
/// Under the flash of the TV effect, over all the rest.
const HEIGHT: f64 = 900.0;
/// Only strips along the edges are drawn anew as it turns: the ring's 2.5 points, the 14 its light reaches inward and the corners fit
/// in them.
const STRIP: f64 = 28.0;
const CORNER: f64 = 12.0;

#[repr(C)]
struct CGPath([u8; 0]);
// SAFETY: only ever pointed to, by the name the Mac gives it.
unsafe impl RefEncode for CGPath {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGPath", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPathCreateWithRoundedRect(rect: Rect, corner_w: f64, corner_h: f64, transform: *const std::ffi::c_void) -> *mut CGPath;
    fn CGPathCreateCopyByStrokingPath(path: *const CGPath, transform: *const std::ffi::c_void, width: f64, cap: i32, join: i32, miter: f64) -> *mut CGPath;
    fn CGPathRelease(path: *mut CGPath);
}
#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    fn CACurrentMediaTime() -> f64;
}

/// What one strip is made of; the layers are kept by the window's own.
struct Strip {
    clip: *mut AnyObject,
    ring: *mut AnyObject,
    turning: *mut AnyObject,
    mask: *mut AnyObject,
    line: *mut AnyObject,
}

pub fn edge(window: &Window, edge: &Edge, anew: bool) -> bool {
    // SAFETY: the main thread's, on layers of a window that lives; what is made here is kept by what it is added to.
    unsafe {
        let Some(w) = ns_window(window) else { return false };
        let Some((content, picture, _)) = layers(w) else { return false };
        let _: () = msg_send![class!(CATransaction), begin];
        let _: () = msg_send![class!(CATransaction), setDisableActions: true];
        let mut strips = found(picture);
        let first = strips.is_empty();
        let corner = if edge.plain { 0.0 } else { CORNER };
        if anew || first {
            let _: () = msg_send![picture, setCornerRadius: corner];
        }
        if first {
            let _: () = msg_send![picture, setMasksToBounds: true];
            strips = (0..4).map(|_| made(picture)).collect();
        }
        let area: Rect = msg_send![content, bounds];
        place(&strips, area.1, corner);
        if anew || first {
            paint(&strips, edge);
        }
        let _: () = msg_send![class!(CATransaction), commit];
        let _: () = msg_send![w, invalidateShadow];
    }
    true
}

unsafe fn below(layer: *mut AnyObject) -> Vec<*mut AnyObject> {
    unsafe {
        let all: *mut AnyObject = msg_send![layer, sublayers];
        let count: usize = if all.is_null() { 0 } else { msg_send![all, count] };
        (0..count).map(|i| msg_send![all, objectAtIndex: i]).collect()
    }
}

/// The strips that are there, as `made` put them together.
unsafe fn found(picture: *mut AnyObject) -> Vec<Strip> {
    unsafe {
        let clips = below(picture).into_iter().filter(|l| rust_string(msg_send![*l, name]) == OURS);
        let strip = |clip: *mut AnyObject| {
            let [line, ring] = below(clip)[..] else { return None };
            Some(Strip { clip, line, ring, turning: *below(ring).first()?, mask: msg_send![ring, mask] })
        };
        clips.filter_map(strip).collect()
    }
}

unsafe fn made(picture: *mut AnyObject) -> Strip {
    unsafe {
        let clip: *mut AnyObject = msg_send![class!(CALayer), layer];
        let ring: *mut AnyObject = msg_send![class!(CALayer), layer];
        let turning: *mut AnyObject = msg_send![class!(CAGradientLayer), layer];
        let mask: *mut AnyObject = msg_send![class!(CAShapeLayer), layer];
        let line: *mut AnyObject = msg_send![class!(CAShapeLayer), layer];
        let none: *mut CGColor = std::ptr::null_mut();
        let _: () = msg_send![clip, setName: ns_string(OURS)];
        let _: () = msg_send![clip, setZPosition: HEIGHT];
        let _: () = msg_send![clip, setMasksToBounds: true];
        let _: () = msg_send![turning, setType: ns_string("conic")];
        let _: () = msg_send![turning, setStartPoint: Pair(0.5, 0.5)];
        let _: () = msg_send![turning, setEndPoint: Pair(0.5, 0.0)];
        let _: () = msg_send![mask, setFillColor: none];
        let _: () = msg_send![mask, setStrokeColor: colour([0.0; 3], 1.0)];
        let _: () = msg_send![mask, setLineWidth: 2.5f64];
        let _: () = msg_send![line, setFillColor: none];
        let _: () = msg_send![line, setLineWidth: 1.0f64];
        let _: () = msg_send![line, setShadowOffset: Size(0.0, 0.0)];
        let _: () = msg_send![line, setShadowRadius: 9.0f64];
        let _: () = msg_send![line, setShadowOpacity: 0.8f32];
        let _: () = msg_send![ring, setMask: mask];
        let _: () = msg_send![ring, addSublayer: turning];
        let _: () = msg_send![clip, addSublayer: line];
        let _: () = msg_send![clip, addSublayer: ring];
        let _: () = msg_send![picture, addSublayer: clip];
        Strip { clip, ring, turning, mask, line }
    }
}

/// Each strip shows its part of a ring round the whole window.
unsafe fn place(strips: &[Strip], Size(w, h): Size, corner: f64) {
    let (high, wide) = (STRIP.min(h / 2.0), STRIP.min(w / 2.0));
    let between = (h - 2.0 * high).max(0.0);
    // The upper and the lower one take the full width, so that nothing is drawn twice.
    let parts = [(0.0, h - high, w, high), (0.0, 0.0, w, high), (0.0, high, wide, between), (w - wide, high, wide, between)];
    let across = w.hypot(h) * 1.05;
    let whole = Size(w, h);
    unsafe {
        let path = CGPathCreateWithRoundedRect(Rect(Pair(1.25, 1.25), Size((w - 2.5).max(2.0 * CORNER), (h - 2.5).max(2.0 * CORNER))), corner, corner, std::ptr::null());
        let lit = CGPathCreateCopyByStrokingPath(path, std::ptr::null(), 2.0, 1, 1, 1.0);
        for (s, (x, y, pw, ph)) in strips.iter().zip(parts) {
            let seen = Rect(Pair(-x, -y), whole);
            let _: () = msg_send![s.clip, setFrame: Rect(Pair(x, y), Size(pw, ph))];
            let _: () = msg_send![s.ring, setFrame: seen];
            let _: () = msg_send![s.line, setFrame: seen];
            let _: () = msg_send![s.mask, setFrame: Rect(Pair(0.0, 0.0), whole)];
            let _: () = msg_send![s.turning, setBounds: Rect(Pair(0.0, 0.0), Size(across, across))];
            let _: () = msg_send![s.turning, setPosition: Pair(w / 2.0, h / 2.0)];
            let _: () = msg_send![s.mask, setPath: path];
            let _: () = msg_send![s.line, setPath: path];
            let _: () = msg_send![s.line, setShadowPath: lit];
        }
        CGPathRelease(lit);
        CGPathRelease(path);
    }
}

/// All strips begin at one moment, so that no seam shows between them.
unsafe fn paint(strips: &[Strip], edge: &Edge) {
    unsafe {
        let start = CACurrentMediaTime();
        for s in strips {
            let _: () = msg_send![s.turning, setColors: list(edge.ring.iter().map(|c| colour(*c, 1.0).cast()))];
            let _: () = msg_send![s.turning, removeAnimationForKey: ns_string(OURS)];
            if edge.turn > 0.0 {
                move_on(s.turning, "transform.rotation.z", (0.0, -std::f64::consts::TAU), edge.turn, false, start);
            }
            let _: () = msg_send![s.line, setHidden: edge.plain];
            let _: () = msg_send![s.ring, setOpacity: if edge.plain { 0.75f32 } else { 1.0 }];
            let _: () = msg_send![s.mask, setLineWidth: if edge.plain { 1.5f64 } else { 2.5 }];
            let _: () = msg_send![s.line, setStrokeColor: colour(edge.light, 0.5)];
            let _: () = msg_send![s.line, setShadowColor: colour(edge.light, 1.0)];
            let _: () = msg_send![s.line, removeAnimationForKey: ns_string(OURS)];
            move_on(s.line, "shadowOpacity", (0.2, 0.95), 1.6, true, start);
        }
    }
}

/// From one value to another in so many seconds, for ever.
unsafe fn move_on(layer: *mut AnyObject, path: &str, (from, to): (f64, f64), seconds: f64, back: bool, start: f64) {
    unsafe {
        let a: *mut AnyObject = msg_send![class!(CABasicAnimation), animationWithKeyPath: ns_string(path)];
        let number = |v: f64| -> *mut AnyObject { msg_send![class!(NSNumber), numberWithDouble: v] };
        let _: () = msg_send![a, setFromValue: number(from)];
        let _: () = msg_send![a, setToValue: number(to)];
        let _: () = msg_send![a, setDuration: seconds];
        let _: () = msg_send![a, setAutoreverses: back];
        let _: () = msg_send![a, setRepeatCount: f32::INFINITY];
        let none: *mut AnyObject = std::ptr::null_mut();
        let begin: f64 = msg_send![layer, convertTime: start, fromLayer: none];
        let _: () = msg_send![a, setBeginTime: begin];
        let _: () = msg_send![layer, addAnimation: a, forKey: ns_string(OURS)];
    }
}
