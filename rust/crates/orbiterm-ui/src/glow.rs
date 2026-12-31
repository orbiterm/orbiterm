//! A text with the CSS `text-shadow: 0 0 <blur> <colour>` behind it, which GPUI doesn't have.

use gpui::*;
use gpui_base::input::paint_glow;
use std::ops::Range;

/// `text` in the current text style with a glow of `blur` px (CSS blur radius) in `glow`, whose alpha is the shadow's. The two themes
/// with a hand of their own have no light on their texts, except the titles'.
pub fn glow(text: impl Into<SharedString>, blur: f32, glow: Hsla) -> Glow {
    let mut lit = title(text, blur, glow);
    if crate::hand::own() {
        lit.lights.clear();
    }
    lit
}

/// The same in every theme.
pub fn title(text: impl Into<SharedString>, blur: f32, glow: Hsla) -> Glow {
    Glow { text: crate::shape::in_one_line(text), lights: vec![(blur, glow, 0.0)], by: 0.0, room: None, bold: Vec::new(), shortens: false }
}

pub struct Glow {
    text: SharedString,
    /// Each with its blur, its colour and how much lower than the text it lies; the first on top.
    lights: Vec<(f32, Hsla, f32)>,
    by: f32,
    room: Option<Pixels>,
    bold: Vec<Range<usize>>,
    /// Takes no more room than it is given.
    shortens: bool,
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

    /// One more glow, under the ones before it; none where they were not wanted.
    pub fn and(mut self, blur: f32, glow: Hsla) -> Self {
        if !self.lights.is_empty() {
            self.lights.push((blur, glow, 0.0));
        }
        self
    }

    /// No wider than this: a longer text ends with an ellipsis.
    pub fn within(self, room: Pixels) -> Self {
        Self { room: Some(room), ..self }
    }

    /// These bytes of the text are bold.
    pub fn bold(self, bold: Vec<Range<usize>>) -> Self {
        Self { bold, ..self }
    }

    /// Ends with an ellipsis where the row has no more room for it.
    pub fn shortens(self) -> Self {
        Self { shortens: true, ..self }
    }

    /// The text in one piece, or its letters when they are spaced, and where each begins; last the width of it all.
    fn lines(&self, window: &Window) -> (Vec<(Pixels, ShapedLine)>, Pixels) {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let shape = |text: SharedString| {
            let run = |len: usize, font: Font| TextRun { len, font, color: style.color, background_color: None, underline: None, strikethrough: None };
            let (mut runs, mut at) = (Vec::new(), 0);
            for bold in self.bold.iter().filter(|b| b.start < text.len()) {
                let end = bold.end.min(text.len());
                runs.push(run(bold.start - at, style.font()));
                runs.push(run(end - bold.start, style.font().bold()));
                at = end;
            }
            runs.push(run(text.len() - at, style.font()));
            runs.retain(|run| run.len > 0);
            window.text_system().shape_line(text, size, &runs, None)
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
        let height = style.line_height_in_pixels(window.rem_size());
        let mut s = Style::default();
        if self.shortens {
            s.min_size.width = px(0.0).into();
            let measure = move |known: Size<Option<Pixels>>, given: Size<AvailableSpace>, _: &mut Window, _: &mut App| {
                let room = match given.width {
                    AvailableSpace::Definite(room) => width.min(room),
                    _ => width,
                };
                size(known.width.unwrap_or(room), height)
            };
            return (window.request_measured_layout(s, measure), ());
        }
        s.size = size(width.into(), height.into());
        (window.request_layout(s, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, _: &mut App) -> Option<NotedLine> {
        if self.shortens {
            // The layout rounds to whole pixels.
            self.room = Some(bounds.size.width + px(1.0));
        }
        if !window.is_noting_text() {
            return None;
        }
        let (lines, width) = self.lines(window);
        if let [(_, line)] = &lines[..] {
            return crate::select::note(&self.text, line.text.clone(), &[], bounds, window);
        }
        let ends = lines.iter().skip(1).map(|l| l.0).chain([width]);
        let rooms: Vec<Pixels> = lines.iter().zip(ends).map(|((at, _), end)| end - *at).collect();
        crate::select::note(&self.text, self.text.clone(), &rooms, bounds, window)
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
