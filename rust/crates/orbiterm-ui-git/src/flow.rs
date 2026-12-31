//! A text as a page's paragraph holds it: pieces of different fonts and sizes on one base line, broken between words, with css's
//! `letter-spacing`. GPUI's own text has one size.

use crate::look::cpx;
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{c, mono};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// One piece of it. What it doesn't say is as around it.
#[derive(Clone, Default)]
pub struct Piece {
    pub text: String,
    pub color: Option<Hsla>,
    pub weight: Option<FontWeight>,
    pub family: Option<SharedString>,
    /// Its size, in parts of the one around it.
    pub scale: Option<f32>,
}

/// Pieces of one size on one line, cut with "…" where its box is too narrow (`text_ellipsis`).
#[derive(IntoElement)]
pub struct Line(pub Vec<Piece>);

impl RenderOnce for Line {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let style = window.text_style();
        let runs = self.0.iter().map(|p| {
            let mut font = style.font();
            font.weight = p.weight.unwrap_or(font.weight);
            TextRun { len: p.text.len(), font, color: p.color.unwrap_or(style.color), background_color: None, underline: None, strikethrough: None }
        });
        let runs = runs.collect();
        StyledText::new(self.0.into_iter().map(|p| p.text).collect::<String>()).with_runs(runs)
    }
}

pub fn flow(pieces: Vec<Piece>) -> Div {
    div().min_w_0().child(Flow { pieces, spacing: 0.0 })
}

/// A text with `by` em after each of its letters.
pub fn spaced(text: String, by: f32) -> Div {
    div().min_w_0().child(Flow { pieces: vec![Piece { text, ..Piece::default() }], spacing: by })
}

/// How wide they are on one line, in the page's font.
pub fn width(pieces: &[Piece], size: Pixels, window: &Window) -> Pixels {
    let wide = |p: &Piece| {
        let mut font = font(p.family.clone().unwrap_or_else(orbiterm_ui::shape::sans));
        font.weight = p.weight.unwrap_or(font.weight);
        shape(&p.text, &font, size * p.scale.unwrap_or(1.0), black(), window).width()
    };
    pieces.iter().map(wide).fold(px(0.0), |all, w| all + w)
}

struct Flow {
    pieces: Vec<Piece>,
    spacing: f32,
}

#[derive(Clone)]
struct Set {
    /// Where it begins in the whole text, in bytes, and on one endless line.
    from: usize,
    x: Pixels,
    font: Font,
    size: Pixels,
    color: Hsla,
    line: ShapedLine,
}

#[derive(Clone)]
struct Laid {
    text: String,
    sets: Vec<Set>,
    /// After each letter.
    spacing: Pixels,
    height: Pixels,
    whole: bool,
    /// The widths it was measured in.
    rooms: Rc<RefCell<Vec<Pixels>>>,
}

fn shape(text: &str, font: &Font, size: Pixels, color: Hsla, window: &Window) -> ShapedLine {
    let run = TextRun { len: text.len(), font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.to_owned().into(), size, &[run], None)
}

/// How far under a text's top a smaller one begins whose letters stand on the same line (`align-items: baseline`): of each its
/// font, its size and the height of its line.
pub fn lower(big: (&SharedString, f32, Pixels), small: (&SharedString, f32, Pixels), window: &Window) -> Pixels {
    let base = |(family, size, high): (&SharedString, f32, Pixels)| shape("x", &font(family.clone()), cpx(size), black(), window).baseline(high, window.scale_factor());
    base(big) - base(small)
}

impl Laid {
    fn new(pieces: &[Piece], spacing: f32, window: &Window) -> Laid {
        let style = window.text_style();
        let around = style.font_size.to_pixels(window.rem_size());
        let mut laid = Laid { text: String::new(), sets: vec![], spacing: around * spacing, height: style.line_height_in_pixels(window.rem_size()), whole: style.white_space == WhiteSpace::Nowrap, rooms: Rc::default() };
        let mut x = px(0.0);
        for p in pieces.iter().filter(|p| !p.text.is_empty()) {
            let mut font = style.font();
            font.family = p.family.clone().unwrap_or(font.family);
            font.weight = p.weight.unwrap_or(font.weight);
            let (size, color) = (around * p.scale.unwrap_or(1.0), p.color.unwrap_or(style.color));
            let line = shape(&p.text, &font, size, color, window);
            let wide = line.width();
            laid.sets.push(Set { from: laid.text.len(), x, font, size, color, line });
            laid.text.push_str(&p.text);
            x += wide;
        }
        laid
    }

    /// Where a byte of the text stands on one endless line.
    fn x(&self, at: usize) -> Pixels {
        let Some(set) = self.sets.iter().rev().find(|s| s.from <= at) else { return px(0.0) };
        set.x + set.line.x_for_index(at - set.from) + self.spacing * self.text[..at].chars().count() as f32
    }

    /// Where a line may end, as for every other text.
    fn breaks(&self) -> Vec<usize> {
        let mut out = vec![];
        LineWrapper::break_indices(&self.text, &mut out);
        out.push(self.text.len());
        out
    }

    fn lines(&self, room: Option<Pixels>) -> Vec<Range<usize>> {
        let Some(room) = room.filter(|_| !self.whole).map(|r| r + px(0.1)) else { return vec![0..self.text.len()] };
        let mut out = vec![];
        let (mut start, mut last) = (0, 0);
        for at in self.breaks() {
            let end = self.text[..at].trim_end().len().max(start);
            if self.x(end) - self.x(start) > room && last > start {
                out.push(start..last);
                start = last;
            }
            // A word that is longer than a line goes on in the next one.
            while self.x(end) - self.x(start) > room {
                let from = self.text[start..].chars().next().map_or(1, char::len_utf8);
                let cut = self.text[start..end].char_indices().map(|(i, _)| start + i).take_while(|i| self.x(*i) - self.x(start) <= room).last().unwrap_or(start).max(start + from);
                out.push(start..cut);
                start = cut;
            }
            last = at;
        }
        out.push(start..self.text.len());
        out
    }

    fn width(&self) -> Pixels {
        self.x(self.text.len())
    }

    /// The pieces that are on a line.
    fn on(&self, line: &Range<usize>) -> impl Iterator<Item = (&Set, Range<usize>)> {
        let line = line.clone();
        self.sets.iter().filter_map(move |s| {
            let part = s.from.max(line.start)..(s.from + s.line.text.len()).min(line.end);
            (part.start < part.end).then_some((s, part))
        })
    }
}

impl Element for Flow {
    type RequestLayoutState = Laid;
    /// Its lines, each noted as a text that can be selected.
    type PrepaintState = Vec<(Range<usize>, Option<NotedLine>)>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, Laid) {
        let laid = Laid::new(&self.pieces, self.spacing, window);
        let (mut style, l) = (Style::default(), laid.clone());
        style.min_size.width = px(0.0).into();
        style.flex_shrink = 1.0;
        let id = window.request_measured_layout(style, move |known, available, _, _| {
            let room = known.width.or(if let AvailableSpace::Definite(w) = available.width { Some(w) } else { None });
            l.rooms.borrow_mut().extend(room);
            let lines = l.lines(room).len();
            size(known.width.unwrap_or_else(|| room.map_or(l.width(), |r| l.width().min(r))), l.height * lines as f32)
        });
        (id, laid)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, laid: &mut Laid, window: &mut Window, _: &mut App) -> Self::PrepaintState {
        // A place on the screen is rounded: its lines are those of the room it was measured in.
        let wide = bounds.size.width;
        let off = |room: &Pixels| f32::from((*room - wide).abs());
        let room = laid.rooms.borrow().iter().copied().filter(|r| off(r) < 1.0).min_by(|a, b| off(a).total_cmp(&off(b)));
        let lines = laid.lines(Some(room.unwrap_or(wide + px(0.6))));
        let noting = window.is_noting_text();
        let note = |(i, line): (usize, Range<usize>)| {
            let noted = noting.then(|| {
                let text = &laid.text[line.clone()];
                let rooms: Vec<Pixels> = text.char_indices().map(|(i, ch)| laid.x(line.start + i + ch.len_utf8()) - laid.x(line.start + i)).collect();
                let first = laid.sets.first()?;
                let at = Bounds::new(bounds.origin + point(px(0.0), laid.height * i as f32), size(bounds.size.width, laid.height));
                window.note_line(&text.to_owned().into(), shape(text, &first.font, first.size, first.color, window), &rooms, laid.height, at)
            });
            (line, noted.flatten())
        };
        lines.into_iter().enumerate().map(note).collect()
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, laid: &mut Laid, lines: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        let style = window.text_style();
        let scale = window.scale_factor();
        let base = shape("x", &style.font(), style.font_size.to_pixels(window.rem_size()), style.color, window).baseline(laid.height, scale);
        for (i, (line, noted)) in lines.iter().enumerate() {
            let top = bounds.top() + laid.height * i as f32;
            if let Some(noted) = noted {
                noted.paint_selection(window);
            }
            for (set, part) in laid.on(line) {
                // Letters set apart are placed one by one.
                let ends = laid.text[part.clone()].char_indices().map(|(i, ch)| part.start + i + ch.len_utf8()).filter(|e| laid.spacing != px(0.0) || *e == part.end);
                let mut from = part.start;
                for end in ends.collect::<Vec<_>>() {
                    let piece = shape(&laid.text[from..end], &set.font, set.size, set.color, window);
                    let piece = noted.iter().fold(piece, |p, noted| noted.colored(p, from - line.start, window));
                    let at = point(bounds.left() + laid.x(from) - laid.x(line.start), top + base - piece.baseline(laid.height, scale));
                    let _ = piece.paint(at, laid.height, TextAlign::Left, None, window, cx);
                    from = end;
                }
            }
        }
    }
}

/// A path on one line, in the code's font among other text; where it is too long it loses its beginning.
pub fn tail(path: String) -> Div {
    div().min_w_0().child(Tail(path))
}

struct Tail(String);

impl Element for Tail {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let code = Font { family: mono(), weight: FontWeight::NORMAL, ..style.font() };
        let path = |text: &str, window: &Window| shape(text, &code, size * 0.92, c("txt2"), window);
        let dots = shape("\u{2026}", &style.font(), size, style.color, window);
        let (height, room) = (window.line_height(), bounds.size.width);
        let whole = path(&self.0, window);
        let (line, cut) = if whole.width() <= room + px(0.5) {
            (whole, false)
        } else {
            let over = whole.width() - (room - dots.width());
            let from = self.0.char_indices().map(|(i, _)| i).find(|i| whole.x_for_index(*i) >= over).unwrap_or(self.0.len());
            (path(&self.0[from..], window), true)
        };
        let base = dots.baseline(height, window.scale_factor());
        let left = if cut { bounds.right() - line.width() } else { bounds.left() };
        let _ = line.paint(point(left, bounds.top() + base - line.baseline(height, window.scale_factor())), height, TextAlign::Left, None, window, cx);
        if cut {
            let _ = dots.paint(point(left - dots.width(), bounds.top()), height, TextAlign::Left, None, window, cx);
        }
    }
}
