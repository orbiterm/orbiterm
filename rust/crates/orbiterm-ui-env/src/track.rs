//! Text with a letter spacing that is cut with an ellipsis when it doesn't fit (Swift `.tracking(..)` with `.lineLimit(1)`).
//! The letters are placed one by one at the text's own size, `by` em after each; the kit's `shape::spaced` can't be cut.

use gpui::*;

/// `text` with `by` em between its letters, in the size, font and colour of the place it stands in. A box of its own
/// that shrinks; wider than the room it ends in "…".
pub fn tight(text: impl Into<SharedString>, by: f32) -> Div {
    boxed(Tight { parts: vec![(text.into(), None)], by, middle: false })
}

/// Parts of one line, each in a colour and weight of its own; wider than the room it loses its middle.
pub fn tight_parts(parts: Vec<(String, Hsla, FontWeight)>, by: f32) -> Div {
    let parts = parts.into_iter().map(|(text, color, weight)| (text.into(), Some((color, weight)))).collect();
    boxed(Tight { parts, by, middle: true })
}

/// Parts of a text that goes on in a new line where there is no more room, each in a colour of its own.
pub fn tight_lines(parts: Vec<(String, Hsla)>, by: f32, weight: FontWeight) -> Div {
    let mut words: Vec<Vec<Part>> = vec![Vec::new()];
    let mut left = parts.iter().map(|(text, _)| text.matches(' ').count()).sum::<usize>();
    for (text, color) in &parts {
        for piece in pieces(text) {
            words.last_mut().expect("never empty").push((piece.to_owned().into(), Some((*color, weight))));
            if piece.ends_with('-') {
                words.push(Vec::new());
                continue;
            }
            if !piece.ends_with(' ') {
                continue;
            }
            left -= 1;
            // The Mac leaves no word alone in the last line.
            if left > 0 || cfg!(windows) {
                words.push(Vec::new());
            }
        }
    }
    div().flex().flex_wrap().children(words.into_iter().filter(|w| !w.is_empty()).map(|parts| boxed(Tight { parts, by, middle: false })))
}

/// Where a line may end: after a space, and after a hyphen between two letters.
fn pieces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    for (i, ch) in text.char_indices() {
        let inside = || text[..i].ends_with(char::is_alphanumeric) && text[i + 1..].starts_with(char::is_alphanumeric);
        if ch == ' ' || ch == '-' && inside() {
            out.push(&text[from..=i]);
            from = i + 1;
        }
    }
    if from < text.len() {
        out.push(&text[from..]);
    }
    out
}

fn boxed(line: Tight) -> Div {
    div().flex().min_w_0().overflow_hidden().whitespace_nowrap().child(line)
}

type Part = (SharedString, Option<(Hsla, FontWeight)>);

struct Tight {
    parts: Vec<Part>,
    by: f32,
    middle: bool,
}

#[derive(Clone)]
struct Look {
    font: Font,
    size: Pixels,
    color: Hsla,
    line: Pixels,
}

impl Look {
    fn of(window: &Window) -> Look {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        Look { font: style.font(), size, color: style.color, line: style.line_height_in_pixels(window.rem_size()) }
    }

    fn shape(&self, s: &str, window: &Window) -> ShapedLine {
        let s: SharedString = s.to_owned().into();
        let run = TextRun { len: s.len(), font: self.font.clone(), color: self.color, background_color: None, underline: None, strikethrough: None };
        window.text_system().shape_line(s, self.size, &[run], None)
    }
}

fn letters(parts: &[Part], look: &Look, window: &Window) -> Vec<ShapedLine> {
    let mut out = Vec::new();
    for (text, own) in parts {
        let mut look = look.clone();
        if let Some((color, weight)) = own {
            look.color = *color;
            look.font.weight = *weight;
        }
        out.extend(text.chars().map(|ch| look.shape(&if ch == ' ' { "\u{a0}".to_owned() } else { ch.to_string() }, window)));
    }
    out
}

/// How many letters stay before and after the ellipsis in `room`.
fn kept(widths: &[Pixels], room: Pixels, middle: bool) -> (usize, usize) {
    let fits = |all: &mut dyn Iterator<Item = &Pixels>, room: Pixels| {
        let mut used = px(0.0);
        let n = all
            .take_while(|w| {
                used += **w;
                used <= room
            })
            .count();
        n
    };
    let front = fits(&mut widths.iter(), if middle { room / 2.0 } else { room });
    if !middle {
        return (front, 0);
    }
    let used = widths[..front].iter().fold(px(0.0), |a, b| a + *b);
    (front, fits(&mut widths[front..].iter().rev(), room - used))
}

impl Tight {
    /// The letters that have a place in `width`, and what they say.
    fn fitted(&self, width: Pixels, look: &Look, window: &Window) -> (Vec<ShapedLine>, String) {
        let mut lines = letters(&self.parts, look, window);
        let mut said: Vec<char> = self.parts.iter().flat_map(|(text, _)| text.chars()).collect();
        let step = look.size * self.by;
        let widths: Vec<Pixels> = lines.iter().map(|s| s.width + step).collect();
        let natural = widths.iter().fold(px(0.0), |a, b| a + *b);
        if natural > width + px(0.5) {
            let dots = look.shape("\u{2026}", window);
            let (front, back) = kept(&widths, width - dots.width, self.middle);
            lines.splice(front..lines.len() - back, [dots]);
            said.splice(front..said.len() - back, ['\u{2026}']);
        }
        (lines, said.into_iter().collect())
    }
}

impl Element for Tight {
    type RequestLayoutState = Look;
    /// What is painted, what it says, and that text noted as one that can be selected.
    type PrepaintState = (Vec<ShapedLine>, String, Option<NotedLine>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Look) {
        let look = Look::of(window);
        let (parts, by, l) = (self.parts.clone(), self.by, look.clone());
        let mut style = Style::default();
        style.min_size.width = px(0.0).into();
        style.flex_shrink = 1.0;
        let id = window.request_measured_layout(style, move |known, available, window, _| {
            let natural = letters(&parts, &l, window).iter().map(|s| s.width + l.size * by).fold(px(0.0), |a, b| a + b);
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(w) => natural.min(w),
                _ => natural,
            });
            size(width, l.line)
        });
        let _ = cx;
        (id, look)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, look: &mut Look, window: &mut Window, _: &mut App) -> Self::PrepaintState {
        let (lines, said) = self.fitted(bounds.size.width, look, window);
        let noted = window.is_noting_text().then(|| {
            let whole: String = self.parts.iter().map(|(text, _)| text.as_ref()).collect();
            let rooms: Vec<Pixels> = lines.iter().map(|l| l.width + look.size * self.by).collect();
            window.note_line(&whole.into(), look.shape(&said, window), &rooms, look.line, bounds)
        });
        (lines, said, noted.flatten())
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, look: &mut Look, (lines, said, noted): &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        if let Some(noted) = noted {
            noted.paint_selection(window);
        }
        let mut x = bounds.left();
        for (line, (start, _)) in lines.drain(..).zip(said.char_indices()) {
            let room = line.width + look.size * self.by;
            let line = noted.iter().fold(line, |line, noted| noted.colored(line, start, window));
            let _ = line.paint(point(x, bounds.top()), look.line, TextAlign::Left, None, window, cx);
            x += room;
        }
    }
}
