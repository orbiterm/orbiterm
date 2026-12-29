//! The brackets of a text's code: their colours by how deep they are, and which two belong together at the cursor.
use super::*;

/// Where it is on its line, how many others it stands in, and whether it opens.
#[derive(Clone, Copy, PartialEq)]
pub struct Bracket {
    pub at: usize,
    level: u32,
    open: bool,
}

impl Bracket {
    /// The byte at `at` of a line, `depth` brackets deep.
    pub fn read(byte: u8, at: usize, depth: &mut u32) -> Option<Bracket> {
        let open = match byte {
            b'(' | b'[' | b'{' => true,
            b')' | b']' | b'}' => false,
            _ => return None,
        };
        if !open {
            *depth = depth.saturating_sub(1);
        }
        let level = *depth;
        *depth += u32::from(open);
        Some(Bracket { at, level, open })
    }

    /// Its colour's name (`editorBracketHighlight.foreground1` to `6`).
    pub fn color(self) -> &'static str {
        ["a12", "a2", "a3", "a9", "a13", "a14"][self.level as usize % 6]
    }
}

/// A line's brackets, and how deep it starts.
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

pub(super) fn pair(text: &Rope, at: usize, of: &BracketsOf) -> Option<Pair> {
    let row = text.offset_to_point(at).row;
    let from = text.line_start_offset(row);
    let (col, here) = (at - from, of(row));
    let closing = |col: usize, level: u32| {
        let find = |row: usize, line: &Brackets, col: usize| line.on.iter().find(|b| b.at >= col && !b.open && b.level == level).map(|b| text.line_start_offset(row) + b.at);
        find(row, &here, col).or_else(|| (row + 1..text.lines_len().min(row + FAR)).find_map(|r| find(r, &of(r), 0)))
    };
    let opening = |col: usize, level: u32| {
        let find = |row: usize, line: &Brackets, col: usize| line.on.iter().rev().find(|b| b.at < col && b.open && b.level == level).map(|b| text.line_start_offset(row) + b.at);
        find(row, &here, col).or_else(|| (row.saturating_sub(FAR)..row).rev().find_map(|r| find(r, &of(r), usize::MAX)))
    };
    let two = |open: usize, close: usize, beside: bool| Pair { places: [open..open + 1, close..close + 1], beside };
    // The one after the cursor goes before the one it stands behind.
    let touched = [Some(col), col.checked_sub(1)].into_iter().flatten().filter_map(|c| here.on.iter().find(|b| b.at == c));
    for b in touched {
        let me = from + b.at;
        let found = if b.open { closing(b.at + 1, b.level).map(|other| two(me, other, true)) } else { opening(b.at, b.level).map(|other| two(other, me, true)) };
        if found.is_some() {
            return found;
        }
    }
    let depth = here.on.iter().rev().find(|b| b.at < col).map_or(here.depth, |b| b.level + u32::from(b.open));
    let level = depth.checked_sub(1)?;
    Some(two(opening(col, level)?, closing(col, level)?, false))
}
