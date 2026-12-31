//! The icons of Settings that the kit has not: the page's own drawings, in black, since the element gives the colour.

macro_rules! ic {
    ($name:ident, $view:literal, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"", $view,
            "\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
        );
    };
}

// The categories, as the page draws them.
ic!(APPEARANCE, "0 0 16 16", "1.4", r#"<path d="M8 1.8a6.2 6.2 0 1 0 0 12.4c.9 0 1.3-.6 1.3-1.2 0-.9-.8-1.2-.8-2 0-.7.6-1.2 1.3-1.2h1.600c1.700 0 2.800-1.100 2.800-2.700C14.200 4.100 11.400 1.800 8 1.800z"/><circle cx="4.900" cy="7.400" r=".9"/><circle cx="6.900" cy="4.600" r=".9"/><circle cx="10.200" cy="4.800" r=".9"/>"#);
ic!(CHATS, "0 0 16 16", "1.4", r#"<path d="M3 3h10a1.500 1.500 0 0 1 1.500 1.500v5.500A1.500 1.500 0 0 1 13 11.500H8.200L5 14v-2.500H3A1.500 1.500 0 0 1 1.500 10V4.500A1.500 1.500 0 0 1 3 3z"/><path d="M4.600 6.200 6.200 7.400 4.600 8.600M7.600 8.600h3"/>"#);
ic!(CLAUDE, "0 0 16 16", "1.4", r#"<circle cx="4.200" cy="8" r="2.100"/><circle cx="11.800" cy="8" r="2.100"/><path d="M6.300 8h3.400"/>"#);
ic!(KEYBOARD, "0 0 16 16", "1.4", r#"<rect x="1.500" y="4" width="13" height="8.500" rx="1.500"/><path d="M4.200 6.700h.01M6.400 6.700h.01M8.600 6.700h.01M10.800 6.700h.01M4.800 9.800h6.400"/>"#);
ic!(PRIVACY, "0 0 16 16", "1.4", r#"<rect x="3" y="7" width="10" height="7.200" rx="1.400"/><path d="M5.200 7V5a2.800 2.800 0 0 1 5.600 0v2"/><path d="M8 10v1.600"/>"#);
ic!(GENERAL, "0 0 16 16", "1.4", r#"<circle cx="8" cy="8" r="2.200"/><circle cx="8" cy="8" r="4.600"/><path d="M8 1.400v2M8 12.600v2M1.400 8h2M12.600 8h2M3.300 3.300l1.400 1.400M11.300 11.300l1.400 1.400M3.300 12.700l1.400-1.400M11.300 4.700l1.400-1.400"/>"#);
ic!(SEARCH, "0 0 16 16", "1.4", r#"<circle cx="7" cy="7" r="4.500"/><path d="m10.300 10.300 3.600 3.600"/>"#);
ic!(DIAL, "0 0 16 16", "1.4", r#"<circle cx="8" cy="8" r="2.200"/><circle cx="8" cy="8" r="4.800"/>"#);
ic!(RING, "0 0 16 16", "2.4", r#"<circle cx="8" cy="8" r="6.8"/>"#);
ic!(QUARTER, "0 0 16 16", "2.4", r#"<path d="M8 1.2a6.8 6.8 0 0 1 6.8 6.8"/>"#);
ic!(PLUS, "0 0 16 16", "1.4", r#"<path d="M8 3v10M3 8h10"/>"#);
// The Ring as the shortcuts' card draws it, in two layers: the ground of its slices, and its lines with the first slice lit.
ic!(WHEEL_GROUND, "0 0 64 64", "0", r##"<path fill="#000" d="M38.36 24.28L49.81 10.39A28 28 0 0 1 59.11 39.01L41.68 34.50A10 10 0 0 0 38.36 24.28zM41.30 35.67L58.05 42.26A28 28 0 0 1 33.71 59.95L32.61 41.98A10 10 0 0 0 41.30 35.67zM31.39 41.98L30.29 59.95A28 28 0 0 1 5.95 42.26L22.70 35.67A10 10 0 0 0 31.39 41.98zM22.32 34.50L4.89 39.01A28 28 0 0 1 14.19 10.39L25.64 24.28A10 10 0 0 0 22.32 34.50z"/>"##);
ic!(WHEEL, "0 0 64 64", "1.2", r##"<path stroke-opacity=".7" d="M38.36 24.28L49.81 10.39A28 28 0 0 1 59.11 39.01L41.68 34.50A10 10 0 0 0 38.36 24.28zM41.30 35.67L58.05 42.26A28 28 0 0 1 33.71 59.95L32.61 41.98A10 10 0 0 0 41.30 35.67zM31.39 41.98L30.29 59.95A28 28 0 0 1 5.95 42.26L22.70 35.67A10 10 0 0 0 31.39 41.98zM22.32 34.50L4.89 39.01A28 28 0 0 1 14.19 10.39L25.64 24.28A10 10 0 0 0 22.32 34.50z"/><path fill="#000" fill-opacity=".32" d="M26.63 23.57L16.96 8.39A28 28 0 0 1 47.04 8.39L37.37 23.57A10 10 0 0 0 26.63 23.57z"/><circle cx="32" cy="32" r="31" stroke-width="1" stroke-opacity=".3" stroke-dasharray="2 4" stroke-linecap="butt"/><circle cx="32" cy="32" r="3" fill="#000" stroke="none"/>"##);
