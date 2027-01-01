//! Monaco's minimap: how wide it is, which rows of the text it shows, and their picture.
use super::*;
use gpui_base::input::{DisplayMap, DisplayPoint};
use std::sync::Arc;

/// Its letters (Monaco's, MIT): how much of the colour the pixels of each of the 96 have, 1 by 2 for a plain screen, then 2 by 4 for a
/// fine one.
const LETTERS: &[u8; 960] = include_bytes!("../../assets/minimap.bin");
/// The columns drawn (`minimap.maxColumn`), and the pixels left free before them.
const MAX_COLUMNS: f64 = 120.0;
pub(super) const LEFT: usize = 8;
/// The width of the scroll bar beside it, and what stays free beside the text, in css's pixels.
const BESIDE: f64 = 14.0 + 2.0;

/// A line of the text and its stretches of one colour; the rest has the text's own.
pub type Cells = Rc<dyn Fn(usize) -> (String, Vec<(Range<usize>, Hsla)>)>;

/// The pixels it is made of: `dpr` to one of css's, a letter `letter` of them wide and twice as tall.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Grid {
    pub(super) dpr: f64,
    pub(super) letter: usize,
}

impl Grid {
    pub(super) fn new(dpr: f64) -> Self {
        Grid { dpr, letter: if dpr >= 2.0 { 2 } else { 1 } }
    }

    /// How tall a row is, in its pixels.
    pub(super) fn row(self) -> usize {
        2 * self.letter
    }

    /// How wide it is in css's pixels, with `room` for it and a text whose characters are `char_w` wide.
    pub(super) fn width(self, room: f64, char_w: f64) -> f64 {
        let letter = self.letter as f64 / self.dpr;
        let share = ((room - BESIDE) * letter / (char_w + letter)).floor().max(0.0);
        (MAX_COLUMNS * letter).floor().min(share + LEFT as f64)
    }
}

/// How the text stands, in css's pixels: the view's height, a line's, the whole text's, how far down it is, the room above it (`pad`,
/// the editor's own) and how many rows it has.
#[derive(Clone, Copy)]
pub(super) struct Down {
    pub(super) view: f64,
    pub(super) line: f64,
    pub(super) whole: f64,
    pub(super) top: f64,
    pub(super) pad: f64,
    pub(super) rows: usize,
}

/// Which rows it shows, and where its slider stands (css's pixels; none: everything is in view).
#[derive(Clone)]
pub(super) struct Layout {
    pub(super) rows: Range<usize>,
    pub(super) slider: Option<(f64, f64)>,
    /// How far the slider goes for one pixel of the text.
    pub(super) ratio: f64,
    top: f64,
    whole: f64,
}

impl Layout {
    pub(super) fn new(d: &Down, grid: Grid, before: Option<&Layout>) -> Layout {
        let row = grid.row() as f64 / grid.dpr;
        let (view, rows) = (d.view / d.line, d.rows as f64);
        let room = ((grid.dpr * d.view).floor() / grid.row() as f64).floor();
        let height = (view * row).floor();
        // The rows' worth of nothing after the last line, which can be scrolled to the top.
        let after = (view - 1.0).max(0.0);
        let way = if after > 0.0 { (rows + after - view - 1.0) * row } else { (rows * row - height).max(0.0) };
        let way = way.min(d.view - height);
        let ratio = if d.whole > d.view { way / (d.whole - d.view) } else { 0.0 };
        let make = |rows: Range<usize>, slider: Option<(f64, f64)>| Layout { rows, slider, ratio, top: d.top, whole: d.whole };
        if room >= rows + after {
            return make(0..d.rows, (way > 0.0).then_some((d.top * ratio, height)));
        }
        // It moves along. Lines are counted from 1 here, as Monaco does.
        let seen = ((d.top - d.pad) / d.line).floor().max(0.0) + 1.0;
        let aim = if seen > 1.0 { seen } else { (d.top / d.line).max(1.0) };
        let mut first = (aim - d.top * ratio / row).floor().max(1.0);
        if let Some(b) = before.filter(|b| b.whole == d.whole) {
            let was = (b.rows.start + 1) as f64;
            if b.top > d.top {
                first = first.min(was);
            } else if b.top < d.top {
                first = first.max(was);
            }
        }
        let last = rows.min(first + room - 1.0);
        let part = (d.top - (d.pad + (seen - 1.0) * d.line)) / d.line;
        let top = if d.top >= d.pad { (seen - first + part) * row } else { d.top / d.pad * part * row };
        make(first as usize - 1..(last as usize).max(first as usize - 1), Some((top, height)))
    }
}

/// A row as it is drawn: its part of the line, the colours in that, and how many columns further in it starts (the rest of a line that
/// goes on in more rows).
pub(super) struct Small {
    text: String,
    colors: Vec<(Range<usize>, Hsla)>,
    indent: usize,
}

/// A letter as wide as two.
fn wide(unit: u16) -> bool {
    matches!(unit, 0x2e80..=0xd7af | 0xf900..=0xfaff | 0xff01..=0xff5e)
}

impl Small {
    pub(super) fn rows(map: &DisplayMap, rows: Range<usize>, cells: &Cells, tab: usize) -> Vec<Small> {
        let all = map.display_row_count();
        let at = |row: usize| (row < all).then(|| map.display_pos_to_buffer_pos(DisplayPoint::new(row, 0)));
        let mut line = None;
        rows.filter_map(|row| {
            let (here, next) = (at(row)?, at(row + 1));
            if line.as_ref().is_none_or(|(n, _)| *n != here.line) {
                line = Some((here.line, cells(here.line)));
            }
            let (text, colors) = &line.as_ref()?.1;
            let to = next.filter(|n| n.line == here.line).map_or(text.len(), |n| n.col.min(text.len()));
            let from = here.col.min(to);
            let indent = if from == 0 { 0 } else { text.chars().take_while(|c| c.is_whitespace()).fold(0, |at, c| if c == '\t' { at + tab - at % tab } else { at + 1 }) };
            let within = colors.iter().filter(|(r, _)| r.start < to && r.end > from).map(|(r, c)| (r.start.max(from) - from..r.end.min(to) - from, *c));
            Some(Small { text: text.get(from..to).unwrap_or("").to_string(), colors: within.collect(), indent })
        })
        .collect()
    }

    /// How far right (in the picture's pixels) a mark at this byte of the row is, at most `width`.
    pub(super) fn x(&self, col: usize, grid: Grid, width: usize, tab: usize) -> usize {
        let cells = |c: char| if c == '\t' { tab } else { c.encode_utf16(&mut [0; 2]).iter().map(|u| 1 + usize::from(wide(*u))).sum() };
        let before: usize = self.text.char_indices().take_while(|(i, _)| *i < col).map(|(_, c)| cells(c)).sum();
        (LEFT + (self.indent + before) * grid.letter).min(width)
    }

    /// Puts the letters into the picture, `width` pixels wide, whose bytes from this row on are `out`.
    fn draw(&self, out: &mut [u8], grid: Grid, width: usize, plain: Hsla, tab: usize) {
        let size = grid.letter;
        let letters = if size == 1 { &LETTERS[..192] } else { &LETTERS[192..] };
        let (mut x, mut column, mut k) = (LEFT + self.indent * size, self.indent, 0);
        for (i, c) in self.text.char_indices() {
            match c {
                '\t' => {
                    let go = tab - column % tab;
                    (x, column) = (x + go * size, column + go);
                    continue;
                }
                ' ' => {
                    (x, column) = (x + size, column + 1);
                    continue;
                }
                _ => {}
            }
            while self.colors.get(k).is_some_and(|(r, _)| r.end <= i) {
                k += 1;
            }
            let color: Rgba = self.colors.get(k).filter(|(r, _)| r.start <= i).map_or(plain, |(_, c)| *c).into();
            for unit in c.encode_utf16(&mut [0; 2]) {
                column += 1;
                let letter = usize::from(*unit).checked_sub(32).filter(|n| *n <= 96).unwrap_or((usize::from(*unit) + 64) % 96);
                for _ in 0..1 + usize::from(wide(*unit)) {
                    if x + size > width {
                        return;
                    }
                    for (n, at) in (0..2 * size).flat_map(|y| (0..size).map(move |dx| (y * size + dx, (y * width + x + dx) * 4))) {
                        // Monaco lays them on black, a little fainter than they are kept, and shows the whole at nine tenths.
                        let strength = f32::from(letters.get(letter * 2 * size * size + n).map_or(0, |l| (u16::from(*l) * 12 / 15) as u8)) / 255.0;
                        let part = |v: f32| (v * 255.0 * strength).round() as u8;
                        out[at..at + 4].copy_from_slice(&[part(color.b), part(color.g), part(color.r), 230]);
                    }
                    x += size;
                }
            }
        }
    }
}

/// The rows as one picture, a pixel of it for each of the screen's.
pub(super) fn picture(rows: &[Small], grid: Grid, width: usize, plain: Hsla, tab: usize) -> Option<Arc<RenderImage>> {
    let row = width * grid.row() * 4;
    let mut out = vec![0; row * rows.len()];
    for (small, part) in rows.iter().zip(out.chunks_exact_mut(row.max(1))) {
        small.draw(part, grid, width, plain, tab);
    }
    let image = image::RgbaImage::from_raw(width as u32, (rows.len() * grid.row()) as u32, out).filter(|i| i.width() * i.height() > 0)?;
    Some(Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(image), 1))))
}
