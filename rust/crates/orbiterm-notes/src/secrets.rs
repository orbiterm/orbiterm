//! The secrets in a note's text, for the notes to show as dots until the cursor is in them (web/notes-secrets.js): the
//! value after a password-like name and ":" or "=" (English and Turkish), and keys in the well-known formats. Places are in
//! UTF-16 units (a document's unit), in order, none overlapping. A plain git hash (hex) is left alone.

use crate::util::{len16, u16_of};
use fancy_regex::Regex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::rc::Rc;
use std::sync::LazyLock;

/// A masked run: `s` to `e`; `man`: hidden by hand (dots with the cursor in it too, until someone shows it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub s: usize,
    pub e: usize,
    pub man: bool,
}

/// A stand-in for a masked letter: the same length as the letter, so a place in the note's Markdown made of these is the same
/// place in the real one.
pub const HOLE: char = '\u{e000}';
pub const MASK: &str = "‹•••›";

fn rx(p: &str) -> Regex {
    Regex::new(p).unwrap_or_else(|e| panic!("bad pattern {p}: {e}"))
}

static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    rx(r#"(?iu)(^|[^\p{L}\p{N}])((?:[\p{L}\p{N}]{1,32}[_.-]){0,3}(?:password|passwd|pass|pwd|[sş][iİ]fre|parola|secret|token|api[ _-]?key)(?:s[iıİ]?|m)?(?:[_.-][\p{L}\p{N}]{1,32}){0,3}["'`]?[ \t]*[:=][ \t]*)(?:"((?:[^"\\\n]|\\[^\n]?)+)(?:"|(?=\n|$))|'((?:[^'\\\n]|\\[^\n]?)+)(?:'|(?=\n|$))|`((?:[^`\\\n]|\\[^\n]?)+)(?:`|(?=\n|$))|([^\s"'`]\S*))"#)
});

static KEYS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"-----BEGIN [A-Z ]{0,64}(?:PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----[\s\S]*?(?:-----END [A-Z ]{0,64}-----|$)",
        r"(\b[a-zA-Z][a-zA-Z0-9+.-]{0,30}://[^\s:/@?#]{1,256}:)([^\s@/?#]{1,4096})@",
        r"sk-ant-[A-Za-z0-9_-]{10,}",
        r"\bsk-[A-Za-z0-9_-]{20,}",
        r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}",
        r"\bgithub_pat_[A-Za-z0-9_]{20,}",
        r"\blin_(?:api|oauth)_[A-Za-z0-9]{20,}",
        r"\bxox[abprs]-[A-Za-z0-9-]{10,}",
        r"\bAKIA[0-9A-Z]{16}\b",
        r"(^|[^A-Za-z0-9_-])(eyJ[A-Za-z0-9_-]{8,512}\.[A-Za-z0-9_-]{8,8192}\.[A-Za-z0-9_-]{4,1024})",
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
    .map(rx)
    .into()
});

static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    rx(r"(\b[Bb][Ee][Aa][Rr][Ee][Rr][ \t]+)((?=[A-Za-z0-9._~+/=-]{20}|[A-Za-z]*(?:[0-9]|[._~+/=-][A-Za-z0-9._~+/=-])|[A-Za-z]*[a-z][A-Za-z]*[A-Z]|[A-Za-z]+[A-Z][A-Za-z]*[a-z])[A-Za-z0-9._~+/=-]{8,})")
});

type Found = Rc<Vec<(usize, usize)>>;
type Seen = RefCell<HashMap<(u64, usize), Found>>;

thread_local! {
    /// What was found in the texts seen last, by the text's hash (never the text): the screen asks several times a frame.
    static SEEN: (RandomState, Seen) = Default::default();
}

/// The secrets found in a text, as (start, end) in UTF-16 units.
pub fn secrets_in(text: &str) -> Found {
    if text.is_empty() {
        return Found::default();
    }
    SEEN.with(|(state, seen)| {
        let key = (state.hash_one(text), text.len());
        if let Some(f) = seen.borrow().get(&key) {
            return f.clone();
        }
        let f = Rc::new(look(text));
        let mut seen = seen.borrow_mut();
        if seen.len() >= 4096 {
            seen.clear();
        }
        seen.insert(key, f.clone());
        f
    })
}

fn look(text: &str) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, usize)> = Vec::new();
    // (The two patterns that look ahead are slow: only for a text that can have what they need.)
    if text.contains([':', '=']) {
        for c in NAMED.captures_iter(text).map_while(Result::ok) {
            let Some(v) = c.get(3).or_else(|| c.get(4)).or_else(|| c.get(5)).or_else(|| c.get(6)) else { continue };
            all.push((u16_of(text, v.start()), u16_of(text, v.end())));
        }
    }
    let bearer = text.as_bytes().windows(6).any(|w| w.eq_ignore_ascii_case(b"bearer"));
    for re in KEYS.iter().chain(bearer.then_some(&*BEARER)) {
        for c in re.captures_iter(text).map_while(Result::ok) {
            let Some(whole) = c.get(0) else { continue };
            let (start, end) = match c.get(2) {
                Some(v) => (v.start(), v.end()),
                None => (whole.start(), whole.end()),
            };
            all.push((u16_of(text, start), u16_of(text, end)));
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut out: Vec<(usize, usize)> = Vec::new();
    for x in all {
        if out.last().is_none_or(|l| x.0 >= l.1) {
            out.push(x);
        }
    }
    out
}

/// A text where it is only read (previews, titles): its secrets as dots of one length, not even the length shown.
pub fn veil(text: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for &(s, e) in secrets_in(text).iter() {
        out.push_str(crate::util::slice16(text, at, s));
        out.push_str("••••••••");
        at = e;
    }
    out.push_str(crate::util::slice16(text, at, len16(text)));
    out
}

pub type Runs = [(usize, usize)];

/// What a block shows as dots: the secrets found in its text, but not those shown by hand (`show`), and what was hidden by
/// hand (`hide`).
pub fn masks(text: &str, hide: &Runs, show: &Runs) -> Vec<Run> {
    let found = secrets_in(text);
    if hide.is_empty() && show.is_empty() {
        return found.iter().map(|&(s, e)| Run { s, e, man: false }).collect();
    }
    let n = len16(text);
    let mut f = vec![0u8; n]; // 1: found, 2: hidden by hand
    for &(s, e) in found.iter() {
        f[s.min(n)..e.min(n)].fill(1);
    }
    for &(a, z) in show {
        f[a.min(n)..z.min(n)].fill(0);
    }
    for &(a, z) in hide {
        f[a.min(n)..z.min(n)].fill(2);
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && f[j] == f[i] {
            j += 1;
        }
        if f[i] != 0 {
            out.push(Run { s: i, e: j, man: f[i] == 2 });
        }
        i = j;
    }
    out
}

/// A block's text where it is only read (a name, a card, the share sheet): its masked runs as one row of dots each, two side
/// by side as one.
pub fn veil_of(text: &str, hide: &Runs, show: &Runs) -> String {
    let mut out = String::new();
    let mut at = 0;
    for k in masks(text, hide, show) {
        out.push_str(crate::util::slice16(text, at, k.s));
        if !(k.s == at && at > 0) {
            out.push_str("••••••••");
        }
        at = k.e;
    }
    out.push_str(crate::util::slice16(text, at, len16(text)));
    out
}

/// The masked run the cursor at `at` is in (or at the edge of), else a run shown by hand there (`shown`), else none.
pub fn run_at(text: &str, hide: &Runs, show: &Runs, at: usize) -> Option<(usize, usize, bool)> {
    let m = masks(text, hide, show);
    if let Some(k) = m.iter().find(|x| at > x.s && at < x.e).or_else(|| m.iter().find(|x| at >= x.s && at <= x.e)) {
        return Some((k.s, k.e, false));
    }
    show.iter().find(|(s, e)| at >= *s && at <= *e).map(|(s, e)| (*s, *e, true))
}

/// Whether every letter of these spans (block text, from, to) is dots now.
pub fn all_masked(spans: &[(&str, &Runs, &Runs, usize, usize)]) -> bool {
    !spans.is_empty()
        && spans.iter().all(|(text, hide, show, a, z)| {
            let m = masks(text, hide, show);
            (*a..*z).all(|i| m.iter().any(|x| i >= x.s && i < x.e))
        })
}

/// A text with each masked letter a stand-in of the same length (newlines kept).
pub fn holes(text: &str, hide: &Runs, show: &Runs) -> String {
    let mut out = String::new();
    let mut at = 0;
    for k in masks(text, hide, show) {
        out.push_str(crate::util::slice16(text, at, k.s));
        for c in crate::util::slice16(text, k.s, k.e).chars() {
            if c == '\n' {
                out.push('\n');
            } else {
                for _ in 0..c.len_utf16() {
                    out.push(HOLE);
                }
            }
        }
        at = k.e;
    }
    out.push_str(crate::util::slice16(text, at, len16(text)));
    out
}

/// What an AI's note tools read: each row of stand-ins as one mask.
pub fn for_ai(holed: &str) -> String {
    let mut out = String::with_capacity(holed.len());
    let mut in_run = false;
    for c in holed.chars() {
        if c == HOLE {
            if !in_run {
                out.push_str(MASK);
            }
            in_run = true;
        } else {
            in_run = false;
            out.push(c);
        }
    }
    out
}

/// Whether an AI's edit of `old` in the note's Markdown (`md`; `holed` the same with stand-ins) touches a line that holds a
/// masked run: refused, as most found secrets hang on the words before them ("wifi pass: x").
pub fn edit_hits_mask(md: &str, holed: &str, old: &str) -> bool {
    let Some(at) = md.find(old) else { return false };
    let from = if at > 0 { md[..at].rfind('\n').map_or(0, |i| i + 1) } else { 0 };
    let nl = md[at + old.len()..].find('\n').map(|i| i + at + old.len());
    // `holed` has stand-ins of the same length in UTF-16 units, so the places are the same in UTF-16 but not in bytes.
    let (a, z) = (u16_of(md, from), nl.map_or(len16(md), |n| u16_of(md, n)));
    crate::util::slice16(holed, a, z).contains(HOLE)
}
