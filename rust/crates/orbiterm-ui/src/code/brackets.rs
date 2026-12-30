//! The brackets of a text's code: their colours by how deep they are, and which two belong together at the cursor.
use super::*;

/// One of a line's.
#[derive(Clone, Copy, PartialEq)]
pub struct Bracket {
    pub at: usize,
    byte: u8,
    /// How many others it stands in, and how many of those have a colour.
    nest: u32,
    level: u32,
    /// Another one belongs to it.
    paired: bool,
}

impl Bracket {
    pub fn new(at: usize, byte: u8) -> Bracket {
        Bracket { at, byte, nest: 0, level: 0, paired: false }
    }

    pub fn byte(self) -> u8 {
        self.byte
    }

    /// Whether no other one belongs to it.
    pub fn alone(self) -> bool {
        !self.paired
    }

    fn opens(self) -> bool {
        matches!(self.byte, b'(' | b'[' | b'{' | b'<')
    }

    /// Those of tags are drawn as the text is.
    fn colored(self) -> bool {
        !matches!(self.byte, b'<' | b'>')
    }

    /// Its colour (`editorBracketHighlight.foreground1` to `6`): one that stands alone is red. `plain`: in a text of no language the
    /// others have none.
    pub fn color(self, plain: bool) -> Option<Hsla> {
        if !self.paired {
            return Some(c("code-bg").blend(rgba(0xff1212cc).into()));
        }
        (self.colored() && !plain).then(|| c(["a12", "a2", "a3", "a9", "a13", "a14"][self.level as usize % 6]))
    }
}

/// Finds which brackets of a text's lines belong together: a closing one belongs to the nearest open one of its kind, and those opened
/// since then stand alone. `whole`: no more lines follow; else what is still open may be closed there. Returns how many are open where
/// each line starts.
pub fn join(lines: &mut [Vec<Bracket>], whole: bool) -> Vec<u32> {
    let mut open: Vec<(usize, usize, Bracket)> = vec![];
    // How many of each kind are open.
    let mut kinds = [0usize; 256];
    let mut starts = Vec::with_capacity(lines.len());
    for row in 0..lines.len() {
        starts.push(open.len() as u32);
        for i in 0..lines[row].len() {
            let mut b = lines[row][i];
            (b.nest, b.paired) = (open.len() as u32, false);
            if b.opens() {
                b.level = open.last().map_or(0, |(.., o)| o.level + u32::from(o.colored()));
                kinds[usize::from(b.byte)] += 1;
                open.push((row, i, b));
            } else {
                let kind = if b.byte == b')' { b'(' } else { b.byte - 2 };
                while kinds[usize::from(kind)] > 0
                    && let Some((r, n, o)) = open.pop()
                {
                    kinds[usize::from(o.byte)] -= 1;
                    if o.byte == kind {
                        (b.nest, b.level, b.paired) = (o.nest, o.level, true);
                        lines[r][n].paired = true;
                        break;
                    }
                }
            }
            lines[row][i] = b;
        }
    }
    for (row, i, _) in open.into_iter().filter(|_| !whole) {
        lines[row][i].paired = true;
    }
    starts
}

/// A line's brackets, and how many are open where it starts.
#[derive(Default)]
pub struct Brackets {
    pub depth: u32,
    pub on: Vec<Bracket>,
}

pub type BracketsOf = Rc<dyn Fn(usize) -> Brackets>;

/// Two that belong together. `beside`: the cursor touches one of them; else it is somewhere between them.
#[derive(Clone, PartialEq)]
pub(super) struct Pair {
    pub(super) places: [Range<usize>; 2],
    pub(super) beside: bool,
}

/// How many lines are looked through for a bracket's partner.
const FAR: usize = 1500;
/// And how many of those it stands in.
const DEEP: usize = 8;

pub(super) fn pair(text: &Rope, at: usize, of: &BracketsOf) -> Option<Pair> {
    let row = text.offset_to_point(at).row;
    let from = text.line_start_offset(row);
    let (col, here) = (at - from, of(row));
    let closing = |col: usize, nest: u32| {
        let find = |row: usize, line: &Brackets, col: usize| line.on.iter().find(|b| b.at >= col && !b.opens() && b.paired && b.nest == nest).map(|b| text.line_start_offset(row) + b.at);
        find(row, &here, col).or_else(|| (row + 1..text.lines_len().min(row + FAR)).find_map(|r| find(r, &of(r), 0)))
    };
    let opening = |col: usize, nest: u32| {
        let find = |row: usize, line: &Brackets, col: usize| line.on.iter().rev().find(|b| b.at < col && b.opens() && b.paired && b.nest == nest).map(|b| text.line_start_offset(row) + b.at);
        find(row, &here, col).or_else(|| (row.saturating_sub(FAR)..row).rev().find_map(|r| find(r, &of(r), usize::MAX)))
    };
    let two = |open: usize, close: usize, beside: bool| Pair { places: [open..open + 1, close..close + 1], beside };
    // The one after the cursor goes before the one it stands behind.
    let touched = [Some(col), col.checked_sub(1)].into_iter().flatten().filter_map(|c| here.on.iter().find(|b| b.at == c && b.paired));
    for b in touched {
        let me = from + b.at;
        let found = if b.opens() { closing(b.at + 1, b.nest).map(|other| two(me, other, true)) } else { opening(b.at, b.nest).map(|other| two(other, me, true)) };
        if found.is_some() {
            return found;
        }
    }
    let depth = here.on.iter().rev().find(|b| b.at < col).map_or(here.depth, |b| b.nest + u32::from(b.opens()));
    // The nearest two around it that belong together: one between them may stand alone.
    (0..depth).rev().take(DEEP).find_map(|nest| Some((opening(col, nest)?, closing(col, nest)?))).map(|(open, close)| two(open, close, false))
}
