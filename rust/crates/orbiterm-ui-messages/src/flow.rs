//! Words with `inline code` among them, laid out as a browser does (messages.css `.mb-ic`): the code smaller and in the page's own
//! font, on a ground of its own with 4 px clear at its two ends. A text without code is a plain `StyledText`.

use crate::marked::{Marked, Row};
use crate::u;
use gpui::*;
use orbiterm_ui::{c, ca, hand, mono};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

pub fn flow(text: SharedString, chips: Vec<Range<usize>>, marked: Option<Marked>) -> Flow {
    Flow { text, chips, marked, laid: FlowLayout::default() }
}

pub struct Flow {
    text: SharedString,
    chips: Vec<Range<usize>>,
    marked: Option<Marked>,
    laid: FlowLayout,
}

impl Flow {
    pub fn layout(&self) -> &FlowLayout {
        &self.laid
    }
}

/// Where the words were drawn, for the mouse.
#[derive(Clone, Default)]
pub struct FlowLayout(Rc<RefCell<Laid>>);

#[derive(Default)]
struct Laid {
    /// The width it was laid out for.
    room: Option<Pixels>,
    lines: Vec<Line>,
    bounds: Bounds<Pixels>,
}

struct Line {
    /// Its bytes of the text.
    range: Range<usize>,
    top: Pixels,
    height: Pixels,
    /// From its top to the letters' foot.
    base: Pixels,
    pieces: Vec<Piece>,
}

impl Line {
    /// Where the letter at this byte begins, and where the one before it ends.
    fn sides(&self, at: usize) -> (Pixels, Pixels) {
        let x = |p: &Piece| p.x + p.line.x_for_index(at - p.at);
        let after = self.pieces.iter().find(|p| at < p.at + p.line.len()).map(|p| if at <= p.at { p.x } else { x(p) });
        let before = self.pieces.iter().rev().find(|p| p.at < at).map(|p| if at > p.at + p.line.len() { p.x + p.line.width } else { x(p) });
        (after.or(before).unwrap_or_default(), before.or(after).unwrap_or_default())
    }
}

struct Piece {
    at: usize,
    x: Pixels,
    line: ShapedLine,
    chip: Option<Ends>,
}

/// Whether a chip's piece has its first letter, and its last.
#[derive(Clone, Copy)]
struct Ends {
    first: bool,
    last: bool,
}

impl FlowLayout {
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().bounds
    }

    /// The place between two letters nearest to a point.
    pub fn index_for_position(&self, at: Point<Pixels>) -> usize {
        let laid = self.0.borrow();
        let at = at - laid.bounds.origin;
        let Some(line) = laid.lines.iter().find(|l| at.y < l.top + l.height).or(laid.lines.last()) else { return 0 };
        let Some(piece) = line.pieces.iter().rev().find(|p| p.x <= at.x).or(line.pieces.first()) else { return line.range.start };
        piece.at + piece.line.closest_index_for_x((at.x - piece.x).max(px(0.0)))
    }
}

/// How the plain words and the code are written.
struct Look {
    plain: TextStyle,
    chip: TextStyle,
    pad: Pixels,
    /// What stands in the clear ends of a chip, in the two themes.
    tick: Option<ShapedLine>,
    rem: Pixels,
    scale: f32,
}

impl Look {
    fn now(window: &Window) -> Look {
        let plain = window.text_style();
        let rem = window.rem_size();
        let mut look = Look { chip: plain.clone(), plain, pad: u(4.0).to_pixels(rem), tick: None, rem, scale: window.scale_factor() };
        if hand::own() {
            // `code`, with the ticks it was written with.
            look.chip.color = c("green");
            let tick = TextStyle { color: c("txt3"), ..look.plain.clone() };
            let tick = window.text_system().shape_line("`".into(), tick.font_size.to_pixels(rem), &[tick.to_run(1)], None);
            look.pad = tick.width;
            look.tick = Some(tick);
        } else {
            look.chip = TextStyle { font_family: mono(), font_size: (look.plain.font_size.to_pixels(rem) * 0.88).into(), line_height: relative(1.4), color: c("accent-soft"), ..look.chip };
        }
        look
    }

    fn shape(&self, text: &str, chip: bool, window: &Window) -> ShapedLine {
        let style = if chip { &self.chip } else { &self.plain };
        window.text_system().shape_line(text.to_owned().into(), style.font_size.to_pixels(self.rem), &[style.to_run(text.len())], None)
    }

    fn line_height(&self, chip: bool) -> Pixels {
        if chip { &self.chip } else { &self.plain }.line_height_in_pixels(self.rem)
    }

    /// How much of a line lies over the letters' foot, and how much under it, whatever letters are in it.
    fn strut(&self, chip: bool, window: &Window) -> (Pixels, Pixels) {
        let height = self.line_height(chip);
        let above = self.shape("x", chip, window).baseline(height, self.scale);
        (above, height - above)
    }
}

/// The stretches of a line that are code, and those that aren't.
fn stretches(line: Range<usize>, chips: &[Range<usize>]) -> Vec<(Range<usize>, bool)> {
    let mut out = Vec::new();
    let mut at = line.start;
    for chip in chips.iter().filter(|r| r.start >= line.start && r.end <= line.end) {
        if at < chip.start {
            out.push((at..chip.start, false));
        }
        out.push((chip.clone(), true));
        at = chip.end;
    }
    if at < line.end {
        out.push((at..line.end, false));
    }
    out
}

/// Where the pen stands before each byte of a line written on and on: before the clear end of a chip that begins there, and after it.
struct Pen {
    before: Vec<Pixels>,
    letter: Vec<Pixels>,
}

impl Pen {
    fn over(text: &str, line: &Range<usize>, parts: &[(Range<usize>, bool)], look: &Look, window: &Window) -> Pen {
        let mut pen = Pen { before: vec![px(0.0); line.len() + 1], letter: vec![px(0.0); line.len() + 1] };
        let mut x = px(0.0);
        for (r, chip) in parts {
            let shaped = look.shape(&text[r.clone()], *chip, window);
            let from = r.start - line.start;
            pen.before[from] = x;
            x += if *chip { look.pad } else { px(0.0) };
            let mut glyphs = vec![None; r.len()];
            for g in shaped.runs.iter().flat_map(|run| &run.glyphs) {
                glyphs[g.index].get_or_insert(g.position.x);
            }
            let mut next = shaped.width;
            for i in (0..r.len()).rev() {
                next = glyphs[i].unwrap_or(next);
                pen.letter[from + i] = x + next;
                if i > 0 {
                    pen.before[from + i] = x + next;
                }
            }
            x += shaped.width + if *chip { look.pad } else { px(0.0) };
        }
        pen.before[line.len()] = x;
        pen.letter[line.len()] = x;
        pen
    }
}

/// Where a line breaks so that each row fits: at the last break a browser allows, else between two letters. Spaces hang over the end.
fn rows(text: &str, pen: &Pen, room: Option<Pixels>) -> Vec<Range<usize>> {
    let Some(room) = room else { return vec![0..text.len()] };
    let mut breaks = Vec::new();
    LineWrapper::break_indices(text, &mut breaks);
    breaks.push(text.len());
    let fits = |from: usize, to: usize| pen.before[from + text[from..to].trim_end_matches(' ').len()] - pen.before[from] <= room + px(0.01);
    let mut out = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let to = breaks.iter().copied().skip_while(|b| *b <= from).take_while(|b| fits(from, *b)).last();
        let to = to.unwrap_or_else(|| {
            let letters: Vec<usize> = text[from..].grapheme_indices(true).map(|(i, g)| from + i + g.len()).collect();
            letters.iter().copied().take_while(|b| fits(from, *b)).last().unwrap_or(letters[0])
        });
        out.push(from..to);
        from = to;
    }
    if out.is_empty() {
        out.push(0..0);
    }
    out
}

fn lay_out(text: &str, chips: &[Range<usize>], room: Option<Pixels>, look: &Look, window: &Window) -> Vec<Line> {
    let (plain, code) = (look.strut(false, window), look.strut(true, window));
    let mut lines = Vec::new();
    let mut top = px(0.0);
    let mut start = 0;
    for hard in text.split('\n') {
        let line = start..start + hard.len();
        start = line.end + 1;
        let parts = stretches(line.clone(), chips);
        let pen = Pen::over(text, &line, &parts, look, window);
        for row in rows(hard, &pen, room) {
            // Code sets its line a little further apart than plain words.
            let (mut above, mut below) = plain;
            let mut pieces = Vec::new();
            for (r, chip) in &parts {
                let (a, b) = ((r.start - line.start).max(row.start), (r.end - line.start).min(row.end));
                if a >= b {
                    continue;
                }
                if *chip {
                    (above, below) = (above.max(code.0), below.max(code.1));
                }
                let ends = Ends { first: a + line.start == r.start, last: b + line.start == r.end };
                pieces.push(Piece { at: line.start + a, x: pen.letter[a] - pen.before[row.start], line: look.shape(&hard[a..b], *chip, window), chip: chip.then_some(ends) });
            }
            lines.push(Line { range: line.start + row.start..line.start + row.end, top, height: above + below, base: above, pieces });
            top += above + below;
        }
    }
    lines
}

impl Element for Flow {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, ()) {
        let (text, chips, laid) = (self.text.clone(), self.chips.clone(), self.laid.clone());
        let look = Look::now(window);
        let id = window.request_measured_layout(Style::default(), move |known, available, window, _| {
            let room = known.width.or(match available.width {
                AvailableSpace::Definite(w) => Some(w),
                AvailableSpace::MinContent => Some(px(0.0)),
                AvailableSpace::MaxContent => None,
            });
            let mut laid = laid.0.borrow_mut();
            if laid.lines.is_empty() || laid.room != room {
                (laid.lines, laid.room) = (lay_out(&text, &chips, room, &look, window), room);
            }
            let wide = laid.lines.iter().flat_map(|l| l.pieces.last()).map(|p| p.x + p.line.width + if p.chip.is_some_and(|e| e.last) { look.pad } else { px(0.0) }).fold(px(0.0), Pixels::max);
            let high = laid.lines.last().map_or(px(0.0), |l| l.top + l.height);
            size(room.map_or(wide.ceil(), |r| wide.ceil().min(r)), high)
        });
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {
        self.laid.0.borrow_mut().bounds = bounds;
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let look = Look::now(window);
        let round = u(3.0).to_pixels(look.rem);
        let (up, down) = look.shape("x", true, window).whole_metrics(look.scale);
        let letters = look.shape("x", false, window).whole_metrics(look.scale);
        let laid = self.laid.0.borrow();
        let last = laid.lines.len().saturating_sub(1);
        let mut above = None;
        for (n, line) in laid.lines.iter().enumerate() {
            let origin = bounds.origin + point(px(0.0), line.top);
            for p in &line.pieces {
                let foot = origin + point(p.x, line.base);
                if let Some(Ends { first, last }) = p.chip.filter(|_| look.tick.is_none()) {
                    let (left, right) = (if first { look.pad } else { px(0.0) }, if last { look.pad } else { px(0.0) });
                    let (l, r) = (if first { round } else { px(0.0) }, if last { round } else { px(0.0) });
                    let ground = Bounds::new(foot - point(left, up), size(left + p.line.width + right, up + down));
                    window.paint_quad(fill(ground, ca("deep", 0.6)).corner_radii(Corners { top_left: l, bottom_left: l, top_right: r, bottom_right: r }));
                }
            }
            let row = Row { top: origin.y, height: line.height, foot: origin.y + line.base, letters };
            self.paint_marked(line, row, above, n == last, bounds, window);
            above = Some(row.foot + letters.1);
            for p in &line.pieces {
                let foot = origin + point(p.x, line.base);
                let height = look.line_height(p.chip.is_some());
                let top = foot - point(px(0.0), p.line.baseline(height, look.scale));
                let colored = self.colored(p, &look, window);
                if let Err(e) = colored.as_ref().unwrap_or(&p.line).paint(top, height, TextAlign::Left, None, window, cx) {
                    tracing::warn!("a message's words: {e}");
                }
                if let (Some(tick), Some(ends)) = (&look.tick, p.chip) {
                    for x in [ends.first.then(|| p.x - look.pad), ends.last.then_some(p.x + p.line.width)].into_iter().flatten() {
                        let _ = tick.paint(point(origin.x + x, top.y), height, TextAlign::Left, None, window, cx);
                    }
                }
            }
        }
    }
}

impl Flow {
    fn paint_marked(&self, line: &Line, row: Row, above: Option<Pixels>, last: bool, bounds: Bounds<Pixels>, window: &mut Window) {
        let Some(m) = self.marked.as_ref().filter(|m| m.range.start <= line.range.end && (m.range.end > line.range.start || m.on)) else { return };
        let goes_on = if last { m.on } else { m.range.end > line.range.end };
        let left = if m.range.start <= line.range.start { px(0.0) } else { line.sides(m.range.start).0 };
        let right = line.sides(m.range.end.min(line.range.end)).1;
        let ends = (bounds.left() + left, bounds.left() + right);
        m.paint(row, above, ends, goes_on.then_some(bounds.right()), window);
    }

    /// The piece with its selected letters in their colour, where the system has one.
    fn colored(&self, p: &Piece, look: &Look, window: &Window) -> Option<ShapedLine> {
        let m = self.marked.as_ref()?;
        let color = m.letters?;
        let (from, to) = (m.range.start.clamp(p.at, p.at + p.line.len()) - p.at, m.range.end.clamp(p.at, p.at + p.line.len()) - p.at);
        let style = if p.chip.is_some() { &look.chip } else { &look.plain };
        let run = |len: usize, color: Hsla| TextRun { color, ..style.to_run(len) };
        let runs = [run(from, style.color), run(to - from, color), run(p.line.len() - to, style.color)];
        let runs: Vec<TextRun> = runs.into_iter().filter(|r| r.len > 0).collect();
        (from < to).then(|| window.text_system().shape_line(p.line.text.clone(), style.font_size.to_pixels(look.rem), &runs, None))
    }
}
