//! ORBITERM: the text in the boxes that say so can be selected with the mouse. While a window lets it, these texts and the
//! boxes around them are noted in the frame as they get their places. Who does the selecting (the kit's `select.rs`)
//! finds out from these what lies where, and says which parts are painted as selected.

use crate::{
    App, Bounds, CursorStyle, DecorationRun, EntityId, FocusHandle, FocusId, HitboxId, Hsla,
    LineLayout, Pixels, Point, ShapedLine, SharedString, TextAlign, TextLayout, TextLayoutInner,
    Window, WrappedLine, WrappedLineLayout, fill, point, px, size,
};
use collections::FxHashMap;
use smallvec::SmallVec;
use std::{
    hash::{Hash, Hasher},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

/// Which text it is, from one frame to the next: the how manieth of its view, or of its row in a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextKey {
    /// The view it is drawn by.
    pub view: EntityId,
    /// The list it is in, 0 outside of one.
    pub list: u64,
    /// The row of that list.
    pub row: usize,
    /// Its number in the view or the row.
    pub nth: u32,
}

/// A text of the frame.
#[derive(Clone)]
pub struct NotedText {
    /// Which one it is.
    pub key: TextKey,
    /// All of it, also what is cut off where it is shown.
    pub text: SharedString,
    layout: TextLayout,
    align: TextAlign,
    /// What can be seen of it.
    pub seen: Bounds<Pixels>,
}

/// An element with text in it, or one that keeps a press for itself. The boxes inside stand directly in front of it.
#[derive(Clone)]
struct TextBox {
    seen: Bounds<Pixels>,
    /// With what sticks out of it.
    reach: Bounds<Pixels>,
    texts: Range<usize>,
    first: usize,
    /// Its text can be selected.
    on: bool,
    /// It keeps a press for itself.
    pressed: bool,
    clicked: bool,
    scrolls: bool,
    hitbox: Option<HitboxId>,
    focus: Option<FocusId>,
}

/// The texts of a frame that can be selected, in the order they are drawn.
#[derive(Default)]
pub struct NotedTexts {
    texts: Vec<NotedText>,
    boxes: Vec<TextBox>,
}

pub(crate) type NotedIndex = (usize, usize);

/// The selection as it is painted.
pub struct TextSelection {
    /// The selected bytes of each text, counted in what is shown of it.
    pub parts: FxHashMap<TextKey, Range<usize>>,
    /// The colour behind it.
    pub color: Hsla,
    /// The colour of its letters, if it isn't their own.
    pub text: Option<Hsla>,
}

/// What a press at a place means for the selection.
pub enum TextPress {
    /// Nothing: something else is pressed there.
    Leave,
    /// It goes away, and none begins.
    Clear,
    /// One can begin at this byte of this text (its place in `NotedTexts`).
    Start {
        /// The text's place in `NotedTexts`.
        text: usize,
        /// The byte in what is shown of it.
        at: usize,
        /// The press is on the letters, not beside them.
        inside: bool,
        /// Something there takes clicks: a few pixels of moving are none yet.
        clicked: bool,
    },
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Noting {
    /// The window doesn't let its text be selected, or nothing is being placed now.
    #[default]
    No,
    /// Where nobody says that the text can be selected, or somebody that it can't.
    Off,
    On,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct TextScope {
    list: u64,
    row: usize,
    nth: u32,
}

type Settle = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Default)]
pub(crate) struct TextSelectState {
    settle: Option<Settle>,
    settling: bool,
    noting: Noting,
    scope: TextScope,
    shown: Option<Rc<TextSelection>>,
    pub(crate) dragged: bool,
}

/// What `begin_text_box` hands to `end_text_box`.
pub(crate) struct OpenBox {
    from: NotedIndex,
    before: Noting,
    on: bool,
    pressed: bool,
}

/// What an element tells of itself when its box is done.
pub(crate) struct BoxTraits {
    pub clicked: bool,
    pub scrolls: bool,
    pub hitbox: Option<HitboxId>,
    pub focus: Option<FocusId>,
}

/// A row of a text on the screen: its bytes, and the two ends it goes from and to in the line that was shaped.
struct Row<'a> {
    line: &'a LineLayout,
    /// Where the line begins in the text.
    start: usize,
    from: (usize, Pixels),
    to: (usize, Pixels),
    left: Pixels,
    width: Pixels,
    top: Pixels,
    /// The next row belongs to the same line.
    wraps: bool,
}

impl Row<'_> {
    fn right(&self) -> Pixels {
        self.left + self.width
    }

    fn x_of(&self, at: usize) -> Pixels {
        if at <= self.start + self.from.0 {
            self.left
        } else if at >= self.start + self.to.0 {
            self.right()
        } else {
            self.left + self.line.x_for_index(at - self.start) - self.from.1
        }
    }

    /// The byte whose left edge is nearest to `x`.
    fn index_at(&self, x: Pixels) -> usize {
        let x = x - self.left + self.from.1;
        let mut near = (self.from.0, self.from.1);
        let glyphs = self.line.runs.iter().flat_map(|run| run.glyphs.iter());
        let ends = glyphs
            .filter(|glyph| glyph.index > self.from.0 && glyph.index < self.to.0)
            .map(|glyph| (glyph.index, glyph.position.x))
            .chain([self.to]);
        for end in ends {
            if (end.1 - x).abs() <= (near.1 - x).abs() {
                near = end;
            }
        }
        self.start + near.0
    }
}

impl TextLayoutInner {
    fn rows<'a>(&'a self, align: TextAlign, mut each: impl FnMut(Row<'a>)) {
        let Some(bounds) = self.bounds else {
            return;
        };
        let mut top = bounds.top();
        let mut start = 0;
        for line in &self.lines {
            let shaped: &LineLayout = &line.unwrapped_layout;
            let mut from = (0, px(0.));
            for row in 0..=line.wrap_boundaries.len() {
                let to = line
                    .wrap_boundaries
                    .get(row)
                    .map_or((shaped.len, shaped.width), |end| {
                        let glyph = &shaped.runs[end.run_ix].glyphs[end.glyph_ix];
                        (glyph.index, glyph.position.x)
                    });
                let width = to.1 - from.1 - line.hanging(row);
                let space = bounds.size.width - width;
                let left = bounds.left()
                    + match align {
                        TextAlign::Left => px(0.),
                        TextAlign::Center => space / 2.,
                        TextAlign::Right => space,
                    };
                each(Row {
                    line: shaped,
                    start,
                    from,
                    to,
                    left,
                    width,
                    top,
                    wraps: row < line.wrap_boundaries.len(),
                });
                from = to;
                top += self.line_height;
            }
            start += line.len() + 1;
        }
    }

    fn shown_len(&self) -> usize {
        self.lines.iter().map(|line| line.len() + 1).sum::<usize>().saturating_sub(1)
    }
}

impl NotedText {
    /// What is shown of it.
    pub fn shown(&self) -> String {
        self.layout.text()
    }

    /// How many bytes of it are shown.
    pub fn shown_len(&self) -> usize {
        self.layout.0.borrow().as_ref().map_or(0, |inner| inner.shown_len())
    }

    /// The byte nearest to a place. Above the text the Mac takes its beginning and below it its end, as WebKit does.
    pub fn index_at(&self, at: Point<Pixels>) -> usize {
        let inner = self.layout.0.borrow();
        let Some(inner) = inner.as_ref() else {
            return 0;
        };
        if cfg!(target_os = "macos") {
            let bounds = inner.bounds.unwrap_or_default();
            if at.y < bounds.top() {
                return 0;
            } else if at.y >= bounds.bottom() {
                return inner.shown_len();
            }
        }
        let mut found = None;
        inner.rows(self.align, |row| {
            if found.is_none() || at.y >= row.top {
                found = Some(row.index_at(at.x));
            }
        });
        found.unwrap_or(0)
    }

    fn has_letters_at(&self, at: Point<Pixels>) -> bool {
        let mut has = false;
        if self.seen.contains(&at)
            && let Some(inner) = self.layout.0.borrow().as_ref()
        {
            inner.rows(self.align, |row| {
                has |= at.y >= row.top
                    && at.y < row.top + inner.line_height
                    && at.x >= row.left
                    && at.x < row.right();
            });
        }
        has
    }

    /// The byte of the whole text that stands at this one of what is shown, which may be cut and end in "…".
    pub fn whole_index(&self, at: usize) -> usize {
        let inner = self.layout.0.borrow();
        let Some(inner) = inner.as_ref() else {
            return 0;
        };
        let shown = inner.lines.iter().flat_map(|line| line.text.bytes().chain([b'\n']));
        let same = shown.zip(self.text.bytes()).take_while(|(a, b)| a == b).count();
        let behind = inner.shown_len().saturating_sub(at);
        let whole = if at <= same { at } else { self.text.len().saturating_sub(behind) };
        floor_boundary(&self.text, whole)
    }
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

impl NotedTexts {
    pub(crate) fn clear(&mut self) {
        self.texts.clear();
        self.boxes.clear();
    }

    pub(crate) fn index(&self) -> NotedIndex {
        (self.texts.len(), self.boxes.len())
    }

    pub(crate) fn truncate(&mut self, to: NotedIndex) {
        self.texts.truncate(to.0);
        self.boxes.truncate(to.1);
    }

    /// Takes over what a view that isn't drawn anew has noted in the last frame.
    pub(crate) fn reuse(&mut self, last: &Self, from: NotedIndex, to: NotedIndex) {
        let (texts, boxes) = self.index();
        self.texts.extend_from_slice(&last.texts[from.0..to.0]);
        self.boxes.extend(last.boxes[from.1..to.1].iter().map(|b| TextBox {
            texts: b.texts.start - from.0 + texts..b.texts.end - from.0 + texts,
            first: b.first - from.1 + boxes,
            ..b.clone()
        }));
    }

    /// The texts, in the order they are drawn.
    pub fn all(&self) -> &[NotedText] {
        &self.texts
    }

    /// The boxes a place lies in, the innermost last.
    fn path(&self, at: Point<Pixels>) -> SmallVec<[usize; 24]> {
        let found = self.under(0, self.boxes.len(), at);
        let mut path = found.map(|(_, path)| path).unwrap_or_default();
        path.reverse();
        path
    }

    /// The box under a point among some, then those around it, and whether the mouse feels it. What is drawn last lies on top,
    /// but a layer over the page hides nothing where it is empty: of such the one counts whose text is nearer.
    fn under(
        &self,
        first: usize,
        mut end: usize,
        at: Point<Pixels>,
    ) -> Option<(bool, SmallVec<[usize; 24]>)> {
        let mut best: Option<(bool, SmallVec<[usize; 24]>)> = None;
        while end > first {
            let ix = end - 1;
            let it = &self.boxes[ix];
            end = it.first;
            if !it.reach.contains(&at) {
                continue;
            }
            let inside = it.seen.contains(&at);
            let itself = || (inside && (it.on || it.hitbox.is_some())).then(|| (false, SmallVec::new()));
            let Some((mut felt, mut path)) = self.under(it.first, ix, at).or_else(itself) else {
                continue;
            };
            path.push(ix);
            felt |= inside && it.hitbox.is_some();
            felt |= self.texts[it.texts.clone()].iter().any(|text| text.seen.contains(&at));
            if felt {
                return Some((true, path));
            }
            if best.as_ref().is_none_or(|best| self.far(path[0], at) < self.far(best.1[0], at)) {
                best = Some((false, path));
            }
        }
        best
    }

    /// How far the nearest text of a box is.
    fn far(&self, ix: usize, at: Point<Pixels>) -> f32 {
        let texts = self.texts[self.boxes[ix].texts.clone()].iter();
        let far = texts.map(|text| {
            let nearest = at.clamp(&text.seen.origin, &text.seen.bottom_right());
            (at - nearest).magnitude() as f32
        });
        far.fold(f32::MAX, f32::min)
    }

    /// The texts that can be selected together with this one: those of the outermost box whose text can be.
    pub fn together(&self, text: usize) -> Range<usize> {
        let mut around = self.boxes.iter().rev().filter(|it| it.on).map(|it| it.texts.clone());
        around.find(|texts| texts.contains(&text)).unwrap_or(text..text + 1)
    }

    /// The same at a place. None: nothing can be selected there.
    fn together_at(&self, at: Point<Pixels>) -> Option<Range<usize>> {
        let path = self.path(at);
        path.iter().map(|ix| &self.boxes[*ix]).find(|it| it.on).map(|it| it.texts.clone())
    }

    /// The text at a place, or beside it in the same box, and the nearest byte in it.
    pub fn nearest(&self, at: Point<Pixels>) -> Option<(usize, usize)> {
        self.nearest_in(self.together_at(at)?, at)
    }

    /// The one of these texts that is nearest to a place, looked for in the innermost box first, and the byte in it.
    pub fn nearest_in(&self, these: Range<usize>, at: Point<Pixels>) -> Option<(usize, usize)> {
        let path = self.path(at);
        let boxes = path.iter().rev().map(|ix| self.boxes[*ix].texts.clone());
        boxes
            .filter(|texts| these.start <= texts.start && texts.end <= these.end)
            .chain([these.clone()])
            .find_map(|texts| self.nearest_of(texts, at))
    }

    fn nearest_of(&self, texts: Range<usize>, at: Point<Pixels>) -> Option<(usize, usize)> {
        let beyond = |from: Pixels, to: Pixels, at: Pixels| (from - at).max(at - to).max(px(0.));
        let seen = || {
            let first = texts.start;
            let some = self.texts[texts.clone()].iter().enumerate();
            some.filter(|(_, text)| !text.seen.is_empty())
                .map(move |(ix, text)| (first + ix, text, beyond(text.seen.top(), text.seen.bottom(), at.y)))
        };
        // The row first, then the text in it.
        let row = seen().map(|(_, _, y)| y).min_by(|a, b| a.0.total_cmp(&b.0))?;
        let (ix, text, _) = seen()
            .filter(|(_, text, y)| *y <= row + if row > px(0.) { text.seen.size.height / 2. } else { px(0.) })
            .min_by(|a, b| {
                let x = |text: &NotedText| beyond(text.seen.left(), text.seen.right(), at.x).0;
                x(a.1).total_cmp(&x(b.1))
            })?;
        Some((ix, text.index_at(at)))
    }
}

impl TextLayout {
    /// Notes where this text is, for selecting it.
    pub(crate) fn note(&self, text: &SharedString, window: &mut Window) {
        let key = window.note_text(text, self);
        if let Some(inner) = self.0.borrow_mut().as_mut() {
            inner.key = key;
        }
    }

    /// The bytes of it that are painted as selected.
    pub(crate) fn selected(&self, window: &Window) -> Option<(Range<usize>, Rc<TextSelection>)> {
        let selection = window.text_select.shown.as_ref()?;
        let key = self.0.borrow().as_ref()?.key?;
        Some((selection.parts.get(&key)?.clone(), selection.clone()))
    }

    /// The colour behind the selected bytes: in WebKit as high as the letters and joined from row to row, in Chromium as
    /// high as the row and a space wider where the selection goes on in the next one.
    pub(crate) fn paint_selection(&self, part: &Range<usize>, color: Hsla, window: &mut Window) {
        let inner = self.0.borrow();
        let Some(inner) = inner.as_ref() else {
            return;
        };
        let align = window.text_style().text_align;
        let scale = window.scale_factor();
        let mut above = None;
        inner.rows(align, |row| {
            let (ascent, descent) = row.line.whole_metrics(scale);
            let baseline = row.top + row.line.baseline(inner.line_height, scale);
            let (mut top, mut bottom) = (above.unwrap_or(baseline - ascent), baseline + descent);
            above = Some(bottom);
            let (from, to) = (row.start + row.from.0, row.start + row.to.0);
            if part.start >= to.max(from + 1) || part.end <= from {
                return;
            }
            let (left, mut right) = (row.x_of(part.start), row.x_of(part.end));
            if !cfg!(target_os = "macos") {
                (top, bottom) = (row.top, row.top + inner.line_height);
                if part.end > to || (row.wraps && part.end == to) {
                    right += row.line.font_size * 0.25;
                }
            }
            if right > left {
                let at = Bounds::new(point(left, top), size(right - left, bottom - top));
                window.paint_quad(fill(at, color));
            }
        });
    }
}

/// The letters of an element that draws them itself, noted for selecting them (`Window::note_line`).
pub struct NotedLine(TextLayout);

impl NotedLine {
    /// Paints what is selected of it, before the letters.
    pub fn paint_selection(&self, window: &mut Window) {
        if let Some((part, selection)) = self.0.selected(window) {
            self.0.paint_selection(&part, selection.color, window);
        }
    }

    /// A piece of it that begins at this byte, its selected letters in the colour that such ones have.
    pub fn colored(&self, mut piece: ShapedLine, start: usize, window: &Window) -> ShapedLine {
        if let Some((part, selection)) = self.0.selected(window)
            && let Some(color) = selection.text
        {
            let part = part.start.saturating_sub(start)..part.end.saturating_sub(start);
            piece.decoration_runs = recolored_runs(&piece.decoration_runs, part, color).into();
        }
        piece
    }
}

/// The line with its selected bytes in another colour. `part` counts from the line's beginning.
pub(crate) fn recolored(line: &WrappedLine, part: Range<usize>, color: Hsla) -> WrappedLine {
    WrappedLine {
        layout: line.layout.clone(),
        text: line.text.clone(),
        decoration_runs: recolored_runs(&line.decoration_runs, part, color),
    }
}

fn recolored_runs(all: &[DecorationRun], part: Range<usize>, color: Hsla) -> Vec<DecorationRun> {
    let mut runs = Vec::with_capacity(all.len() + 2);
    let mut from = 0;
    for run in all {
        let to = from + run.len as usize;
        let cuts = [from, part.start.clamp(from, to), part.end.clamp(from, to), to];
        for (ix, cut) in cuts.windows(2).enumerate().filter(|(_, cut)| cut[1] > cut[0]) {
            runs.push(DecorationRun {
                len: (cut[1] - cut[0]) as u32,
                color: if ix == 1 { color } else { run.color },
                ..run.clone()
            });
        }
        from = to;
    }
    runs
}

impl Window {
    /// Lets the text of this window be selected. `settle` runs in each frame that has a selection, when everything has its
    /// place and nothing is painted yet: the selection follows its text there.
    pub fn let_text_be_selected(&mut self, settle: Rc<dyn Fn(&mut Window, &mut App)>) {
        self.text_select.settle = Some(settle);
    }

    /// Whether the text of this window can be selected.
    pub fn text_can_be_selected(&self) -> bool {
        self.text_select.settle.is_some()
    }

    /// The texts of the frame, inside of `settle` of the one that is being drawn.
    pub fn noted_texts(&self) -> &NotedTexts {
        if self.text_select.settling {
            &self.next_frame.noted
        } else {
            &self.rendered_frame.noted
        }
    }

    /// What is painted as selected from now on. The views whose texts it changes have to be drawn anew.
    pub fn show_text_selection(&mut self, selection: Option<Rc<TextSelection>>) {
        self.text_select.shown = selection;
    }

    /// The mouse selects text: letting go of it clicks nothing.
    pub fn text_is_dragged(&mut self) {
        self.text_select.dragged = true;
    }

    pub(crate) fn text_was_dragged(&self) -> bool {
        self.text_select.dragged
    }

    /// What a press at the pointer's place means for the selection.
    pub fn text_press(&self) -> TextPress {
        let at = self.mouse_position();
        let cursor = self.rendered_frame.cursor_style(self).unwrap_or_default();
        // A field, or a handle that something is moved by.
        if !matches!(cursor, CursorStyle::Arrow | CursorStyle::PointingHand) {
            return TextPress::Clear;
        }
        let noted = &self.rendered_frame.noted;
        let path = noted.path(at);
        let Some(inner) = path.last().map(|ix| &noted.boxes[*ix]) else {
            return TextPress::Clear;
        };
        if self.is_text_covered(&path) {
            return TextPress::Clear;
        } else if inner.pressed {
            return TextPress::Leave;
        } else if !inner.on {
            return TextPress::Clear;
        }
        let Some((text, at_byte)) = noted.nearest(at) else {
            return TextPress::Clear;
        };
        TextPress::Start {
            text,
            at: at_byte,
            inside: noted.texts[text].has_letters_at(at),
            clicked: path.iter().any(|ix| noted.boxes[*ix].clicked),
        }
    }

    /// Something without text lies over it.
    fn is_text_covered(&self, path: &[usize]) -> bool {
        if self.is_on_scroll_bar() {
            return true;
        }
        let boxes = &self.rendered_frame.noted.boxes;
        let hitbox = path.iter().rev().find_map(|ix| boxes[*ix].hitbox);
        hitbox.is_some_and(|hitbox| !hitbox.is_hovered_ignoring_last_input(self))
    }

    /// The box around a place that can be scrolled.
    pub fn text_scroller(&self, at: Point<Pixels>) -> Option<Bounds<Pixels>> {
        let noted = &self.rendered_frame.noted;
        let path = noted.path(at);
        let mut boxes = path.iter().rev().map(|ix| &noted.boxes[*ix]);
        boxes.find(|it| it.scrolls).map(|it| it.seen)
    }

    /// Gives the keys to the page a place belongs to, unless it has them. False: there is none.
    pub fn focus_text_at(&mut self, at: Point<Pixels>, cx: &mut App) -> bool {
        let noted = &self.rendered_frame.noted;
        let path = noted.path(at);
        let around: SmallVec<[FocusId; 4]> = path.iter().rev().filter_map(|ix| noted.boxes[*ix].focus).collect();
        if self.focus.is_some_and(|focus| around.contains(&focus)) {
            return true;
        }
        let handle = around.iter().find_map(|id| FocusHandle::for_id(*id, &cx.focus_handles));
        if let Some(handle) = &handle {
            handle.focus(self, cx);
        }
        handle.is_some()
    }

    /// The pointer over text that can be selected, where nothing else says what it looks like.
    pub(crate) fn text_cursor(&self) -> Option<CursorStyle> {
        let noted = &self.rendered_frame.noted;
        if self.text_select.settle.is_none() {
            return None;
        } else if self.text_select.dragged {
            return Some(CursorStyle::IBeam);
        }
        let at = self.mouse_position();
        let path = noted.path(at);
        let inner = path.last().map(|ix| &noted.boxes[*ix]).filter(|it| it.on)?;
        let over = noted.texts[inner.texts.clone()].iter().any(|text| text.has_letters_at(at));
        (over && !self.is_text_covered(&path)).then_some(CursorStyle::IBeam)
    }

    pub(crate) fn begin_noting_text(&mut self) {
        let on = self.text_select.settle.is_some();
        self.text_select.noting = if on { Noting::Off } else { Noting::No };
        self.text_select.scope = TextScope::default();
    }

    pub(crate) fn end_noting_text(&mut self, cx: &mut App) {
        self.text_select.noting = Noting::No;
        if self.text_select.shown.is_some()
            && let Some(settle) = self.text_select.settle.clone()
        {
            self.text_select.settling = true;
            settle(self, cx);
            self.text_select.settling = false;
        }
    }

    /// Whether texts are noted where the frame is being placed now.
    pub fn is_noting_text(&self) -> bool {
        self.text_select.noting == Noting::On
    }

    /// For the prepaint of an element that draws its letters itself: they can be selected as other text. `text` is all of
    /// it, `line` what is shown of it in one piece, `rooms` how wide each letter stands there, if not as in `line`.
    pub fn note_line(
        &mut self,
        text: &SharedString,
        line: ShapedLine,
        rooms: &[Pixels],
        line_height: Pixels,
        bounds: Bounds<Pixels>,
    ) -> Option<NotedLine> {
        if !self.is_noting_text() {
            return None;
        }
        let mut letters = Arc::unwrap_or_clone(line.layout);
        if !rooms.is_empty() {
            let mut x = Pixels::ZERO;
            let place = |((ix, _), room): ((usize, char), &Pixels)| {
                x += *room;
                (ix, x - *room)
            };
            let places: Vec<(usize, Pixels)> = line.text.char_indices().zip(rooms).map(place).collect();
            for glyph in letters.runs.iter_mut().flat_map(|run| run.glyphs.iter_mut()) {
                if let Ok(ix) = places.binary_search_by_key(&glyph.index, |(ix, _)| *ix) {
                    glyph.position.x = places[ix].1;
                }
            }
            letters.width = x;
        }
        let layout = Arc::new(WrappedLineLayout {
            unwrapped_layout: Arc::new(letters),
            wrap_boundaries: SmallVec::new(),
            wrap_width: None,
            hanging: SmallVec::new(),
        });
        let line = WrappedLine { layout, text: line.text, decoration_runs: line.decoration_runs.to_vec() };
        let noted = TextLayout::placed(line, line_height, bounds);
        noted.note(text, self);
        Some(NotedLine(noted))
    }

    fn note_text(&mut self, text: &SharedString, layout: &TextLayout) -> Option<TextKey> {
        if self.text_select.noting != Noting::On || text.is_empty() {
            return None;
        }
        let scope = &mut self.text_select.scope;
        scope.nth += 1;
        let TextScope { list, row, nth } = *scope;
        let key = TextKey { view: self.current_view(), list, row, nth };
        let seen = layout.bounds().intersect(&self.content_mask().bounds);
        let align = self.text_style().text_align;
        self.next_frame.noted.texts.push(NotedText {
            key,
            text: text.clone(),
            layout: layout.clone(),
            align,
            seen,
        });
        Some(key)
    }

    /// `selects`: the text in the element can or can't be selected; None is as around it.
    pub(crate) fn begin_text_box(&mut self, selects: Option<bool>) -> Option<OpenBox> {
        let before = self.text_select.noting;
        if before == Noting::No {
            return None;
        }
        let on = selects.unwrap_or(before == Noting::On);
        self.text_select.noting = if on { Noting::On } else { Noting::Off };
        Some(OpenBox {
            from: self.next_frame.noted.index(),
            before,
            on,
            pressed: selects == Some(false),
        })
    }

    pub(crate) fn end_text_box(&mut self, open: Option<OpenBox>, bounds: Bounds<Pixels>, traits: BoxTraits) {
        let Some(open) = open else {
            return;
        };
        self.text_select.noting = open.before;
        // Most of a page: no text in it that can be selected, and nothing to press.
        if self.next_frame.noted.index() == open.from && !open.pressed {
            return;
        }
        let seen = bounds.intersect(&self.content_mask().bounds);
        let noted = &mut self.next_frame.noted;
        let mut reach = seen;
        let mut end = noted.boxes.len();
        while end > open.from.1 {
            let inside = &noted.boxes[end - 1];
            if !inside.reach.is_empty() {
                reach = reach.union(&inside.reach);
            }
            end = inside.first;
        }
        noted.boxes.push(TextBox {
            seen,
            reach,
            texts: open.from.0..noted.texts.len(),
            first: open.from.1,
            on: open.on,
            pressed: open.pressed,
            clicked: traits.clicked,
            scrolls: traits.scrolls,
            hitbox: traits.hitbox,
            focus: traits.focus,
        });
    }

    /// A list that is about to place its rows: what `with_text_row` takes.
    pub(crate) fn next_text_list(&mut self) -> u64 {
        if self.text_select.noting == Noting::No {
            return 0;
        }
        let view = self.current_view();
        let scope = &mut self.text_select.scope;
        scope.nth += 1;
        let mut hasher = collections::FxHasher::default();
        (view, scope.list, scope.row, scope.nth).hash(&mut hasher);
        hasher.finish().max(1)
    }

    pub(crate) fn with_text_row<R>(&mut self, list: u64, row: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let around = std::mem::replace(&mut self.text_select.scope, TextScope { list, row, nth: 0 });
        let result = f(self);
        self.text_select.scope = around;
        result
    }

    pub(crate) fn text_scope(&self) -> TextScope {
        self.text_select.scope
    }

    pub(crate) fn set_text_scope(&mut self, scope: TextScope) {
        self.text_select.scope = scope;
    }

    /// The texts of a view are counted from its first one.
    pub(crate) fn enter_text_view(&mut self) -> u32 {
        std::mem::take(&mut self.text_select.scope.nth)
    }

    pub(crate) fn leave_text_view(&mut self, nth: u32) {
        self.text_select.scope.nth = nth;
    }

    /// What is drawn after the rest of the frame counts its texts for itself.
    pub(crate) fn enter_deferred_text(&mut self, ix: usize) {
        self.text_select.scope = TextScope { list: u64::MAX - ix as u64, row: 0, nth: 0 };
    }
}
