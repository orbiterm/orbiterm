//! Small things about texts that more than one part of the app needs.

use std::cmp::Ordering;
use std::iter::Peekable;
use std::str::Chars;

/// One line of at most `n` characters: whitespace runs become one space, a longer text ends in "…".
pub fn clip(s: &str, n: usize) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n { format!("{}…", t.chars().take(n.saturating_sub(1)).collect::<String>()) } else { t }
}

/// Bytes as small hex digits.
pub fn hex(bytes: impl AsRef<[u8]>) -> String {
    use std::fmt::Write;
    let bytes = bytes.as_ref();
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// 8-4-4-4-12 hex digits.
pub fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36 && b.iter().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_hexdigit() })
}

/// The start of a text, at most `max` UTF-16 units (JavaScript's and the API's length), never half a character.
pub fn cut_utf16(s: &str, max: usize) -> String {
    let mut n = 0;
    s.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= max
        })
        .collect()
}

/// FNV-1a: a text's number, the same on every run.
pub fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// A piece of an address with every byte as %XX but ASCII letters, digits and those in `plain`.
pub fn percent_encode(s: &str, plain: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || plain.contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// A piece of an address with its %20s and the like as what they stand for; a "%" that starts none stays.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let digit = |c: u8| char::from(c).to_digit(16);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if let [b'%', h, l, ..] = b[i..]
            && let (Some(h), Some(l)) = (digit(h), digit(l))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where a character stands among the others, as in the browser's order: blanks and marks, digits, letters. An accent doesn't count.
fn rank(c: char) -> (u8, u32) {
    let marks = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    let c = c.to_lowercase().next().unwrap_or(c);
    if !c.is_alphanumeric() {
        return (0, marks.find(c).map_or(c as u32, |i| i as u32));
    }
    let (letter, behind) = match c {
        'à'..='å' => ('a', 0),
        'ç' => ('c', 0),
        'è'..='ë' => ('e', 0),
        'ğ' => ('g', 0),
        'ì'..='ï' => ('i', 0),
        'ı' => ('i', 1),
        'ñ' => ('n', 0),
        'ò'..='ö' => ('o', 0),
        'ş' => ('s', 0),
        'ù'..='ü' => ('u', 0),
        c => (c, 0),
    };
    (1 + u8::from(!c.is_ascii_digit()), letter as u32 * 2 + behind)
}

/// Names in the order people read them: numbers by their value ("a2" before "a10"), case and accents aside.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    // The digits that come next, without the zeros in front.
    let number = |of: &mut Peekable<Chars>| {
        let digits: String = std::iter::from_fn(|| of.next_if(char::is_ascii_digit)).collect();
        digits.trim_start_matches('0').to_owned()
    };
    loop {
        let order = match (x.peek().copied(), y.peek().copied()) {
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (n, m) = (number(&mut x), number(&mut y));
                n.len().cmp(&m.len()).then_with(|| n.cmp(&m))
            }
            (Some(c), Some(d)) => {
                (x.next(), y.next());
                rank(c).cmp(&rank(d))
            }
            (left, right) => return left.is_some().cmp(&right.is_some()),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}
