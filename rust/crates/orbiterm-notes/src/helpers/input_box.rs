//! What an AI's input box shows, read from the screen: from the prompt mark to the caret, and what stands after it.

use crate::mcp::send::empty_or_placeholder;
use orbiterm_base::screen::{Look, Screen};

pub struct InputBox {
    /// From the prompt mark to the caret, over every row it wraps to, without spaces and box characters.
    pub before: String,
    /// From the caret to the box's end, the same way.
    pub after: String,
    /// Proved empty: the caret stands at the mark, and behind it is nothing or only the AI's own faint text.
    pub empty: bool,
    pub cols: usize,
    pub rows: usize,
}

const FRAME: [char; 3] = ['│', '┃', '|'];
const RULES: [char; 9] = ['─', '━', '═', '╰', '└', '┗', '╭', '┌', '┏'];
const MARKS: [char; 5] = ['>', '❯', '›', '!', '→'];

/// Text without what a wrapped box adds or loses.
pub fn squeezed(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !FRAME.contains(c)).collect()
}

fn letter(cell: &Look) -> char {
    cell.text.chars().next().unwrap_or(' ')
}

fn first(row: &[Look]) -> Option<char> {
    row.iter().map(letter).find(|c| *c != ' ')
}

/// `own_caret`: the AI draws its caret itself, as the only inverse cell in the box.
pub fn read(screen: &Screen, own_caret: bool) -> Option<InputBox> {
    let rows = &screen.rows;
    for y in (0..rows.len()).rev().take(30) {
        let lead = rows[y].iter().take_while(|c| letter(c) == ' ' || FRAME.contains(&letter(c))).count();
        let Some(mark) = rows[y].get(lead).map(letter).filter(|c| MARKS.contains(c)) else { continue };
        // A shell command of the AI's own.
        if mark == '!' {
            return None;
        }
        let bottom = bottom(rows, y, lead);
        let caret = caret(screen, y, bottom, own_caret)?;
        return Some(between(screen, (lead, y), caret, bottom));
    }
    None
}

/// The row past the box's last one. The text runs to the first rule or blank row below the prompt line; a draft can have empty lines
/// in it, so past a blank row the box goes on as far as its own background does (Codex, Cursor) or to its bottom rule (Claude,
/// Antigravity). With neither, plain text further down counts as the box's too.
fn bottom(rows: &[Vec<Look>], y: usize, lead: usize) -> usize {
    let end = (y + 1..rows.len()).find(|r| first(&rows[*r]).is_none_or(|c| RULES.contains(&c))).unwrap_or(rows.len());
    if end == rows.len() || first(&rows[end]).is_some() {
        return end;
    }
    if let Some(own) = rows[y][lead].behind {
        return (end..rows.len()).find(|r| rows[*r].get(lead).and_then(|c| c.behind) != Some(own)).unwrap_or(rows.len());
    }
    if let Some(rule) = (end..rows.len()).find(|r| first(&rows[*r]).is_some_and(|c| RULES.contains(&c))) {
        return rule;
    }
    let next = (end..rows.len()).find(|r| first(&rows[*r]).is_some());
    let typed = |r: usize| rows[r].iter().find(|c| letter(c) != ' ').is_some_and(|c| c.plain && !c.dim);
    next.filter(|r| typed(*r)).map_or(end, |r| r + 1)
}

fn caret(screen: &Screen, y: usize, bottom: usize, own: bool) -> Option<(usize, usize)> {
    if !own {
        return Some(screen.cursor).filter(|c| (y..bottom).contains(&c.1));
    }
    let mut inverse = (y..bottom).flat_map(|r| screen.rows[r].iter().enumerate().filter(|(_, c)| c.inverse).map(move |(x, _)| (x, r)));
    inverse.next().filter(|_| inverse.next().is_none())
}

fn between(screen: &Screen, (lead, y): (usize, usize), (cx, cy): (usize, usize), bottom: usize) -> InputBox {
    let rows = &screen.rows;
    let text = |r: usize, from: usize, to: usize| -> String {
        let to = to.min(rows[r].len());
        rows[r][from.min(to)..to].iter().map(|c| if c.text.is_empty() { " " } else { c.text.as_str() }).collect()
    };
    let before: String = (y..=cy).map(|r| squeezed(&text(r, if r == y { lead + 1 } else { 0 }, if r == cy { cx } else { screen.cols }))).collect();
    let row = text(cy, cx, screen.cols);
    let later: String = (cy + 1..bottom).map(|r| squeezed(&text(r, 0, screen.cols))).collect();
    let rest = row.trim().trim_end_matches(|c: char| c.is_whitespace() || FRAME.contains(&c));
    // Most draw such text dim, Antigravity in bright black; the caret may sit inverse on its first letter.
    let faint = || {
        (cy..bottom).all(|r| {
            rows[r].iter().enumerate().skip(if r == cy { cx } else { 0 }).all(|(x, c)| {
                letter(c) == ' ' || FRAME.contains(&letter(c)) || ((x, r) == (cx, cy) && c.inverse) || c.dim || c.grey
            })
        })
    };
    let at_mark = before.is_empty() && cy == y && cx <= lead + 2;
    let empty = at_mark && ((later.is_empty() && empty_or_placeholder(rest)) || faint());
    InputBox { before, after: squeezed(&row) + &later, empty, cols: screen.cols, rows: rows.len() }
}
