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
    let text = strip_code(body);
    match FENCE.captures(body) {
        Some(c) if text.is_empty() => {
            let name = lang_name(&c[1].to_lowercase());
            format!("</> {}", if name.is_empty() { t("messages.code") } else { name })
        }
        _ => text.chars().take(100).collect(),
    }
}

/// One to three emoji and nothing else: shown big.
pub fn only_emoji(text: &str) -> bool {
    use unicode_segmentation::UnicodeSegmentation;
    static EMOJI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Extended_Pictographic}|\p{Regional_Indicator}").expect("a fixed pattern"));
    let s: String = text.split_whitespace().collect();
    if s.is_empty() || s.encode_utf16().count() > 40 {
        return false;
    }
    let mut each = s.graphemes(true);
    let few = each.by_ref().take(3).all(|g| EMOJI.is_match(g));
    few && each.next().is_none()
}

/// The language a fence names, by the name it has here. None: not one of ours.
pub fn known_lang(name: &str) -> Option<&'static str> {
    let name = match name {
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "py" | "gyp" => "python",
        "rs" => "rust",
        "rb" => "ruby",
        "sh" | "zsh" | "shell" | "console" => "bash",
        "h" => "c",
        "cc" | "hpp" | "cxx" | "c++" => "cpp",
        "cs" | "c#" => "csharp",
        "kt" | "kts" => "kotlin",
        "golang" => "go",
        "html" | "svg" | "xhtml" | "plist" => "xml",
        "yml" => "yaml",
        "md" => "markdown",
        "patch" => "diff",
        n => n,
    };
    LANGS.into_iter().find(|l| *l == name)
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
    if let Some((l, _)) = TELLS.iter().find(|(_, re)| re.is_match(t)) {
        return (*l).to_owned();
    }
    auto_lang(t)
}

/// What highlight.js's `highlightAuto` does over the languages the chat knows: each one scores by how much of the code is
/// its words and shapes, the best wins when it reaches 6 (and is ahead of the second best).
fn auto_lang(code: &str) -> String {
    static DECL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*[\w-]+\s*:\s*[^;{}\n]+;").expect("a fixed pattern"));
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[^\n{};]+\{\s*$|^[^\n{}]+\{[^}\n]*\}").expect("a fixed pattern"));
    static MD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^#{1,6} \S|^\s*[-*] \S|^\s*\d+\. \S|\*\*[^*\n]+\*\*|\[[^\]\n]+\]\([^)\n]+\)").expect("a fixed pattern"));
    // highlight.js's css counts every html or svg tag name on its own as a selector.
    static TAGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(a|abbr|address|article|aside|audio|b|blockquote|body|button|canvas|caption|circle|cite|code|dd|del|details|dfn|div|dl|dt|ellipse|em|fieldset|figcaption|figure|footer|form|g|h[1-6]|header|hgroup|html|i|iframe|img|input|ins|kbd|label|legend|li|line|main|mark|menu|nav|object|ol|p|path|polygon|polyline|q|rect|samp|section|span|strong|summary|sup|table|tbody|td|text|textarea|tfoot|th|thead|time|tr|ul|var|video)\b").expect("a fixed pattern")
    });
    static RUBY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m):\w+|#\{|@\w+|\bdo \|").expect("a fixed pattern"));
    let score = |lang: &str| -> u32 {
        match lang {
            "diff" => code.lines().map(|l| if l.starts_with("@@") { 10 } else if l.starts_with("+++") || l.starts_with("---") { 3 } else if l.starts_with(['+', '-']) { 1 } else { 0 }).sum(),
            "css" => (DECL.find_iter(code).count() * 2 + if DECL.is_match(code) { BLOCK.find_iter(code).count() * 3 } else { 0 } + code.lines().filter(|l| !l.contains(['(', '=', ';'])).map(|l| TAGS.find_iter(l).count()).sum::<usize>()) as u32,
            "markdown" => MD.find_iter(code).count() as u32 + 1,
            "json" | "yaml" | "xml" | "bash" => 0,
            "ruby" => (highlight(code, lang).iter().filter(|(_, t)| matches!(t, Tok::Keyword | Tok::Type | Tok::Meta | Tok::Attr)).count() + RUBY.find_iter(code).count()) as u32,
            "cpp" => (highlight(code, lang).iter().filter(|(_, t)| matches!(t, Tok::Keyword | Tok::Type | Tok::Meta | Tok::Attr)).count() + code.matches("std::").count() * 2) as u32,
            _ => highlight(code, lang).iter().filter(|(_, t)| matches!(t, Tok::Keyword | Tok::Type | Tok::Meta | Tok::Attr)).count() as u32,
        }
    };
    // As highlight.js picks: the highest score, a tie going to the language that includes the other, else the first in the list.
    let mut best: Option<(u32, &str)> = None;
    for l in LANGS {
        let n = score(l);
        best = match best {
            Some((m, _)) if n < m => best,
            Some((m, b)) if n == m && !matches!((l, b), ("cpp", "c") | ("typescript", "javascript")) => best,
            _ => Some((n, l)),
        };
    }
    match best {
        Some((n, lang)) if n >= 6 => lang.to_owned(),
        _ => String::new(),
    }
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
    /// Functions and macros the language has ready (highlight.js's `built_in`).
    builtins: &'static [&'static str],
}

/// Words that are values: highlight.js's `literal`, coloured as numbers.
const LITERALS: &[&str] = &["true", "false", "null", "nil", "None", "True", "False", "undefined", "nullptr", "NULL", "NaN", "Infinity", "iota"];

const C_TYPES: &[&str] = &["int", "long", "short", "char", "float", "double", "unsigned", "signed", "void", "bool"];

/// A name after one of these is a class.
const NAMES_A_TYPE: &[&str] = &["class", "struct", "interface", "enum", "trait", "impl", "extends", "implements", "protocol", "object", "union", "record"];

/// The lines highlight.js sets apart as `meta`: Rust attributes, decorators and annotations, the C preprocessor. Where one
/// starts at `i`: where it ends, and its pieces.
fn meta(code: &str, i: usize, lang: &str) -> Option<(usize, Vec<(Range<usize>, Tok)>)> {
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
            Some((i + n, vec![(i..i + n, Tok::Meta)]))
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
        "ruby" if rest.starts_with('@') => {
            let n = rest.trim_start_matches('@').find(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(rest.len(), |n| n + rest.len() - rest.trim_start_matches('@').len());
            Some((i + n, vec![(i..i + n, Tok::Attr)]))
        }
        "php" if rest.starts_with("<?php") => Some((i + 5, vec![(i..i + 5, Tok::Meta)])),
        _ => None,
    }
}

/// The length of the `$name` or `${…}` at the start of `rest`.
fn bash_var(rest: &str) -> usize {
    let body = &rest[1..];
    if body.starts_with('{') {
        return body.find('}').map_or(1, |n| n + 2);
    }
    1 + body.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(body.len())
}

/// Strings that hold `$name`: the names are variables inside them.
fn split_variables(code: &str, marks: Vec<(Range<usize>, Tok)>) -> Vec<(Range<usize>, Tok)> {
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
            if len > 1 {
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

const C_LIKE: &[&str] = &[
    "if", "else", "for", "while", "do", "switch", "case", "break", "continue", "return", "new", "delete", "class", "struct", "enum", "union", "typedef", "static", "const", "void", "int", "long", "short", "char", "float", "double", "unsigned", "signed",
    "sizeof", "namespace", "using", "template", "typename", "public", "private", "protected", "virtual", "override", "try", "catch", "throw", "this", "nullptr", "true", "false", "null", "auto", "default", "extern", "inline", "goto", "bool", "interface",
    "async", "await", "string", "abstract", "final", "import", "package", "extends", "implements", "instanceof", "synchronized", "throws", "var", "val", "fun", "internal", "object", "when", "is", "in", "as",
];

fn lang_of(l: &str) -> Lang {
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

fn word_char(c: char) -> bool {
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
            let tok = if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") {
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
    let l = lang_of(lang);
    let sql = lang == "sql";
    let bytes = code.as_bytes();
    let mut out: Vec<(Range<usize>, Tok)> = Vec::new();
    let mut i = 0;
    // The last word read, and where it ended: a name after `class` is a type.
    let mut prev: Option<(&str, usize)> = None;
    // Where a string with a prefix (`f"…"`) began, and the parentheses of function parameters.
    let mut string_from: Option<usize> = None;
    let mut params: Vec<Range<usize>> = Vec::new();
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
            out.push((begin..j, if key { Tok::Attr } else { Tok::Str }));
            i = j;
            continue;
        }
        if c.is_ascii_digit() && lang != "bash" {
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
            if lang == "python" && w.len() <= 2 && w.chars().all(|c| "fFrRbBuU".contains(c)) && code[j..].starts_with(['"', '\'']) {
                string_from = Some(i);
                i = j;
                continue;
            }
            let after_fn = prev.is_some_and(|(p, end)| code[end..i].trim().is_empty() && matches!(p, "function" | "func" | "fun" | "def"));
            if after_fn && code[j..].starts_with('(') && matches!(lang, "python" | "javascript" | "typescript" | "ruby") && let Some(close) = matching(code, j) {
                params.push(j + 1..close);
            }
            let key = |list: &[&str]| if sql { list.iter().any(|k| k.eq_ignore_ascii_case(w)) } else { list.contains(&w) };
            let named = prev.is_some_and(|(p, end)| code[end..i].trim().is_empty() && NAMES_A_TYPE.contains(&p) && !(matches!(lang, "javascript" | "typescript") && matches!(p, "interface" | "enum")) && lang != "ruby");
            let var = lang == "rust" && w != "mut" && prev.is_some_and(|(p, end)| code[end..i].trim().is_empty() && matches!(p, "let" | "mut"));
            let tok = if after_fn && !matches!(lang, "bash" | "ruby") {
                Some(Tok::Title)
            } else if lang == "json" && LITERALS.contains(&w) {
                Some(Tok::Keyword)
            } else if LITERALS.contains(&w) && !matches!(lang, "bash" | "css" | "sql") {
                Some(Tok::Number)
            } else if (matches!(lang, "javascript" | "typescript" | "python" | "ruby" | "php" | "swift" | "kotlin") && matches!(w, "this" | "self" | "super")) || (matches!(lang, "javascript" | "typescript") && matches!(w, "console" | "window" | "document")) {
                Some(Tok::Attr)
            } else if matches!(lang, "c" | "cpp" | "java") && C_TYPES.contains(&w) {
                Some(Tok::Type)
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
            } else if key(l.types) || named {
                Some(if lang == "csharp" && named { Tok::Title } else { Tok::Type })
            } else if code[j..].starts_with('(') && !matches!(lang, "bash" | "yaml" | "css" | "go" | "java" | "kotlin" | "csharp" | "swift") {
                Some(Tok::Title)
            } else if lang == "yaml" && code[j..].starts_with(':') {
                Some(Tok::Attr)
            } else {
                None
            };
            if let Some(tok) = tok {
                out.push((i..j, tok));
            }
            prev = Some((w, j));
            i = j;
            continue;
        }
        i += c.len_utf8();
    }
    if matches!(lang, "bash" | "kotlin") {
        out = split_variables(code, out);
    }
    if !params.is_empty() {
        out = fill(out, &params, Tok::Attr);
    }
    out
}

/// Where the parenthesis that opens at `open` closes.
fn matching(code: &str, open: usize) -> Option<usize> {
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
fn fill(marks: Vec<(Range<usize>, Tok)>, areas: &[Range<usize>], tok: Tok) -> Vec<(Range<usize>, Tok)> {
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

fn highlight_xml(code: &str) -> Vec<(Range<usize>, Tok)> {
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
                    out.push((j + eq + 1..j + eq + 1 + close + 2, Tok::Str));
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

fn highlight_markdown(code: &str) -> Vec<(Range<usize>, Tok)> {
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

fn highlight_yaml(code: &str) -> Vec<(Range<usize>, Tok)> {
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
            out.push((from..from + k + 1, Tok::Attr));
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
        } else if LITERALS.contains(&value) || matches!(value, "yes" | "no") || value.parse::<f64>().is_ok() {
            out.push((vfrom..vfrom + value.len(), Tok::Number));
        } else {
            out.push((vfrom..vfrom + value.len(), Tok::Str));
        }
    }
    out
}

fn highlight_css(code: &str) -> Vec<(Range<usize>, Tok)> {
    let mut out = Vec::new();
    let b = code.as_bytes();
    let mut i = 0;
    // 0: outside any block (selectors), else inside a declaration block.
    let mut depth = 0usize;
    // Whether this statement is a rule head (up to a `{`) or a declaration (up to a `;`).
    let mut head = true;
    let mut value = false;
    let mut paren = 0usize;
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
            if head && paren == 0 {
                if !code[..i].ends_with(':') {
                    out.push((i..end, Tok::Keyword));
                }
            } else if !value && (paren > 0 || depth > 0) && b[end..].iter().find(|c| !c.is_ascii_whitespace()) == Some(&b':') {
                out.push((i..end, Tok::Attr));
            }
            i = end;
            continue;
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}
