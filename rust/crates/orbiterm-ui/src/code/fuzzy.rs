//! How what was typed is found in a word or a name, with VS Code's rules (its filters.ts), and how the letters found are lit.
use super::*;

/// The letters at these places (counted in letters) in bold, in Monaco's blue.
pub(super) fn lit(text: &str, places: &[usize]) -> Vec<(Range<usize>, HighlightStyle)> {
    let color = crate::hand::either(rgb(0x2aaaff).into(), c("amber"));
    let hit = HighlightStyle { color: Some(color), font_weight: Some(FontWeight::BOLD), ..Default::default() };
    text.char_indices().enumerate().filter(|(n, _)| places.contains(n)).map(|(_, (at, c))| (at..at + c.len_utf8(), hit)).collect()
}

fn low(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

// ---------- a command's name ----------

/// A small letter without its mark: "ğ" is found with "g".
fn plain(c: char) -> char {
    match low(c) {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ğ' => 'g',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'ş' => 's',
        'ù'..='ü' => 'u',
        c => c,
    }
}

fn between_words(c: char) -> bool {
    c.is_whitespace() || "()[]{}<>`'\"-/;:,.?!".contains(c)
}

/// Where `query` is in a name: at its start, at the starts of its words one after the other ("gtl" in "Go to Line"), or somewhere in
/// one piece.
pub fn in_name(query: &str, name: &str) -> Option<Vec<usize>> {
    let query: Vec<char> = query.trim().chars().map(plain).collect();
    let name: Vec<char> = name.chars().map(plain).collect();
    if name.starts_with(&query) {
        return Some((0..query.len()).collect());
    }
    let starts = (0..name.len()).filter(|&i| i == 0 || between_words(name[i]) || between_words(name[i - 1]));
    let whole = || name.windows(query.len()).position(|w| w == query.as_slice()).map(|at| (at..at + query.len()).collect());
    starts.clone().find_map(|at| from_word(&query, &name, at)).or_else(whole)
}

/// `query` from this letter on: each of its letters right after the last one, or at the start of a later word.
fn from_word(query: &[char], name: &[char], at: usize) -> Option<Vec<usize>> {
    let Some((first, rest)) = query.split_first() else { return Some(vec![]) };
    let there = *name.get(at)?;
    if *first != there && !(between_words(*first) && between_words(there)) {
        return None;
    }
    let later = (at + 2..name.len()).filter(|&i| between_words(name[i]) || between_words(name[i - 1]));
    let mut places = std::iter::once(at + 1).chain(later).find_map(|next| from_word(rest, name, next))?;
    if *first == there {
        places.insert(0, at);
    }
    Some(places)
}

// ---------- a word of the text ----------

/// The longest that is compared.
const MOST: usize = 128;

/// How well what was typed is found in a word as letters in order, with their places; the higher the better. Two letters typed in the
/// wrong order are forgiven (`forgive`), for a little less.
pub fn fuzzy(typed: &str, word: &str, forgive: bool) -> Option<(i32, Vec<usize>)> {
    let (typed, word): (Vec<char>, Vec<char>) = (typed.chars().collect(), word.chars().collect());
    let mut best = score(&typed, &word);
    if forgive && typed.len() >= 3 {
        for i in 1..(typed.len() - 1).min(7) {
            if typed[i] == typed[i + 1] {
                continue;
            }
            let mut other = typed.clone();
            other.swap(i, i + 1);
            if let Some((n, places)) = score(&other, &word).map(|(n, p)| (n - 3, p)).filter(|(n, _)| best.as_ref().is_none_or(|b| *n > b.0)) {
                best = Some((n, places));
            }
        }
    }
    best
}

#[derive(Clone, Copy, PartialEq)]
enum From {
    Letter,
    Left,
    LeftLeft,
}

/// One cell: the best up to here, how many letters in a row end here, and where it comes from.
#[derive(Clone, Copy)]
struct Cell {
    score: i32,
    run: i32,
    from: From,
}

/// VS Code's `fuzzyScore`.
fn score(typed: &[char], word: &[char]) -> Option<(i32, Vec<usize>)> {
    let (typed, word) = (&typed[..typed.len().min(MOST)], &word[..word.len().min(MOST)]);
    let (t, w): (Vec<char>, Vec<char>) = (typed.iter().map(|c| low(*c)).collect(), word.iter().map(|c| low(*c)).collect());
    let (rows, cols) = (t.len(), w.len());
    if rows == 0 || rows > cols {
        return None;
    }
    // The first and the last place each letter can be at.
    let (mut min, mut max) = (vec![0; rows], vec![0; rows]);
    let mut at = 0;
    for (i, c) in t.iter().enumerate() {
        at += w[at..].iter().position(|x| x == c)?;
        min[i] = at;
        at += 1;
    }
    at = cols;
    for (i, c) in t.iter().enumerate().rev() {
        at = w[..at].iter().rposition(|x| x == c)?;
        max[i] = at;
    }
    let mut table = vec![Cell { score: 0, run: 0, from: From::Letter }; (rows + 1) * (cols + 1)];
    let cell = |row: usize, col: usize| row * (cols + 1) + col;
    let mut strong = false;
    for row in 1..=rows {
        let i = row - 1;
        for at in min[i]..max.get(row).copied().unwrap_or(cols) {
            let col = at + 1;
            let before = table[cell(row - 1, col - 1)];
            let here = (at <= max[i] && t[i] == w[at]).then(|| letter(typed, word, &w, i, at, before.run == 0, &mut strong) + before.score);
            let from = |back: usize| {
                let c = table[cell(row, col - back)];
                (c.score - if c.run > 0 { 5 } else { 0 }, c.run)
            };
            let left = (at > min[i]).then(|| from(1).0);
            let far = (at > min[i] + 1 && from(1).1 > 0).then(|| from(2).0);
            table[cell(row, col)] = match (here, left, far) {
                (_, _, Some(f)) if left.is_none_or(|l| f >= l) && here.is_none_or(|h| f >= h) => Cell { score: f, run: 0, from: From::LeftLeft },
                (_, Some(l), _) if here.is_none_or(|h| l >= h) => Cell { score: l, run: 0, from: From::Left },
                (Some(h), _, _) => Cell { score: h, run: before.run + 1, from: From::Letter },
                _ => return None,
            };
        }
    }
    // A word that has the first letter only somewhere inside isn't meant.
    if !strong {
        return None;
    }
    let (mut row, mut col) = (rows, cols);
    let (mut total, mut run, mut last) = (table[cell(row, col)].score, 0, 0);
    let mut places = vec![];
    while row >= 1 {
        let mut to = col;
        while to >= 1 {
            match table[cell(row, to)].from {
                From::LeftLeft => to = to.saturating_sub(2),
                From::Left => to -= 1,
                From::Letter => break,
            }
        }
        // The letters before one found are taken in one piece where they can be.
        if run > 1 && t[row - 1] == w[col - 1] && to > 0 && word[to - 1] == w[to - 1] && run + 1 > table[cell(row, to)].run {
            to = col;
        }
        run = if to == col { run + 1 } else { 1 };
        if last == 0 {
            last = to;
        }
        row -= 1;
        col = to.checked_sub(1)?;
        places.push(col);
    }
    places.reverse();
    if rows == cols {
        total += 2;
    }
    Some((total - (last as i32 - rows as i32), places))
}

fn apart(c: char) -> bool {
    matches!(c, '_' | '-' | '.' | ' ' | '/' | '\\' | '\'' | '"' | ':' | '$' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}')
}

/// What one letter found is worth. `fresh`: the one before it wasn't found right before it.
fn letter(typed: &[char], word: &[char], small: &[char], i: usize, at: usize, fresh: bool, strong: &mut bool) -> i32 {
    let capital = |at: usize| word[at] != small[at];
    let after_gap = at > 0 && (apart(small[at - 1]) || small[at - 1] == '\t');
    let (mut worth, mut gap) = (1, false);
    if at == i {
        worth = if typed[i] == word[at] { 7 } else { 5 };
    } else if capital(at) && !capital(at - 1) {
        (worth, gap) = (if typed[i] == word[at] { 7 } else { 5 }, true);
    } else if apart(small[at]) && !apart(small[at - 1]) {
        worth = 5;
    } else if after_gap {
        (worth, gap) = (5, true);
    }
    *strong |= worth > 1 && i == 0;
    gap |= capital(at) || after_gap;
    let far = if gap { 3 } else { 5 };
    if i == 0 {
        worth -= if at > 0 { far } else { 0 };
    } else {
        worth += i32::from(gap == fresh) * if fresh { 2 } else { 1 };
    }
    if at + 1 == word.len() { worth - far } else { worth }
}
