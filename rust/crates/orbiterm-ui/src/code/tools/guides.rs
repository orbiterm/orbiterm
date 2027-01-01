//! The lines that show how far in the text is, those of the block the cursor is in brighter (Monaco's indentation guides).
use super::edge::Seen;
use super::*;

/// How many empty lines are looked over for the text above and below them.
const FAR: usize = 5_000;

pub(super) struct Guides {
    /// How many columns further in each of them is.
    pub(super) tab: usize,
    /// A letter's width, in css's pixels.
    pub(super) letter: f64,
    /// The cursor's line.
    pub(super) at: usize,
}

impl Guides {
    /// How many columns in a line's text starts; None: it has none.
    fn columns(&self, text: &Rope, line: usize) -> Option<usize> {
        let mut n = 0;
        for ch in text.slice_line(line).chars() {
            match ch {
                ' ' => n += 1,
                '\t' => n += self.tab - n % self.tab,
                '\n' | '\r' => return None,
                _ => return Some(n),
            }
        }
        None
    }

    /// How many blocks a line is in; an empty one goes by those around it.
    fn level(&self, text: &Rope, line: usize) -> usize {
        if let Some(n) = self.columns(text, line) {
            return n.div_ceil(self.tab);
        }
        let above = (0..line).rev().take(FAR).find_map(|l| self.columns(text, l));
        let below = (line + 1..text.lines_len()).take(FAR).find_map(|l| self.columns(text, l));
        match (above, below) {
            (Some(a), Some(b)) if a < b => 1 + a / self.tab,
            (Some(a), Some(b)) if a == b => b.div_ceil(self.tab),
            (Some(_), Some(b)) => 1 + b / self.tab,
            _ => 0,
        }
    }

    /// The block the cursor is in: its first and last line, no further than what is `seen`, and its level. The line that opens it and
    /// the one that closes it count to it.
    fn block(&self, text: &Rope, seen: &Range<usize>) -> (usize, usize, usize) {
        let level = |line: usize| if line < text.lines_len() { self.level(text, line) } else { 0 };
        let (at, here) = (self.at, level(self.at));
        let (up, down) = (at.checked_sub(1).map_or(0, level), level(at + 1));
        let (mut from, mut to, here) = if down == here + 1 {
            (at + 1, at + 1, down)
        } else if up == here + 1 {
            (at - 1, at - 1, up)
        } else {
            (at, at, here)
        };
        while here > 0 && from <= at && from > seen.start && level(from - 1) >= here {
            from -= 1;
        }
        while here > 0 && to >= at && to + 1 < seen.end && level(to + 1) >= here {
            to += 1;
        }
        (from, to, here)
    }

    pub(super) fn paint(&self, s: &EditorState, seen: &Seen, window: &mut Window) {
        let (text, map, down) = (s.text(), s.display_map(), &seen.down);
        let first = ((down.top - seen.pad) / down.line).floor().max(0.0) as usize;
        let last = (((down.top + down.view - seen.pad) / down.line).ceil().max(0.0) as usize).min(down.rows);
        if self.tab == 0 || first >= last {
            return;
        }
        let line = |row: usize| map.display_row_to_buffer_line(row);
        let (from, to, here) = self.block(text, &(line(first)..line(last - 1) + 1));
        let mut known = (usize::MAX, 0);
        for row in first..last {
            let on = line(row);
            if known.0 != on {
                known = (on, self.level(text, on));
            }
            for n in 1..=known.1 {
                let bright = n == here && (from..=to).contains(&on);
                let x = seen.gutter + ((n - 1) * self.tab) as f64 * self.letter - seen.left;
                if x >= seen.gutter && x < seen.text_right() {
                    window.paint_quad(fill(seen.place(x, seen.y(row) - down.top, 1.0, down.line), c("code-fg").opacity(if bright { 0.2 } else { 0.078 })));
                }
            }
        }
    }
}
