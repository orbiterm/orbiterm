//! A line of the diff as it is drawn: its colours, what is marked and selected in it, the colours a style sheet names.
use super::*;

/// A line made ready to draw.
pub(super) struct Shown {
    pub(super) text: SharedString,
    pub(super) styles: Vec<(Range<usize>, HighlightStyle)>,
    /// Where a byte of the drawn text comes from: (drawn, own), at each place the two run apart.
    pub(super) map: Vec<(usize, usize)>,
    /// The columns its text starts at: a long line wraps under its own indent.
    pub(super) indent: usize,
    /// What is marked or selected of the indent: its columns.
    pub(super) lead: Vec<(Range<usize>, Wash)>,
    /// The same of the drawn text.
    pub(super) washes: Vec<(Range<usize>, Wash)>,
    /// The colours a style sheet names, each at its place in the drawn text.
    pub(super) swatches: Vec<(usize, Hsla)>,
}

/// What lies under a part of a line. As css does it, a mark is as high as the letters, the selection as the line.
#[derive(Clone, Copy)]
pub(super) enum Wash {
    Mark(Hsla),
    Selected,
}

/// The room a swatch has in the text: its box and the space around it. The line may be broken behind it.
const SWATCH: &str = "\u{A0}\u{A0}\u{200B}";

/// The text drawn for a line, from behind its indent: tabs are spaces, a colour has room for its box.
pub(super) fn drawn(own: &str, css: bool) -> (String, Vec<(usize, usize)>, Vec<(usize, Hsla)>) {
    let (mut col, cut) = leading(own);
    let mut text = String::with_capacity(own.len() + 8);
    let (mut map, mut boxes) = (vec![(0, cut)], vec![]);
    let swatches = if css { highlight::swatches(own) } else { vec![] };
    for (i, ch) in own[cut..].char_indices().map(|(i, ch)| (i + cut, ch)) {
        if let Some((_, color)) = swatches.iter().find(|(at, _)| *at == i) {
            boxes.push((text.len(), *color));
            text.push_str(SWATCH);
            map.push((text.len(), i));
        }
        if ch == '\t' {
            let n = 4 - col % 4;
            text.extend(std::iter::repeat_n(' ', n));
            col += n;
            map.push((text.len(), i + 1));
        } else {
            text.push(ch);
            col += 1;
        }
    }
    (text, map, boxes)
}

/// `mark`: the colour behind the changed words; `ink`: what the selected letters turn into.
pub(super) fn lay(own: &str, runs: Option<&Vec<Run>>, marks: &[Mark], mark: Option<Hsla>, sel: Option<Range<usize>>, ink: Option<Hsla>, css: bool) -> Shown {
    let (indent, cut) = leading(own);
    let (text, map, swatches) = drawn(own, css);
    let to = |at: usize| {
        let (shown, from) = map.iter().rev().find(|(_, o)| *o <= at).copied().unwrap_or((0, cut));
        (shown + at.saturating_sub(from)).min(text.len())
    };
    let span = |r: &Range<usize>| to(r.start.max(cut))..to(r.end.max(cut));
    let better = runs.and_then(|runs| highlight::better(own, runs));
    let syntax = runs.into_iter().flatten().map(|(r, k)| (span(r), if *k == Kind::Comment { better.unwrap_or(highlight::style(*k)) } else { highlight::style(*k) })).filter(|(r, _)| !r.is_empty());
    let inked = sel.as_ref().zip(ink).map(|(r, color)| (span(r), HighlightStyle { color: Some(color), ..Default::default() })).filter(|(r, _)| !r.is_empty());
    let styles = combine_highlights(syntax, inked).collect();
    let (mut lead, mut washes) = (vec![], vec![]);
    let mut wash = |own_range: Range<usize>, wash: Wash| {
        let column = |at: usize| leading(&own[..at.min(cut)]).0;
        if own_range.start < cut && !own_range.is_empty() {
            lead.push((column(own_range.start)..column(own_range.end), wash));
        }
        let r = span(&own_range);
        if !r.is_empty() {
            washes.push((r, wash));
        }
    };
    if let Some(color) = mark {
        for (s, e) in marks {
            wash(*s..*e, Wash::Mark(color));
        }
    }
    if let Some(s) = sel {
        wash(s, Wash::Selected);
    }
    Shown { text: text.into(), styles, map, indent, lead, washes, swatches }
}

/// How far down a line its letters' box begins, and how high it is.
fn letters(line: &LineLayout, line_h: Pixels, window: &Window) -> (Pixels, Pixels) {
    let (ascent, descent) = line.whole_metrics(window.scale_factor());
    (line.baseline(line_h, window.scale_factor()) - ascent, ascent + descent)
}

impl Wash {
    fn paint(self, at: Bounds<Pixels>, letters: (Pixels, Pixels), window: &mut Window) {
        let (at, color) = match self {
            Wash::Mark(color) => (Bounds::new(at.origin + point(px(0.0), letters.0), size(at.size.width, letters.1)), color),
            Wash::Selected => (at, orbiterm_ui::select::colors(window).0),
        };
        window.paint_quad(fill(at, color));
    }
}

/// What lies under a line's text, whose indent is `indent` wide: goes before it, and is painted when that has its place.
pub(super) fn under_text(layout: TextLayout, lead: Vec<(Range<usize>, Wash)>, washes: Vec<(Range<usize>, Wash)>, indent: f32, ch: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let Some(line) = layout.line_layout_for_index(0) else { return };
            let (at, line_h) = (layout.bounds().origin, layout.line_height());
            let letters = letters(&line.unwrapped_layout, line_h, window);
            for (cols, wash) in lead {
                let left = at.x + px(cols.start as f32 * ch - indent);
                wash.paint(Bounds::new(point(left, at.y), size(px(cols.len() as f32 * ch), line_h)), letters, window);
            }
            let text = &line.unwrapped_layout;
            let mut starts = vec![0];
            starts.extend(line.wrap_boundaries.iter().map(|b| text.runs[b.run_ix].glyphs[b.glyph_ix].index));
            for (row, start) in starts.iter().enumerate() {
                let end = starts.get(row + 1).copied().unwrap_or(text.len);
                for (part, wash) in &washes {
                    let (from, to) = (part.start.max(*start), part.end.min(end));
                    if from < to {
                        let x = |ix: usize| text.x_for_index(ix) - text.x_for_index(*start);
                        wash.paint(Bounds::new(at + point(x(from), line_h * row), size(x(to) - x(from), line_h)), letters, window);
                    }
                }
            }
        },
    )
    .absolute()
}

/// What goes over a line's text once that has its place: the boxes of its colours, and the blame behind its end.
pub(super) fn over_text(layout: TextLayout, swatches: Vec<(usize, Hsla)>, blame: Option<SharedString>, em: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            let line_h = layout.line_height();
            let base = layout.line_layout_for_index(0).map_or(px(0.0), |line| line.unwrapped_layout.baseline(line_h, window.scale_factor()));
            for (at, color) in swatches {
                let Some(p) = layout.position_for_index(at) else { continue };
                let square = Bounds::new(p + point(px(0.2 * em), base - px(0.78 * em)), size(px(0.8 * em), px(0.8 * em)));
                window.paint_quad(quad(square, px(0.0), color, px(0.1 * em), rgb(0xeeeeee), BorderStyle::Solid));
            }
            if let (Some(text), Some(end)) = (blame, layout.position_for_index(layout.len())) {
                let run = TextRun { len: text.len(), font: gpui::font(look::code_font()), color: ca("a7", 0.45), background_color: None, underline: None, strikethrough: None };
                let line = window.text_system().shape_line(text, px(em), &[run], None);
                let _ = line.paint(end + point(px(3.0 * em), px(0.0)), line_h, TextAlign::Left, None, window, cx);
            }
        },
    )
    .absolute()
}

