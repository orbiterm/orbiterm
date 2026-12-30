//! The keys that change whole lines, and another text put in the place of the one there.
use super::*;

/// Monaco's own line height for a font of this size.
pub fn line_height(size: f32) -> f32 {
    (size * if cfg!(target_os = "macos") { 1.5 } else { 1.35 }).round()
}

#[derive(Clone, Copy, PartialEq)]
pub enum LineOp {
    Comment,
    Up,
    Down,
    CopyUp,
    CopyDown,
    Delete,
    /// An empty line above or below, with the cursor in it.
    Above,
    Below,
}

/// One of VS Code's keys that change whole lines: what to replace with what, and the selection after it. `mark`: what begins a comment.
pub(super) fn line_op(text: &Rope, sel: Range<usize>, op: LineOp, mark: Option<&str>) -> Option<(Range<usize>, String, Range<usize>)> {
    let first = text.offset_to_point(sel.start).row;
    let mut last = text.offset_to_point(sel.end).row;
    if last > first && text.line_start_offset(last) == sel.end {
        last -= 1;
    }
    let (from, to) = (text.line_start_offset(first), text.line_end_offset(last));
    let rows = text.lines_len();
    let part = |a: usize, b: usize| text.slice(a..b).to_string();
    // A new line begins as far in as the one it is beside.
    let lead = |row: usize| text.slice_line(row).chars().take_while(|c| matches!(c, ' ' | '\t')).collect::<String>();
    match op {
        LineOp::Comment => {
            let mark = mark?;
            let old = part(from, to);
            let lines: Vec<&str> = old.split('\n').collect();
            let filled = || lines.iter().filter(|l| !l.trim().is_empty());
            let on = filled().next().is_some() && filled().all(|l| l.trim_start().starts_with(mark));
            let lead = filled().map(|l| l.len() - l.trim_start_matches([' ', '\t']).len()).min().unwrap_or(0);
            let (mut before, mut after) = (0isize, 0isize);
            let mut new: Vec<String> = Vec::with_capacity(lines.len());
            for (i, l) in lines.iter().enumerate() {
                let line = if l.trim().is_empty() {
                    (*l).to_owned()
                } else if on {
                    let at = l.len() - l.trim_start().len();
                    let rest = &l[at + mark.len()..];
                    format!("{}{}", &l[..at], rest.strip_prefix(' ').unwrap_or(rest))
                } else {
                    format!("{}{mark} {}", &l[..lead], &l[lead..])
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
        LineOp::Up if first > 0 => {
            let above = text.line_start_offset(first - 1);
            let by = from - above;
            Some((above..to, format!("{}\n{}", part(from, to), part(above, from - 1)), sel.start - by..sel.end - by))
        }
        LineOp::Down if last + 1 < rows => {
            let end = text.line_end_offset(last + 1);
            let below = part(text.line_start_offset(last + 1), end);
            let by = below.len() + 1;
            Some((from..end, format!("{below}\n{}", part(from, to)), sel.start + by..sel.end + by))
        }
        LineOp::CopyUp => Some((to..to, format!("\n{}", part(from, to)), sel)),
        LineOp::CopyDown => {
            let by = to - from + 1;
            Some((to..to, format!("\n{}", part(from, to)), sel.start + by..sel.end + by))
        }
        LineOp::Delete => {
            let whole = whole_lines(text, first, last);
            let at = whole.start;
            Some((whole, String::new(), at..at))
        }
        LineOp::Above => {
            let lead = lead(first);
            let at = from + lead.len();
            Some((from..from, format!("{lead}\n"), at..at))
        }
        LineOp::Below => {
            let lead = lead(last);
            let at = to + 1 + lead.len();
            Some((to..to, format!("\n{lead}"), at..at))
        }
        LineOp::Up | LineOp::Down => None,
    }
}

/// Lines with the end that goes when they are deleted.
pub fn whole_lines(text: &Rope, first: usize, last: usize) -> Range<usize> {
    let (from, to) = (text.line_start_offset(first), text.line_end_offset(last));
    if last + 1 < text.lines_len() { from..text.line_start_offset(last + 1) } else { from.saturating_sub(1)..to }
}

/// Another text in the editor: only the part that differs is put in, as one step to undo, with the cursor and the place on the
/// screen left where they are. False: it is the same.
pub fn put_text(state: &Entity<EditorState>, new: &str, window: &mut Window, cx: &mut App) -> bool {
    let old = state.read(cx).text().to_string();
    if old == new {
        return false;
    }
    let mut a = old.bytes().zip(new.bytes()).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(a) || !new.is_char_boundary(a) {
        a -= 1;
    }
    let most = old.len().min(new.len()) - a;
    let mut b = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(old.len() - b) || !new.is_char_boundary(new.len() - b) {
        b -= 1;
    }
    let (was, put) = (a..old.len() - b, &new[a..new.len() - b]);
    // Where a place of the old text is in the new one.
    let place = |at: usize| {
        let mut at = if at <= was.start { at } else if at >= was.end { at + new.len() - old.len() } else { was.start + (at - was.start).min(put.len()) };
        while !new.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    state.update(cx, |s, cx| {
        let (sel, top) = (s.selected_range(), s.scroll_y_f64());
        s.set_selected_range(was.clone(), cx);
        s.replace(put.to_owned(), window, cx);
        s.set_selected_range(place(sel.start)..place(sel.end), cx);
        s.set_scroll_y_f64(top, cx);
    });
    true
}
