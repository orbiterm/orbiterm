//! The colours of a selection: those the pages have, which leave it to WebKit on the Mac and to Chromium on Windows.
use gpui::*;

/// Behind the letters, and the letters' own if they change, in this window as it is now.
pub fn colors(window: &Window) -> (Hsla, Option<Hsla>) {
    let active = window.is_window_active();
    if active && crate::hand::own() {
        return (crate::hand::marked(white()), Some(white()));
    }
    #[cfg(target_os = "macos")]
    return (over_white(system(active).unwrap_or(if active { [179.0, 215.0, 255.0] } else { [220.0; 3] })), None);
    #[cfg(not(target_os = "macos"))]
    if active {
        (over_white([25.0, 103.0, 210.0]), Some(white()))
    } else {
        (over_white([200.0; 3]), Some(rgb(0x323232).into()))
    }
}

/// See-through as both engines make it: as little as it can be and still look like this colour on white.
fn over_white(color: [f32; 3]) -> Hsla {
    let at = |alpha: f32| color.map(|c| (c - (255.0 - alpha)) * 255.0 / alpha);
    let alpha = [153.0, 170.0, 187.0, 204.0].into_iter().find(|a| at(*a).iter().all(|c| *c >= 0.0)).unwrap_or(204.0);
    let [r, g, b] = at(alpha).map(|c| c.clamp(0.0, 255.0).trunc() / 255.0);
    Rgba { r, g, b, a: alpha / 255.0 }.into()
}

/// The system's colour of selected text, in a window that has the keys or not. In the light look, as the pages know no dark one.
#[cfg(target_os = "macos")]
fn system(active: bool) -> Option<[f32; 3]> {
    use crate::system::string;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // SAFETY: AppKit's own methods on the main thread; the look that is current stands again afterwards.
    unsafe {
        let before: Option<Retained<AnyObject>> = msg_send![class!(NSAppearance), currentAppearance];
        let light: Option<Retained<AnyObject>> = msg_send![class!(NSAppearance), appearanceNamed: &*string("NSAppearanceNameAqua")?];
        let _: () = msg_send![class!(NSAppearance), setCurrentAppearance: light.as_deref()];
        let named: Option<Retained<AnyObject>> = if active {
            msg_send![class!(NSColor), selectedTextBackgroundColor]
        } else {
            msg_send![class!(NSColor), unemphasizedSelectedTextBackgroundColor]
        };
        let srgb: Option<Retained<AnyObject>> = msg_send![class!(NSColorSpace), sRGBColorSpace];
        let color: Option<Retained<AnyObject>> = match (&named, &srgb) {
            (Some(named), Some(srgb)) => msg_send![&**named, colorUsingColorSpace: &**srgb],
            _ => None,
        };
        let _: () = msg_send![class!(NSAppearance), setCurrentAppearance: before.as_deref()];
        let color = color?;
        let (r, g, b): (f64, f64, f64) = (msg_send![&*color, redComponent], msg_send![&*color, greenComponent], msg_send![&*color, blueComponent]);
        Some([r, g, b].map(|c| (c * 255.0).round() as f32))
    }
}
