//! ORBITERM: variable fonts at any weight. The system's font has faces at 400, 510, 590, 700, 860 … on css's scale; WebKit draws it at
//! exactly the weight a page asks for.

use core_foundation::{
    base::{CFType, TCFType},
    dictionary::{CFDictionary, CFDictionaryRef},
    number::CFNumber,
    string::{CFString, CFStringRef},
};
use core_text::font::CTFont;
use font_kit::font::Font as FontKitFont;
use objc2_core_text::{
    kCTFontVariationAttribute, kCTFontVariationAxisDefaultValueKey,
    kCTFontVariationAxisIdentifierKey, kCTFontVariationAxisMaximumValueKey,
};

/// The axis 'wght'.
const WEIGHT: i32 = 0x7767_6874;

/// The font's weight on css's scale, if it can be drawn at any other.
pub fn weight(font: &FontKitFont) -> Option<f32> {
    let native = font.native_font();
    let of = |axis: &CFDictionary<CFString, CFType>, name: &objc2_core_foundation::CFString| {
        let number = axis.find(key(name))?.downcast::<CFNumber>()?;
        number.to_f64()
    };
    let axes = native.get_variation_axes()?;
    let axis = axes.iter().find(|axis| {
        of(axis, unsafe { kCTFontVariationAxisIdentifierKey }) == Some(f64::from(WEIGHT))
    })?;
    // Fonts older than css's scale count from 0.5 to 3.
    if of(&axis, unsafe { kCTFontVariationAxisMaximumValueKey })? <= 100. {
        return None;
    }
    let own = unsafe { generated(&native).variation() }.and_then(|set| {
        let set: CFDictionary<CFNumber, CFNumber> = unsafe {
            CFDictionary::wrap_under_get_rule((&raw const *set).cast::<()>() as CFDictionaryRef)
        };
        set.find(CFNumber::from(WEIGHT))?.to_f64()
    });
    own.or_else(|| of(&axis, unsafe { kCTFontVariationAxisDefaultValueKey }))
        .map(|weight| weight as f32)
}

/// The font at another weight; at any size it keeps the shapes the system gives that size.
pub fn at_weight(font: &FontKitFont, weight: f32) -> FontKitFont {
    let axes = CFDictionary::from_CFType_pairs(&[(
        CFNumber::from(WEIGHT),
        CFNumber::from(f64::from(weight)),
    )]);
    let attributes =
        CFDictionary::from_CFType_pairs(&[(key(unsafe { kCTFontVariationAttribute }), axes.as_CFType())]);
    let native = font.native_font();
    unsafe {
        let descriptor = core_text::font_descriptor::new_from_attributes(&attributes);
        let descriptor = &*descriptor
            .as_concrete_TypeRef()
            .cast::<objc2_core_text::CTFontDescriptor>();
        let copy = generated(&native).copy_with_attributes(0.0, std::ptr::null(), Some(descriptor));
        FontKitFont::from_native_font(&CTFont::wrap_under_create_rule(
            objc2_core_foundation::CFRetained::into_raw(copy)
                .as_ptr()
                .cast(),
        ))
    }
}

/// The same font for the generated bindings, as `open_type` does it.
unsafe fn generated(font: &CTFont) -> &objc2_core_text::CTFont {
    unsafe {
        &*font
            .as_concrete_TypeRef()
            .cast::<objc2_core_text::CTFont>()
    }
}

fn key(name: &objc2_core_foundation::CFString) -> CFString {
    unsafe { CFString::wrap_under_get_rule((&raw const *name) as CFStringRef) }
}
