//! The secrets in a note's text, for the notes to show as dots until the cursor is in them (web/notes-secrets.js): the
//! value after a password-like name and ":" or "=" (English and Turkish), and keys in the well-known formats. Places are in
//! UTF-16 units (a document's unit), in order, none overlapping. A plain git hash (hex) is left alone.

use crate::util::{Walk, len16, u16_of};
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

/// JavaScript's `\b`: a border of ASCII word letters (the patterns write it `(?-u:\b)`; fancy_regex has no such form).
const WORD_EDGE: &str = r"(?:(?<=[A-Za-z0-9_])(?![A-Za-z0-9_])|(?<![A-Za-z0-9_])(?=[A-Za-z0-9_]))";

/// JavaScript's white space (`\s`): not the same set as Unicode's (it has U+FEFF, and not U+0085).
const JS_SPACE: &str = r"\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";

fn rx(p: &str) -> Regex {
    let p = p
        .replace(r"(?-u:\b)", WORD_EDGE)
        .replace(r"[\s\S]", "\u{1}")
        .replace(r"[^\s", &format!("[^{JS_SPACE}"))
        .replace(r"\S", &format!("[^{JS_SPACE}]"))
        .replace('\u{1}', r"[\s\S]");
    Regex::new(&p).unwrap_or_else(|e| panic!("bad pattern {p}: {e}"))
}

static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    rx(r#"(?iu)(^|[^\p{L}\p{N}])((?:[\p{L}\p{N}]{1,32}[_.-]){0,3}(?:password|passwd|pass|pwd|[sş][iİ]fre|parola|secret|token|api[ _-]?key)(?:s[iıİ]?|m)?(?:[_.-][\p{L}\p{N}]{1,32}){0,3}["'`]?[ \t]*[:=][ \t]*)(?:"((?:[^"\\\n]|\\[^\n]?)+)(?:"|(?=\n|$))|'((?:[^'\\\n]|\\[^\n]?)+)(?:'|(?=\n|$))|`((?:[^`\\\n]|\\[^\n]?)+)(?:`|(?=\n|$))|([^\s"'`]\S*))"#)
});

/// The names `NAMED` looks for, alone: found many times faster than by `NAMED` itself, which looks back at every letter.
static NAMES: LazyLock<Regex> = LazyLock::new(|| rx(r"(?iu)pass|pwd|[sş][iİ]fre|parola|secret|token|api[ _-]?key"));

/// Each with what every key of the kind has in it: a text without that isn't searched for it.
static KEYS: LazyLock<Vec<(&[&str], Regex)>> = LazyLock::new(|| {
    let all: [(&[&str], &str); 19] = [
        (&["-----BEGIN "], r"-----BEGIN [A-Z ]{0,64}(?:PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----[\s\S]*?(?:-----END [A-Z ]{0,64}-----|$)"),
        (&["://"], r"((?-u:\b)[a-zA-Z][a-zA-Z0-9+.-]{0,30}://[^\s:/@?#]{1,256}:)([^\s@/?#]{1,4096})@"),
        (&["sk-ant-"], r"sk-ant-[A-Za-z0-9_-]{10,}"),
        (&["sk-"], r"(?-u:\b)sk-[A-Za-z0-9_-]{20,}"),
        (&["ghp_", "gho_", "ghu_", "ghs_", "ghr_"], r"(?-u:\b)(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}"),
        (&["github_pat_"], r"(?-u:\b)github_pat_[A-Za-z0-9_]{20,}"),
        (&["lin_"], r"(?-u:\b)lin_(?:api|oauth)_[A-Za-z0-9]{20,}"),
        (&["xox"], r"(?-u:\b)xox[abprs]-[A-Za-z0-9-]{10,}"),
        (&["AKIA"], r"(?-u:\b)AKIA[0-9A-Z]{16}(?-u:\b)"),
        (&["eyJ"], r"(^|[^A-Za-z0-9_-])(eyJ[A-Za-z0-9_-]{8,512}\.[A-Za-z0-9_-]{8,8192}\.[A-Za-z0-9_-]{4,1024})"),
        (&["k_live_", "k_test_"], r"(?-u:\b)(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{16,}"),
        (&["whsec_"], r"(?-u:\b)whsec_[A-Za-z0-9]{16,}"),
        (&["rpa_"], r"(?-u:\b)rpa_[A-Za-z0-9]{16,}"),
        (&["AIza"], r"(?-u:\b)AIza[0-9A-Za-z_-]{30,}"),
        (&["GOCSPX-"], r"(?-u:\b)GOCSPX-[A-Za-z0-9_-]{16,}"),
        (&["npm_", "pypi_"], r"(?-u:\b)(?:npm|pypi)_[A-Za-z0-9]{30,}"),
        (&["glpat-"], r"(?-u:\b)glpat-[A-Za-z0-9_-]{16,}"),
        (&["vercel_"], r"(?-u:\b)vercel_[A-Za-z0-9_]{20,}"),
        (&["sbp_"], r"(?-u:\b)sbp_[a-f0-9]{30,}"),
    ];
    all.map(|(has, p)| (has, rx(p))).into()
});

static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    rx(r"((?-u:\b)[Bb][Ee][Aa][Rr][Ee][Rr][ \t]+)((?=[A-Za-z0-9._~+/=-]{20}|[A-Za-z]*(?:[0-9]|[._~+/=-][A-Za-z0-9._~+/=-])|[A-Za-z]*[a-z][A-Za-z]*[A-Z]|[A-Za-z]+[A-Z][A-Za-z]*[a-z])[A-Za-z0-9._~+/=-]{8,})")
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
    // (The patterns are slow, some milliseconds each for a long text: only for a text that can have what they need.)
    let mut walk = Walk::new(text);
    if text.contains([':', '=']) && NAMES.is_match(text).unwrap_or(true) {
        for c in NAMED.captures_iter(text).map_while(Result::ok) {
            let Some(v) = c.get(3).or_else(|| c.get(4)).or_else(|| c.get(5)).or_else(|| c.get(6)) else { continue };
            all.push((walk.u16_of(v.start()), walk.u16_of(v.end())));
        }
    }
    let bearer = text.as_bytes().windows(6).any(|w| w.eq_ignore_ascii_case(b"bearer"));
    for re in KEYS.iter().filter(|(has, _)| has.iter().any(|h| text.contains(h))).map(|(_, re)| re).chain(bearer.then_some(&*BEARER)) {
        for c in re.captures_iter(text).map_while(Result::ok) {
            let Some(whole) = c.get(0) else { continue };
            let (start, end) = match c.get(2) {
                Some(v) => (v.start(), v.end()),
                None => (whole.start(), whole.end()),
            };
            all.push((walk.u16_of(start), walk.u16_of(end)));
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
    let mut walk = Walk::new(text);
    for &(s, e) in secrets_in(text).iter() {
        out.push_str(walk.upto(s));
        out.push_str("••••••••");
        walk.upto(e);
    }
    out.push_str(walk.upto(usize::MAX));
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
    let mut walk = Walk::new(text);
    for k in masks(text, hide, show) {
        out.push_str(walk.upto(k.s));
        if !(k.s == at && at > 0) {
            out.push_str("••••••••");
        }
        at = k.e;
        walk.upto(at);
    }
    out.push_str(walk.upto(usize::MAX));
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

/// A text with each masked letter a stand-in of the same length (newlines kept). A run that ends inside a pair of UTF-16 units
/// takes the whole letter: nothing of a secret is left for an AI.
pub fn holes(text: &str, hide: &Runs, show: &Runs) -> String {
    let m = masks(text, hide, show);
    let mut out = String::with_capacity(text.len());
    let mut n = 0;
    let mut next = 0;
    for c in text.chars() {
        let l = c.len_utf16();
        while m.get(next).is_some_and(|k| k.e <= n) {
            next += 1;
        }
        if c != '\n' && m.get(next).is_some_and(|k| n + l > k.s) {
            out.extend(std::iter::repeat_n(HOLE, l));
        } else {
            out.push(c);
        }
        n += l;
    }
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
