//! ORBITERM: where a line may be broken, as the browsers have it: WebKit on the Mac, Chromium on Windows (measured). Between two
//! ASCII characters both go by a table of their own, else by UAX #14. A path, a URL or `a.b(c)` is so one word.
use icu_segmenter::{
    LineSegmenter, LineSegmenterBorrowed,
    options::{LineBreakOptions, LineBreakStrictness},
};

const AFTER: &[u8] = b"!\"#%&)*+,.:;=>?\\]|}~";
const NOT_AFTER_QUESTION: &[u8] = b"!\"'),./:;?]}";

/// Whether a line may break between the ASCII signs `a` and `b`; `before` is what stands in front of `a`.
fn ascii_break(before: u8, a: u8, b: u8, webkit: bool) -> bool {
    match a {
        // Not in "-1", which may be a number, but in "2026-12" and "ABCD-1234".
        b'-' if b.is_ascii_digit() => before.is_ascii_alphanumeric(),
        b'-' if webkit => !matches!(b, b',' | b'.'),
        b'-' => !matches!(b, b'!' | b'$' | b')' | b',' | b'.' | b'/' | b':' | b';' | b'?' | b']' | b'}'),
        b'?' => !NOT_AFTER_QUESTION.contains(&b),
        _ => matches!(b, b'(' | b'<' | b'[' | b'{') && AFTER.contains(&a),
    }
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

/// A sign before or after a number: a currency, a percent, a degree.
fn is_number_sign(c: char) -> bool {
    matches!(c, '$' | '+' | '%' | '\u{a2}'..='\u{a5}' | '°' | '±' | '−' | '′' | '″' | '‰' | '\u{20a0}'..='\u{20bf}' | '℃' | '№' | '％' | '＄' | '￥' | '￡')
}

fn is_opening(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '¡' | '¿' | '‚' | '„' | '〈' | '《' | '「' | '『' | '【' | '〔' | '〝' | '（' | '［' | '｛' | '｢')
}

fn is_closing(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '、' | '。' | '〉' | '》' | '」' | '』' | '】' | '〕' | '〟' | '，' | '．' | '）' | '］' | '｝' | '｡' | '､' | '｣')
}

/// Chinese, Japanese, Korean and emoji, which are broken between any two.
fn is_wide(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff01}'..='\u{ffdc}' | '\u{1f300}'..='\u{1faff}' | '\u{20000}'..='\u{3ffff}')
}

/// The text with its curly quotes as opening and closing signs of the same length, where the browser takes them for that.
fn quotes_as_brackets(text: &str, webkit: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let between_wide = !webkit && before.is_some_and(is_wide) && chars.peek().copied().is_some_and(is_wide);
        out.push(match c {
            '“' | '‘' if webkit => '‚',
            '”' if webkit => '⁆',
            '“' | '‘' if between_wide => '〝',
            '”' | '’' if between_wide => '〟',
            _ => c,
        });
        before = Some(c);
    }
    out
}

fn segmenter(webkit: bool) -> LineSegmenterBorrowed<'static> {
    let mut options = LineBreakOptions::default();
    options.strictness = Some(if webkit { LineBreakStrictness::Strict } else { LineBreakStrictness::Normal });
    LineSegmenter::new_for_non_complex_scripts(options)
}

/// Adds the byte offsets in `text` at which a line may break.
pub(crate) fn line_breaks(text: &str, webkit: bool, breaks: &mut Vec<usize>) {
    if text.is_ascii() {
        let bytes = text.as_bytes();
        for ix in 1..bytes.len() {
            let (a, b) = (bytes[ix - 1], bytes[ix]);
            let space = is_space(a as char);
            if !is_space(b as char) && (space || ascii_break(if ix > 1 { bytes[ix - 2] } else { b' ' }, a, b, webkit)) {
                breaks.push(ix);
            }
        }
        return;
    }
    let quoted = text.contains(['“', '”', '‘', '’']).then(|| quotes_as_brackets(text, webkit));
    let text = quoted.as_deref().unwrap_or(text);
    let mut unicode = segmenter(webkit).segment_str(text).peekable();
    let (mut before, mut a) = (' ', ' ');
    let mut chars = text.char_indices();
    while let Some((ix, b)) = chars.next() {
        while unicode.next_if(|at| *at < ix).is_some() {}
        let allowed = unicode.peek() == Some(&ix);
        let digit_after = || chars.clone().next().is_some_and(|(_, c)| c.is_ascii_digit());
        let breaks_here = if ix == 0 || is_space(b) {
            false
        } else if is_space(a) {
            true
        } else if a.is_ascii() && b.is_ascii() {
            ascii_break(if before.is_ascii() { before as u8 } else { b' ' }, a as u8, b as u8, webkit)
                // WebKit's own: "barış/ev" may break after the "/", "bari/ev" may not.
                || (webkit && allowed && before > '\u{ff}' && b.is_ascii_alphabetic())
        } else if matches!(a, '-' | '‐') && is_space(before) && !is_wide(b) && !(webkit && b <= '\u{ff}') {
            // A hyphen in front of a word belongs to it.
            false
        } else {
            allowed
                || (is_number_sign(a) && is_opening(b) && !digit_after())
                || (is_closing(a) && is_number_sign(b) && !before.is_ascii_digit())
        };
        if breaks_here {
            breaks.push(ix);
        }
        (before, a) = (a, b);
    }
}
