//! The keys that change whole lines.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lines {
    Comment,
    Up,
    Down,
    CopyUp,
    CopyDown,
    Delete,
    Above,
    Below,
}

/// What to replace with what, and the selection after it.
pub(super) fn line_op(text: &Rope, sel: Range<usize>, op: Lines) -> Option<(Range<usize>, String, Range<usize>)> {
    let first = text.offset_to_point(sel.start).row;
    let mut last = text.offset_to_point(sel.end).row;
    if last > first && text.line_start_offset(last) == sel.end {
        last -= 1;
    }
    let (from, to) = (text.line_start_offset(first), text.line_end_offset(last));
    let rows = text.lines_len();
    let part = |a: usize, b: usize| text.slice(a..b).to_string();
    match op {
        Lines::Comment => {
            let old = part(from, to);
            let lines: Vec<&str> = old.split('\n').collect();
            let filled = || lines.iter().filter(|l| !l.trim().is_empty());
            let on = filled().next().is_some() && filled().all(|l| l.trim_start().starts_with('#'));
            let lead = filled().map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
            let (mut before, mut after) = (0isize, 0isize);
            let mut new: Vec<String> = Vec::with_capacity(lines.len());
            for (i, l) in lines.iter().enumerate() {
                let line = if l.trim().is_empty() {
                    (*l).to_owned()
                } else if on {
                    let at = l.len() - l.trim_start().len();
                    let rest = &l[at + 1..];
                    format!("{}{}", &l[..at], rest.strip_prefix(' ').unwrap_or(rest))
                } else {
                    format!("{}# {}", &l[..lead], &l[lead..])
                };
                let by = line.len() as isize - l.len() as isize;
                if i == 0 {
                    before = by;
                }
                after += by;
                new.push(line);
            }
            let start = (sel.start as isize + before).max(from as isize) as usize;
            let end = (sel.end as isize + after).max(start as isize) as usize;
            Some((from..to, new.join("\n"), start..end))
        }
        Lines::Up if first > 0 => {
            let above = text.line_start_offset(first - 1);
            let by = from - above;
            Some((above..to, format!("{}\n{}", part(from, to), part(above, from - 1)), sel.start - by..sel.end - by))
        }
        Lines::Down if last + 1 < rows => {
            let end = text.line_end_offset(last + 1);
            let below = part(text.line_start_offset(last + 1), end);
            let by = below.len() + 1;
            Some((from..end, format!("{below}\n{}", part(from, to)), sel.start + by..sel.end + by))
        }
        Lines::CopyUp => Some((to..to, format!("\n{}", part(from, to)), sel)),
        Lines::CopyDown => {
            let by = to - from + 1;
            Some((to..to, format!("\n{}", part(from, to)), sel.start + by..sel.end + by))
        }
        Lines::Delete => {
            let whole = whole_lines(text, first, last);
            let at = whole.start;
            Some((whole, String::new(), at..at))
        }
        Lines::Above => Some((from..from, "\n".into(), from..from)),
        Lines::Below => Some((to..to, "\n".into(), to + 1..to + 1)),
        Lines::Up | Lines::Down => None,
    }
}

/// Lines with the end that goes when they are deleted.
pub(super) fn whole_lines(text: &Rope, first: usize, last: usize) -> Range<usize> {
    let (from, to) = (text.line_start_offset(first), text.line_end_offset(last));
    if last + 1 < text.lines_len() { from..text.line_start_offset(last + 1) } else { from.saturating_sub(1)..to }
}

pub(super) fn mark(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}
