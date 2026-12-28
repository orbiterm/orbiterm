//! The icons of Settings' list that the kit has not: the same 16 by 16 drawings as the page's, black strokes.

macro_rules! ic {
    ($name:ident, $view:literal, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"", $view,
            "\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
        );
    };
}

ic!(KEYBOARD, "0 0 16 16", "1.2", r#"<rect x="1.4" y="3.4" width="13.2" height="9.2" rx="1.4"/><path d="M4 6.2h.1M6.4 6.2h.1M8.8 6.2h.1M11.2 6.2h.1M4 9.8h8"/>"#);
ic!(SHIELD, "0 0 16 16", "1.2", r#"<path d="M8 1.6 13.4 3.6v4.2c0 3-2.3 5.2-5.4 6.6C4.900 13 2.600 10.800 2.600 7.800V3.600z"/><path d="m5.800 8 1.500 1.500 3-3.200"/>"#);
ic!(CHAT, "0 0 16 16", "1.2", r#"<path d="M2.200 2.800h11.600v7.600H7.400L4.200 13.400v-3H2.200z"/>"#);
ic!(SPARK, "0 0 16 16", "1.2", r#"<path d="M8 1.600v3.200M8 11.200v3.200M1.600 8h3.200M11.200 8h3.200M3.500 3.500l2.200 2.200M10.300 10.300l2.200 2.200M12.500 3.500l-2.200 2.200M5.700 10.300l-2.200 2.200"/>"#);
ic!(USER, "0 0 16 16", "1.2", r#"<circle cx="8" cy="5.400" r="2.800"/><path d="M2.600 14c0-3 2.400-4.800 5.400-4.800s5.400 1.800 5.400 4.800"/>"#);
ic!(UNDO, "0 0 16 16", "1.4", r#"<path d="M3.200 6.200h6.200a3.400 3.400 0 0 1 0 6.800H5.600M5.800 3.600 3.200 6.200l2.600 2.600"/>"#);
ic!(DOTS, "0 0 16 16", "1.8", r#"<path d="M3.500 8h.1M8 8h.1M12.500 8h.1"/>"#);
ic!(DOWNLOAD, "0 0 16 16", "1.3", r#"<path d="M8 2v8.200M4.800 7.200 8 10.400l3.200-3.200M2.600 13.600h10.800"/>"#);
ic!(CHECK, "0 0 16 16", "1.6", r#"<path d="m3.200 8.400 3 3L12.800 4.800"/>"#);
