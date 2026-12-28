//! What a search finds a shortcut by, the same in Settings and in the list of them all: "cmd t" finds the row whose key is that,
//! not every row with a "t" in it.

const SIGNS: [(char, &[&str]); 4] = [('\u{2318}', &["cmd", "command"]), ('\u{21e7}', &["shift"]), ('\u{2325}', &["opt", "option", "alt"]), ('\u{2303}', &["ctrl", "control"])];

fn is_sign(c: char) -> bool {
    SIGNS.iter().any(|(s, _)| *s == c)
}

fn is_modifier(word: &str) -> bool {
    SIGNS.iter().any(|(_, words)| words.contains(&word))
}

/// In small letters; the Turkish capital I with its dot becomes a plain "i".
pub fn lower(text: &str) -> String {
    text.to_lowercase().replace('\u{307}', "")
}

/// The words typed.
pub fn words(typed: &str) -> Vec<String> {
    lower(typed).split_whitespace().map(str::to_owned).collect()
}

/// The keys of a row's labels, each part on its own: the label, its key without the signs, the modifiers' names. Windows writes its
/// keys out (Ctrl+Shift+N): each part counts there.
pub fn keys<'a>(labels: impl IntoIterator<Item = &'a str>) -> String {
    let mut out: Vec<String> = Vec::new();
    for label in labels.into_iter().filter(|l| !l.is_empty()) {
        let label = lower(label);
        out.push(label.replace(is_sign, "").trim().to_owned());
        out.extend(label.chars().filter_map(|c| SIGNS.iter().find(|(s, _)| *s == c)).flat_map(|(_, words)| words.iter().map(|w| (*w).to_owned())));
        if cfg!(windows) {
            out.extend(label.split('+').map(|p| p.trim().to_owned()));
        }
        out.push(label);
    }
    out.join(" ")
}

/// Whether a row has every word typed: `find` is its name, group and keys in small letters, `keys` what `keys()` gave. A word that
/// names a modifier or has its sign looks at the keys only, and so does a single letter typed with one; alone, a letter also finds a
/// name's word that starts with it.
pub fn matches(words: &[String], find: &str, keys: &str) -> bool {
    let has_part = |w: &str| keys.split(' ').any(|p| p == w);
    let by_keys = words.iter().any(|w| is_modifier(w) || w.contains(is_sign));
    words.iter().all(|w| {
        if is_modifier(w) {
            has_part(w)
        } else if w.contains(is_sign) {
            keys.contains(w.as_str())
        } else if w.chars().count() == 1 {
            has_part(w) || (!by_keys && find.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w.as_str())))
        } else {
            find.contains(w.as_str()) || keys.contains(w.as_str())
        }
    })
}
