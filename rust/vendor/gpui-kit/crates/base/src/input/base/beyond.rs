//! ORBITERM: an editor whose page draws something over the right of its text (a minimap), and whose text goes as far and comes into
//! view as Monaco's does; and what such a page reads of it.

use std::{ops::Range, rc::Rc};

use gpui::{Context, Corners, LineLayout, Path, PathBuilder, Pixels, Point, ShapedLine, point, px};

use super::{InputModeKind, cursor::CursorSelection, state::InputBaseState};

/// Room at the edges of an editor's text, besides its paddings. Its last line can be scrolled up to the top.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Beyond {
    /// How wide what lies over the text at the right is: the text is cut off there.
    pub right: Pixels,
    /// What is free after the longest row, where rows don't wrap.
    pub after: Pixels,
    /// What stays in view before the cursor there.
    pub before: Pixels,
    /// How many rows stay in view above and below the cursor when it is moved with the keys; a click moves nothing but to bring the
    /// whole row in.
    pub rows: f32,
    /// How wide the room between the line numbers and the text is; all of it folds the line's block.
    pub gutter: Pixels,
    /// How round the outer corners of what is selected are.
    pub round: Pixels,
    /// One of the page's pixels: the line numbers' column, what is lit in the text and the cursors stand on whole ones of them.
    pub css: Pixels,
    /// How wide a cursor between two letters is: as high as its row, and one of the page's pixels into the letter before it.
    pub caret: Pixels,
    /// How wide the room is that `RoomsOf` asks for.
    pub room: Pixels,
}

/// The places of a line (its bytes) before which there is room for something the page draws there. Where rows wrap it counts as a letter.
pub type RoomsOf = Rc<dyn Fn(&str) -> Vec<usize>>;

/// Moves a row's letters on for the rooms before them.
pub(super) fn leave_rooms(line: &mut ShapedLine, rooms: &[usize], wide: Pixels) {
    if rooms.is_empty() {
        return;
    }
    let mut layout: LineLayout = (***line).clone();
    let on = |index: usize| wide * rooms.partition_point(|at| *at <= index) as f32;
    for glyph in layout.runs.iter_mut().flat_map(|run| &mut run.glyphs) {
        glyph.position.x += on(glyph.index);
    }
    layout.width += wide * rooms.len() as f32;
    **line = std::sync::Arc::new(layout);
}

impl Beyond {
    pub(super) fn whole(&self, v: Pixels) -> Pixels {
        self.css * (v / self.css).round()
    }

    /// A cursor's left edge and width at this distance from where the text begins.
    pub(super) fn cursor(&self, x: Pixels) -> (Pixels, Pixels) {
        let x = self.whole(x);
        if x < self.css { (x, self.css * 2.) } else { (x - self.css, self.caret) }
    }

    /// The parts of a range in their rows: where they begin and how wide they are, each in whole pixels.
    pub(super) fn snap(&self, rows: &mut [Corners<Point<Pixels>>]) {
        for row in rows {
            let left = self.whole(row.top_left.x);
            let right = left + self.whole(row.top_right.x - row.top_left.x);
            (row.top_left.x, row.bottom_left.x, row.top_right.x, row.bottom_right.x) = (left, left, right, right);
        }
    }
}

/// An outline drawn clockwise with its outer corners round.
pub(super) fn rounded(mut points: Vec<Point<Pixels>>, by: Pixels) -> Option<Path> {
    points.dedup();
    if points.first() == points.last() {
        points.pop();
    }
    let n = points.len();
    let mut path = PathBuilder::fill();
    for (i, at) in points.iter().enumerate() {
        let (from, to) = (points[(i + n - 1) % n], points[(i + 1) % n]);
        let way = |a: Point<Pixels>, b: Point<Pixels>| {
            let (x, y) = (f32::from(b.x - a.x), f32::from(b.y - a.y));
            let long = x.hypot(y).max(f32::EPSILON);
            (x / long, y / long, long)
        };
        let (into, out) = (way(from, *at), way(*at, to));
        let r = if into.0 * out.1 - into.1 * out.0 > 0. { f32::from(by).min(into.2 / 2.).min(out.2 / 2.) } else { 0. };
        let (start, end) = (*at - point(px(into.0 * r), px(into.1 * r)), *at + point(px(out.0 * r), px(out.1 * r)));
        if i == 0 { path.move_to(start) } else { path.line_to(start) }
        path.curve_to(end, *at);
    }
    path.close();
    path.build().ok()
}

impl<M: InputModeKind> InputBaseState<M> {
    /// Like [`Self::set_editor_style`], this does not notify.
    pub fn set_beyond(&mut self, beyond: Option<Beyond>) {
        self.beyond = beyond;
    }

    /// Set before the text is.
    pub fn set_rooms(&mut self, rooms: RoomsOf) {
        self.rooms = Some(rooms);
    }

    /// Every selection, the active one first.
    pub fn selected_ranges(&self) -> Vec<Range<usize>> {
        self.selections.iter().map(|s| s.start..s.end).collect()
    }

    /// Selects each of these places, the first as the active one.
    pub fn select_places(&mut self, places: Vec<Range<usize>>, cx: &mut Context<Self>) {
        let mut places = places.into_iter();
        let Some(first) = places.next() else { return };
        self.set_selected_range(first, cx);
        for place in places {
            let id = self.selections.generate_id();
            self.selections.add(CursorSelection::new(id, place.start, place.end));
        }
        self.selections.merge_overlapping();
        cx.notify();
    }

    /// Where every cursor is, the active one first.
    pub fn cursors(&self) -> Vec<usize> {
        self.selections.iter().map(|s| s.cursor_offset()).collect()
    }

    /// Whether a space at this place is marked: under a minimap only in what is selected.
    pub(super) fn whitespace_shown(&self, at: usize) -> bool {
        self.beyond.is_none() || self.selections.iter().any(|s| (s.start..s.end).contains(&at))
    }

    /// How many columns a tab goes on for; 0: as far as the system's shaper takes it, in a field that is no editor.
    pub(super) fn tab_columns(&self) -> usize {
        if cfg!(target_os = "macos") && !self.is_code_editor() { 0 } else { self.mode.tab_size().tab_size }
    }

    /// Changes with each edit of the text.
    pub fn revision(&self) -> u64 {
        self.document_revision
    }

    /// How wide the longest row is, with its gutter and what is free after it, as it was laid out last.
    pub fn row_width(&self) -> Pixels {
        self.scroll_size.width + self.editor_paddings.right - self.beyond.map_or(px(0.), |b| b.right)
    }

    /// The room under the last line that lets it go up to the top.
    pub(super) fn beyond_bottom(&self, height: Pixels, line_height: Pixels) -> Option<Pixels> {
        self.beyond.map(|_| (height + self.editor_paddings.top - line_height).max(px(0.)))
    }

    /// Text that is scrolled up is drawn in the padding above it, too.
    pub(super) fn beyond_top(&self) -> f64 {
        self.beyond.map_or(0., |_| f64::from(f32::from(self.editor_paddings.top)))
    }

    /// `row`: the longest one with the gutter.
    pub(super) fn beyond_width(&self, row: Pixels) -> Option<Pixels> {
        self.beyond.map(|b| if self.soft_wrap { row } else { row + b.after + b.right - self.editor_paddings.right })
    }

    /// The scroll offset that has the cursor's row in view.
    pub(super) fn beyond_reveal(&self, offset: f64, row_top: f64, line_height: f64, height: f64) -> Option<f64> {
        let (beyond, padding) = (self.beyond?, self.beyond_top());
        let rows = if self.pressed { 0. } else { f64::from(beyond.rows).min((height + padding) / line_height / 2.) };
        let most = height - (rows + 1.) * line_height - row_top;
        Some(offset.min(most).max(rows * line_height - padding - row_top).min(0.))
    }
}
