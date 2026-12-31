//! Why a feature is on the ballot, and after the last word whose idea it was: smaller, on the same baseline, never broken
//! in two (`.rm-opt-why`, `.rm-by`).

use gpui::*;
use orbiterm_ui::{c, em};

/// The words in the parent's text style, `by` at `by_size` px. With `one_line` what doesn't fit is cut with "…".
pub struct Why {
    pub text: SharedString,
    pub by: Option<SharedString>,
    pub by_size: f32,
    pub one_line: bool,
}

struct Laid {
    text: WrappedLine,
    /// The byline, where it stands and how high its own line is.
    by: Option<(ShapedLine, Point<Pixels>, Pixels)>,
    size: Size<Pixels>,
}

impl Why {
    fn lay_out(&self, style: &TextStyle, room: Option<Pixels>, window: &Window) -> Laid {
        let rem = window.rem_size();
        let (letters, high) = (style.font_size.to_pixels(rem), style.line_height_in_pixels(rem));
        let shape = |text: SharedString, room: Option<Pixels>| {
            let run = style.to_run(text.len());
            window.text_system().shape_text(text, letters, &[run], room, None).ok().and_then(|mut all| (!all.is_empty()).then(|| all.remove(0))).unwrap_or_default()
        };
        let by = self.by.as_ref().map(|by| {
            let small = TextStyle { font_size: em(self.by_size / orbiterm_ui::TEXT).into(), color: c("dim"), ..style.clone() };
            let shape = |by: SharedString| window.text_system().shape_line(by.clone(), small.font_size.to_pixels(rem), &[small.to_run(by.len())], None);
            let mut line = shape(by.clone());
            // A name wider than the column by itself is cut.
            if let Some(room) = room.filter(|room| *room > px(0.0) && line.width > *room + px(0.01)) {
                let end = line.index_for_x((room - shape("\u{2026}".into()).width).max(px(0.0))).unwrap_or(by.len());
                line = shape(format!("{}\u{2026}", by[..end].trim_end()).into());
            }
            (line, small.line_height_in_pixels(rem))
        });
        let space = shape("\u{a0}".into(), None).width();
        let one = shape(self.text.clone(), None);
        let whole = one.width() + by.as_ref().map_or(px(0.0), |(line, _)| space + line.width);
        if self.one_line && room.is_some_and(|room| whole > room + px(0.01)) {
            let text = self.cut(&one, room.unwrap_or_default(), &shape);
            let size = size(text.width(), high);
            return Laid { text, by: None, size };
        }
        let text = shape(self.text.clone(), room);
        let mut size = text.size(high);
        let by = by.map(|(line, by_high)| {
            let end = text.position_for_index(text.len(), high).unwrap_or_default();
            let mut at = if text.len() == 0 { end } else { end + point(space, px(0.0)) };
            if text.len() > 0 && room.is_some_and(|room| at.x + line.width > room + px(0.01)) {
                at = point(px(0.0), end.y + high);
            }
            size.width = size.width.max(at.x + line.width);
            size.height = at.y + high;
            let scale = window.scale_factor();
            let lower = text.unwrapped_layout.baseline(high, scale) - line.baseline(by_high, scale);
            (line, at + point(px(0.0), lower), by_high)
        });
        Laid { text, by, size }
    }

    /// The first line's words and "…", less letters where that has no room either.
    fn cut(&self, one: &WrappedLine, room: Pixels, shape: &impl Fn(SharedString, Option<Pixels>) -> WrappedLine) -> WrappedLine {
        let first = shape(self.text.clone(), Some(room));
        let end = first.wrap_boundaries().first().map_or(one.len(), |b| first.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix].index);
        let mut kept = self.text[..end].trim_end();
        loop {
            let line = shape(format!("{kept}\u{2026}").into(), None);
            match kept.char_indices().last() {
                Some((at, _)) if line.width() > room => kept = &kept[..at],
                _ => return line,
            }
        }
    }
}

impl Element for Why {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, ()) {
        let (it, style) = (Why { text: self.text.clone(), by: self.by.clone(), ..*self }, window.text_style());
        let id = window.request_measured_layout(Style::default(), move |known, available, window, _| {
            let room = known.width.or(match available.width {
                AvailableSpace::Definite(w) => Some(w),
                AvailableSpace::MinContent => Some(px(0.0)),
                AvailableSpace::MaxContent => None,
            });
            it.lay_out(&style, room, window).size
        });
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let style = window.text_style();
        let laid = self.lay_out(&style, Some(bounds.size.width), window);
        let high = style.line_height_in_pixels(window.rem_size());
        let _ = laid.text.paint(bounds.origin, high, TextAlign::Left, None, window, cx);
        if let Some((line, at, high)) = laid.by {
            let _ = line.paint(bounds.origin + at, high, TextAlign::Left, None, window, cx);
        }
    }
}
