//! Model and effort names, the same for every tool.
use super::*;

pub(super) static DATE_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-\d{8}$").expect("a fixed pattern"));

pub(super) static ODD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9._-]+").expect("a fixed pattern"));

pub(super) static ODD_LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9.]+").expect("a fixed pattern"));

pub(super) fn trim_start_odd(s: &str) -> &str {
    s.trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
}

/// A model as the API keeps it: lower case, Claude's without "claude-" and a date ("opus-5-5"), only the characters it
/// takes.
pub fn model(s: Option<&str>) -> String {
    let lower = s.unwrap_or("").to_lowercase();
    let m = lower.trim_matches(|c: char| c.is_whitespace() && (c == ' ' || c == '\t' || c == '\u{a0}'));
    let m = m.strip_prefix("claude-").unwrap_or(m);
    let m = DATE_TAIL.replace(m, "");
    let m = ODD.replace_all(&m, "-");
    let m = trim_start_odd(&m);
    let m: String = m.chars().take(48).collect();
    if m.is_empty() { "unknown".into() } else { m }
}

pub fn effort(s: Option<&str>) -> String {
    let e = ODD.replace_all(&s.unwrap_or("").to_lowercase(), "-").into_owned();
    trim_start_odd(&e).chars().take(16).collect()
}

pub(super) fn key_name(tool: &str, model: &str, effort_name: Option<&str>) -> String {
    format!("{tool}|{model}|{}", effort(effort_name))
}

/// "gemini-4-argon-medium" -> ("gemini-4-argon", "medium"); a name without an effort at its end stays whole.
pub fn split_effort(s: &str) -> (String, String) {
    let m = model(Some(s));
    match m.rfind('-') {
        Some(dash) if EFFORTS.contains(&&m[dash + 1..]) => (m[..dash].to_owned(), m[dash + 1..].to_owned()),
        _ => (m, String::new()),
    }
}

/// "Gemini 4 Argon (Medium)" -> ("gemini-4-argon", "medium"); "Claude Opus 5.5 (High)" -> ("opus-5-5", "high"), as Claude
/// names its models.
pub fn from_label(label: &str) -> (String, String) {
    let (mut name, mut effort) = (label, String::new());
    if let (Some(open), Some(close)) = (label.rfind('('), label.rfind(')'))
        && open < close {
            name = &label[..open];
            effort = label[open + 1..close].trim().to_lowercase();
        }
    let lower = name.to_lowercase();
    let mut m = ODD_LABEL.replace_all(&lower, "-").trim_matches('-').to_owned();
    if let Some(rest) = m.strip_prefix("claude-") {
        m = rest.replace('.', "-");
    }
    let known = EFFORTS.contains(&effort.as_str());
    (m, if known { effort } else { String::new() })
}

/// A name as the API keeps one: lower-case letters, digits, ".", "_" and "-", a letter or digit first, `max` long at most.
pub(super) fn fits(s: &str, max: usize, empty: bool) -> bool {
    let b = s.as_bytes();
    let Some(&f) = b.first() else { return empty };
    let alnum = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    b.len() <= max && alnum(f) && b.iter().all(|&c| alnum(c) || c == b'.' || c == b'_' || c == b'-')
}
