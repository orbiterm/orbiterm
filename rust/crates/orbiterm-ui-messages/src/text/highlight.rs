//! The colours of code, word by word, as highlight.js gives them.
use super::*;

/// The kinds of word the code's colours tell apart (highlight.js's classes the CSS colours).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Keyword,
    Str,
    Number,
    Comment,
    Title,
    Type,
    Attr,
    Meta,
    Add,
    Del,
}

pub(super) struct Lang {
    pub(super) keywords: &'static [&'static str],
    pub(super) types: &'static [&'static str],
    pub(super) line_comment: &'static [&'static str],
    pub(super) block_comment: bool,
    pub(super) quotes: &'static str,
    /// Functions and macros the language has ready (highlight.js's `built_in`).
    pub(super) builtins: &'static [&'static str],
}

/// Words that are values: highlight.js's `literal`, coloured as numbers.
pub(super) const LITERALS: &[&str] = &["true", "false", "null", "nil", "None", "True", "False", "undefined", "nullptr", "NULL", "NaN", "Infinity", "iota"];

/// A name after one of these is a class.
pub(super) const NAMES_A_TYPE: &[&str] = &["class", "struct", "interface", "enum", "trait", "impl", "extends", "implements", "protocol", "object", "union", "record"];

/// The lines highlight.js sets apart as `meta`: Rust attributes, decorators and annotations, the C preprocessor. Where one
/// starts at `i`: where it ends, and its pieces.
pub(super) fn meta(code: &str, i: usize, lang: &str) -> Option<(usize, Vec<(Range<usize>, Tok)>)> {
    let rest = &code[i..];
    let line_start = code[..i].rsplit('\n').next().is_some_and(|l| l.trim().is_empty());
    let line_end = rest.find('\n').map_or(code.len(), |n| i + n);
    match lang {
        "rust" if rest.starts_with("#[") || rest.starts_with("#![") => {
            let end = rest.find(']').map_or(line_end, |n| i + n + 1);
            Some((end, vec![(i..end, Tok::Meta)]))
        }
        "python" | "java" | "kotlin" | "swift" | "csharp" if rest.starts_with('@') && (lang != "python" || line_start) => {
            let n = rest[1..].find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).map_or(rest.len(), |n| n + 1);
            // Swift's attributes are keywords; Java's take their arguments in; Kotlin's own parenthesis is theirs.
            if lang == "swift" {
                let attr = matches!(&rest[1..n], "main" | "escaping" | "autoclosure" | "available" | "objc" | "discardableResult" | "inlinable" | "convention");
                return Some((i + n, vec![(i..i + n, if attr { Tok::Keyword } else { Tok::Meta })]));
            }
            if lang == "java" && rest[n..].starts_with('(') && let Some(close) = matching(code, i + n) {
                return Some((close + 1, vec![(i..close + 1, Tok::Meta)]));
            }
            let n = if lang == "kotlin" && rest[n..].starts_with('(') { n + 1 } else { n };
            Some((i + n, vec![(i..i + n, Tok::Meta)]))
        }
        "csharp" if rest.starts_with('[') && line_start => {
            let n = rest[1..].find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).map_or(rest.len(), |n| n + 1);
            (n > 1 && rest[n..].starts_with(']')).then(|| (i + n, vec![(i + 1..i + n, Tok::Meta)]))
        }
        "c" | "cpp" if rest.starts_with('#') && line_start => {
            let word = &rest[1..];
            let n = word.find(|c: char| !c.is_alphabetic()).unwrap_or(word.len());
            let mut toks = vec![(i..i + 1, Tok::Meta)];
            if n > 0 {
                toks.push((i + 1..i + 1 + n, Tok::Keyword));
            }
            let from = i + 1 + n;
            let tail = &code[from..line_end];
            if &word[..n] == "include" {
                if let Some(a) = tail.find('<') {
                    toks.push((from + a..from + tail.rfind('>').map_or(tail.len(), |b| b + 1), Tok::Str));
                } else if let Some(a) = tail.find('"') {
                    toks.push((from + a..from + tail.rfind('"').map_or(tail.len(), |b| b + 1).max(a + 1), Tok::Str));
                }
            } else if from < line_end {
                let lead = tail.len() - tail.trim_start().len();
                toks.push((from + lead..line_end, Tok::Meta));
            }
            Some((line_end, toks))
        }
        "rust" if rest.starts_with('\'') && rest[1..].chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') => {
            let n = rest[1..].find(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(rest.len() - 1, |n| n);
            (!rest[1 + n..].starts_with('\'')).then(|| (i + 1 + n, vec![(i..i + 1 + n, Tok::Number)]))
        }
        "bash" if i == 0 && rest.starts_with("#!") => Some((line_end, vec![(i..line_end, Tok::Meta)])),
        "bash" if rest.starts_with('$') => {
            let n = bash_var(rest);
            (n > 1).then(|| (i + n, vec![(i..i + n, Tok::Attr)]))
        }
        "ruby" if rest.starts_with(':') && !rest.starts_with("::") && !code[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == ':') => {
            let n = rest[1..].find(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(rest.len(), |n| n + 1);
            (n > 1).then(|| (i + n, vec![(i..i + n, Tok::Number)]))
        }
        "ruby" if rest.starts_with('%') && rest[1..].starts_with(['w', 'W', 'i', 'I', 'q', 'Q']) && rest[2..].starts_with(['[', '(', '{', '<']) => {
            let close = match rest.as_bytes()[2] {
                b'[' => ']',
                b'(' => ')',
                b'{' => '}',
                _ => '>',
            };
            let end = rest[3..].find(close).map_or(code.len(), |n| i + 3 + n + 1);
            Some((end, vec![(i..end, Tok::Str)]))
        }
        "ruby" if rest.starts_with('@') => {
            let n = rest.trim_start_matches('@').find(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(rest.len(), |n| n + rest.len() - rest.trim_start_matches('@').len());
            Some((i + n, vec![(i..i + n, Tok::Attr)]))
        }
        "php" if rest.starts_with('$') && rest[1..].starts_with(|c: char| c.is_alphabetic() || c == '_') => {
            let n = 1 + rest[1..].find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len() - 1);
            Some((i + n, vec![(i..i + n, Tok::Attr)]))
        }
        "php" if rest.starts_with("<?php") => Some((i + 5, vec![(i..i + 5, Tok::Meta)])),
        _ => None,
    }
}

/// The length of the `$name` or `${…}` at the start of `rest`.
pub(super) fn bash_var(rest: &str) -> usize {
    let body = &rest[1..];
    if body.starts_with('{') {
        return body.find('}').map_or(1, |n| n + 2);
    }
    1 + body.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(body.len())
}

/// Strings that hold `$name`: the names are variables inside them.
pub(super) fn split_variables(code: &str, marks: Vec<(Range<usize>, Tok)>, braces: bool) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::with_capacity(marks.len());
    for (r, t) in marks {
        if t != Tok::Str {
            out.push((r, t));
            continue;
        }
        let mut from = r.start;
        let mut at = r.start;
        while let Some(n) = code[at..r.end].find('$') {
            let d = at + n;
            let len = bash_var(&code[d..r.end]);
            if len > 1 && (braces || !code[d + 1..].starts_with('{')) {
                if d > from {
                    out.push((from..d, Tok::Str));
                }
                out.push((d..d + len, Tok::Attr));
                from = d + len;
            }
            at = d + len.max(1);
        }
        if from < r.end {
            out.push((from..r.end, Tok::Str));
        }
    }
    out
}

pub(super) const C_LIKE: &[&str] = &[
    "if", "else", "for", "while", "do", "switch", "case", "break", "continue", "return", "new", "delete", "class", "struct", "enum", "union", "typedef", "static", "const", "void", "int", "long", "short", "char", "float", "double", "unsigned", "signed",
    "sizeof", "namespace", "using", "template", "typename", "public", "private", "protected", "virtual", "override", "try", "catch", "throw", "this", "nullptr", "true", "false", "null", "auto", "default", "extern", "inline", "goto", "bool", "interface",
    "async", "await", "string", "abstract", "final", "import", "package", "extends", "implements", "instanceof", "synchronized", "throws", "var", "val", "fun", "internal", "object", "when", "is", "in", "as",
];

pub(super) fn lang_of(l: &str) -> Lang {
    match l {
        "javascript" | "typescript" => Lang {
            keywords: &[
                "const", "let", "var", "function", "return", "if", "else", "for", "while", "do", "switch", "case", "break", "continue", "new", "delete", "typeof", "instanceof", "class", "extends", "import", "from", "export", "default", "async", "await", "try",
                "catch", "finally", "throw", "this", "super", "in", "of", "yield", "static", "get", "set", "interface", "type", "enum", "implements", "public", "private", "protected", "readonly", "as", "declare", "namespace", "void", "null", "undefined", "string", "number", "boolean", "any", "unknown", "never",
                "true", "false",
            ],
            types: &["Promise", "Array", "Map", "Set", "Record", "Partial"],
            line_comment: &["//"],
            block_comment: true,
            quotes: "\"'`",
            builtins: &["Math", "JSON", "Object", "parseInt", "setTimeout", "require"],
        },
        "python" => Lang {
            keywords: &[
                "def", "class", "return", "if", "elif", "else", "for", "while", "in", "not", "and", "or", "is", "import", "from", "as", "with", "try", "except", "finally", "raise", "lambda", "pass", "break", "continue", "yield", "global", "nonlocal", "async",
                "await", "None", "True", "False", "del", "assert",
            ],
            types: &[],
            line_comment: &["#"],
            block_comment: false,
            quotes: "\"'",
            builtins: &["print", "len", "range", "str", "int", "float", "list", "dict", "set", "tuple", "open", "isinstance", "enumerate", "zip", "map", "sorted", "min", "max", "sum", "abs", "type"],
        },
        "rust" => Lang {
            keywords: &[
                "fn", "let", "mut", "pub", "use", "mod", "struct", "enum", "impl", "trait", "for", "while", "loop", "if", "else", "match", "return", "break", "continue", "as", "in", "ref", "move", "async", "await", "dyn", "const", "static", "type", "where",
                "unsafe", "crate", "self", "Self", "super", "true", "false",
            ],
            types: &["i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32", "f64", "bool", "char", "str", "String", "Vec", "Option", "Result", "Box", "Rc", "Arc"],
            line_comment: &["//"],
            block_comment: true,
            quotes: "\"",
            builtins: &[],
        },
        "go" => Lang {
            keywords: &[
                "package", "import", "func", "var", "const", "type", "struct", "interface", "map", "chan", "go", "defer", "return", "if", "else", "for", "range", "switch", "case", "default", "break", "continue", "select", "fallthrough", "nil", "true", "false",
            ],
            types: &["int", "int8", "int16", "int32", "int64", "uint", "uint8", "uint16", "uint32", "uint64", "float32", "float64", "string", "bool", "byte", "rune", "error", "any"],
            line_comment: &["//"],
            block_comment: true,
            quotes: "\"'`",
            builtins: &["make", "len", "cap", "append", "panic", "new", "copy", "delete", "recover", "print", "println"],
        },
        "swift" => Lang {
            keywords: &[
                "import", "func", "let", "var", "class", "struct", "enum", "protocol", "extension", "init", "deinit", "return", "if", "else", "guard", "switch", "case", "default", "for", "in", "while", "repeat", "break", "continue", "defer", "do", "try", "catch",
                "throw", "throws", "async", "await", "self", "super", "nil", "true", "false", "static", "private", "public", "internal", "fileprivate", "open", "final", "override", "lazy", "weak", "some", "any", "where", "as", "is",
            ],
            types: &["Int", "String", "Double", "Float", "Bool", "Array", "Dictionary", "Set", "Optional", "Void", "Any", "View", "State"],
            line_comment: &["//"],
            block_comment: true,
            quotes: "\"",
            builtins: &[],
        },
        "bash" => Lang {
            keywords: &["if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "in", "function", "return", "export", "local", "echo", "cd", "sudo", "exit", "source", "alias", "unset", "set"],
            types: &[],
            line_comment: &["#"],
            block_comment: false,
            quotes: "\"'",
            builtins: &[],
        },
        "sql" => Lang {
            keywords: &[
                "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table", "alter", "drop", "index", "join", "left", "right", "inner", "outer", "on", "group", "by", "order", "having", "as", "and", "or",
                "not", "null", "is", "in", "like", "between", "distinct", "union", "all", "primary", "key", "foreign", "references", "default", "unique", "count", "sum", "avg", "min", "max", "case", "when", "then", "else", "end", "asc", "desc",
            ],
            types: &["int", "integer", "text", "varchar", "boolean", "timestamp", "date", "serial", "bigint", "numeric", "uuid"],
            line_comment: &["--"],
            block_comment: true,
            quotes: "\"'",
            builtins: &[],
        },
        "css" => Lang { keywords: &["important"], types: &[], line_comment: &[], block_comment: true, quotes: "\"'", builtins: &[] },
        "ruby" => Lang {
            keywords: &["def", "end", "class", "module", "if", "elsif", "else", "unless", "while", "until", "for", "in", "do", "return", "yield", "begin", "rescue", "ensure", "raise", "require", "include", "nil", "true", "false", "self", "then", "case", "when"],
            types: &[],
            line_comment: &["#"],
            block_comment: false,
            quotes: "\"'",
            builtins: &[],
        },
        "php" => Lang {
            keywords: &["function", "return", "if", "else", "elseif", "foreach", "for", "while", "echo", "class", "public", "private", "protected", "static", "new", "use", "namespace", "try", "catch", "throw", "null", "true", "false", "as", "isset", "array"],
            types: &[],
            line_comment: &["//", "#"],
            block_comment: true,
            quotes: "\"'",
            builtins: &[],
        },
        "yaml" => Lang { keywords: &["true", "false", "null", "yes", "no"], types: &[], line_comment: &["#"], block_comment: false, quotes: "\"'", builtins: &[] },
        "json" => Lang { keywords: &["true", "false", "null"], types: &[], line_comment: &[], block_comment: false, quotes: "\"", builtins: &[] },
        _ => Lang { keywords: C_LIKE, types: &[], line_comment: &["//"], block_comment: true, quotes: "\"'", builtins: &[] },
    }
}

pub(super) fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The coloured pieces of some code, as byte ranges in order. Without a language: none (the text, uncoloured).
pub fn highlight(code: &str, lang: &str) -> Vec<(Range<usize>, Tok)> {
    if lang.is_empty() || lang == "text" {
        return Vec::new();
    }
    if lang == "diff" {
        let mut out = Vec::new();
        let mut at = 0;
        for line in code.split_inclusive('\n') {
            let end = at + line.trim_end_matches('\n').len();
            let tok = if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") || line.starts_with("index ") {
                Some(Tok::Comment)
            } else if line.starts_with("@@") {
                Some(Tok::Meta)
            } else if line.starts_with('+') {
                Some(Tok::Add)
            } else if line.starts_with('-') {
                Some(Tok::Del)
            } else {
                None
            };
            if let Some(tok) = tok {
                // A hunk's header is the two `@@`s and what is between them; the function's name after it stays plain.
                let end = if tok == Tok::Meta { line[2..].find("@@").map_or(end, |n| at + 2 + n + 2) } else { end };
                out.push((at..end, tok));
            }
            at += line.len();
        }
        return out;
    }
    if lang == "xml" {
        return highlight_xml(code);
    }
    match lang {
        "yaml" => return highlight_yaml(code),
        "css" => return highlight_css(code),
        "markdown" => return highlight_markdown(code),
        _ => {}
    }
    let mut l = lang_of(lang);
    let mut lits = LITERALS;
    let generated = super::words::of(lang);
    if let Some((k, ty, n)) = generated {
        l.keywords = k;
        l.types = ty;
        // The aggregate functions and `key` are keywords of SQL too.
        l.builtins = if lang == "sql" { &["count", "sum", "avg", "min", "max", "key"] } else { &[] };
        lits = n;
    }
    let sql = lang == "sql";
    let bytes = code.as_bytes();
    let mut out: Vec<(Range<usize>, Tok)> = Vec::new();
    let mut i = 0;
    // The last word read, and where it ended: a name after `class` is a type.
    let mut prev: Option<(&str, usize)> = None;
    // Where a string with a prefix (`f"…"`) began, and the parentheses of function parameters.
    let mut string_from: Option<usize> = None;
    let mut params: Vec<Range<usize>> = Vec::new();
    // A PHP `namespace` or `use` path, to its semicolon; the names between the parentheses of a Python class.
    let mut path_tok: Option<Tok> = None;
    let mut bases: Vec<Range<usize>> = Vec::new();
    while i < code.len() {
        let rest = &code[i..];
        let c = rest.chars().next().unwrap_or(' ');
        if let Some((end, toks)) = meta(code, i, lang) {
            out.extend(toks);
            i = end;
            prev = None;
            continue;
        }
        // Comments.
        if l.line_comment.iter().any(|lc| rest.starts_with(*lc)) {
            let end = rest.find('\n').map_or(code.len(), |n| i + n);
            out.push((i..end, Tok::Comment));
            i = end;
            continue;
        }
        if l.block_comment && rest.starts_with("/*") {
            let end = rest[2..].find("*/").map_or(code.len(), |n| i + 2 + n + 2);
            out.push((i..end, Tok::Comment));
            i = end;
            continue;
        }
        if c == '/' && matches!(lang, "javascript" | "typescript" | "ruby") && let Some(end) = super::rules::regex_end(code, i) {
            out.push((i..end, Tok::Str));
            i = end;
            continue;
        }
        if lang == "bash" && rest.starts_with("<<") && !rest.starts_with("<<<") && let Some(end) = heredoc_end(code, i + 2) {
            out.push((i + 2..end, Tok::Str));
            i = end;
            continue;
        }
        if rest.starts_with("\"\"\"") && matches!(lang, "python" | "kotlin" | "swift" | "java") {
            let end = rest[3..].find("\"\"\"").map_or(code.len(), |n| i + 3 + n + 3);
            out.push((string_from.take().unwrap_or(i)..end, Tok::Str));
            i = end;
            continue;
        }
        if l.quotes.contains(c) {
            let begin = string_from.take().unwrap_or(i);
            let mut j = i + c.len_utf8();
            while j < code.len() {
                let d = code[j..].chars().next().unwrap_or(' ');
                if d == '\\' {
                    j += 1 + code[j + 1..].chars().next().map_or(0, char::len_utf8);
                    continue;
                }
                j += d.len_utf8();
                // A quote ends a string; one that is not closed on its line ends there (except a backtick).
                if d == c {
                    break;
                }
                if d == '\n' && c != '`' {
                    j -= 1;
                    break;
                }
            }
            // In JSON a key (a string followed by a colon) reads as an attribute.
            let key = lang == "json" && code[j..].trim_start_matches([' ', '\t']).starts_with(':');
            if c == '`' && matches!(lang, "javascript" | "typescript") {
                out.extend(super::rules::template_pieces(code, begin, j, lang));
            } else {
                out.push((begin..j, if key { Tok::Attr } else { Tok::Str }));
            }
            i = j;
            continue;
        }
        if (c.is_ascii_digit() || (lang == "json" && c == '-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))) && lang != "bash" {
            let mut j = i + (c == '-') as usize;
            let hex = code[i..].starts_with("0x") || code[i..].starts_with("0X");
            while j < code.len()
                && (bytes[j].is_ascii_alphanumeric()
                    || bytes[j] == b'_'
                    || (bytes[j] == b'.' && bytes.get(j + 1).is_some_and(u8::is_ascii_digit))
                    || (!hex && matches!(bytes[j], b'-' | b'+') && j > i && matches!(bytes[j - 1], b'e' | b'E') && bytes.get(j + 1).is_some_and(u8::is_ascii_digit)))
            {
                j += 1;
            }
            out.push((i..j, Tok::Number));
            i = j;
            continue;
        }
        if word_char(c) {
            let mut j = i;
            while j < code.len() && code[j..].chars().next().is_some_and(word_char) {
                j += code[j..].chars().next().map_or(1, char::len_utf8);
            }
            let w = &code[i..j];
            if lang == "python" && w.len() <= 2 && w.chars().all(|c| "fFrRbBuU".contains(c)) && code[j..].starts_with(['"', '\'']) {
                string_from = Some(i);
                i = j;
                continue;
            }
            let dot = code[..i].ends_with('.');
            let def_close = if matches!(lang, "c" | "cpp" | "java" | "csharp") && !dot { super::rules::definition(code, i, j, lang) } else { None };
            if lang == "kotlin" && after_fn_kt(prev, code, i) && code[j..].starts_with('(') && let Some(close) = matching(code, j) {
                params.push(j..close + 1);
            }
            if let Some(close) = def_close && !(l.keywords.contains(&w) || l.types.contains(&w)) {
                params.push(if lang == "csharp" { j + 1..close } else { j..close + 1 });
            }
            let after_fn = prev.is_some_and(|(p, end)| code[end..i].trim().is_empty() && matches!(p, "function" | "func" | "fun" | "def"));
            if after_fn && code[j..].starts_with('(') && matches!(lang, "python" | "javascript" | "typescript" | "ruby") && let Some(close) = matching(code, j) {
                params.push(j + 1..close);
            }
            let key = |list: &[&str]| if sql { list.iter().any(|k| k.eq_ignore_ascii_case(w)) } else { list.contains(&w) };
            let named = prev.is_some_and(|(p, end)| code[end..i].trim().is_empty() && NAMES_A_TYPE.contains(&p) && !(matches!(lang, "javascript" | "typescript") && matches!(p, "interface" | "enum")) && lang != "ruby" && !(matches!(lang, "javascript" | "typescript") && matches!(p, "extends" | "implements")));
            let var = lang == "rust" && w != "mut" && prev.is_some_and(|(p, end)| code[end..i].trim().is_empty() && matches!(p, "let" | "mut"));
            let tok = if after_fn && lang != "bash" || (def_close.is_some() && !(l.keywords.contains(&w) || l.types.contains(&w))) {
                Some(Tok::Title)
            } else if let Some(t) = path_tok.filter(|_| lang == "php") {
                Some(t)
            } else if lang == "json" && LITERALS.contains(&w) {
                Some(Tok::Keyword)
            } else if lits.contains(&w) && (generated.is_some() || !matches!(lang, "bash" | "css" | "sql")) {
                Some(Tok::Number)
            } else if (matches!(lang, "javascript" | "typescript" | "python" | "ruby" | "php" | "swift" | "kotlin") && matches!(w, "this" | "self" | "super")) || (matches!(lang, "javascript" | "typescript") && matches!(w, "console" | "window" | "document")) {
                Some(Tok::Attr)
            } else if var {
                Some(Tok::Attr)
            } else if lang == "bash" && prev.is_some_and(|(p, end)| p == "function" && code[end..i].trim().is_empty()) {
                Some(Tok::Title)
            } else if key(l.keywords) {
                Some(Tok::Keyword)
            } else if key(l.builtins) || (lang == "rust" && code[j..].starts_with('!') && !code[j..].starts_with("!=")) {
                if lang == "rust" {
                    out.push((i..j + 1, Tok::Keyword));
                    prev = Some((w, j + 1));
                    i = j + 1;
                    continue;
                }
                Some(Tok::Keyword)
            } else if class_like(lang, w, code, i, j, prev) {
                Some(Tok::Type)
            } else if key(l.types) || named {
                match lang {
                    "csharp" | "c" | "php" if named => Some(Tok::Title),
                    "cpp" if named => None,
                    _ => Some(Tok::Type),
                }
            } else if lang == "cpp" && code[j..].starts_with('(') {
                Some(Tok::Keyword)
            } else if matches!(lang, "javascript" | "typescript") && code[j..].starts_with(':') && !code[j..].starts_with("::") {
                Some(Tok::Attr)
            } else if lang == "swift" && w == "_" {
                Some(Tok::Keyword)
            } else if code[j..].starts_with('(') && !(matches!(lang, "python" | "ruby") && dot) && !matches!(lang, "bash" | "yaml" | "css" | "go" | "java" | "kotlin" | "csharp" | "swift" | "c" | "sql") {
                Some(Tok::Title)
            } else if lang == "yaml" && code[j..].starts_with(':') {
                Some(Tok::Attr)
            } else {
                None
            };
            if let Some(tok) = tok {
                out.push((i..j, tok));
            }
            if lang == "php" {
                path_tok = match w {
                    "namespace" => Some(Tok::Type),
                    "use" => Some(Tok::Title),
                    _ => path_tok,
                };
            }
            if lang == "python" && named && code[j..].starts_with('(') && let Some(close) = matching(code, j) {
                bases.push(j + 1..close);
            }
            prev = Some((w, j));
            i = j;
            continue;
        }
        if c == ';' {
            path_tok = None;
        }
        if c == '(' && matches!(lang, "javascript" | "typescript") && let Some(close) = matching(code, i) && code[close + 1..].trim_start().starts_with("=>") {
            params.push(i + 1..close);
        }
        if c == '(' && lang == "go" && prev.is_some_and(|(p, end)| p == "func" && code[end..i].trim().is_empty()) && let Some(close) = matching(code, i) {
            params.push(i..close + 1);
        }
        i += c.len_utf8();
    }
    for r in &bases {
        let mut at = r.start;
        for word in code[r.clone()].split(|c: char| !(word_char(c) || c == '.')) {
            let from = code[at..r.end].find(word).map_or(at, |n| at + n);
            if !word.is_empty() && !word.contains('.') && word.starts_with(|c: char| c.is_uppercase()) {
                out.push((from..from + word.len(), Tok::Type));
            }
            at = from + word.len();
        }
    }
    out.sort_by_key(|(r, _)| r.start);
    if matches!(lang, "bash" | "kotlin") {
        out = split_variables(code, out, lang == "bash");
    }
    if !params.is_empty() {
        out = fill(out, &params, Tok::Attr);
    }
    out
}

/// Where the parenthesis that opens at `open` closes.
pub(super) fn matching(code: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (n, c) in code[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + n);
                }
            }
            _ => {}
        }
    }
    None
}

/// What of the `areas` no mark covers gets `tok` (highlight.js's `params`: its own words keep their own colours).
pub(super) fn fill(marks: Vec<(Range<usize>, Tok)>, areas: &[Range<usize>], tok: Tok) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::with_capacity(marks.len() + areas.len() * 4);
    let mut next = areas.iter().peekable();
    let mut at = 0;
    for (r, t) in marks {
        while let Some(a) = next.next_if(|a| a.end <= r.start) {
            out.push((a.start.max(at)..a.end, tok));
            at = a.end;
        }
        if let Some(a) = next.peek().filter(|a| a.start < r.end) {
            let from = a.start.max(at);
            if from < r.start {
                out.push((from..r.start, tok));
            }
            out.push((r.clone(), t));
            at = r.end;
            if a.end <= r.end {
                next.next();
            }
            continue;
        }
        out.push((r.clone(), t));
        at = at.max(r.end);
    }
    for a in next {
        out.push((a.start.max(at)..a.end, tok));
    }
    out
}

/// Where a shell here-document that begins after `<<` at `from` ends: the line that is its delimiter alone.
fn heredoc_end(code: &str, from: usize) -> Option<usize> {
    let rest = code[from..].trim_start_matches('-');
    let skipped = code.len() - from - rest.len();
    let line_end = rest.find('\n')?;
    let word: String = rest[..line_end].trim_start_matches(['\'', '"']).chars().take_while(|c| word_char(*c)).collect();
    if word.is_empty() {
        return None;
    }
    let mut at = from + skipped + line_end + 1;
    while at <= code.len() {
        let end = code[at..].find('\n').map_or(code.len(), |n| at + n);
        if code[at..end].trim_end() == word {
            return Some(end);
        }
        if end >= code.len() {
            break;
        }
        at = end + 1;
    }
    None
}

/// A name highlight.js colours as a class (the type colour) by its looks or place.
fn class_like(lang: &str, w: &str, code: &str, i: usize, j: usize, prev: Option<(&str, usize)>) -> bool {
    let first_up = w.chars().next().is_some_and(|c| c.is_uppercase());
    let after_dot = code[..i].ends_with('.');
    let after_new = prev.is_some_and(|(p, end)| p == "new" && code[end..i].trim().is_empty());
    match lang {
        "javascript" | "typescript" => !after_dot && super::words::js_class(w),
        "ruby" => first_up,
        "swift" => first_up && !prev.is_some_and(|(p, end)| p == "import" && code[end..i].trim().is_empty()),
        "java" => first_up && (after_new || code[j..].starts_with('<')) && !after_dot,
        _ => false,
    }
}

/// Whether a Kotlin name comes right after `fun`.
fn after_fn_kt(prev: Option<(&str, usize)>, code: &str, i: usize) -> bool {
    prev.is_some_and(|(p, end)| p == "fun" && code[end..i].trim().is_empty())
}
