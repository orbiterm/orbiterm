//! A text with the CSS `text-shadow: 0 0 <blur> <colour>` behind it. GPUI has no text shadow: the glow is the same text laid
//! many times around the real one, each copy faint, spread as the blur spreads it.

use gpui::*;

/// `text` in the current text style with a glow of `blur` px (CSS blur radius) in `glow`, whose alpha is the shadow's.
pub fn glow(text: impl Into<SharedString>, blur: f32, glow: Hsla) -> Glow {
    Glow { text: text.into(), blur, glow, by: 0.0 }
}

pub struct Glow {
    text: SharedString,
    blur: f32,
    glow: Hsla,
    by: f32,
}

impl Glow {
    /// With space between the letters, as `shape::spaced`; no letter lies under the glow of the next.
    pub fn spaced(self, by: f32) -> Self {
        Self { by, ..self }
    }

    /// The text in one piece, or its letters when they are spaced, and where each begins; last the width of it all.
    fn lines(&self, window: &Window, color: Hsla) -> (Vec<(Pixels, ShapedLine)>, Pixels) {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let pieces: Vec<SharedString> = if self.by == 0.0 { vec![self.text.clone()] } else { self.text.chars().map(|c| c.to_string().into()).collect() };
        let mut x = px(0.0);
        let lines = pieces
            .into_iter()
            .map(|text| {
                let run = TextRun { len: text.len(), font: style.font(), color, background_color: None, underline: None, strikethrough: None };
                let line = window.text_system().shape_line(text, size, &[run], None);
                let at = x;
                x += line.width + size * self.by;
                (at, line)
            })
            .collect();
        (lines, x)
    }
}

impl Element for Glow {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let style = window.text_style();
        let width = self.lines(window, style.color).1;
        let mut s = Style::default();
        s.size = size(width.into(), style.line_height_in_pixels(window.rem_size()).into());
        (window.request_layout(s, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let style = window.text_style();
        let height = style.line_height_in_pixels(window.rem_size());
        // The blur is a Gaussian, its sigma half the CSS radius: equal copies, closer together the nearer they are.
        // A wide blur needs more copies to be smooth (the gaps between them show); each stays above one level of the 8-bit target.
        let copies = ((self.blur * 6.0) as usize).clamp(48, 144);
        // Whole pixels of the screen apart, so that every copy of a letter is the same picture and it is drawn once, not four times.
        let scale = window.scale_factor();
        let whole = |v: f32| px((v * scale).round() / scale);
        let faint = self.lines(window, Hsla { a: self.glow.a / copies as f32, ..self.glow }).0;
        for i in 0..copies {
            let r = self.blur * 0.5 * (-2.0 * ((i as f32 + 0.5) / copies as f32).ln()).sqrt();
            let turn = i as f32 * 2.399_963;
            let at = bounds.origin + point(whole(r * turn.cos()), whole(r * turn.sin()));
            for (x, line) in &faint {
                let _ = line.paint(at + point(*x, px(0.0)), height, TextAlign::Left, None, window, cx);
            }
        }
        for (x, line) in self.lines(window, style.color).0 {
            let _ = line.paint(bounds.origin + point(x, px(0.0)), height, TextAlign::Left, None, window, cx);
        }
    }
}
