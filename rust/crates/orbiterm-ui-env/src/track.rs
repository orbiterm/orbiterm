//! Text with a letter spacing that is cut with an ellipsis when it doesn't fit (Swift `.tracking(..)` with `.lineLimit(1)`).
//! The letters are placed one by one at the text's own size, `by` em after each; the kit's `shape::spaced` can't be cut.

use gpui::*;

/// `text` with `by` em between its letters, in the size, font and colour of the place it stands in. A box of its own
/// that shrinks; wider than the room it ends in "…".
pub fn tight(text: impl Into<SharedString>, by: f32) -> Div {
    div().flex().min_w_0().overflow_hidden().whitespace_nowrap().child(Tight { text: text.into(), by })
}

struct Tight {
    text: SharedString,
    by: f32,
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

fn letters(text: &str, look: &Look, window: &Window) -> Vec<ShapedLine> {
    text.chars().map(|ch| look.shape(&if ch == ' ' { "\u{a0}".to_owned() } else { ch.to_string() }, window)).collect()
}

impl Element for Tight {
    type RequestLayoutState = Look;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Look) {
        let look = Look::of(window);
        let (text, by, l) = (self.text.clone(), self.by, look.clone());
        let mut style = Style::default();
        style.min_size.width = px(0.0).into();
        style.flex_shrink = 1.0;
        let id = window.request_measured_layout(style, move |known, available, window, _| {
            let natural = letters(&text, &l, window).iter().map(|s| s.width + l.size * by).fold(px(0.0), |a, b| a + b);
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(w) => natural.min(w),
                _ => natural,
            });
            size(width, l.line)
        });
        let _ = cx;
        (id, look)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Look, _: &mut Window, _: &mut App) {}

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut Look, _: &mut (), window: &mut Window, cx: &mut App) {
        let look = &Look::of(window);
        let lines = letters(&self.text, look, window);
        let step = look.size * self.by;
        let natural = lines.iter().map(|s| s.width + step).fold(px(0.0), |a, b| a + b);
        let (right, mut x) = (bounds.right(), bounds.left());
        if natural <= bounds.size.width + px(0.5) {
            for line in lines {
                let _ = line.paint(point(x, bounds.top()), look.line, TextAlign::Left, None, window, cx);
                x += line.width + step;
            }
            return;
        }
        let dots = look.shape("\u{2026}", window);
        for line in lines {
            if x + line.width + step + dots.width > right {
                break;
            }
            let _ = line.paint(point(x, bounds.top()), look.line, TextAlign::Left, None, window, cx);
            x += line.width + step;
        }
        let _ = dots.paint(point(x, bounds.top()), look.line, TextAlign::Left, None, window, cx);
    }
}
