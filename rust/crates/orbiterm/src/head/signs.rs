//! The head's pictures, drawn after the system's symbols the Mac app has there (SF Symbols, bold). Each in the size it has, in points.
use gpui::*;
use orbiterm_ui::glyphs;
use orbiterm_ui::scope::cpx;

macro_rules! sign {
    ($name:ident, $own:literal, $side:literal, $width:literal, $view:literal, $body:literal) => {
        pub const $name: Sign = Sign {
            own: $own,
            side: $side,
            svg: concat!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"", $view, "\" fill=\"none\" stroke=\"#000\" stroke-width=\"", $width,
                "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
            ),
        };
    };
}

pub struct Sign {
    /// The icon of a theme that has its own.
    own: &'static str,
    side: f32,
    svg: &'static str,
}

impl Sign {
    pub fn draw(&self, ink: Hsla) -> Svg {
        if let Some(own) = glyphs::named(self.own) {
            return svg().data(own.as_bytes()).cells(glyphs::cells()).flex_none().size(cpx(12.0)).text_color(ink);
        }
        orbiterm_ui::picture(self.svg).flex_none().size(cpx(self.side)).text_color(ink)
    }
}

// Two sheets with a turned corner, one behind the other.
sign!(COPY, "copy", 14.0, "1.3", "-1 0 15 15", r##"<path d="M2.9 4.5h2.6q.5 0 .9.4l2 2.1q.4.4.4.9v4.2q0 1.2-1.2 1.2H2.9q-1.2 0-1.2-1.2V5.7q0-1.2 1.2-1.2zM4.3 3.9v-1q0-1.2 1.2-1.2h2.6q.5 0 .9.4l2 2.1q.4.4.4.9v4.4q0 1.2-1.2 1.2h-.6"/><path stroke-width=".9" d="M4.95 4.7v2.7q0 .8.8.8h2.8M7.95 1.9v2.3q0 .8.8.8h2.4"/>"##);
sign!(STAR, "star-o", 13.5, "1.1", "-.4 -.5 14 14", r##"<path d="M7 1.75 8.35 5.2l3.85.15-3 2.3 1.05 3.55L7 9.15 3.75 11.2 4.8 7.65l-3-2.3 3.85-.15z"/>"##);
sign!(STAR_FILL, "star", 13.5, "1.1", "-.4 -.5 14 14", r##"<path fill="#000" d="M7 1.75 8.35 5.2l3.85.15-3 2.3 1.05 3.55L7 9.15 3.75 11.2 4.8 7.65l-3-2.3 3.85-.15z"/>"##);
sign!(PIN, "pin", 14.0, ".95", "-1 0 14 14", r##"<path d="M3.1 1.6h5.75q.1.5-.35.8l-1.35.95.3 2.75M3.1 1.6q-.1.5.35.8l1.35.95-.3 2.75M2.5 8.7c0-1.7 1.6-2.75 3.47-2.75S9.44 7 9.44 8.7z"/><path fill="#000" stroke="none" d="M5.4 9h1.15v2.7L5.97 13l-.57-1.3z"/>"##);
sign!(PIN_FILL, "pin-on", 14.0, ".95", "-1 0 14 14", r##"<path fill="#000" d="M3.1 1.6h5.75q.1.5-.35.8l-1.35.95.3 2.75C8.6 6.5 9.44 7.4 9.44 8.7H2.5c0-1.3.84-2.2 2-2.6l.3-2.75L3.45 2.4q-.45-.3-.35-.8z"/><path fill="#000" stroke="none" d="M5.4 9h1.15v2.7L5.97 13l-.57-1.3z"/>"##);
sign!(POWER, "power", 13.0, "1.15", "0 0 13 13", r##"<path d="M6.7 1.7v4.35M3.45 3.35a4.6 4.6 0 1 0 6.5 0"/>"##);

/// The session's mark with the light round it: 15.5 points wide, its light 16 more on each side.
pub const HEXAGON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-16 -16 48 48"><defs><filter id="b" x="-2" y="-2" width="5" height="5"><feGaussianBlur stdDeviation="6"/></filter></defs><g stroke="#000" stroke-width="1.5" fill="none" stroke-linejoin="round"><path filter="url(#b)" d="M7.05 1.65q.75-.4 1.5 0L12.25 3.8q.75.4.75 1.25v4.9q0 .85-.75 1.25l-3.7 2.15q-.75.4-1.5 0L3.35 11.2q-.75-.4-.75-1.25v-4.9q0-.85.75-1.25z"/><path d="M7.05 1.65q.75-.4 1.5 0L12.25 3.8q.75.4.75 1.25v4.9q0 .85-.75 1.25l-3.7 2.15q-.75.4-1.5 0L3.35 11.2q-.75-.4-.75-1.25v-4.9q0-.85.75-1.25z"/></g></svg>"##;
