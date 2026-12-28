//! Syntax colours without a web view: a small lexer (comments, strings, numbers, keywords, calls, types, tags) with a
//! word list for each language, in the terminals' colours (git-editor.js `ROLE`: keywords a1, constants a12, strings a14,
//! functions a13, types a3, tags a2, comments a8). Monaco's own highlighter is a lexer of this kind too.

use gpui::*;
use orbiterm_ui::c;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Keyword,
    Constant,
    String,
    Func,
    Type,
    Tag,
    Comment,
    Property,
}

pub fn style(kind: Kind) -> HighlightStyle {
    let token = match kind {
        Kind::Keyword => "a1",
        Kind::Constant => "a12",
        Kind::String => "a14",
        Kind::Func => "a13",
        Kind::Type => "a3",
        Kind::Tag => "a2",
        Kind::Comment => "a8",
        Kind::Property => "a12",
    };
    HighlightStyle { color: Some(c(token)), ..Default::default() }
}

/// A comment that starts with a tag of the user's Better Comments has its colour (git-editor.js `BETTER`).
pub fn better(line: &str, runs: &[Run]) -> Option<HighlightStyle> {
    let comment: String = runs.iter().filter(|(_, k)| *k == Kind::Comment).filter_map(|(r, _)| line.get(r.clone())).collect();
    let mut rest = comment.trim_start();
    rest = ["//", "#", "<!--", "--"].iter().find_map(|p| rest.strip_prefix(p)).unwrap_or_else(|| match rest.strip_prefix('/') {
        Some(r) if r.starts_with('*') => r.trim_start_matches('*'),
        _ => rest.strip_prefix('*').unwrap_or(rest),
    });
    let rest = rest.strip_prefix([' ', '\t']).unwrap_or(rest).to_lowercase();
    let (color, strike) = if rest.starts_with('!') {
        (0xff2d00, false)
    } else if rest.starts_with('?') {
        (0x3498db, false)
    } else if rest.starts_with("//") {
        (0x474747, true)
    } else if rest.starts_with("todo") {
        (0xff8c00, false)
    } else if rest.starts_with('*') {
        (0x98c379, false)
    } else {
        return None;
    };
    let strikethrough = strike.then(|| StrikethroughStyle { thickness: px(1.0), color: None });
    Some(HighlightStyle { color: Some(rgb(color).into()), strikethrough, ..Default::default() })
}

pub fn is_css(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| ["css", "scss", "less"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The colours a line of a style sheet names, and where: "#rgb", "#rrggbb", with or without an alpha, "rgb(…)", "rgba(…)".
pub fn swatches(line: &str) -> Vec<(usize, Hsla)> {
    let mut out = vec![];
    for (i, _) in line.match_indices('#') {
        let hex: String = line[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if matches!(hex.len(), 3 | 4 | 6 | 8)
            && let Ok(color) = Rgba::try_from(format!("#{hex}").as_str())
        {
            out.push((i, color.into()));
        }
    }
    for (i, _) in line.match_indices("rgb") {
        let rest = line[i + 3..].trim_start_matches('a');
        let Some(inner) = rest.strip_prefix('(').and_then(|r| r.split_once(')')).map(|r| r.0) else { continue };
        let n: Vec<f32> = inner.split([',', ' ', '/']).filter_map(|p| p.trim().parse().ok()).collect();
        if let [r, g, b, more @ ..] = n.as_slice() {
            out.push((i, Rgba { r: r / 255.0, g: g / 255.0, b: b / 255.0, a: more.first().copied().unwrap_or(1.0) }.into()));
        }
    }
    out.sort_by_key(|(i, _)| *i);
    out
}

/// What a language is made of.
pub struct Lang {
    pub id: &'static str,
    pub label: &'static str,
    keywords: &'static [&'static str],
    pub line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    /// Quote characters; a backtick or a triple quote may span lines.
    quotes: &'static str,
    pub markup: bool,
    /// Words in the style of a constant (true, null…).
    constants: &'static [&'static str],
}

const C_LIKE: &[&str] = &["if", "else", "for", "while", "do", "switch", "case", "default", "break", "continue", "return", "goto", "typedef", "struct", "union", "enum", "static", "const", "extern", "volatile", "register", "inline", "sizeof", "void", "int", "char", "long", "short", "float", "double", "unsigned", "signed", "class", "public", "private", "protected", "namespace", "using", "template", "typename", "new", "delete", "try", "catch", "throw", "virtual", "override", "final", "auto", "bool", "this", "operator", "friend", "constexpr", "noexcept"];
const JS: &[&str] = &["break", "case", "catch", "class", "const", "continue", "debugger", "default", "delete", "do", "else", "export", "extends", "finally", "for", "function", "if", "import", "in", "instanceof", "let", "new", "return", "super", "switch", "this", "throw", "try", "typeof", "var", "void", "while", "with", "yield", "async", "await", "of", "static", "get", "set", "from", "as", "interface", "type", "enum", "implements", "namespace", "declare", "readonly", "public", "private", "protected", "abstract", "keyof", "satisfies"];
const PY: &[&str] = &["and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "match", "case"];
const RUST: &[&str] = &["as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait", "type", "unsafe", "use", "where", "while", "union"];
const GO: &[&str] = &["break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough", "for", "func", "go", "goto", "if", "import", "interface", "map", "package", "range", "return", "select", "struct", "switch", "type", "var"];
const SWIFT: &[&str] = &["associatedtype", "class", "deinit", "enum", "extension", "fileprivate", "func", "import", "init", "inout", "internal", "let", "open", "operator", "private", "protocol", "public", "static", "struct", "subscript", "typealias", "var", "break", "case", "continue", "default", "defer", "do", "else", "fallthrough", "for", "guard", "if", "in", "repeat", "return", "switch", "where", "while", "as", "catch", "is", "rethrows", "super", "self", "throw", "throws", "try", "async", "await", "actor", "some", "any", "final", "override", "lazy", "weak", "mutating"];
const JAVA: &[&str] = &["abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue", "default", "do", "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if", "implements", "import", "instanceof", "int", "interface", "long", "native", "new", "package", "private", "protected", "public", "return", "short", "static", "strictfp", "super", "switch", "synchronized", "this", "throw", "throws", "transient", "try", "void", "volatile", "while", "var", "record", "fun", "val", "when", "object", "companion", "data", "sealed", "override", "suspend"];
const SHELL: &[&str] = &["if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in", "function", "select", "return", "exit", "export", "local", "readonly", "declare", "set", "unset", "source", "alias", "echo", "cd", "test"];
const RUBY: &[&str] = &["alias", "and", "begin", "break", "case", "class", "def", "defined?", "do", "else", "elsif", "end", "ensure", "for", "if", "in", "module", "next", "not", "or", "redo", "rescue", "retry", "return", "self", "super", "then", "undef", "unless", "until", "when", "while", "yield", "require", "include", "attr_accessor"];
const PHP: &[&str] = &["abstract", "and", "array", "as", "break", "case", "catch", "class", "clone", "const", "continue", "declare", "default", "do", "echo", "else", "elseif", "extends", "final", "finally", "for", "foreach", "function", "global", "if", "implements", "include", "instanceof", "interface", "namespace", "new", "or", "private", "protected", "public", "require", "return", "static", "switch", "throw", "trait", "try", "use", "var", "while", "yield"];
const SQL: &[&str] = &["select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table", "alter", "drop", "index", "join", "left", "right", "inner", "outer", "on", "group", "by", "order", "having", "limit", "offset", "as", "and", "or", "not", "null", "is", "in", "like", "distinct", "union", "all", "primary", "key", "foreign", "references", "default", "constraint", "begin", "commit", "rollback", "case", "when", "then", "else", "end", "with", "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE", "ALTER", "DROP", "JOIN", "ON", "GROUP", "BY", "ORDER", "AS", "AND", "OR", "NOT", "NULL"];
const NONE: &[&str] = &[];
const CONSTS: &[&str] = &["true", "false", "null", "nil", "None", "True", "False", "undefined", "NaN", "Infinity", "NULL", "YES", "NO", "self"];

const LANGS: &[Lang] = &[
    Lang { id: "rust", label: "Rust", keywords: RUST, line: &["//"], block: Some(("/*", "*/")), quotes: "\"", markup: false, constants: CONSTS },
    Lang { id: "typescript", label: "TypeScript", keywords: JS, line: &["//"], block: Some(("/*", "*/")), quotes: "\"'`", markup: false, constants: CONSTS },
    Lang { id: "javascript", label: "JavaScript", keywords: JS, line: &["//"], block: Some(("/*", "*/")), quotes: "\"'`", markup: false, constants: CONSTS },
    Lang { id: "python", label: "Python", keywords: PY, line: &["#"], block: None, quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "go", label: "Go", keywords: GO, line: &["//"], block: Some(("/*", "*/")), quotes: "\"'`", markup: false, constants: CONSTS },
    Lang { id: "swift", label: "Swift", keywords: SWIFT, line: &["//"], block: Some(("/*", "*/")), quotes: "\"", markup: false, constants: CONSTS },
    Lang { id: "java", label: "Java", keywords: JAVA, line: &["//"], block: Some(("/*", "*/")), quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "c", label: "C", keywords: C_LIKE, line: &["//"], block: Some(("/*", "*/")), quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "cpp", label: "C++", keywords: C_LIKE, line: &["//"], block: Some(("/*", "*/")), quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "csharp", label: "C#", keywords: JAVA, line: &["//"], block: Some(("/*", "*/")), quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "shell", label: "Shell Script", keywords: SHELL, line: &["#"], block: None, quotes: "\"'`", markup: false, constants: CONSTS },
    Lang { id: "ruby", label: "Ruby", keywords: RUBY, line: &["#"], block: None, quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "php", label: "PHP", keywords: PHP, line: &["//", "#"], block: Some(("/*", "*/")), quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "sql", label: "SQL", keywords: SQL, line: &["--"], block: Some(("/*", "*/")), quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "json", label: "JSON", keywords: NONE, line: &["//"], block: Some(("/*", "*/")), quotes: "\"", markup: false, constants: CONSTS },
    Lang { id: "yaml", label: "YAML", keywords: NONE, line: &["#"], block: None, quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "toml", label: "TOML", keywords: NONE, line: &["#"], block: None, quotes: "\"'", markup: false, constants: CONSTS },
    Lang { id: "css", label: "CSS", keywords: NONE, line: &[], block: Some(("/*", "*/")), quotes: "\"'", markup: false, constants: NONE },
    Lang { id: "html", label: "HTML", keywords: NONE, line: &[], block: Some(("<!--", "-->")), quotes: "\"'", markup: true, constants: NONE },
    Lang { id: "xml", label: "XML", keywords: NONE, line: &[], block: Some(("<!--", "-->")), quotes: "\"'", markup: true, constants: NONE },
    Lang { id: "markdown", label: "Markdown", keywords: NONE, line: &[], block: None, quotes: "", markup: false, constants: NONE },
];

/// The language of a file by its name: the whole name, then its longest ending (VS Code's way).
pub fn language_of(path: &str) -> Option<&'static Lang> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    let by_name = match name.as_str() {
        "dockerfile" | ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" | ".zprofile" => Some("shell"),
        "makefile" | "gemfile" | "rakefile" => Some("ruby"),
        "cargo.lock" | "pipfile" => Some("toml"),
        _ => None,
    };
    let id = by_name.or_else(|| {
        let ext = name.rsplit_once('.').map(|(_, e)| e)?;
        Some(match ext {
            "rs" => "rust",
            "ts" | "tsx" | "mts" | "cts" => "typescript",
            "js" | "jsx" | "mjs" | "cjs" => "javascript",
            "py" | "pyw" => "python",
            "go" => "go",
            "swift" => "swift",
            "java" | "kt" | "kts" | "scala" => "java",
            "cs" => "csharp",
            "c" | "h" | "m" => "c",
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "mm" => "cpp",
            "sh" | "bash" | "zsh" | "fish" | "command" => "shell",
            "rb" | "rake" | "gemspec" => "ruby",
            "php" => "php",
            "sql" => "sql",
            "json" | "jsonc" | "json5" | "webmanifest" => "json",
            "yml" | "yaml" => "yaml",
            "toml" => "toml",
            "css" | "scss" | "less" => "css",
            "html" | "htm" | "vue" | "svelte" => "html",
            "xml" | "svg" | "plist" | "xsd" | "xaml" | "csproj" => "xml",
            "md" | "markdown" | "mdx" => "markdown",
            _ => return None,
        })
    })?;
    LANGS.iter().find(|l| l.id == id)
}

/// The language a code block's fence names.
pub fn by_name(name: &str) -> Option<&'static Lang> {
    LANGS.iter().find(|l| l.id == name || l.label.eq_ignore_ascii_case(name)).or_else(|| language_of(&format!("x.{name}")))
}

/// The language's name for the status bar ("Plain Text" has its own key, `editor.plainText`).
pub fn label_of(path: &str) -> String {
    match language_of(path) {
        Some(l) => l.label.to_string(),
        None => orbiterm_base::t("editor.plainText"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Code,
    /// Inside a block comment.
    Block,
    /// Inside a string that goes over the lines: the quote (a backtick, or the first of a triple quote).
    Multi(char, bool),
}

/// One run of coloured text on a line: bytes of the line.
pub type Run = (Range<usize>, Kind);

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The runs of every line, a line's state going on into the next.
pub fn lex(text: &str, lang: &Lang) -> Vec<Vec<Run>> {
    let mut out = Vec::new();
    let mut state = State::Code;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let (runs, next) = lex_line(line, lang, state);
        out.push(runs);
        state = next;
    }
    out
}

pub fn lex_line(line: &str, lang: &Lang, mut state: State) -> (Vec<Run>, State) {
    let mut runs: Vec<Run> = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let starts = |i: usize, p: &str| line[i..].starts_with(p);
    if lang.id == "markdown" {
        let t = line.trim_start();
        if t.starts_with('#') {
            runs.push((0..line.len(), Kind::Keyword));
        } else if t.starts_with("```") {
            runs.push((0..line.len(), Kind::String));
        } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("> ") {
            let at = line.len() - t.len();
            runs.push((at..at + 1, Kind::Constant));
        }
        return (runs, State::Code);
    }
    while i < line.len() {
        match state {
            State::Block => {
                let end = lang.block.map_or("", |b| b.1);
                match line[i..].find(end) {
                    Some(p) => {
                        runs.push((i..i + p + end.len(), Kind::Comment));
                        i += p + end.len();
                        state = State::Code;
                    }
                    None => {
                        runs.push((i..line.len(), Kind::Comment));
                        i = line.len();
                    }
                }
                continue;
            }
            State::Multi(q, triple) => {
                let mut j = i;
                let mut closed = false;
                while j < line.len() {
                    let ch = line[j..].chars().next().unwrap_or(' ');
                    if ch == '\\' {
                        j += 1 + line[j + 1..].chars().next().map_or(0, char::len_utf8);
                        continue;
                    }
                    if ch == q {
                        if !triple {
                            j += 1;
                            closed = true;
                            break;
                        }
                        if line[j..].starts_with(&q.to_string().repeat(3)) {
                            j += 3;
                            closed = true;
                            break;
                        }
                    }
                    j += ch.len_utf8();
                }
                runs.push((i..j.min(line.len()), Kind::String));
                i = j.min(line.len());
                if closed {
                    state = State::Code;
                }
                continue;
            }
            State::Code => {}
        }
        let ch = line[i..].chars().next().unwrap_or(' ');
        if let Some(b) = lang.block.filter(|b| starts(i, b.0)) {
            state = State::Block;
            runs.push((i..i + b.0.len(), Kind::Comment));
            i += b.0.len();
            continue;
        }
        if lang.line.iter().any(|p| starts(i, p)) && !(lang.id == "shell" && i > 0 && bytes[i - 1] == b'$') {
            runs.push((i..line.len(), Kind::Comment));
            break;
        }
        if lang.markup && ch == '<' {
            let rest = &line[i + 1..];
            let skip = usize::from(rest.starts_with('/'));
            let name: String = rest[skip..].chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == ':').collect();
            if !name.is_empty() {
                runs.push((i + 1..i + 1 + skip + name.len(), Kind::Tag));
                i += 1 + skip + name.len();
                continue;
            }
        }
        if lang.quotes.contains(ch) {
            let triple = (ch == '"' || ch == '\'') && lang.id == "python" && starts(i, &ch.to_string().repeat(3));
            let start = i;
            i += if triple { 3 } else { 1 };
            let mut closed = false;
            while i < line.len() {
                let d = line[i..].chars().next().unwrap_or(' ');
                if d == '\\' && lang.id != "shell" {
                    i += 1 + line[i + 1..].chars().next().map_or(0, char::len_utf8);
                    continue;
                }
                if d == ch && (!triple || starts(i, &ch.to_string().repeat(3))) {
                    i += if triple { 3 } else { 1 };
                    closed = true;
                    break;
                }
                i += d.len_utf8();
            }
            let i2 = i.min(line.len());
            let json_key = lang.id == "json" && line[i2..].trim_start().starts_with(':');
            let yaml_key = matches!(lang.id, "yaml" | "toml") && line[i2..].trim_start().starts_with([':', '=']);
            runs.push((start..i2, if json_key || yaml_key { Kind::Property } else { Kind::String }));
            i = i2;
            if !closed && (ch == '`' || triple) {
                state = State::Multi(ch, triple);
            }
            continue;
        }
        if ch.is_ascii_digit() || (ch == '.' && line[i + 1..].starts_with(|c: char| c.is_ascii_digit())) {
            let start = i;
            while i < line.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_') {
                i += 1;
            }
            runs.push((start..i, Kind::Constant));
            continue;
        }
        if is_word(ch) || (lang.id == "css" && (ch == '-' || ch == '#' || ch == '.')) {
            let start = i;
            i += ch.len_utf8();
            while i < line.len() {
                let d = line[i..].chars().next().unwrap_or(' ');
                if is_word(d) || (lang.id == "css" && d == '-') || (matches!(lang.id, "shell" | "ruby") && d == '?') {
                    i += d.len_utf8();
                } else {
                    break;
                }
            }
            let word = &line[start..i];
            let after = line[i..].trim_start();
            let kind = if lang.keywords.contains(&word) {
                Some(Kind::Keyword)
            } else if lang.constants.contains(&word) {
                Some(Kind::Constant)
            } else if lang.id == "css" {
                if after.starts_with(':') && !line[..start].contains('{') && line[..start].trim().is_empty() {
                    Some(Kind::Property)
                } else if word.starts_with('.') || word.starts_with('#') {
                    Some(Kind::Tag)
                } else {
                    None
                }
            } else if matches!(lang.id, "yaml" | "toml") && after.starts_with([':', '=']) {
                Some(Kind::Property)
            } else if after.starts_with('(') && !matches!(lang.id, "json") {
                Some(Kind::Func)
            } else if word.chars().next().is_some_and(char::is_uppercase) && word.len() > 1 && word.chars().any(char::is_lowercase) {
                Some(Kind::Type)
            } else {
                None
            };
            if let Some(k) = kind {
                runs.push((start..i, k));
            }
            continue;
        }
        i += ch.len_utf8();
    }
    (runs, state)
}
