//! The profanity filter for profile comments (web/profanity.js): done for whoever reads, while the comment is drawn: a listed
//! word shows as three hearts (Steam's). The stored text never changes. Words are written plain (no capitals, no Turkish
//! letters) and matched whatever way they are typed: i/dotless i, s/s-cedilla, g/g-breve, c/c-cedilla, o/o-umlaut and
//! u/u-umlaut stand for each other. A word matches whole, never inside a longer one ("class" is safe); a stem also matches
//! the endings people add ("fucking", "siktirgit"). Keep it short and sure: a wrong mask is worse than a miss.

/// The three hearts.
pub const MASK: &str = "\u{2665}\u{2665}\u{2665}";

/// Matched with endings (the stem, then any letters).
const STEMS: &[&str] = &[
    // English
    "fuck", "shit", "bitch", "bastard", "asshole", "cunt", "whore", "slut", "wank", "twat", "nigger", "nigga", "faggot",
    // Turkish
    "orospu", "siktir", "sikik", "sikis", "sikeyim", "sikerim", "sikim", "yarrak", "yarak", "pezevenk", "gavat", "amcik", "amina", "ibne",
    "kahpe", "serefsiz", "gotveren", "gotunu",
];

/// Matched only as the whole word (short, or common inside other words). "pu\u{15f}t" and "anan\u{131}" are written with their
/// Turkish letters.
const WORDS: &[&str] = &["dick", "dicks", "cock", "cocks", "pussy", "retard", "retarded", "pu\u{15f}t", "amk", "aq", "bok", "sik", "anani", "anan\u{131}"];

/// A letter folded so that the spellings that stand for each other are one: i, dotless i and dotted capital I are i; s and
/// s-cedilla are s; and so on.
fn fold(c: char) -> char {
    let lower = c.to_lowercase().next().unwrap_or(c);
    match lower {
        '\u{131}' | '\u{130}' => 'i',
        '\u{15f}' => 's',
        '\u{11f}' => 'g',
        '\u{e7}' => 'c',
        '\u{f6}' => 'o',
        '\u{fc}' => 'u',
        // A capital dotted I lowercases to "i" plus a combining dot: the first char is already i.
        other => other,
    }
}

fn is_letter(c: char) -> bool {
    c.is_alphanumeric()
}

fn folded(s: &str) -> Vec<char> {
    // NFC is what the word list is written in; text typed with a combining dot is rare and left alone, as the original.
    s.chars().map(fold).collect()
}

fn listed(word: &[char]) -> bool {
    let starts = |w: &str| {
        let w: Vec<char> = folded(w);
        word.len() >= w.len() && word[..w.len()] == w[..]
    };
    STEMS.iter().any(|s| starts(s)) || WORDS.iter().any(|w| folded(w) == word)
}

/// Whether a listed word that is also how "sik" (often, tight: "sik sik", "sikisti") and "sik" (smart) begin: those
/// spellings are left alone: a dotless i right after s, or s-cedilla before the vowel.
fn not_that(raw: &[char]) -> bool {
    // /^(?:[sS]\u{131}|[\u{15f}\u{15e}][i\u{131}\u{130}I])k/u: case-sensitive, as the original.
    matches!(
        (raw.first().copied(), raw.get(1).copied(), raw.get(2).copied()),
        (Some('s' | 'S'), Some('\u{131}'), Some('k')) | (Some('\u{15f}' | '\u{15e}'), Some('i' | '\u{131}' | '\u{130}' | 'I'), Some('k'))
    )
}

/// `text` with every listed word turned into the mask (plain text in, plain text out).
pub fn mask(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if !is_letter(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // A run of letters and digits is a word.
        let start = i;
        while i < chars.len() && is_letter(chars[i]) {
            i += 1;
        }
        let raw = &chars[start..i];
        let word: Vec<char> = raw.iter().map(|c| fold(*c)).collect();
        if listed(&word) && !not_that(raw) {
            out.push_str(MASK);
        } else {
            out.extend(raw);
        }
    }
    out
}
