//! The colours of the languages that are not words and braces: HTML/XML, Markdown, YAML, CSS.
use super::css_names::{ATTRS, TAGS};
use super::*;

/// The functions highlight.js colours in a stylesheet's values.
const FUNCTIONS: &[&str] = &[
    "attr", "blur", "brightness", "calc", "circle", "contrast", "cubic-bezier", "drop-shadow", "ellipse", "env", "fit-content", "grayscale", "hsl", "hsla", "hue-rotate", "hwb", "image", "inset", "invert", "lab", "lch", "linear-gradient", "matrix",
    "matrix3d", "max", "min", "minmax", "oklab", "oklch", "opacity", "perspective", "polygon", "radial-gradient", "ray", "repeat", "repeating-linear-gradient", "repeating-radial-gradient", "rgb", "rgba", "rotate", "rotate3d", "rotateX", "rotateY",
    "rotateZ", "saturate", "scale", "scale3d", "scaleX", "scaleY", "scaleZ", "sepia", "skew", "skewX", "skewY", "steps", "translate", "translate3d", "translateX", "translateY", "translateZ", "var", "clamp", "conic-gradient",
];

pub(super) fn highlight_xml(code: &str) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < code.len() {
        let rest = &code[i..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(code.len(), |n| i + n + 3);
            out.push((i..end, Tok::Comment));
            i = end;
        } else if rest.starts_with("<?") {
            let end = rest.find("?>").map_or(code.len(), |n| i + n + 2);
            let mut at = i;
            while let Some(q) = code[at..end].find(['"', '\'']) {
                let open = at + q;
                let Some(len) = code[open + 1..end].find(&code[open..open + 1]) else { break };
                out.push((at..open, Tok::Meta));
                out.push((open..open + len + 2, Tok::Str));
                at = open + len + 2;
            }
            out.push((at..end, Tok::Meta));
            i = end;
        } else if rest.starts_with("<![") {
            i = rest.find("]]>").map_or(code.len(), |n| i + n + 3);
        } else if rest.starts_with("<!") {
            let end = rest.find('>').map_or(code.len(), |n| i + n + 1);
            let decl = &code[i..end];
            let head = decl.find(char::is_whitespace).unwrap_or(decl.len());
            out.push((i..i + head, Tok::Meta));
            let mut at = head;
            while at < decl.len() {
                let c = decl[at..].chars().next().unwrap_or(' ');
                if c == '"' || c == '\'' {
                    let close = decl[at + 1..].find(c).map_or(decl.len(), |n| at + n + 2);
                    out.push((i + at..i + close, Tok::Str));
                    at = close;
                } else if c == '>' {
                    out.push((i + at..i + at + 1, Tok::Meta));
                    at += 1;
                } else if c.is_whitespace() {
                    at += c.len_utf8();
                } else {
                    let stop = decl[at..].find(|d: char| d.is_whitespace() || d == '>' || d == '"').map_or(decl.len(), |n| at + n);
                    out.push((i + at..i + stop, Tok::Keyword));
                    at = stop;
                }
            }
            i = end;
        } else if rest.starts_with('<') {
            let end = rest.find('>').map_or(code.len(), |n| i + n + 1);
            let tag = &code[i..end];
            let from = if tag.starts_with("</") { 2 } else { 1 };
            let name_end = tag[from..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').map_or(tag.len(), |n| n + from);
            out.push((i + from..i + name_end, Tok::Keyword));
            let mut j = i + name_end;
            while j < end {
                let rest = &code[j..end];
                let Some(eq) = rest.find('=') else { break };
                let name_start = rest[..eq].rfind(char::is_whitespace).map_or(0, |n| n + 1);
                out.push((j + name_start..j + eq, Tok::Attr));
                let after = &rest[eq + 1..];
                if let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'')
                    && let Some(close) = after[1..].find(q)
                {
                    entities(code, j + eq + 1, j + eq + 1 + close + 2, &mut out);
                    j += eq + 1 + close + 2;
                    continue;
                }
                j += eq + 1;
            }
            i = end;
        } else if rest.starts_with('&') && let Some(n) = rest.find(';').filter(|n| *n < 12 && rest[1..*n].chars().all(|c| c.is_alphanumeric() || c == '#')) {
            out.push((i..i + n + 1, Tok::Number));
            i += n + 1;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// A string with `&amp;`-like entities in it: the entities are values, the rest is the string.
fn entities(code: &str, from: usize, end: usize, out: &mut Vec<(Range<usize>, Tok)>) {
    let mut at = from;
    let mut i = from;
    while let Some(n) = code[i..end].find('&') {
        let a = i + n;
        match code[a..end].find(';').filter(|k| *k < 12 && code[a + 1..a + *k].chars().all(|c| c.is_alphanumeric() || c == '#')) {
            Some(k) => {
                if a > at {
                    out.push((at..a, Tok::Str));
                }
                out.push((a..a + k + 1, Tok::Number));
                at = a + k + 1;
                i = at;
            }
            None => i = a + 1,
        }
    }
    if at < end {
        out.push((at..end, Tok::Str));
    }
}

pub(super) fn highlight_markdown(code: &str) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in code.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        let end = at + body.len();
        let hashes = body.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && body[hashes..].starts_with(' ') {
            out.push((at..end, Tok::Title));
        } else if body.starts_with('>') {
            out.push((at..end, Tok::Comment));
        } else {
            let mut from = 0;
            while let Some(a) = body[from..].find('[') {
                let open = from + a;
                let Some(close) = body[open..].find("](") else { break };
                out.push((at + open + 1..at + open + close, Tok::Str));
                from = open + close + 2;
            }
        }
        at += line.len();
    }
    out
}

pub(super) fn highlight_yaml(code: &str) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::new();
    let mut at = 0;
    // The indent of a `|` or `>` block scalar: lines indented deeper than it are its text.
    let mut block: Option<usize> = None;
    for line in code.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        let indent = body.len() - body.trim_start().len();
        let text = body.trim_start();
        let base = at + indent;
        at += line.len();
        if let Some(b) = block {
            if text.is_empty() || indent > b {
                if !text.is_empty() {
                    out.push((base..base + text.len(), Tok::Str));
                }
                continue;
            }
            block = None;
        }
        if text.starts_with('#') {
            out.push((base..base + text.len(), Tok::Comment));
            continue;
        }
        let merge = text.starts_with("<<:");
        let (mut from, mut rest) = (base, text);
        let item = rest.starts_with("- ");
        if item {
            from += 2;
            rest = &rest[2..];
        }
        let quoted = rest.starts_with(['"', '\'']);
        let colon = if quoted {
            rest[1..].find(&rest[..1]).and_then(|q| rest[q + 2..].starts_with(':').then_some(q + 2))
        } else {
            rest.find(": ").or_else(|| rest.ends_with(':').then(|| rest.len() - 1))
        };
        let mut value = rest;
        let mut vfrom = from;
        if let Some(k) = colon {
            out.push((from..from + k + 1, if merge { Tok::Str } else { Tok::Attr }));
            value = &rest[k + 1..];
            vfrom = from + k + 1;
        }
        let lead = value.len() - value.trim_start().len();
        let (vfrom, value) = (vfrom + lead, value.trim_start());
        let value = value.find(" #").map_or(value, |n| &value[..n]).trim_end();
        if value.is_empty() {
            continue;
        }
        if colon.is_some() && matches!(value, "|" | ">" | "|-" | ">-" | "|+" | ">+") {
            block = Some(indent + if item { 2 } else { 0 });
            out.push((vfrom..vfrom + value.len(), Tok::Str));
        } else if value.starts_with(['&', '*']) {
            let n = value[1..].find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-'))).map_or(value.len(), |n| n + 1);
            out.push((vfrom..vfrom + n, Tok::Meta));
        } else if value.starts_with(['[', '{']) {
            flow(value, vfrom, &mut out);
        } else if LITERALS.contains(&value) || matches!(value, "yes" | "no") || value.trim_start_matches('-').starts_with(|c: char| c.is_ascii_digit()) && value.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '_')) || value.parse::<f64>().is_ok() {
            out.push((vfrom..vfrom + value.len(), Tok::Number));
        } else {
            out.push((vfrom..vfrom + value.len(), Tok::Str));
        }
    }
    out
}

/// A `[a, b]` or `{k: v}` value: numbers, keys and the values after them.
fn flow(value: &str, from: usize, out: &mut Vec<(Range<usize>, Tok)>) {
    let mut at = 0;
    let mut after_key = false;
    while at < value.len() {
        let c = value[at..].chars().next().unwrap_or(' ');
        if matches!(c, '[' | ']' | '{' | '}' | ',' | ' ') {
            after_key &= c == ' ';
            at += 1;
            continue;
        }
        let stop = value[at..].find([',', ']', '}']).map_or(value.len(), |n| at + n);
        let item = value[at..stop].trim_end();
        if let Some(k) = item.find(':').filter(|k| item[k + 1..].is_empty() || item[k + 1..].starts_with(' ')) {
            out.push((from + at..from + at + k + 1, Tok::Attr));
            after_key = true;
            at += k + 1;
            continue;
        }
        let tok = if item.parse::<f64>().is_ok() { Tok::Number } else { Tok::Str };
        if tok == Tok::Number || after_key {
            out.push((from + at..from + at + item.len(), tok));
        }
        after_key = false;
        at = stop;
    }
}

pub(super) fn highlight_css(code: &str) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::new();
    let b = code.as_bytes();
    let mut i = 0;
    // 0: outside any block (selectors), else inside a declaration block.
    let mut depth = 0usize;
    // Whether this statement is a rule head (up to a `{`) or a declaration (up to a `;`).
    let mut head = true;
    let mut value = false;
    let mut paren = 0usize;
    // The at-rule the statement began with: its `url(` is plain.
    let mut at_rule = false;
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
    while i < b.len() {
        let c = b[i];
        if code[i..].starts_with("/*") {
            let end = code[i..].find("*/").map_or(code.len(), |n| i + n + 2);
            out.push((i..end, Tok::Comment));
            i = end;
            continue;
        }
        if c == b'"' || c == b'\'' {
            let end = code[i + 1..].find(c as char).map_or(code.len(), |n| i + n + 2);
            out.push((i..end, Tok::Str));
            i = end;
            continue;
        }
        match c {
            b'{' => {
                at_rule = false;
                depth += 1;
                value = false;
                paren = 0;
                // Whether what follows is a rule head again: up to a `{` and not a `;` or `}` first.
                let next = code[i + 1..].find(['{', ';', '}']).map(|n| i + 1 + n);
                head = next.is_some_and(|n| b[n] == b'{');
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                value = false;
                head = depth == 0 || code[i + 1..].find(['{', ';', '}']).is_some_and(|n| b[i + 1 + n] == b'{');
            }
            b';' if paren == 0 => {
                at_rule = false;
                value = false;
                head = code[i + 1..].find(['{', ';', '}']).is_some_and(|n| b[i + 1 + n] == b'{');
            }
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b':' if !head && paren == 0 && !value => value = true,
            _ => {}
        }
        if matches!(c, b'{' | b'}' | b';' | b'(' | b')' | b':') {
            i += 1;
            continue;
        }
        if c == b'@' {
            at_rule = true;
            let end = (i + 1..b.len()).find(|j| !ident(b[*j])).unwrap_or(b.len());
            out.push((i..end, Tok::Keyword));
            i = end;
            continue;
        }
        if c == b'!' {
            let end = (i + 1..b.len()).find(|j| !ident(b[*j])).unwrap_or(b.len());
            out.push((i..end, Tok::Meta));
            i = end;
            continue;
        }
        if head && paren == 0 && (c == b'.' || c == b'#') {
            let end = (i + 1..b.len()).find(|j| !ident(b[*j])).unwrap_or(b.len());
            out.push((i..end, Tok::Title));
            i = end;
            continue;
        }
        if c == b'#' && (value || paren > 0) {
            let end = (i + 1..b.len()).find(|j| !b[*j].is_ascii_hexdigit()).unwrap_or(b.len());
            out.push((i..end, Tok::Number));
            i = end;
            continue;
        }
        if c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit) && !head {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let end = (i + 1..b.len()).find(|j| !(b[*j].is_ascii_alphanumeric() || b[*j] == b'.' || b[*j] == b'%')).unwrap_or(b.len());
            out.push((i..end, Tok::Number));
            i = end;
            continue;
        }
        if ident(c) {
            let end = (i + 1..b.len()).find(|j| !ident(b[*j])).unwrap_or(b.len());
            let word = &code[i..end];
            let call = b.get(end) == Some(&b'(');
            if call && word == "url" && at_rule {
                i = end;
                continue;
            }
            if call && word == "url" {
                out.push((i..end, Tok::Keyword));
                // An address without quotes is a string.
                let close = code[end..].find(')').map_or(code.len(), |n| end + n);
                if !code[end + 1..close].trim_start().starts_with(['"', '\'']) && close > end + 1 {
                    out.push((end + 1..close, Tok::Str));
                }
                i = close;
                continue;
            }
            if call && FUNCTIONS.contains(&word) {
                out.push((i..end, Tok::Keyword));
                i = end;
                continue;
            }
            if word.starts_with("--") {
                out.push((i..end, Tok::Attr));
                i = end;
                continue;
            }
            if head && paren == 0 && matches!(word, "from" | "to") {
                out.push((i..end, Tok::Keyword));
                i = end;
                continue;
            }
            // Only the names highlight.js knows are coloured, in a selector or a declaration, never in a value.
            if !value {
                let lower = word.to_ascii_lowercase();
                if head && paren == 0 && TAGS.contains(&lower.as_str()) {
                    if !code[..i].ends_with(':') {
                        out.push((i..end, Tok::Keyword));
                    }
                } else if ATTRS.contains(&lower.as_str()) {
                    out.push((i..end, Tok::Attr));
                } else if !head && TAGS.contains(&lower.as_str()) {
                    out.push((i..end, Tok::Keyword));
                }
            }
            i = end;
            continue;
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}
