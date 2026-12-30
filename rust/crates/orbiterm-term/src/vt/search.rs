//! Finds text in all the terminal keeps. What is found becomes the selection, as in today's apps; Windows lights the others up too.
use super::*;
use fancy_regex::Regex;

/// What stands between two words (SwiftTerm's list).
const BETWEEN: &str = " ~!@#$%^&*()+`-=[]{}|\\;:\"',./<>?";
/// Windows counts no further.
pub const MOST: usize = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub case: bool,
    pub regex: bool,
    pub word: bool,
}

/// A text to look for, and how.
#[derive(Clone, Debug)]
pub struct Needle {
    pub text: String,
    pub look: Look,
    /// None: not a pattern that can be read.
    pattern: Option<Regex>,
}

impl Needle {
    pub fn new(text: &str, look: Look) -> Needle {
        let pattern = if look.regex { text.to_owned() } else { fancy_regex::escape(text).into_owned() };
        let pattern = Regex::new(&format!("{}{pattern}", if look.case { "" } else { "(?i)" }));
        Needle { text: text.to_owned(), look, pattern: pattern.ok().filter(|_| !text.is_empty()) }
    }

    /// Where it is in a line, in bytes.
    fn hits<'a>(&'a self, line: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
        let edge = |c: Option<char>| c.is_none_or(|c| BETWEEN.contains(c));
        let found = self.pattern.iter().flat_map(|p| p.find_iter(line)).map_while(Result::ok).map(|m| (m.start(), m.end()));
        found.filter(move |(a, b)| a < b && (!self.look.word || (edge(line[..*a].chars().next_back()) && edge(line[*b..].chars().next()))))
    }
}

/// A line as it was printed, before it was wrapped into rows.
pub(super) struct Line {
    /// Its first row, from the top of the history.
    row: u32,
    text: String,
}

/// Cells of the screen the needle was found in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchSpan {
    pub row: u16,
    pub start: u16,
    pub end: u16,
    /// It is the one in front, which is selected.
    pub selected: bool,
}

impl Vt {
    /// The next one after the selection, or the one before it; from the other end when there is no more. It is selected, and brought
    /// onto the screen. Whether there is one. `anew`: the needle is another than before, and what is selected may already be it.
    pub fn find(&mut self, needle: &Needle, back: bool, anew: bool) -> bool {
        self.read_lines();
        let Some(lines) = self.lines.take().filter(|l| !l.is_empty()) else { return false };
        let selected = self.selection_ends();
        // Where to look from: a line, and how far into it.
        let (at, from) = match selected {
            Some((start, end)) => {
                let (cell, after) = if back || anew { (start, false) } else { (end, true) };
                self.offset(&lines, cell, after)
            }
            None if back => (lines.len() - 1, usize::MAX),
            None => (0, 0),
        };
        let first = |i: usize, from: usize| needle.hits(&lines[i].text).find(|h| h.0 >= from).map(|h| (i, h));
        let last = |i: usize, to: usize| needle.hits(&lines[i].text).take_while(|h| h.1 <= to).last().map(|h| (i, h));
        let found = if back {
            let here = if anew { first(at, from).filter(|(_, h)| h.0 == from) } else { None };
            here.or_else(|| last(at, from)).or_else(|| (0..at).rev().find_map(|i| last(i, usize::MAX))).or_else(|| (at..lines.len()).rev().find_map(|i| last(i, usize::MAX)))
        } else {
            first(at, from).or_else(|| (at + 1..lines.len()).chain(0..=at).find_map(|i| first(i, 0)))
        };
        match found.and_then(|(i, hit)| self.ends(&lines[i], hit)) {
            Some((start, end)) => {
                self.select_cells(start, end);
                self.reveal(start.row);
            }
            None => self.clear_selection(),
        }
        self.lines = Some(lines);
        found.is_some()
    }

    /// Which of all the selected one is, from 0, and how many there are, up to `MOST`.
    pub fn count(&mut self, needle: &Needle) -> (Option<usize>, usize) {
        self.read_lines();
        let Some(lines) = self.lines.take() else { return (None, 0) };
        let selected = self.selection_ends().map(|(start, _)| self.offset(&lines, start, false));
        let (mut total, mut which) = (0, None);
        for (i, h) in lines.iter().enumerate().flat_map(|(i, l)| needle.hits(&l.text).map(move |h| (i, h.0))).take(MOST) {
            if selected == Some((i, h)) {
                which = Some(total);
            }
            total += 1;
        }
        self.lines = Some(lines);
        (which.filter(|_| total < MOST), total)
    }

    /// What of the screen lights up.
    pub(super) fn search_spans(&self) -> Vec<SearchSpan> {
        let Some(needle) = &self.lit else { return Vec::new() };
        let (top, rows) = (self.scrollbar().offset as u32, u32::from(self.rows));
        let selected = self.selection_ends();
        let mut spans = Vec::new();
        let mut y = self.first_row(top);
        while y < top + rows {
            let line = self.read_line(y);
            for (start, end) in needle.hits(&line.0.text).filter_map(|h| self.ends(&line.0, h)) {
                for row in start.row.max(top)..=end.row.min((top + rows).saturating_sub(1)) {
                    let (from, to) = (if row == start.row { start.col } else { 0 }, if row == end.row { end.col } else { self.cols.saturating_sub(1) });
                    spans.push(SearchSpan { row: (row - top) as u16, start: from, end: to, selected: selected == Some((start, end)) });
                }
            }
            y += line.1.max(1);
        }
        spans
    }

    /// Lights up what is found, or nothing any more: the search is over.
    pub fn light(&mut self, needle: Option<Needle>) {
        if needle.is_none() {
            self.lines = None;
        }
        self.lit = needle;
    }

    /// The rows with what was found in their colours: each on a wash of the accent, the one in front on the accent.
    pub(super) fn light_rows(&self, rows: &mut [Rc<Vec<Cell>>], spans: &[SearchSpan]) {
        let theme = &self.theme;
        for span in spans {
            let Some(row) = rows.get_mut(usize::from(span.row)) else { continue };
            let behind = if span.selected { theme.accent } else { mix(theme.bg, theme.accent, 0.35) };
            for cell in Rc::make_mut(row).iter_mut().skip(span.start.into()).take(usize::from(span.end.saturating_sub(span.start)) + 1) {
                cell.selection_bg = Some(behind);
                if !preserves_graphics_color(&cell.text) {
                    cell.fg = readable(cell.fg, behind, LEAST_CONTRAST);
                }
            }
        }
    }

    /// The first row of the line that `row` belongs to.
    fn first_row(&self, mut row: u32) -> u32 {
        while row > 0 && self.grid_ref(GHOSTTY_POINT_TAG_SCREEN, 0, row - 1).is_some_and(|r| row_wraps(&r)) {
            row -= 1;
        }
        row
    }

    fn read_lines(&mut self) {
        if self.lines.is_some() {
            return;
        }
        let (mut lines, mut y, total) = (Vec::new(), 0, self.scrollbar().total as u32);
        while y < total {
            let (line, rows) = self.read_line(y);
            y += rows.max(1);
            lines.push(line);
        }
        self.lines = Some(lines);
    }

    /// The line that starts at row `y`, and how many rows it takes.
    fn read_line(&self, y: u32) -> (Line, u32) {
        let (mut text, mut rows) = (String::new(), 0);
        while let Some(r) = self.grid_ref(GHOSTTY_POINT_TAG_SCREEN, 0, y + rows) {
            rows += 1;
            self.read_row(r, |_, cell| text.push_str(cell));
            if !row_wraps(&r) {
                break;
            }
        }
        text.truncate(text.trim_end_matches(' ').len());
        (Line { row: y, text }, rows)
    }

    /// The cells of a row that hold a letter, or nothing, which counts as a space; the second half of a wide one isn't told.
    fn read_row(&self, mut r: GhosttyGridRef, mut each: impl FnMut(u16, &str)) {
        for x in 0..self.cols {
            r.x = x;
            let (mut cell, mut wide, mut code, mut tag) = (GhosttyCell::default(), GHOSTTY_CELL_WIDE_NARROW, 0u32, GHOSTTY_CELL_CONTENT_CODEPOINT);
            unsafe {
                ghostty_grid_ref_cell(&r, &mut cell);
                ghostty_cell_get(cell, GHOSTTY_CELL_DATA_WIDE, &mut wide as *mut _ as *mut c_void);
                ghostty_cell_get(cell, GHOSTTY_CELL_DATA_CONTENT_TAG, &mut tag as *mut _ as *mut c_void);
                ghostty_cell_get(cell, GHOSTTY_CELL_DATA_CODEPOINT, &mut code as *mut _ as *mut c_void);
            }
            if matches!(wide, GHOSTTY_CELL_WIDE_SPACER_HEAD | GHOSTTY_CELL_WIDE_SPACER_TAIL) {
                continue;
            }
            match char::from_u32(code).filter(|c| *c != '\0') {
                _ if tag == GHOSTTY_CELL_CONTENT_CODEPOINT_GRAPHEME => each(x, &cell_grapheme(&r)),
                Some(c) => each(x, c.encode_utf8(&mut [0; 4])),
                None => each(x, " "),
            }
        }
    }

    /// The first and the last cell of a piece of a line.
    fn ends(&self, line: &Line, (from, to): (usize, usize)) -> Option<(CellPosition, CellPosition)> {
        let (mut at, mut row, mut start, mut end) = (0, line.row, None, None);
        while at < to {
            let r = self.grid_ref(GHOSTTY_POINT_TAG_SCREEN, 0, row)?;
            self.read_row(r, |col, cell| {
                if at <= from {
                    start = Some(CellPosition { row, col });
                }
                if at < to {
                    end = Some(CellPosition { row, col });
                }
                at += cell.len();
            });
            if !row_wraps(&r) {
                break;
            }
            row += 1;
        }
        start.zip(end.map(|end| self.whole(end)))
    }

    /// A wide letter's second cell, for its first.
    fn whole(&self, at: CellPosition) -> CellPosition {
        let wide = self.grid_ref(GHOSTTY_POINT_TAG_SCREEN, at.col, at.row).is_some_and(|r| is_wide(&r));
        CellPosition { col: at.col + u16::from(wide), ..at }
    }

    /// Which line a cell is in, and how many bytes of it are before the cell, or before and in it.
    fn offset(&self, lines: &[Line], cell: CellPosition, after: bool) -> (usize, usize) {
        let i = lines.partition_point(|l| l.row <= cell.row).saturating_sub(1);
        let mut bytes = 0;
        for row in lines[i].row..=cell.row {
            let Some(r) = self.grid_ref(GHOSTTY_POINT_TAG_SCREEN, 0, row) else { break };
            self.read_row(r, |col, text| {
                if row < cell.row || col < cell.col || (after && col == cell.col) {
                    bytes += text.len();
                }
            });
        }
        (i, bytes)
    }

    /// The first and the last cell of the selection, whichever way it was drawn.
    fn selection_ends(&self) -> Option<(CellPosition, CellPosition)> {
        let s = self.selection_positions()?;
        Some(if (s.start.row, s.start.col) <= (s.end.row, s.end.col) { (s.start, s.end) } else { (s.end, s.start) })
    }

    fn select_cells(&mut self, start: CellPosition, end: CellPosition) {
        let cell = |at: CellPosition| self.grid_ref(GHOSTTY_POINT_TAG_SCREEN, at.col, at.row);
        let Some((start, end)) = cell(start).zip(cell(end)) else { return };
        let selection = GhosttySelection { size: std::mem::size_of::<GhosttySelection>(), start, end, ..Default::default() };
        unsafe { ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_SELECTION, &selection as *const _ as *const c_void) };
    }

    /// Scrolls a row that isn't on the screen to the middle of it.
    fn reveal(&mut self, row: u32) {
        let (top, rows) = (self.scrollbar().offset as u32, u32::from(self.rows));
        if !(top..top + rows).contains(&row) {
            self.scroll_to_row(row.saturating_sub(rows / 2) as usize);
        }
    }
}
