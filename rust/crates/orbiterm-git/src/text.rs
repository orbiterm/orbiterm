//! Small text helpers the view models share.

use orbiterm_base::{i18n, t, tp};

/// A catalog text with its `<b>` and `<code>` tags dropped (the catalogs hold a little markup for the web pages).
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// `tp` with the tags dropped.
pub fn tpp(key: &str, params: &[(&str, &str)]) -> String {
    plain(&tp(key, params))
}

/// "a, b and c" as the language writes a list.
pub fn and_list(items: &[String]) -> String {
    let and = if i18n::lang() == "tr" { "ve" } else { "and" };
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} {and} {}", items[0], items[1]),
        n => format!("{}, {and} {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

/// A counted noun ("3 files"): `w` is a key under `ship.n` (commit, file, changedFile, newCommit, terminal, chat).
pub fn pl(n: usize, w: &str) -> String {
    tp(&format!("ship.n.{w}"), &[("count", &n.to_string())])
}

/// A list cut after `max` items with "and N more".
pub fn list(a: &[String], max: usize) -> String {
    if a.len() > max { tp("ship.andMore", &[("list", &a[..max].join(", ")), ("count", &(a.len() - max).to_string())]) } else { a.join(", ") }
}

/// The computer as the sheets name it.
pub fn here() -> String {
    t(if cfg!(windows) { "ship.here.pc" } else { "ship.here.mac" })
}

/// The bin as the sheets name it (Recycle Bin, Trash).
pub fn trash_name() -> String {
    t(if cfg!(windows) { "ship.trash.win" } else { "ship.trash.mac" })
}
