//! What goes in and out as text: a task, a model's name, a folder, and the lines typed for a giver.

use super::agent;
use crate::mcp::send::{clean, is_format};
use orbiterm_base::mask::redact_more;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

/// How much of a helper's answer goes into the line for its giver; the rest is a read_helper away.
const MAX_INLINE: usize = 600;

/// A model's name as the AIs' command lines take it; None when it has anything else in it.
pub fn clean_model(raw: &str) -> Option<String> {
    static NAME: LazyLock<fancy_regex::Regex> = LazyLock::new(|| fancy_regex::Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._:/\[\]-]{0,80}\z").expect("model pattern"));
    NAME.is_match(raw).unwrap_or(false).then(|| raw.to_owned())
}

/// The task as plain text: controls (Esc among them), invisible and direction marks go, line breaks stay. None when nothing is left.
pub fn clean_task(raw: &str) -> Option<String> {
    let kept = |c: char| match c {
        '\n' | '\t' => Some(c),
        '\u{2028}' | '\u{2029}' => Some('\n'),
        _ if c.is_control() => Some(' '),
        _ if is_format(c) => None,
        _ => Some(c),
    };
    let text: String = raw.replace("\r\n", "\n").chars().filter_map(kept).collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The folder asked for (relative ones from the caller's), or the caller's own; None when it isn't an existing folder.
pub fn resolve_folder(raw: Option<&str>, base: &str) -> Option<PathBuf> {
    let asked = raw.map(str::trim).filter(|r| !r.is_empty()).unwrap_or(base);
    let home = orbiterm_base::paths::home();
    let path = match asked.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with(orbiterm_base::folders::is_sep) => home.join(&rest[1..]),
        _ => Path::new(base).join(asked),
    };
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => _ = plain.pop(),
            _ => plain.push(part),
        }
    }
    (plain.is_absolute() && plain.is_dir()).then_some(plain)
}

/// A helper's name in a note: letters, digits, space, - and _ only, at most 32.
fn note_name(raw: &str) -> String {
    let name: String = raw.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(32).collect();
    name.trim().to_owned()
}

fn title(kind: &str) -> &'static str {
    agent::named(kind).map_or("AI", |a| a.title)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Finished { seems: bool },
    Failed,
    NeedsYou,
    Closed,
    Ended(Option<u32>),
    Said,
}

/// The one line Orbiterm types into the giver about a helper, in fixed wording: only the AI's title (from the table) and the
/// helper's cleaned name go in. What the helper itself says goes in between tags of its own (`quote`).
pub fn note(kind: &str, name: &str, id: &str, news: News) -> String {
    let name = note_name(name);
    let who = title(kind).to_owned() + &if name.is_empty() { String::new() } else { format!(" \"{name}\"") };
    let what = match news {
        News::Finished { seems } => format!("{}. Read it: read_helper {id}", if seems { "seems finished" } else { "finished" }),
        News::Failed => format!("stopped on an error. Read it: read_helper {id}"),
        News::NeedsYou => "needs the user: an approval or an answer, in its own pane".into(),
        News::Closed => "was closed by the user".into(),
        News::Ended(code) => "ended".to_owned() + &code.map_or(String::new(), |c| format!(" (exit code {c})")),
        News::Said => format!("has a message for you. Read it: read_helper {id}"),
    };
    format!("<orbiterm>{who} {what}</orbiterm>")
}

/// What a helper wrote, for its giver's input: one line, secrets masked, cut short, and tagged as the helper's. It can't close the
/// tag or open another: nothing in it reads as a line of Orbiterm's or of the user's.
pub fn quote(kind: &str, name: &str, id: &str, raw: &str) -> Option<String> {
    static TAGS: LazyLock<fancy_regex::Regex> = LazyLock::new(|| fancy_regex::Regex::new(r"(?i)<(\s*/?\s*(orbiterm|hc|system))").expect("tag pattern"));
    let flat = clean(&redact_more(raw)).split_whitespace().collect::<Vec<_>>().join(" ");
    let flat = TAGS.replace_all(&flat, "‹$1").into_owned();
    if flat.is_empty() {
        return None;
    }
    let name = note_name(name);
    let who = title(kind).to_owned() + &if name.is_empty() { String::new() } else { format!(" {name}") };
    let text = match flat.char_indices().nth(MAX_INLINE) {
        Some((at, _)) => format!("{}… (cut here; all of it: read_helper {id})", &flat[..at]),
        None => flat,
    };
    Some(format!("<orbiterm from=\"{who}\" id=\"{id}\">{text}</orbiterm>"))
}
