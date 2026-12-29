//! The names of languages, and the guess of which one some code is in.
use super::*;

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
pub(super) fn auto_lang(code: &str) -> String {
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
            // Only the words that mean something in a query count: highlight.js's SQL knows many that are everyday English.
            "sql" => highlight(code, lang).iter().filter(|(r, t)| matches!(t, Tok::Keyword | Tok::Type) && SQL_WORDS.contains(&code[r.clone()].to_ascii_lowercase().as_str())).count() as u32,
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

const SQL_WORDS: &[&str] = &[
    "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table", "alter", "drop", "index", "join", "left", "right", "inner", "outer", "on", "group", "by", "order", "having", "as", "and", "or", "not", "null", "is", "in",
    "like", "between", "distinct", "union", "all", "primary", "key", "foreign", "references", "default", "unique", "count", "sum", "avg", "min", "max", "case", "when", "then", "else", "end", "asc", "desc", "int", "integer", "text", "varchar", "boolean",
    "timestamp", "date", "serial", "bigint", "numeric", "uuid",
];
