//! Tab, and lines a step in or out.

use super::{Begin, Page, indent};
use gpui_base::input::{RopeExt, TypedEdit};
use std::ops::Range;

type Edits = Vec<(Range<usize>, String)>;

/// How far up a blank line looks for text.
const FAR: usize = 500;

impl Page<'_> {
    /// Blanks up to the next stop. Whole lines that are selected go a step in; a blank line goes as deep as it is due.
    pub(super) fn tab_key(&self, places: &[Range<usize>]) -> TypedEdit {
        let (mut edits, mut over) = (vec![], vec![]);
        for at in places {
            let (first, last) = self.rows(at);
            let start = self.text.line_start_offset(first);
            let line = self.line(first);
            over.push(first == last && (at.is_empty() || *at != (start..start + line.len())));
            if !over[over.len() - 1] {
                self.shift_rows(at, true, &mut edits);
                continue;
            }
            let due = if at.is_empty() && line.trim().is_empty() { self.due(first) } else { String::new() };
            if line.starts_with(&due) {
                let step = self.columns(&line[..at.start - start]);
                edits.push((at.clone(), if self.tabs().hard_tabs { "\t".into() } else { " ".repeat(self.step() - step % self.step()) }));
            } else {
                edits.push((start..start + line.len(), due));
            }
        }
        self.shifted(edits, places, &over)
    }

    pub(super) fn shift(&self, places: &[Range<usize>], deeper: bool) -> TypedEdit {
        let mut edits = vec![];
        for at in places {
            self.shift_rows(at, deeper, &mut edits);
        }
        self.shifted(edits, places, &[])
    }

    /// What Enter behind the text above would begin the line with, or else a step.
    fn due(&self, row: usize) -> String {
        let above = (0..row).rev().take(FAR).map(|row| self.line(row)).find(|line| !line.trim().is_empty());
        let begins = above.and_then(|line| {
            let depth = self.columns(&indent(&line));
            self.rule(&line, "").map(|rule| match rule {
                Begin::Deeper => self.blanks(self.deeper(depth)),
                Begin::With(text) => self.blanks(depth) + text,
                Begin::Back(columns) => self.blanks(depth.saturating_sub(columns)),
                Begin::Between(_) => self.blanks(depth),
            })
        });
        begins.filter(|text| !text.is_empty()).unwrap_or_else(|| self.blanks(self.step()))
    }

    fn shift_rows(&self, at: &Range<usize>, deeper: bool, edits: &mut Edits) {
        let (first, mut last) = self.rows(at);
        if first != last && at.end == self.text.line_start_offset(last) {
            last -= 1;
        }
        // The blanks a comment's lines have before their star aren't depth.
        let mut own = 0;
        for row in first..=last {
            let line = self.line(row);
            let mut lead = indent(&line).len();
            let above = std::mem::take(&mut own);
            if line.is_empty() && (first != last || !deeper) {
                continue;
            }
            if row > 0
                && self.columns(&line[..lead]) % self.step() != 0
                && let Some(rule) = self.rule(&self.line(row - 1), "")
            {
                own = match rule {
                    Begin::With(text) => (above + text.len() - text.trim_start().len()).min(self.step()),
                    Begin::Back(columns) => above.saturating_sub(columns),
                    _ => above,
                };
                lead -= line[..lead].bytes().rev().take_while(|b| *b == b' ').count().min(own);
            }
            if !deeper && lead == 0 {
                continue;
            }
            let depth = self.columns(&line[..lead]);
            let to = if deeper { self.deeper(depth) } else { depth.saturating_sub(1) / self.step() * self.step() };
            let start = self.text.line_start_offset(row);
            edits.push((start..start + lead, self.blanks(to)));
        }
    }

    /// The selections go with the text; where one begins in the blanks before it, it stays at its column. `over`: which were typed over.
    fn shifted(&self, mut edits: Edits, places: &[Range<usize>], over: &[bool]) -> TypedEdit {
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        edits.dedup_by(|next, last| next.0.start < last.0.end || next.0 == last.0);
        let select = places.iter().enumerate().map(|(i, at)| {
            let end = moved(&edits, at.end);
            if at.is_empty() || over.get(i) == Some(&true) {
                return end..end;
            }
            let mut start = moved(&edits, at.start);
            let line = self.text.line_start_offset(self.rows(at).0);
            let own = edits.partition_point(|(range, _)| range.start < line);
            if edits.get(own).is_some_and(|(range, _)| range.start == line && at.start <= range.end) {
                start = start.min(moved(&edits[..own], at.start));
            }
            start..end.max(start)
        });
        TypedEdit { select: select.collect(), edits, closed: vec![] }
    }

    fn rows(&self, at: &Range<usize>) -> (usize, usize) {
        (self.text.offset_to_point(at.start).row, self.text.offset_to_point(at.end).row)
    }

    fn line(&self, row: usize) -> String {
        self.text.slice(self.text.line_start_offset(row)..self.text.line_end_offset(row)).to_string()
    }
}

fn moved(edits: &[(Range<usize>, String)], at: usize) -> usize {
    let mut by = 0;
    for (range, text) in edits.iter().take_while(|(range, _)| range.start <= at) {
        if range.end > at {
            return range.start.saturating_add_signed(by) + (at - range.start).min(text.len());
        }
        by += text.len() as isize - range.len() as isize;
    }
    at.saturating_add_signed(by)
}
