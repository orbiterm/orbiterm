//! A message's words: fenced code, `inline code`, quoted lines, the language of some code and its colours (messages.js
//! renderBody, guessLang, looksLikeCode; highlight.js's job is `highlight`).

use orbiterm_base::t;
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

pub const LANGS: [&str; 21] = [
    "bash", "c", "cpp", "csharp", "css", "diff", "go", "java", "javascript", "json", "kotlin", "markdown", "php", "python", "ruby", "rust", "sql", "swift", "typescript", "xml", "yaml",
];

pub fn lang_name(l: &str) -> String {
    match l {
        "cpp" => "C++".into(),
        "csharp" => "C#".into(),
        "javascript" => "JavaScript".into(),
        "typescript" => "TypeScript".into(),
        "xml" => "HTML / XML".into(),
        "bash" => "Shell".into(),
        "json" => "JSON".into(),
        "sql" => "SQL".into(),
        "css" => "CSS".into(),
        "php" => "PHP".into(),
        "yaml" => "YAML".into(),
        "go" => "Go".into(),
        "c" => "C".into(),
        "diff" => "diff".into(),
        "" => String::new(),
        other => {
            let mut c = other.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

/// A piece of a line: plain, or `inline code`.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Text(Vec<Piece>),
    /// Lines that start with "> ".
    Quote(Vec<Piece>),
    Code { lang: String, code: String },
}

#[derive(Clone, Debug, Default)]
pub struct Body {
    pub blocks: Vec<Block>,
}

fn inline(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut plain = String::new();
    while let Some(open) = rest.find('`') {
        // `code` with something in it, on one line.
        let after = &rest[open + 1..];
        match after.find('`') {
            Some(close) if close > 0 && !after[..close].contains('\n') => {
                plain.push_str(&rest[..open]);
                if !plain.is_empty() {
                    out.push(Piece { text: std::mem::take(&mut plain), code: false });
                }
                out.push(Piece { text: after[..close].to_owned(), code: true });
                rest = &after[close + 1..];
            }
            _ => {
                plain.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        out.push(Piece { text: plain, code: false });
    }
    out
}

fn push_text(blocks: &mut Vec<Block>, text: &str) {
    let mut plain: Vec<&str> = Vec::new();
    let mut quote: Vec<&str> = Vec::new();
    let flush = |blocks: &mut Vec<Block>, plain: &mut Vec<&str>, quote: &mut Vec<&str>| {
        if !plain.is_empty() {
            blocks.push(Block::Text(inline(&plain.join("\n"))));
            plain.clear();
        }
        if !quote.is_empty() {
            blocks.push(Block::Quote(inline(&quote.join("\n"))));
            quote.clear();
        }
    };
    for line in text.split('\n') {
        if let Some(q) = line.strip_prefix("> ") {
            if !plain.is_empty() {
                flush(blocks, &mut plain, &mut quote);
            }
            quote.push(q);
        } else {
            if !quote.is_empty() {
                flush(blocks, &mut plain, &mut quote);
            }
            plain.push(line);
        }
    }
    flush(blocks, &mut plain, &mut quote);
}

/// A message's blocks: its fenced code, and the text between.
pub fn parse(text: &str) -> Body {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"```([A-Za-z0-9_+#.-]*)[ \t]*\n?([\s\S]*?)```").expect("a fixed pattern"));
    let mut blocks = Vec::new();
    let mut at = 0;
    for m in FENCE.captures_iter(text) {
        let whole = m.get(0).expect("group 0");
        let before = text[at..whole.start()].strip_suffix('\n').unwrap_or(&text[at..whole.start()]);
        if !before.is_empty() {
            push_text(&mut blocks, before);
        }
        let code = m[2].strip_suffix('\n').unwrap_or(&m[2]);
        blocks.push(Block::Code { lang: m[1].to_lowercase(), code: code.to_owned() });
        at = whole.end();
        if text[at..].starts_with('\n') {
            at += 1;
        }
    }
    if at < text.len() {
        push_text(&mut blocks, &text[at..]);
    }
    Body { blocks }
}

/// What a message is, without its code and its quoted lines: one line, as Social.preview.
pub fn strip_code(body: &str) -> String {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"```[\s\S]*?(```|$)").expect("a fixed pattern"));
    static QUOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^> .*$").expect("a fixed pattern"));
    let a = CODE.replace_all(body, " ");
    let b = QUOTE.replace_all(&a, "");
    b.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A message in one line for the reply strip and the quote above a reply.
pub fn quote_line(body: &str) -> String {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"```([A-Za-z0-9_+#.-]*)").expect("a fixed pattern"));
    let code = FENCE.captures(body);
    let text = strip_code(body);
    if text.is_empty() {
        return match code {
            Some(c) => {
                let name = lang_name(&c[1].to_lowercase());
                format!("</> {}", if name.is_empty() { t("messages.code") } else { name })
            }
            None => String::new(),
        };
    }
    text.chars().take(100).collect()
}

/// One to three emoji and nothing else: shown big.
pub fn only_emoji(text: &str) -> bool {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() || s.chars().count() > 40 {
        return false;
    }
    // Clusters: a base emoji with its joiners, variation selectors, skin tones and tags; flags are two letters.
    let mut clusters = 0;
    let mut prev_joiner = false;
    let mut regional = 0;
    for c in s.chars() {
        let cp = c as u32;
        let modifier = matches!(cp, 0xFE0F | 0xFE0E | 0x200D | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F);
        if modifier {
            prev_joiner = cp == 0x200D;
            continue;
        }
        let pictographic = matches!(cp, 0x1F300..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0x2190..=0x21FF | 0x2300..=0x23FF | 0x1F000..=0x1F2FF | 0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x3030 | 0x303D | 0x3297 | 0x3299);
        let flag = matches!(cp, 0x1F1E6..=0x1F1FF);
        if flag {
            regional += 1;
            if regional % 2 == 1 {
                clusters += 1;
            }
            prev_joiner = false;
            continue;
        }
        if !pictographic {
            return false;
        }
        if !prev_joiner {
            clusters += 1;
        }
        prev_joiner = false;
    }
    clusters > 0 && clusters <= 3
}

/// Pasted text that is code: most of its lines look like code, not like sentences.
pub fn looks_like_code(text: &str) -> bool {
    static CODEY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)[{}();=<>\[\]]|^\s{2,}\S|^\t|^\s*(def|class|import|from|function|const|let|var|return|if|for|while|#include|public|private|fn|func|package|select|insert|update|echo|export)\b").expect("a fixed pattern")
    });
    let lines: Vec<&str> = text.trim_end().split('\n').filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 2 {
        return false;
    }
    let codey = lines.iter().filter(|l| CODEY.is_match(l)).count();
    codey as f32 / lines.len() as f32 >= 0.5
}

/// The language of some code: telltale lines first (short snippets fool a guess). Nothing rather than a wrong name.
pub fn guess_lang(code: &str) -> String {
    static TELLS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
        let r = |l, p: &str| (l, Regex::new(p).expect("a fixed pattern"));
        vec![
            r("go", r"(?m)^\s*package \w+|\w+ := |^\s*func \(\w+ \*?\w+\) "),
            r("swift", r"(?m)^\s*(import (Foundation|SwiftUI|AppKit|UIKit|Combine)\b|guard let |@MainActor|@State |func \w+\(.*\)\s*(->|async|throws))"),
            r("python", r"(?m)^\s*(def \w+\(|from [\w.]+ import |import \w+$|elif |print\()"),
            r("rust", r"(?m)^\s*(fn \w+|let mut |impl |use \w+::|pub fn )"),
            r("typescript", r"(?m)^\s*(interface \w+|type \w+ = |.*: (string|number|boolean)\b[;,)=])"),
            r("javascript", r"(?m)^\s*(const |let |var |function |import .* from |export |module\.exports|.*=> )"),
            r("java", r"(?m)^\s*(public (static )?(class|void)|System\.out\.)"),
            r("kotlin", r"(?m)^\s*(fun \w+|val \w+ =)"),
            r("php", r"<\?php"),
            r("cpp", r"(?m)^\s*#include\s*<\w+(\.h)?>|std::"),
            r("sql", r"(?im)^\s*(select .+ from |insert into |update \w+ set |create table |delete from )"),
            r("xml", r"(?im)^\s*<(\w+|!doctype)[^>]*>"),
            r("bash", r"(?m)^\s*(\$ |sudo |npm |npx |git |cd |ls |echo |brew |curl |docker |export \w+=)"),
            r("yaml", r"(?m)^[\w-]+:( |$)[^{]*\n[\w-]+:( |$)"),
        ]
    });
    let t = code.trim();
    if t.is_empty() || t.len() > 20_000 {
        return String::new();
    }
    if t.starts_with(['[', '{']) && serde_json::from_str::<serde_json::Value>(t).is_ok() {
        return "json".into();
    }
    TELLS.iter().find(|(_, re)| re.is_match(t)).map(|(l, _)| (*l).to_owned()).unwrap_or_default()
}

// ----- colours -----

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

struct Lang {
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    line_comment: &'static [&'static str],
    block_comment: bool,
    quotes: &'static str,
}

const C_LIKE: &[&str] = &[
    "if", "else", "for", "while", "do", "switch", "case", "break", "continue", "return", "new", "delete", "class", "struct", "enum", "union", "typedef", "static", "const", "void", "int", "long", "short", "char", "float", "double", "unsigned", "signed",
    "sizeof", "namespace", "using", "template", "typename", "public", "private", "protected", "virtual", "override", "try", "catch", "throw", "this", "nullptr", "true", "false", "null", "auto", "default", "extern", "inline", "goto", "bool", "interface",
    "abstract", "final", "import", "package", "extends", "implements", "instanceof", "synchronized", "throws", "var", "val", "fun", "internal", "object", "when", "is", "in", "as",
];

fn lang_of(l: &str) -> Lang {
    match l {
        "javascript" | "typescript" => Lang {
            keywords: &[
                "const", "let", "var", "function", "return", "if", "else", "for", "while", "do", "switch", "case", "break", "continue", "new", "delete", "typeof", "instanceof", "class", "extends", "import", "from", "export", "default", "async", "await", "try",
                "catch", "finally", "throw", "this", "super", "in", "of", "yield", "static", "get", "set", "interface", "type", "enum", "implements", "public", "private", "protected", "readonly", "as", "declare", "namespace", "void", "null", "undefined",
                "true", "false",
            ],
            types: &["string", "number", "boolean", "any", "unknown", "never", "Promise", "Array", "Map", "Set", "Record", "Partial"],
            line_comment: &["//"],
            block_comment: true,
            quotes: "\"'`",
        },
        "python" => Lang {
            keywords: &[
                "def", "class", "return", "if", "elif", "else", "for", "while", "in", "not", "and", "or", "is", "import", "from", "as", "with", "try", "except", "finally", "raise", "lambda", "pass", "break", "continue", "yield", "global", "nonlocal", "async",
                "await", "None", "True", "False", "del", "assert",
            ],
            types: &["int", "str", "float", "bool", "list", "dict", "set", "tuple", "self", "print", "len", "range"],
            line_comment: &["#"],
            block_comment: false,
            quotes: "\"'",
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
        },
        "go" => Lang {
            keywords: &[
                "package", "import", "func", "var", "const", "type", "struct", "interface", "map", "chan", "go", "defer", "return", "if", "else", "for", "range", "switch", "case", "default", "break", "continue", "select", "fallthrough", "nil", "true", "false",
            ],
            types: &["int", "int8", "int16", "int32", "int64", "uint", "uint8", "uint16", "uint32", "uint64", "float32", "float64", "string", "bool", "byte", "rune", "error", "any"],
            line_comment: &["//"],
            block_comment: true,
            quotes: "\"'`",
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
        },
        "bash" => Lang {
            keywords: &["if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "in", "function", "return", "export", "local", "echo", "cd", "sudo", "exit", "source", "alias", "unset", "set"],
            types: &[],
            line_comment: &["#"],
            block_comment: false,
            quotes: "\"'",
        },
        "sql" => Lang {
            keywords: &[
                "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table", "alter", "drop", "index", "join", "left", "right", "inner", "outer", "on", "group", "by", "order", "having", "limit", "offset", "as", "and", "or",
                "not", "null", "is", "in", "like", "between", "distinct", "union", "all", "primary", "key", "foreign", "references", "default", "unique", "count", "sum", "avg", "min", "max", "case", "when", "then", "else", "end", "asc", "desc",
            ],
            types: &["int", "integer", "text", "varchar", "boolean", "timestamp", "date", "serial", "bigint", "numeric", "uuid"],
            line_comment: &["--"],
            block_comment: true,
            quotes: "\"'",
        },
        "css" => Lang { keywords: &["important"], types: &[], line_comment: &[], block_comment: true, quotes: "\"'" },
        "ruby" => Lang {
            keywords: &["def", "end", "class", "module", "if", "elsif", "else", "unless", "while", "until", "for", "in", "do", "return", "yield", "begin", "rescue", "ensure", "raise", "require", "include", "nil", "true", "false", "self", "then", "case", "when", "puts"],
            types: &[],
            line_comment: &["#"],
            block_comment: false,
            quotes: "\"'",
        },
        "php" => Lang {
            keywords: &["function", "return", "if", "else", "elseif", "foreach", "for", "while", "echo", "class", "public", "private", "protected", "static", "new", "use", "namespace", "try", "catch", "throw", "null", "true", "false", "as", "isset", "array"],
            types: &[],
            line_comment: &["//", "#"],
            block_comment: true,
            quotes: "\"'",
        },
        "yaml" => Lang { keywords: &["true", "false", "null", "yes", "no"], types: &[], line_comment: &["#"], block_comment: false, quotes: "\"'" },
        "json" => Lang { keywords: &["true", "false", "null"], types: &[], line_comment: &[], block_comment: false, quotes: "\"" },
        _ => Lang { keywords: C_LIKE, types: &[], line_comment: &["//"], block_comment: true, quotes: "\"'" },
    }
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The coloured pieces of some code, as byte ranges in order. Without a language: none (the text, uncoloured).
pub fn highlight(code: &str, lang: &str) -> Vec<(Range<usize>, Tok)> {
    if lang.is_empty() || lang == "markdown" || lang == "text" {
        return Vec::new();
    }
    if lang == "diff" {
        let mut out = Vec::new();
        let mut at = 0;
        for line in code.split_inclusive('\n') {
            let end = at + line.trim_end_matches('\n').len();
            let tok = if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") || line.starts_with("diff ") {
                Some(Tok::Meta)
            } else if line.starts_with('+') {
                Some(Tok::Add)
            } else if line.starts_with('-') {
                Some(Tok::Del)
            } else {
                None
            };
            if let Some(tok) = tok {
                out.push((at..end, tok));
            }
            at += line.len();
        }
        return out;
    }
    if lang == "xml" {
        return highlight_xml(code);
    }
    let l = lang_of(lang);
    let sql = lang == "sql";
    let bytes = code.as_bytes();
    let mut out: Vec<(Range<usize>, Tok)> = Vec::new();
    let mut i = 0;
    while i < code.len() {
        let rest = &code[i..];
        let c = rest.chars().next().unwrap_or(' ');
        // Comments.
        if let Some(lc) = l.line_comment.iter().find(|lc| rest.starts_with(**lc)) {
            let _ = lc;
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
        if l.quotes.contains(c) {
            let mut j = i + c.len_utf8();
            let mut done = false;
            while j < code.len() {
                let d = code[j..].chars().next().unwrap_or(' ');
                if d == '\\' {
                    j += 1 + code[j + 1..].chars().next().map_or(0, char::len_utf8);
                    continue;
                }
                j += d.len_utf8();
                // A quote ends a string; one that is not closed on its line ends there (except a backtick).
                if d == c {
                    done = true;
                    break;
                }
                if d == '\n' && c != '`' {
                    j -= 1;
                    break;
                }
            }
            let _ = done;
            // In JSON a key (a string followed by a colon) reads as an attribute.
            let key = lang == "json" && code[j..].trim_start_matches([' ', '\t']).starts_with(':');
            out.push((i..j, if key { Tok::Attr } else { Tok::Str }));
            i = j;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            while j < code.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.' || bytes[j] == b'_') {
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
            let key = |list: &[&str]| if sql { list.iter().any(|k| k.eq_ignore_ascii_case(w)) } else { list.contains(&w) };
            let tok = if key(l.keywords) {
                Some(Tok::Keyword)
            } else if key(l.types) || (w.chars().next().is_some_and(char::is_uppercase) && w.len() > 1 && !w.chars().all(|c| c.is_uppercase() || c == '_' || c.is_ascii_digit()) && lang != "bash" && lang != "yaml") {
                Some(Tok::Type)
            } else if code[j..].starts_with('(') && !matches!(lang, "bash" | "yaml" | "css") {
                Some(Tok::Title)
            } else if lang == "yaml" && code[j..].starts_with(':') {
                Some(Tok::Attr)
            } else {
                None
            };
            if let Some(tok) = tok {
                out.push((i..j, tok));
            }
            i = j;
            continue;
        }
        // CSS: properties and selectors are the words before ":" and "{"; left plain, as a quiet colour is better than a wrong one.
        i += c.len_utf8();
    }
    out
}

fn highlight_xml(code: &str) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(open) = code[i..].find('<') {
        let start = i + open;
        if code[start..].starts_with("<!--") {
            let end = code[start..].find("-->").map_or(code.len(), |n| start + n + 3);
            out.push((start..end, Tok::Comment));
            i = end;
            continue;
        }
        let end = code[start..].find('>').map_or(code.len(), |n| start + n + 1);
        let tag = &code[start..end];
        let name_end = tag[1..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').map_or(tag.len(), |n| n + 1);
        out.push((start..start + name_end, Tok::Keyword));
        // attr="value"
        let mut j = start + name_end;
        while j < end {
            let rest = &code[j..end];
            if let Some(eq) = rest.find('=') {
                let name_start = rest[..eq].rfind(char::is_whitespace).map_or(0, |n| n + 1);
                out.push((j + name_start..j + eq, Tok::Attr));
                let after = &rest[eq + 1..];
                if let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'')
                    && let Some(close) = after[1..].find(q)
                {
                    out.push((j + eq + 1..j + eq + 1 + close + 2, Tok::Str));
                    j += eq + 1 + close + 2;
                    continue;
                }
                j += eq + 1;
            } else {
                break;
            }
        }
        i = end;
    }
    out.sort_by_key(|(r, _)| r.start);
    out
}
