//! The rules the shared env merges by (mac `EnvSync.swift`, "names"): which line stands for a name, what may be sent, which names
//! are dangerous, and the salted hash that tells "changed since the last sync" without keeping a value.

use crate::files::{self, Line, LineKind};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

const DANGEROUS: [&str; 33] = [
    "PATH", "NODE_OPTIONS", "NODE_PATH", "LD_PRELOAD", "LD_LIBRARY_PATH", "DYLD_INSERT_LIBRARIES", "DYLD_LIBRARY_PATH", "PYTHONPATH",
    "PYTHONSTARTUP", "RUBYOPT", "PERL5OPT", "BASH_ENV", "ENV", "PROMPT_COMMAND", "SHELL", "GIT_SSH", "GIT_SSH_COMMAND", "GIT_ASKPASS",
    "SSH_ASKPASS", "JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "BROWSER", "EDITOR", "VISUAL", "PAGER", "GIT_PAGER", "GIT_EXTERNAL_DIFF",
    "ELECTRON_RUN_AS_NODE", "NODE_EXTRA_CA_CERTS", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY",
];
const DANGEROUS_MORE: [&str; 3] = ["SSL_CERT_FILE", "CURL_CA_BUNDLE", "REQUESTS_CA_BUNDLE"];
/// Windows' own (the Mac's SHELL and PATH here): the shell most tools start, what counts as a program, PowerShell's modules.
/// Only on Windows, as in the Electron app.
#[cfg(windows)]
const DANGEROUS_WINDOWS: [&str; 3] = ["COMSPEC", "PATHEXT", "PSMODULEPATH"];
const DANGEROUS_PREFIXES: [&str; 8] = ["NPM_CONFIG_", "DYLD_", "LD_", "GIT_", "PYTHON", "PERL", "RUBY", "NODE_"];

/// Names that can make a program run code or send traffic elsewhere: trimmed, an `export ` in front dropped, compared in upper case.
pub fn is_dangerous(name: &str) -> bool {
    let blank = |c: char| matches!(c, ' ' | '\t' | '\u{a0}');
    let mut u = name.trim_matches(blank);
    if let Some(rest) = u.strip_prefix("export ") {
        u = rest.trim_matches(blank);
    }
    let u = u.to_uppercase();
    #[cfg(windows)]
    if DANGEROUS_WINDOWS.contains(&u.as_str()) {
        return true;
    }
    DANGEROUS.contains(&u.as_str()) || DANGEROUS_MORE.contains(&u.as_str()) || DANGEROUS_PREFIXES.iter().any(|p| u.starts_with(p))
}

/// Values compared as bytes, the way the hash and the API compare them.
pub fn same(a: Option<&str>, b: Option<&str>) -> bool {
    a.map(str::as_bytes) == b.map(str::as_bytes)
}

/// Whether a value may go to the API (65 536 bytes, no NUL) and the name is a variable's name.
pub fn sendable(name: &str, value: &str) -> bool {
    files::valid_key(name) && name.chars().count() <= 128 && value.len() <= 65_536 && !value.contains('\0')
}

#[derive(Clone)]
pub struct EffItem {
    pub value: String,
    pub enabled: bool,
    pub index: usize,
    pub ambiguous: bool,
}

/// The value is a secret: Debug never shows it.
impl std::fmt::Debug for EffItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EffItem").field("enabled", &self.enabled).field("index", &self.index).field("ambiguous", &self.ambiguous).finish_non_exhaustive()
    }
}

pub type Eff = BTreeMap<String, EffItem>;

/// The salted hash of a value (HMAC-SHA256 with this computer's salt, hex): what is kept of a synced value.
pub struct Hasher {
    key: [u8; 32],
}

impl Hasher {
    pub fn new(key: [u8; 32]) -> Self {
        Hasher { key }
    }

    pub fn hash(&self, value: &str) -> String {
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&self.key).expect("any key length");
        mac.update(value.as_bytes());
        mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// One hash per value in a pass (a value is hashed the first time it is asked about).
pub struct Memo<'a> {
    hasher: &'a Hasher,
    map: RefCell<HashMap<String, String>>,
}

impl<'a> Memo<'a> {
    pub fn new(hasher: &'a Hasher) -> Self {
        Memo { hasher, map: RefCell::new(HashMap::new()) }
    }

    pub fn h(&self, v: &str) -> String {
        if let Some(h) = self.map.borrow().get(v) {
            return h.clone();
        }
        let h = self.hasher.hash(v);
        self.map.borrow_mut().insert(v.to_owned(), h.clone());
        h
    }
}

/// A name's state in a file: its last enabled line, else a disabled one. With `synced` (name to the hash of the value last
/// synced) and a hasher, the disabled line is the one whose value is the synced one; when none is, the name is `ambiguous`
/// (switched off, with its synced value unknown here) and no other commented line's value is ever taken for it.
pub fn effective(lines: &[Line], synced: Option<&HashMap<String, String>>, memo: Option<&Memo>) -> Eff {
    let mut on: HashMap<&str, usize> = HashMap::new();
    let mut off: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        if l.kind == LineKind::Pair && files::valid_key(&l.key) {
            if l.enabled {
                on.insert(&l.key, i);
            } else {
                off.entry(&l.key).or_default().push(i);
            }
        }
    }
    let mut out = Eff::new();
    // The canonical value (what a program reads), not the raw text between the quotes.
    for (k, idxs) in &off {
        let mut pick = idxs[idxs.len() - 1];
        let mut ambiguous = false;
        if !on.contains_key(k)
            && let (Some(synced), Some(memo)) = (synced, memo)
                && let Some(h) = synced.get(*k).filter(|h| !h.is_empty()) {
                    match idxs.iter().rev().find(|&&i| memo.h(&files::canonical(&lines[i])) == *h) {
                        Some(&m) => pick = m,
                        None => ambiguous = true,
                    }
                }
        out.insert((*k).to_owned(), EffItem { value: files::canonical(&lines[pick]), enabled: false, index: pick, ambiguous });
    }
    for (k, &i) in &on {
        out.insert((*k).to_owned(), EffItem { value: files::canonical(&lines[i]), enabled: true, index: i, ambiguous: false });
    }
    out
}

/// `effective` for one name only (what a change to that name needs, without hashing every other commented line again).
pub fn effective_one(lines: &[Line], name: &str, synced: Option<&str>, memo: &Memo) -> Option<EffItem> {
    let mut on = None;
    let mut off = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if l.kind == LineKind::Pair && l.key == name {
            if l.enabled { on = Some(i) } else { off.push(i) }
        }
    }
    if let Some(i) = on {
        return Some(EffItem { value: files::canonical(&lines[i]), enabled: true, index: i, ambiguous: false });
    }
    let mut pick = *off.last()?;
    let mut ambiguous = false;
    if let Some(h) = synced.filter(|h| !h.is_empty()) {
        match off.iter().rev().find(|&&i| memo.h(&files::canonical(&lines[i])) == h) {
            Some(&m) => pick = m,
            None => ambiguous = true,
        }
    }
    Some(EffItem { value: files::canonical(&lines[pick]), enabled: false, index: pick, ambiguous })
}

/// A share id as the API writes it: nothing else may go into a path.
pub fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 36
        && b.iter().enumerate().all(|(i, &c)| if [8, 13, 18, 23].contains(&i) { c == b'-' } else { c.is_ascii_digit() || (b'a'..=b'f').contains(&c) })
}

/// Seconds since 1970 of an API time (ISO 8601, with or without fractions of a second).
pub fn iso_secs(s: &str) -> Option<f64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis() as f64 / 1000.0)
}
