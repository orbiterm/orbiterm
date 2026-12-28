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
