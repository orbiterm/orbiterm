//! A text with the CSS `text-shadow: 0 0 <blur> <colour>` behind it, which GPUI doesn't have.

use gpui::*;
use gpui_base::input::paint_glow;

/// `text` in the current text style with a glow of `blur` px (CSS blur radius) in `glow`, whose alpha is the shadow's.
pub fn glow(text: impl Into<SharedString>, blur: f32, glow: Hsla) -> Glow {
    Glow { text: text.into(), lights: vec![(blur, glow, 0.0)], by: 0.0, room: None }
}

pub struct Glow {
    text: SharedString,
    /// Each with its blur, its colour and how much lower than the text it lies; the first on top.
    lights: Vec<(f32, Hsla, f32)>,
    by: f32,
    room: Option<Pixels>,
}

impl Glow {
    /// With space between the letters, as `shape::spaced`; no letter lies under the glow of the next.
    pub fn spaced(self, by: f32) -> Self {
        Self { by, ..self }
    }

    /// The last glow so many points lower than the text: a shadow.
    pub fn down(mut self, down: f32) -> Self {
        if let Some(light) = self.lights.last_mut() {
            light.2 = down;
        }
        self
    }

    /// One more glow, under the ones before it.
    pub fn and(mut self, blur: f32, glow: Hsla) -> Self {
        self.lights.push((blur, glow, 0.0));
        self
    }

    /// No wider than this: a longer text ends with an ellipsis.
    pub fn within(self, room: Pixels) -> Self {
        Self { room: Some(room), ..self }
    }

    /// The text in one piece, or its letters when they are spaced, and where each begins; last the width of it all.
    fn lines(&self, window: &Window) -> (Vec<(Pixels, ShapedLine)>, Pixels) {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let shape = |text: SharedString| {
            let run = TextRun { len: text.len(), font: style.font(), color: style.color, background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(text, size, &[run], None)
        };
        if let Some(room) = self.room {
            let line = shape(self.text.clone());
            if line.width <= room {
                let wide = line.width;
                return (vec![(px(0.0), line)], wide);
            }
            let end = line.index_for_x((room - shape("\u{2026}".into()).width).max(px(0.0))).unwrap_or(0);
            return (vec![(px(0.0), shape(format!("{}\u{2026}", &self.text[..end]).into()))], room);
        }
        let pieces: Vec<SharedString> = if self.by == 0.0 { vec![self.text.clone()] } else { self.text.chars().map(|c| c.to_string().into()).collect() };
        let mut x = px(0.0);
        let lines = pieces
            .into_iter()
            .map(|text| {
                let line = shape(text);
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
    type PrepaintState = Option<NotedLine>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let style = window.text_style();
        let width = self.lines(window).1;
        let mut s = Style::default();
        s.size = size(width.into(), style.line_height_in_pixels(window.rem_size()).into());
        (window.request_layout(s, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, _: &mut App) -> Option<NotedLine> {
        if !window.is_noting_text() {
            return None;
        }
        let shown = match &self.lines(window).0[..] {
            [(_, line)] => line.text.clone(),
            _ => self.text.clone(),
        };
        crate::select::note(&self.text, shown, self.by, bounds, window)
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), noted: &mut Option<NotedLine>, window: &mut Window, cx: &mut App) {
        let style = window.text_style();
        let height = style.line_height_in_pixels(window.rem_size());
        let lines = self.lines(window).0;
        for (blur, glow, down) in self.lights.iter().rev() {
            for (x, line) in &lines {
                paint_glow(line, bounds.origin + point(*x, px(*down)), px(*blur), *glow, height, window);
            }
        }
        if let Some(noted) = noted {
            noted.paint_selection(window);
        }
        let mut start = 0;
        for (x, line) in lines {
            let next = start + line.text.len();
            let line = noted.iter().fold(line, |line, noted| noted.colored(line, start, window));
            let _ = line.paint(bounds.origin + point(x, px(0.0)), height, TextAlign::Left, None, window, cx);
            start = next;
        }
    }
}
