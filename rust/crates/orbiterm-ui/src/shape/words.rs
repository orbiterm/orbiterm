//! How a theme writes: capitals in the user's language, the count of a text's letters, and words with space between their letters. Text
//! with letter spacing is drawn letter by letter, so it is only for the few words of a tag or a mark.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::i18n;
use unicode_segmentation::UnicodeSegmentation;

/// In capitals, as the user's language writes them.
pub fn upper(text: &str) -> String {
    if i18n::lang() == "tr" { text.replace('i', "\u{130}").to_uppercase() } else { text.to_uppercase() }
}

/// With its first letter in capitals.
pub fn capital(text: &str) -> String {
    let mut all = text.chars();
    all.next().map(|first| upper(&first.to_string()) + all.as_str()).unwrap_or_default()
}

/// How long a text is, as today's apps count it: letters as the eye sees them on the Mac, the pages' UTF-16 on Windows.
pub fn letters(text: &str) -> usize {
    if cfg!(windows) { text.encode_utf16().count() } else { text.graphemes(true).count() }
}

/// A few words with space between their letters (`by` em of the text's own size, as CSS `letter-spacing`, after the last
/// one too). Each letter is placed by itself, so the widths are the text's own, not rounded.
pub fn spaced(text: &str, by: f32) -> Div {
    div().flex().flex_none().whitespace_nowrap().child(Spaced { text: in_one_line(text.to_owned()).into(), by, cut: false })
}

/// The same on a line that gives way, cut with "…" where it no longer fits.
pub fn spaced_line(text: &str, by: f32) -> Div {
    div().min_w_0().overflow_hidden().child(Spaced { text: in_one_line(text.to_owned()).into(), by, cut: true })
}

/// Line breaks as spaces, as a page shows them: what is shaped as one line can't have any. No byte of the text moves.
pub fn in_one_line(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if text.contains(['\n', '\r']) { text.replace(['\n', '\r'], " ").into() } else { text }
}

struct Spaced {
    text: String,
    by: f32,
    cut: bool,
}

impl Spaced {
    /// The letters shaped at the current text style, each with the room it takes; the width and the height of it all.
    fn letters(&self, text: &str, window: &Window) -> (Vec<(Pixels, ShapedLine)>, Pixels, Pixels) {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let step = size * self.by;
        let font = style.font();
        let shaped = |s: SharedString| {
            let run = TextRun { len: s.len(), font: font.clone(), color: style.color, background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(s, size, &[run], None)
        };
        let text = text.replace(' ', "\u{a0}");
        // css keeps the font's kerning between letters set apart: the rooms are those of the text in one piece.
        let whole = shaped(text.clone().into());
        let lines = text.char_indices().map(|(i, ch)| (whole.x_for_index(i + ch.len_utf8()) - whole.x_for_index(i) + step, shaped(ch.to_string().into()))).collect::<Vec<_>>();
        let width = lines.iter().map(|l| l.0).fold(px(0.0), |a, b| a + b);
        (lines, width, style.line_height_in_pixels(window.rem_size()))
    }

    /// The letters that fit into the room, with "…" where that isn't all; how many of the text's own there are; the height.
    fn fitted(&self, wide: Pixels, window: &Window) -> (Vec<(Pixels, ShapedLine)>, usize, Pixels) {
        let (mut lines, width, height) = self.letters(&self.text, window);
        let mut fit = lines.len();
        if self.cut && width > wide + px(0.5) {
            let (dots, mut room, _) = self.letters("\u{2026}", window);
            fit = lines.iter().take_while(|l| { room += l.0; room <= wide + px(0.5) }).count();
            lines.truncate(fit);
            lines.extend(dots);
        }
        (lines, fit, height)
    }
}

impl Element for Spaced {
    type RequestLayoutState = ();
    /// The letters that fit, and their height.
    type PrepaintState = (Vec<(Pixels, ShapedLine)>, Pixels, Option<NotedLine>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let (_, width, height) = self.letters(&self.text, window);
        let mut style = Style::default();
        style.size = size(width.into(), height.into());
        if self.cut {
            style.max_size.width = relative(1.0).into();
        }
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, _: &mut App) -> Self::PrepaintState {
        let (lines, fit, height) = self.fitted(bounds.size.width, window);
        if !window.is_noting_text() {
            return (lines, height, None);
        }
        let shown = if fit < self.text.chars().count() { self.text.chars().take(fit).chain(['\u{2026}']).collect() } else { self.text.clone() };
        let rooms: Vec<Pixels> = lines.iter().map(|l| l.0).collect();
        let noted = crate::select::note(&self.text.clone().into(), shown.into(), &rooms, bounds, window);
        (lines, height, noted)
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), (lines, height, noted): &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        if let Some(noted) = noted {
            noted.paint_selection(window);
        }
        let mut x = bounds.left();
        let mut starts = self.text.char_indices().map(|(i, _)| i);
        for (room, line) in lines.drain(..) {
            let start = starts.next().unwrap_or(self.text.len());
            let line = noted.iter().fold(line, |line, noted| noted.colored(line, start, window));
            let _ = line.paint(point(x, bounds.top()), *height, TextAlign::Left, None, window, cx);
            x += room;
        }
    }
}
