//! The names of languages, and the guess of which one some code is in.
use super::highlight::best;
use super::rules::RULES;
use super::*;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;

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

/// The language a fence names, by any name highlight.js has for it. None: it has no such name, so the language is guessed.
pub fn known_lang(name: &str) -> Option<&'static str> {
    RULES.language(name).map(|(name, _)| name)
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

/// Up to this many letters the telltale lines are looked for at once (that grows with the square of a long line).
const QUICK: usize = 1_500;
static GUESSED: LazyLock<Mutex<HashMap<u64, String>>> = LazyLock::new(Mutex::default);
/// Languages some code was coloured in: their patterns are made, the next code takes no time.
static WARM: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

fn key_of(code: &str) -> u64 {
    let mut h = DefaultHasher::new();
    code.hash(&mut h);
    h.finish()
}

/// The language of the code if it is known without a wait: a line in it tells, or it was guessed before.
pub fn guess_ready(code: &str) -> Option<String> {
    let guessed = GUESSED.lock().ok()?.get(&key_of(code)).cloned();
    guessed.or_else(|| if code.len() <= QUICK { told(code) } else { None })
}

/// The slow guess, off the window's thread, kept for the text (a window's chat asks for the same text again and again).
pub fn guess_store(code: &str) -> String {
    let lang = guess_lang(code);
    if let Ok(mut g) = GUESSED.lock() {
        if g.len() >= 256 {
            g.clear();
        }
        g.insert(key_of(code), lang.clone());
    }
    lang
}

/// Whether code in this language can be coloured at once.
pub fn is_warm(lang: &str) -> bool {
    lang.is_empty() || WARM.lock().is_ok_and(|w| w.contains(lang))
}

/// Guesses the language if there is none yet and makes ready to colour in it, off the window's thread.
pub fn prepare(code: &str, lang: Option<String>) {
    let lang = lang.unwrap_or_else(|| guess_store(code));
    highlight(code, &lang);
    if let Ok(mut w) = WARM.lock() {
        w.insert(lang);
    }
}

/// The language of some code: telltale lines first (short snippets fool a guess), then highlight.js's guess when it is sure enough.
/// Nothing rather than a wrong name.
pub fn guess_lang(code: &str) -> String {
    told(code).unwrap_or_else(|| best(code.trim(), &LANGS).filter(|(_, n)| *n >= 6.0).map(|(l, _)| l.to_owned()).unwrap_or_default())
}

/// What a line in the code tells of its language.
fn told(code: &str) -> Option<String> {
    static TELLS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
        // A word is one of ASCII, as in JavaScript.
        let r = |l, p: &str| (l, Regex::new(&p.replace(r"\w", "[0-9A-Za-z_]").replace(r"\b", r"(?-u:\b)")).expect("a fixed pattern"));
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
    if t.is_empty() || t.len() > 20_000 && t.encode_utf16().count() > 20_000 {
        return Some(String::new());
    }
    if t.starts_with(['[', '{']) && serde_json::from_str::<serde_json::Value>(t).is_ok() {
        return Some("json".into());
    }
    TELLS.iter().find(|(_, re)| re.is_match(t)).map(|(l, _)| (*l).to_owned())
}
