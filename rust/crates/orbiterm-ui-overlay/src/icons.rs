//! The drawings of the Ring, the picker and Clean Up: black strokes, the element colours them.

macro_rules! ic {
    // The same twice: `$bold` for the square at a group's head (`.wt-ico svg`: 1.8).
    ($name:ident / $bold:ident, $view:literal, $width:literal, $body:literal) => {
        ic!($name, $view, $width, $body);
        ic!($bold, $view, "1.8", $body);
    };
    ($name:ident, $view:literal, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"", $view,
            "\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
            "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
        );
    };
}

ic!(FOLDER_LINE, "0 0 24 24", "1.5", r#"<path d="M3 7.5a1.5 1.5 0 0 1 1.5-1.5h4.6l2 2.2h8.4a1.5 1.5 0 0 1 1.5 1.5v8.3a1.5 1.5 0 0 1-1.5 1.5h-15a1.5 1.5 0 0 1-1.5-1.5z"/>"#);
// The Ring's, a little stronger.
ic!(FOLDER_LINE_BOLD, "0 0 24 24", "1.6", r#"<path stroke-linecap="butt" d="M3 7.5a1.5 1.5 0 0 1 1.5-1.5h4.6l2 2.2h8.4a1.5 1.5 0 0 1 1.5 1.5v8.3a1.5 1.5 0 0 1-1.5 1.5h-15a1.5 1.5 0 0 1-1.5-1.5z"/>"#);
ic!(FOLDER_FILL, "0 0 24 24", "0", r##"<path fill="#000" d="M3 7.5a1.5 1.5 0 0 1 1.5-1.5h4.6l2 2.2h8.4a1.5 1.5 0 0 1 1.5 1.5v8.3a1.5 1.5 0 0 1-1.5 1.5h-15a1.5 1.5 0 0 1-1.5-1.5z"/>"##);
ic!(PLUS_RING, "0 0 24 24", "1.2", r#"<circle cx="12" cy="12" r="9.5" stroke-dasharray="3 3" stroke-linecap="butt"/>"#);
ic!(PLUS_FILL, "0 0 24 24", "0", r##"<circle fill="#000" cx="12" cy="12" r="9.5"/>"##);
ic!(PLUS, "0 0 24 24", "1.8", r#"<path d="M7.5 12h9M12 7.5v9"/>"#);
ic!(HEXAGON, "0 0 8 8", ".95", r#"<path stroke-linejoin="miter" d="M4 .5 7.030 2.250v3.500L4 7.500.970 5.750v-3.500z"/>"#);
ic!(CHEVRON, "0 0 8 8", "1.6", r#"<path stroke-linecap="butt" stroke-linejoin="miter" d="M1 2.500 4 5.500 7 2.500"/>"#);
ic!(BRANCH_SMALL, "0 0 16 16", "1.5", r#"<circle cx="4.5" cy="3" r="1.6"/><circle cx="4.5" cy="13" r="1.6"/><circle cx="11.5" cy="5" r="1.6"/><path d="M4.5 4.6v6.8M11.5 6.6c0 3.2-7 2.4-7 4.8"/>"#);

// Clean Up (cleanup.js).
ic!(CHIP, "0 0 16 16", "1.5", r#"<rect x="3.5" y="3.5" width="9" height="9" rx="1.6"/><rect x="6" y="6" width="4" height="4" rx=".6"/><path d="M6 1.5v2M10 1.5v2M6 12.5v2M10 12.5v2M1.5 6h2M1.5 10h2M12.5 6h2M12.5 10h2"/>"#);
ic!(SPARKLE / SPARKLE_BOLD, "0 0 16 16", "1.7", r#"<path d="M7 1.8 8.3 5.7 12.2 7 8.3 8.3 7 12.2 5.7 8.3 1.8 7 5.7 5.7z"/><path d="M12.6 10.6l.6 1.6 1.6.6-1.6.6-.6 1.6-.6-1.6-1.6-.6 1.6-.6z"/>"#);
ic!(CHATS_BOLD, "0 0 16 16", "1.8", r#"<path d="M3 3h10a1.5 1.5 0 0 1 1.5 1.5v5.5A1.5 1.5 0 0 1 13 11.5H8.2L5 14v-2.5H3A1.5 1.5 0 0 1 1.5 10V4.5A1.5 1.5 0 0 1 3 3z"/>"#);
ic!(GEAR / GEAR_BOLD, "0 0 16 16", "1.7", r#"<circle cx="8" cy="8" r="2.3"/><path d="M8 1.6v2.1M8 12.3v2.1M1.6 8h2.1M12.3 8h2.1M3.5 3.5l1.5 1.5M11 11l1.5 1.5M3.5 12.5 5 11M11 5l1.5-1.5"/>"#);
ic!(BRANCH / BRANCH_BOLD, "0 0 16 16", "1.6", r#"<circle cx="4.5" cy="3.5" r="1.7"/><circle cx="4.5" cy="12.5" r="1.7"/><circle cx="11.5" cy="5.5" r="1.7"/><path d="M4.5 5.2v5.6M11.5 7.2c0 2.6-2.2 3.2-5.4 4"/>"#);
ic!(CLAUDE, "0 0 16 16", "1.7", r#"<path d="M8 1.8v12.4M1.8 8h12.4M3.6 3.6l8.8 8.8M12.4 3.6l-8.8 8.8"/>"#);
ic!(CURSOR, "0 0 16 16", "1.6", r#"<path d="M8 1.6 13.6 4.8v6.4L8 14.4 2.4 11.2V4.8z"/><path d="M8 8 2.4 4.8M8 8l5.6-3.2M8 8v6.4"/>"#);
ic!(CODEX, "0 0 16 16", "1.6", r#"<path d="M8 1.6 13.6 4.8v6.4L8 14.4 2.4 11.2V4.8z"/><path d="M5.6 6.6 7.4 8 5.6 9.4M8.6 9.6h2"/>"#);
ic!(AGY, "0 0 16 16", "1.7", r#"<path d="M3.5 10.5 8 6l4.5 4.5"/><ellipse cx="8" cy="8" rx="6.4" ry="2.6" transform="rotate(-20 8 8)" opacity=".6"/>"#);
ic!(TEST, "0 0 16 16", "1.6", r#"<path d="M6 1.8h4M6.6 1.8v4.3L2.9 12.4a1.2 1.2 0 0 0 1 1.8h8.2a1.2 1.2 0 0 0 1-1.8L9.4 6.1V1.8"/><path d="M4.6 9.6h6.8"/>"#);
ic!(SERVER, "0 0 16 16", "1.6", r#"<rect x="2" y="2.5" width="12" height="4.5" rx="1.2"/><rect x="2" y="9" width="12" height="4.5" rx="1.2"/><path d="M4.6 4.75h.01M4.6 11.25h.01M7 4.75h4.4M7 11.25h4.4"/>"#);
ic!(BROWSER, "0 0 16 16", "1.6", r#"<rect x="1.8" y="2.5" width="12.4" height="11" rx="1.6"/><path d="M1.8 5.8h12.4M4.2 4.15h.01M6.2 4.15h.01"/>"#);
ic!(FLAME, "0 0 16 16", "1.6", r#"<path d="M8 14.4c2.8 0 4.6-1.9 4.6-4.4 0-3.3-3-4.6-2.9-8.2C7.4 3 5.8 5 6.1 7.3 5.1 6.9 4.6 6 4.6 5c-1 1-1.2 2.6-1.2 3.6 0 3.300 2 5.800 4.600 5.800z"/>"#);
ic!(TICK, "0 0 18 18", "2", r#"<path stroke-linecap="butt" stroke-linejoin="miter" d="M3.881 8.577 7.756 12.452 14.119 6.088"/>"#);
ic!(CHECK, "0 0 16 16", "2", r#"<path d="M3.2 8.4 6.5 11.6 12.8 4.6"/>"#);
ic!(WARN, "0 0 16 16", "1.6", r#"<path d="M8 2.2 14.4 13.4H1.6z"/><path d="M8 6.6v3M8 11.6h.01"/>"#);
ic!(TRASH, "0 0 16 16", "1.6", r#"<path d="M2.6 4.2h10.8M6.2 4.2V2.6h3.6v1.6M4 4.2l.7 9.2h6.6l.7-9.2"/>"#);
ic!(RESUME, "0 0 16 16", "1.6", r#"<path d="M3 3h10a1.5 1.5 0 0 1 1.5 1.5v5.5A1.5 1.5 0 0 1 13 11.5H8.2L5 14v-2.5H3A1.5 1.5 0 0 1 1.5 10V4.5A1.5 1.5 0 0 1 3 3z"/><path d="M6.6 5.6 9.4 7.3 6.6 9z"/>"#);
ic!(LOG, "0 0 16 16", "1.6", r#"<path d="M4 2.2h5.6L12.4 5v8.8H4z"/><path d="M6.2 7.4h4M6.2 9.8h4M6.2 12h2.4"/>"#);
ic!(IN_USE, "0 0 16 16", "1.6", r#"<rect x="3.4" y="7" width="9.2" height="7" rx="1.4"/><path d="M5.6 7V5a2.4 2.4 0 0 1 4.8 0v2"/>"#);
ic!(CROSS, "0 0 10 10", "1.6", r#"<path d="M2 2l6 6M8 2 2 8"/>"#);

/// The small arrow under the ticked amount, 8 by 4.
pub const POINTER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 4"><path fill="#000" d="M0 0h8L4 4z"/></svg>"##;
/// The planet's star, 14 square, and the ember that goes round it.
pub const STAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="86 50 14 14"><path fill="#000" d="M93 50l1.8 5.2 5.2 1.8-5.2 1.8L93 64l-1.8-5.2L86 57l5.200-1.800z"/></svg>"##;
pub const EMBER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle fill="#000" cx="4" cy="4" r="4"/></svg>"##;
