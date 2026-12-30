//! Secrets in what the app shows and passes on: the page may end up in a screen recording, and an AI may ask for it.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex, Replacer};

fn pattern(p: &str) -> Regex {
    Regex::new(p).unwrap_or_else(|e| panic!("bad pattern {p}: {e}"))
}

/// What stands in a secret's place.
pub const MASK: &str = "‹•••›";

// Word boundaries here are ASCII ones: a Unicode `\b` makes the regex engine take its slow path on any text with an accent.
static SECRET_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"sk-ant-[A-Za-z0-9_-]{10,}",
        r"(?-u:\b)sk-[A-Za-z0-9_-]{20,}",
        r"(?-u:\b)(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}",
        r"(?-u:\b)github_pat_[A-Za-z0-9_]{20,}",
        r"(?-u:\b)lin_(?:api|oauth)_[A-Za-z0-9]{20,}",
        r"(?-u:\b)xox[abprs]-[A-Za-z0-9-]{10,}",
        r"(?-u:\b)AKIA[0-9A-Z]{16}(?-u:\b)",
        r"(?-u:\b)eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}",
        r"(?-u:\b)[A-Fa-f0-9]{32,}(?-u:\b)",
    ]
    .iter()
    .map(|p| pattern(p))
    .collect()
});
static KEY_VALUE_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"(?i)(?-u:\b)(pass(?:word|wd)?|secret|token|api[_-]?key|apikey|authorization|bearer)(["']?\s*[:=]\s*["']?|\s+)([^\s"'&;]{6,})"#)
});
static LONG_TOKEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"[A-Za-z0-9+=]{32,}"));

/// `text` with what `rx` finds replaced; the text itself when it finds nothing.
fn replaced<'a>(text: Cow<'a, str>, rx: &Regex, with: impl Replacer) -> Cow<'a, str> {
    let changed = match rx.replace_all(&text, with) {
        Cow::Owned(o) => Some(o),
        Cow::Borrowed(_) => None,
    };
    changed.map_or(text, Cow::Owned)
}

/// Obvious credentials masked.
pub fn redact(s: &str) -> Cow<'_, str> {
    let mut t = Cow::Borrowed(s);
    for rx in SECRET_PATTERNS.iter() {
        t = replaced(t, rx, MASK);
    }
    t = replaced(t, &KEY_VALUE_SECRET, |c: &Captures| if c[3].starts_with('$') { c[0].to_owned() } else { format!("{}{}{MASK}", &c[1], &c[2]) });
    replaced(t, &LONG_TOKEN, |c: &Captures| {
        let w = &c[0];
        let digits = w.chars().filter(char::is_ascii_digit).count();
        let upper = w.chars().filter(char::is_ascii_uppercase).count();
        let lower = w.chars().filter(char::is_ascii_lowercase).count();
        if digits >= 2 && upper >= 2 && lower >= 2 { MASK.to_owned() } else { w.to_owned() }
    })
}

// What leaves the computer for Claude and the other AIs (the local MCP server) is masked further: Bearer tokens, PEM
// keys, addresses with a password in them, secrets named by a key, .env lines wherever they stand on a line, and more
// providers' keys.
static EXTRA_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"-----BEGIN [A-Z ]*(?:PRIVATE KEY|CERTIFICATE|PGP PRIVATE KEY BLOCK)-----[\s\S]*?(?:-----END [A-Z ]*-----|$)",
        r#"\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s:/@]+:[^\s@/]+@[^\s"']+"#,
        r"\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{16,}",
        r"\bwhsec_[A-Za-z0-9]{16,}",
        r"\brpa_[A-Za-z0-9]{16,}",
        r"\bAIza[0-9A-Za-z_-]{30,}",
        r"\bGOCSPX-[A-Za-z0-9_-]{16,}",
        r"\b(?:npm|pypi)_[A-Za-z0-9]{30,}",
        r"\bglpat-[A-Za-z0-9_-]{16,}",
        r"\bvercel_[A-Za-z0-9_]{20,}",
        r"\bsbp_[a-f0-9]{30,}",
    ]
    .iter()
    .map(|p| pattern(p))
    .collect()
});
/// `Authorization: Bearer <token>`: the token, which the generic key-and-value mask would leave behind.
static BEARER_TOKEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)(\b(?:bearer|basic|token)[ \t]+)[A-Za-z0-9._~+/=-]{8,}"));
/// A name with a secret word in it (any text around the word, `_` and `-` included), then `:` or `=`, then the value.
/// At most 64 characters around the word each side: unbounded, a long run of word characters backtracked for seconds.
static NAMED_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?i)([A-Za-z0-9_.-]{0,64}(?:pass(?:word|wd|phrase)?|secret|token|api[_-]?key|apikey|authorization|private[_-]?key|access[_-]?key|credential|auth)[A-Za-z0-9_.-]{0,64}["']?[ \t]*[:=][ \t]*["']?)([^\s"'&;,]{4,})"#,
    )
});
static ENV_LINE: LazyLock<Regex> = LazyLock::new(|| {
    // On Windows a PowerShell line sets one as `$env:DATABASE_URL = "…"`: the name after a colon.
    let lead = if cfg!(windows) { r"[\s❯›>$%#:]" } else { r"[\s❯›>$%#]" };
    pattern(&format!(
        r#"(?m)(^|{lead})((?:export[ \t]+)?[A-Z][A-Z0-9_]*(?:KEY|SECRET|TOKEN|PASSWORD|PASSWD|PASS|DSN|URL|URI|CREDENTIALS?|AUTH)[A-Z0-9_]*[ \t]*=[ \t]*)("[^"\n]*"|'[^'\n]*'|\S+)"#
    ))
});

/// Text on its way to an AI, masked: `redact`, and more on top of it.
pub fn redact_more(s: &str) -> String {
    let mut t = BEARER_TOKEN.replace_all(s, |c: &Captures| format!("{}{MASK}", &c[1])).into_owned();
    t = redact(&t).into_owned();
    for rx in EXTRA_PATTERNS.iter() {
        t = rx.replace_all(&t, MASK).into_owned();
    }
    // A named secret's value, unless it is already masked or only a variable's name.
    t = NAMED_SECRET
        .replace_all(&t, |c: &Captures| {
            if c[2].starts_with('$') || c[2].starts_with('‹') { c[0].to_owned() } else { format!("{}{MASK}", &c[1]) }
        })
        .into_owned();
    ENV_LINE.replace_all(&t, |c: &Captures| format!("{}{}{MASK}", &c[1], &c[2])).into_owned()
}
