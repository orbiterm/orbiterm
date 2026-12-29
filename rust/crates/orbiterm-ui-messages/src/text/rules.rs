//! Shapes of code that highlight.js's grammars know and plain word lists don't: regular expressions, `${}` in template strings,
//! function definitions.
use super::*;

/// A regular expression literal that begins at `i`: where it ends, flags included.
pub(super) fn regex_end(code: &str, i: usize) -> Option<usize> {
    let before = code[..i].trim_end();
    let allowed = before.is_empty()
        || before.ends_with(['(', ',', '=', ':', '[', '!', '&', '|', '?', '{', '}', ';', '+', '-', '*', '%', '<', '>', '~', '^'])
        || ["return", "typeof", "case", "in", "of"].iter().any(|k| before.ends_with(k) && !before[..before.len() - k.len()].ends_with(super::word_char));
    if !allowed || code[i..].starts_with("//") || code[i..].starts_with("/*") {
        return None;
    }
    let mut j = i + 1;
    let mut class = false;
    let mut chars = code[j..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\n' => return None,
            '\\' => j += 1 + chars.next().map_or(0, char::len_utf8),
            '[' => {
                class = true;
                j += 1;
            }
            ']' => {
                class = false;
                j += 1;
            }
            '/' if !class => {
                j += 1;
                break;
            }
            _ => j += c.len_utf8(),
        }
        if j >= code.len() {
            return None;
        }
    }
    if !code[..j].ends_with('/') || j == i + 1 {
        return None;
    }
    while code[j..].starts_with(|c: char| c.is_ascii_alphabetic()) {
        j += 1;
    }
    Some(j)
}

/// A template string with `${…}` in it: the string's colour all through, and what is inside the braces coloured as code.
pub(super) fn template_pieces(code: &str, begin: usize, end: usize, lang: &str) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::new();
    let mut from = begin;
    let mut at = begin;
    while let Some(n) = code[at..end].find("${") {
        let open = at + n;
        let mut depth = 0;
        let mut close = None;
        for (k, c) in code[open + 1..end].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + 1 + k);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else { break };
        for (r, t) in highlight(&code[open + 2..close], lang) {
            let (a, b) = (open + 2 + r.start, open + 2 + r.end);
            if a > from {
                out.push((from..a, Tok::Str));
            }
            out.push((a..b, t));
            from = b;
        }
        at = close + 1;
    }
    if from < end {
        out.push((from..end, Tok::Str));
    }
    out
}

/// Whether the word `w` that ends at `j` begins a function's definition (a return type before it, the parameters, then the body
/// or a `;`): where its parameters close.
pub(super) fn definition(code: &str, i: usize, j: usize, lang: &str) -> Option<usize> {
    if !code[j..].starts_with('(') {
        return None;
    }
    let before = code[..i].trim_end_matches([' ', '\t']);
    if !before.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '*' | '>' | ']' | '&')) {
        return None;
    }
    let prev_word: String = before.chars().rev().take_while(|c| super::word_char(*c)).collect::<Vec<_>>().into_iter().rev().collect();
    if ["new", "return", "else", "do", "throw", "case", "sizeof", "goto", "delete", "typeof", "await", "yield"].contains(&prev_word.as_str()) {
        return None;
    }
    let close = matching(code, j)?;
    let mut tail = code[close + 1..].trim_start();
    while let Some(rest) = tail.strip_prefix("throws ").or_else(|| tail.strip_prefix("const ")) {
        tail = rest.trim_start_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | ',' | ' ' | '.')).trim_start();
    }
    let ok = tail.starts_with(['{', ';']) || (lang == "csharp" && tail.starts_with("=>")) || (lang != "java" && tail.starts_with('='));
    ok.then_some(close)
}
