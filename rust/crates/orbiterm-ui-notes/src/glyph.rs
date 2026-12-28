//! The notes' own icons, drawn as the kit's are: black strokes, the element colours them.

macro_rules! ic {
    ($name:ident, $view:literal, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"", $view,
            "\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
        );
    };
}

// The lock's card.
ic!(LOCK, "0 0 16 16", "1.2", r##"<path d="M5.3 7.1V5.25a2.7 2.7 0 0 1 5.4 0V7.1"/><rect x="3.1" y="7.1" width="9.8" height="7" rx="1.9"/><circle cx="8" cy="10" r="1.05" fill="#000" stroke="none"/><path d="M8 10.6v1.35"/>"##);
ic!(LOCK_SHARED, "0 0 19.5 16", "1.2", r##"<path d="M5.3 7.1V5.25a2.7 2.7 0 0 1 5.4 0V7.1"/><path d="M12.9 9.7V9a1.9 1.9 0 0 0-1.9-1.9H5A1.9 1.9 0 0 0 3.1 9v3.2A1.9 1.9 0 0 0 5 14.1h4.6"/><circle cx="8" cy="10" r="1.05" fill="#000" stroke="none"/><path d="M8 10.6v1.35"/><g fill="#000" stroke="none"><circle cx="13.2" cy="13.6" r="1.7"/><circle cx="15.3" cy="12.7" r="2.05"/><circle cx="17.2" cy="13.75" r="1.55"/><rect x="13.2" y="13.3" width="4" height="2"/></g>"##);
ic!(LAPTOP_LOCK, "0 0 16 16", "1.2", r##"<rect x="2.4" y="2.5" width="11.2" height="8.2" rx="1.4"/><path d="M.9 13h14.2"/><path d="M6.85 6.1v-.7a1.15 1.15 0 0 1 2.3 0v.7" stroke-width="1"/><rect x="6.1" y="6.1" width="3.8" height="2.7" rx=".7" fill="#000" stroke="none"/>"##);
ic!(CLOUD_LOCK, "0 0 16 16", "1.2", r##"<path d="M4.4 13h7.3a3.05 3.05 0 0 0 .55-6.05A4.3 4.3 0 0 0 3.9 7.4 2.85 2.85 0 0 0 4.4 13z"/><path d="M6.85 8.6v-.7a1.15 1.15 0 0 1 2.3 0v.7" stroke-width="1"/><rect x="6.1" y="8.6" width="3.8" height="2.7" rx=".7" fill="#000" stroke="none"/>"##);
ic!(CLOUD, "0 0 16 16", "1.2", r##"<path d="M4.4 13h7.3a3.05 3.05 0 0 0 .55-6.05A4.3 4.3 0 0 0 3.9 7.4 2.85 2.85 0 0 0 4.4 13z"/>"##);
ic!(FRIENDS, "0 0 16 16", "1.2", r##"<circle cx="6" cy="5.4" r="2.2"/><path d="M1.9 13c.4-2.3 2-3.5 4.1-3.5s3.7 1.2 4.1 3.5"/><path d="M10.6 3.5a2.1 2.1 0 0 1 0 3.9M12.2 9.8c1.1.4 1.8 1.4 2 3.1"/>"##);
ic!(SWAP, "0 0 16 16", "1.2", r##"<path d="M2.6 5.6h10.3M10.4 3.1l2.5 2.5-2.5 2.5"/><path d="M13.4 10.4H3.1M5.6 7.9l-2.5 2.5 2.5 2.5"/>"##);
ic!(KEY, "0 0 16 16", "1.2", r##"<circle cx="5.2" cy="10.8" r="2.7"/><path d="M7.2 8.8l6-6M11 5l1.8 1.8M9.3 6.7l1.3 1.3"/>"##);
ic!(NO_SEND, "0 0 16 16", "1.2", r##"<path d="M2.2 8h3.2M7.4 8h1.2M10.6 8h3.2"/><path d="M6.2 5.6l3.6 4.8M9.8 5.6l-3.6 4.8" stroke-width="1.1"/>"##);
ic!(EYE, "0 0 16 16", "1.2", r##"<path d="M1.4 8s2.4-4.3 6.6-4.3S14.6 8 14.6 8 12.2 12.3 8 12.3 1.4 8 1.4 8z"/><circle cx="8" cy="8" r="2"/>"##);

ic!(TRASH, "0 0 16 16", "1.2", r#"<path d="M2.6 4h10.8M6 4V2.4h4V4M4 4l.6 9.6h6.800L12 4M6.600 6.600v4.600M9.400 6.600v4.600"/>"#);
ic!(EYE_OFF, "0 0 16 16", "1.2", r#"<path d="M6.200 3.900A6.300 6.300 0 0 1 8 3.600c4.200 0 6.600 4.400 6.600 4.400a11 11 0 0 1-1.800 2.300M4.200 4.800A10.600 10.600 0 0 0 1.400 8S3.800 12.400 8 12.400a6.600 6.600 0 0 0 3.500-1M2 2l12 12"/>"#);
ic!(SPARK, "0 0 16 16", "1.2", r#"<path d="M7 2.400 8.300 6 12 7.300 8.300 8.600 7 12.300 5.700 8.600 2 7.300 5.700 6zM12.300 10.400l.6 1.500 1.500.6-1.500.6-.6 1.500-.6-1.500-1.500-.6 1.500-.6z"/>"#);
ic!(FILE, "0 0 16 16", "1.2", r#"<path d="M9.400 1.800H4.200c-.6 0-1 .4-1 1v10.400c0 .6.4 1 1 1h7.600c.6 0 1-.4 1-1V5.200zM9.400 1.800v3.400h3.400"/>"#);
ic!(DOWNLOAD, "0 0 16 16", "1.3", r#"<path d="M8 2.200v7.600M4.800 6.800 8 10l3.200-3.200M2.600 13.400h10.800"/>"#);
ic!(WINDOW, "0 0 16 16", "1.2", r#"<path d="M9.400 2.400h4.200v4.200M13.600 2.400 8.200 7.800M11.800 9.200v3.200c0 .7-.5 1.200-1.200 1.200H3.600c-.7 0-1.200-.5-1.200-1.200V5.400c0-.7.5-1.200 1.200-1.200h3.200"/>"#);
ic!(FOLDER, "0 0 16 16", "1.3", r#"<path d="M1.75 4.25a1 1 0 0 1 1-1h3.1l1.4 1.5h6a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1H2.75a1 1 0 0 1-1-1z"/>"#);
ic!(DESK, "0 0 16 16", "1.2", r#"<rect x="1.6" y="2.6" width="12.8" height="8.6" rx="1"/><path d="M8 11.200v2.400M5.200 13.600h5.600"/>"#);
ic!(CHECK, "0 0 12 12", "1.9", r#"<path d="M2.400 6.400 4.800 8.800 9.600 3.400"/>"#);

/// Six dots: what a block is moved by.
pub const GRIP: &str = concat!(
    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 16\" fill=\"#000\">",
    "<circle cx=\"3\" cy=\"3.5\" r=\"1.1\"/><circle cx=\"7\" cy=\"3.5\" r=\"1.1\"/><circle cx=\"3\" cy=\"8\" r=\"1.1\"/>",
    "<circle cx=\"7\" cy=\"8\" r=\"1.1\"/><circle cx=\"3\" cy=\"12.5\" r=\"1.1\"/><circle cx=\"7\" cy=\"12.5\" r=\"1.1\"/></svg>"
);
