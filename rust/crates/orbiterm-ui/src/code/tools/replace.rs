//! What the find bar puts in the place of what it found, as Monaco does it: the text as it is or, for a pattern, with its `$1`, `\n`
//! and `\u`; and in the case of what it takes the place of, when that is asked for.
use crate::code::search::Found;

enum Piece {
    Text(String),
    /// A group of the pattern, and what is to be done to its letters: `u` one in capitals, `U` the rest of them, `l` and `L` small.
    Group(usize, Vec<char>),
}

pub(super) struct With {
    pieces: Vec<Piece>,
    keep: bool,
}

impl With {
    /// `pattern`: what was looked for is one; `keep`: the case of what is there.
    pub(super) fn new(with: &str, pattern: bool, keep: bool) -> Self {
        With { pieces: if pattern { read(with) } else { vec![Piece::Text(with.to_string())] }, keep }
    }

    /// What comes in the place of this one.
    pub(super) fn put(&self, found: &Found) -> String {
        if let [Piece::Text(with)] = self.pieces.as_slice() {
            return if self.keep { keep_case(&found[0], with) } else { with.clone() };
        }
        let put = |piece: &Piece| match piece {
            Piece::Text(text) => text.clone(),
            Piece::Group(n, ops) => cased(&group(*n, found), ops),
        };
        self.pieces.iter().map(put).collect()
    }
}

/// Reads "$1", "$&", "$$", "\n", "\t", "\\" and "\u" out of what the user typed.
fn read(with: &str) -> Vec<Piece> {
    let (mut pieces, mut text, mut ops) = (vec![], String::new(), vec![]);
    let mut rest = with.chars().peekable();
    while let Some(c) = rest.next() {
        let Some(&next) = rest.peek() else {
            text.push(c);
            break;
        };
        let group = match (c, next) {
            ('\\', '\\') | ('$', '$') => {
                text.push(c);
                None
            }
            ('\\', 'n') => {
                text.push('\n');
                None
            }
            ('\\', 't') => {
                text.push('\t');
                None
            }
            ('\\', 'u' | 'U' | 'l' | 'L') => {
                ops.push(next);
                None
            }
            ('$', '0' | '&') => Some(0),
            ('$', '1'..='9') => next.to_digit(10),
            _ => {
                text.push(c);
                continue;
            }
        };
        rest.next();
        let Some(mut n) = group else { continue };
        if let Some(d) = rest.peek().filter(|_| n > 0).and_then(|c| c.to_digit(10)) {
            n = n * 10 + d;
            rest.next();
        }
        if !text.is_empty() {
            pieces.push(Piece::Text(std::mem::take(&mut text)));
        }
        pieces.push(Piece::Group(n as usize, std::mem::take(&mut ops)));
    }
    if !text.is_empty() || pieces.is_empty() {
        pieces.push(Piece::Text(text));
    }
    pieces
}

/// A group's text. "$12" is the first group and a 2 when the pattern has no twelfth.
fn group(n: usize, found: &Found) -> String {
    let (mut n, mut after) = (n, String::new());
    loop {
        if n < found.len() {
            return found.get(n).map_or("", |m| m.as_str()).to_string() + &after;
        }
        after.insert_str(0, &(n % 10).to_string());
        n /= 10;
        if n == 0 {
            return format!("${after}");
        }
    }
}

fn cased(text: &str, ops: &[char]) -> String {
    let (mut out, mut ops) = (String::new(), ops.iter().peekable());
    for c in text.chars() {
        match ops.peek() {
            Some('u' | 'U') => out.extend(c.to_uppercase()),
            Some('l' | 'L') => out.extend(c.to_lowercase()),
            _ => out.push(c),
        }
        ops.next_if(|op| matches!(op, 'u' | 'l'));
    }
    out
}

/// `with` in the case `there` has: all capitals, all small, or the first letter's; part by part when both have as many parts between
/// hyphens or underscores.
fn keep_case(there: &str, with: &str) -> String {
    let parts = |mark: char| there.contains(mark) && with.contains(mark) && there.split(mark).count() == with.split(mark).count();
    let by = |mark: char| there.split(mark).zip(with.split(mark)).map(|(t, w)| keep_case(t, w)).collect::<Vec<_>>().join(&mark.to_string());
    match (parts('-'), parts('_')) {
        (true, false) => return by('-'),
        (false, true) => return by('_'),
        _ => {}
    }
    let (Some(first), mut rest) = (there.chars().next(), with.chars()) else { return with.to_string() };
    if there.to_uppercase() == there {
        return with.to_uppercase();
    }
    if there.to_lowercase() == there {
        return with.to_lowercase();
    }
    let Some(c) = rest.next() else { return String::new() };
    if first.is_uppercase() {
        c.to_uppercase().chain(rest).collect()
    } else if first.to_uppercase().ne([first]) {
        c.to_lowercase().chain(rest).collect()
    } else {
        with.to_string()
    }
}
