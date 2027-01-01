//! Apple's SF Symbols, as the Mac app's own controls have them: the system draws them, the window tints them as it does a text.

#[cfg(target_os = "macos")]
pub use mac::symbol;

/// Windows has none.
#[cfg(not(target_os = "macos"))]
pub fn symbol(_: &'static str, _: f32, _: gpui::FontWeight) -> Option<gpui::Svg> {
    None
}

#[cfg(target_os = "macos")]
mod mac {
    use crate::scope::zoom;
    use crate::system::{Rect, Size, Spot, string};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use gpui::{FontWeight, Styled, Svg, px, svg};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::cell::RefCell;
    use std::collections::HashMap;

    type Object = Retained<AnyObject>;

    /// How many pixels a point has in the drawing: GPUI draws a picture at twice the size a Retina screen shows it in.
    const FINE: f64 = 4.0;

    #[derive(Clone)]
    struct Drawing {
        svg: std::rc::Rc<str>,
        wide: f32,
        high: f32,
    }

    thread_local! {
        static DRAWN: RefCell<HashMap<(&'static str, u32, u32), Option<Drawing>>> = RefCell::default();
    }

    /// The symbol of this name for a text of `points` points, growing with the text size setting. None where the system has none.
    pub fn symbol(name: &'static str, points: f32, weight: FontWeight) -> Option<Svg> {
        let points = points * zoom();
        let key = (name, points.to_bits(), weight.0.to_bits());
        let of = DRAWN.with_borrow_mut(|all| all.entry(key).or_insert_with(|| draw(name, points.into(), weight)).clone())?;
        Some(svg().data(of.svg.as_bytes()).flex_none().w(px(of.wide)).h(px(of.high)))
    }

    /// AppKit's NSFontWeight of a css one.
    fn heavy(weight: FontWeight) -> f64 {
        match weight.0 {
            w if w < 450.0 => 0.0,
            w if w < 550.0 => 0.23,
            w if w < 650.0 => 0.3,
            w if w < 750.0 => 0.4,
            _ => 0.56,
        }
    }

    fn draw(name: &str, points: f64, weight: FontWeight) -> Option<Drawing> {
        const PNG: usize = 4;
        // SAFETY: AppKit's own methods with what they take, on the main thread, where GPUI builds its elements.
        unsafe {
            let plain: Option<Object> = msg_send![class!(NSImage), imageWithSystemSymbolName: &*string(name)?, accessibilityDescription: Option::<&AnyObject>::None];
            let look: Object = msg_send![class!(NSImageSymbolConfiguration), configurationWithPointSize: points, weight: heavy(weight)];
            let image: Option<Object> = msg_send![&*plain?, imageWithSymbolConfiguration: &*look];
            let image = image?;
            let Size(w, h): Size = msg_send![&*image, size];
            let (wide, high) = ((w * FINE).ceil(), (h * FINE).ceil());
            let rep: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
            let rep: Option<Object> = msg_send![rep, initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(), pixelsWide: wide as isize, pixelsHigh: high as isize, bitsPerSample: 8isize, samplesPerPixel: 4isize, hasAlpha: true, isPlanar: false, colorSpaceName: &*string("NSCalibratedRGBColorSpace")?, bytesPerRow: 0isize, bitsPerPixel: 0isize];
            let rep = rep?;
            let all = Size(wide / FINE, high / FINE);
            let _: () = msg_send![&*rep, setSize: all];
            let paper: Option<Object> = msg_send![class!(NSGraphicsContext), graphicsContextWithBitmapImageRep: &*rep];
            let _: () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
            let _: () = msg_send![class!(NSGraphicsContext), setCurrentContext: paper.as_deref()];
            let _: () = msg_send![&*image, drawInRect: Rect(Spot(0.0, 0.0), Size(w, h))];
            let _: () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
            let none: Object = msg_send![class!(NSDictionary), dictionary];
            let png: Option<Object> = msg_send![&*rep, representationUsingType: PNG, properties: &*none];
            let png = png?;
            let (start, len): (*const u8, usize) = (msg_send![&*png, bytes], msg_send![&*png, length]);
            if start.is_null() {
                return None;
            }
            let png = STANDARD.encode(std::slice::from_raw_parts(start, len));
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {wide} {high}"><image width="{wide}" height="{high}" href="data:image/png;base64,{png}"/></svg>"#);
            Some(Drawing { svg: svg.into(), wide: all.0 as f32, high: all.1 as f32 })
        }
    }
}
