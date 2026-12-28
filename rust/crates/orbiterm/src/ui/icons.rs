//! The app's icons, the same drawings the pages have. Black strokes: the element colours them.

macro_rules! ic {
    ($name:ident, $view:literal, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"", $view,
            "\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
        );
    };
}

// The map's session shape: filled while live, an outline once ended.
ic!(HEX, "-1 -1 12 13", "1.1", r##"<path fill="#000" d="M5 .7 9.3 3.2v4.6L5 10.3.7 7.8V3.2z"/>"##);
ic!(HEX_OUTLINE, "-1 -1 12 13", "1.1", r#"<path d="M5 .7 9.3 3.2v4.6L5 10.3.7 7.8V3.2z"/>"#);
ic!(CHEVRON_RIGHT, "0 0 10 10", "1.5", r#"<path d="M3.5 1.8 6.7 5 3.5 8.2"/>"#);
ic!(CHEVRON_DOWN, "0 0 10 10", "1.5", r#"<path d="M1.8 3.5 5 6.7 8.2 3.5"/>"#);
ic!(CHEVRON_UP, "0 0 10 10", "1.5", r#"<path d="M1.8 6.5 5 3.3 8.2 6.5"/>"#);
ic!(BRANCH, "0 0 12 12", "1.2", r#"<circle cx="3" cy="2.5" r="1.3"/><circle cx="3" cy="9.5" r="1.3"/><circle cx="9" cy="4" r="1.3"/><path d="M3 3.8v4.4M9 5.3c0 2-6 1.4-6 2.9"/>"#);
ic!(PLUS, "0 0 12 12", "1.5", r#"<path d="M6 2v8M2 6h8"/>"#);
ic!(FIND, "0 0 12 12", "1.4", r#"<circle cx="5.2" cy="5.2" r="3.5"/><path d="m7.8 7.8 2.8 2.8"/>"#);
ic!(FOLDER_PLUS, "0 0 14 12", "1.2", r#"<path d="M1 2.4h4l1.3 1.4H13v6.8H1z"/><path d="M9.6 5.7v3.2M8 7.3h3.2"/>"#);
ic!(STAR, "0 0 12 12", "1.1", r#"<path d="M6 .9 7.6 4.2l3.6.4-2.7 2.5.8 3.6L6 8.9 2.7 10.7l.8-3.6L.8 4.6l3.6-.4z"/>"#);
ic!(STAR_FILL, "0 0 12 12", "1.1", r##"<path fill="#000" d="M6 .9 7.6 4.2l3.6.4-2.7 2.5.8 3.6L6 8.9 2.7 10.7l.8-3.6L.8 4.6l3.6-.4z"/>"##);
ic!(ARCHIVE, "0 0 12 12", "1.2", r#"<rect x="1" y="1.8" width="10" height="2.6" rx=".5"/><path d="M2 4.4v5.8h8V4.4M4.6 6.6h2.8"/>"#);
ic!(TERMINAL, "0 0 12 10", "1.2", r#"<rect x=".7" y=".7" width="10.6" height="8.6" rx="1.4"/><path d="m3 3.4 1.7 1.6L3 6.6M6 6.6h3"/>"#);
ic!(CLOSE, "0 0 12 12", "1.5", r#"<path d="M3 3l6 6M9 3 3 9"/>"#);
ic!(PIN, "0 0 16 16", "1.5", r#"<path d="M9.8 1.8 14.2 6.2l-2 .4-2.6 2.6.3 3.1-1.3 1.3L5.9 10.9 2.6 14.2M5.9 10.9 2.8 7.8l1.3-1.3 3.1.3 2.6-2.6z"/>"#);
ic!(TICK, "0 0 16 16", "1.6", r#"<circle cx="8" cy="8" r="6.4"/><path d="M5.1 8.3l2 2 3.8-4.3"/>"#);
ic!(SPLIT_RIGHT, "0 0 14 12", "1.2", r#"<rect x="1" y="1" width="12" height="10" rx="1.4"/><path d="M7 1v10"/>"#);
ic!(SPLIT_DOWN, "0 0 14 12", "1.2", r#"<rect x="1" y="1" width="12" height="10" rx="1.4"/><path d="M1 6h12"/>"#);
ic!(SIDEBAR, "0 0 14 12", "1.2", r#"<rect x="1" y="1" width="12" height="10" rx="1.4"/><path d="M5 1v10"/>"#);
// The activity bar's and the top bar's.
ic!(DASHBOARD, "0 0 16 16", "1.2", r#"<rect x="1.8" y="2.2" width="12.4" height="11.6" rx="1.2"/><path d="M1.8 10h12.4M10 2.2V10M6 10v3.8"/>"#);
ic!(SOURCE_CONTROL, "0 0 16 16", "1.2", r#"<circle cx="4.2" cy="3.6" r="1.8"/><circle cx="4.2" cy="12.4" r="1.8"/><circle cx="11.8" cy="5.6" r="1.8"/><path d="M4.2 5.4v5.2M11.8 7.4c0 2.6-7.6 1.4-7.6 3.2"/>"#);
ic!(NOTES, "0 0 16 16", "1.2", r#"<rect x="3" y="2.6" width="10" height="11.4" rx="1.3"/><path d="M5.6 1.4v2.4M8 1.4v2.4M10.4 1.4v2.4M5.4 7h5.2M5.4 9.4h5.2M5.4 11.6h3"/>"#);
ic!(ROCKET, "0 0 16 16", "1.2", r#"<path d="M9.4 10.8 5.2 6.6C6.6 3.6 9.4 1.6 14 2c.4 4.6-1.6 7.4-4.6 8.8zM5.2 6.6l-2.8.6-1 2 2.8.2M9.4 10.8l-.6 2.8-2 1-.2-2.8M4.4 11.6 2 14"/><circle cx="10.4" cy="5.6" r="1.1"/>"#);
ic!(PEOPLE, "0 0 16 16", "1.2", r#"<circle cx="6" cy="5.2" r="2.4"/><path d="M1.6 13.2c0-2.7 1.9-4.4 4.4-4.4s4.4 1.7 4.4 4.4M10.6 3.1a2.3 2.3 0 0 1 0 4.2M12 9.3c1.5.6 2.4 2 2.4 3.9"/>"#);
ic!(TROPHY, "0 0 16 16", "1.2", r#"<path d="M4.6 2h6.8v4.2a3.4 3.4 0 0 1-6.8 0zM4.6 3.2H2.2c0 2.3.9 3.6 2.6 3.9M11.4 3.2h2.4c0 2.3-.9 3.6-2.6 3.9M8 9.6v2.6M5.4 14h5.2M6.4 12.2h3.2"/>"#);
ic!(PALETTE, "0 0 16 16", "1.2", r##"<path d="M8 1.8a6.2 6.2 0 1 0 0 12.4c1 0 1.5-.7 1.3-1.5-.3-1.2.4-2 1.5-2h1.5c1.200 0 1.900-.9 1.900-2.200C14.200 4.700 11.400 1.800 8 1.800z"/><circle cx="5" cy="7" r=".7" fill="#000"/><circle cx="7.600" cy="4.700" r=".7" fill="#000"/><circle cx="10.700" cy="6" r=".7" fill="#000"/>"##);
ic!(BELL, "0 0 16 16", "1.2", r#"<path d="M8 1.900c-2.500 0-4 1.900-4 4.200 0 3.300-1.500 4.200-1.500 5.200h11c0-1-1.500-1.900-1.500-5.200 0-2.300-1.500-4.200-4-4.200zM6.500 13.300c.3.600.8.900 1.500.9s1.200-.3 1.500-.9"/>"#);
ic!(FEEDBACK, "0 0 16 16", "1.2", r#"<path d="M2 2.800h12v8.400H8.200L5 14v-2.800H2zM8 5v2.600M8 9.200v.1"/>"#);
ic!(GEAR, "0 0 16 16", "1.2", r#"<circle cx="8" cy="8" r="2.200"/><circle cx="8" cy="8" r="4.600"/><path d="M8 1.400v2M8 12.600v2M1.400 8h2M12.600 8h2M3.300 3.300l1.400 1.400M11.300 11.300l1.400 1.400M12.700 3.300l-1.400 1.400M4.700 11.300l-1.400 1.400"/>"#);
