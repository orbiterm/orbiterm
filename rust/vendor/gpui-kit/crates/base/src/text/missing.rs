//! ORBITERM: what a browser shows for a picture that isn't there: a thin frame, as large as the picture would be, with its text.
use gpui::{AnyElement, IntoElement as _, ParentElement as _, Pixels, SharedString, Size, Styled as _, TextRun, TextStyle, Window, div, px, rgb, size};

/// The text's room on every side.
const ROOM: Pixels = px(2.);

pub(super) struct Missing {
    text: SharedString,
    style: TextStyle,
    line: Pixels,
    thin: Pixels,
    /// Its size where nothing else is asked for; none without a text.
    pub(super) size: Size<Pixels>,
}

impl Missing {
    pub(super) fn new(text: &str, style: TextStyle, window: &Window) -> Self {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let run = TextRun { len: text.len(), font: style.font(), color: style.color, background_color: None, underline: None, strikethrough: None };
        let shaped = window.text_system().layout_line(&text, style.font_size.to_pixels(window.rem_size()), &[run], None);
        let line = shaped.ascent.round() + shaped.descent.round();
        let size = if text.is_empty() { Size::default() } else { size(shaped.width.ceil() + ROOM * 2., line + ROOM * 2.) };
        Self { text: text.into(), style, line, thin: px(1. / window.scale_factor()), size }
    }

    /// The text is left out where it has no room.
    pub(super) fn frame(&self, size: Size<Pixels>) -> AnyElement {
        if size.width <= ROOM || size.height <= ROOM {
            return div().into_any_element();
        }
        let fits = size.width + ROOM >= self.size.width;
        div()
            .size_full()
            .overflow_hidden()
            .border(self.thin)
            .border_color(rgb(0xc0c0c0))
            // The text begins half a pixel before that room ends.
            .p(ROOM - self.thin - px(0.5))
            .font(self.style.font())
            .text_size(self.style.font_size)
            .text_color(self.style.color)
            .line_height(self.line)
            .whitespace_nowrap()
            .text_left()
            .children(fits.then(|| self.text.clone()))
            .into_any_element()
    }
}
