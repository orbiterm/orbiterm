//! Small helpers the notes share: texts counted in UTF-16 units (the unit the notes' documents and their marks use, as
//! JavaScript's strings do), ids, hashes and the JSON the notes' files are written in.

use serde_json::Value;
use std::path::Path;

/// Length of a text in UTF-16 units.
pub fn len16(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// The byte offset of UTF-16 offset `at` (rounded down to a character).
pub fn byte_of(s: &str, at: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= at {
            return i;
        }
        n += c.len_utf16();
        if n > at {
            return i;
        }
    }
    s.len()
}

/// The UTF-16 offset of byte offset `b`.
pub fn u16_of(s: &str, b: usize) -> usize {
    s[..b.min(s.len())].chars().map(char::len_utf16).sum()
}

/// `s` from UTF-16 offset `a` to `z`.
pub fn slice16(s: &str, a: usize, z: usize) -> &str {
    let (a, z) = (byte_of(s, a), byte_of(s, z));
    &s[a.min(z)..z]
}

/// `u16_of` and `slice16` for many places of one text that come in order: each is counted from the one before, where those two
/// count from the start every time.
pub struct Walk<'a> {
    s: &'a str,
    /// Where it is: bytes, and UTF-16 units.
    b: usize,
    n: usize,
}

impl<'a> Walk<'a> {
    pub fn new(s: &'a str) -> Self {
        Self { s, b: 0, n: 0 }
    }

    /// The UTF-16 offset of byte offset `b`.
    pub fn u16_of(&mut self, b: usize) -> usize {
        let b = b.min(self.s.len());
        if b < self.b {
            self.n -= len16(&self.s[b..self.b]);
        } else {
            self.n += len16(&self.s[self.b..b]);
        }
        self.b = b;
        self.n
    }

    /// The text from here to UTF-16 offset `at` (rounded down to a character), which is then "here".
    pub fn upto(&mut self, at: usize) -> &'a str {
        let from = self.b;
        for c in self.s[from..].chars() {
            if self.n + c.len_utf16() > at {
                break;
            }
            self.n += c.len_utf16();
            self.b += c.len_utf8();
        }
        &self.s[from..self.b]
    }
}

/// A cheap hash of a text as JavaScript's notes.js made it (FNV-1a over UTF-16 units, base 36): a note's `version`.
pub fn hash_of(s: &str) -> String {
    let mut h: u32 = 2_166_136_261;
    for u in s.encode_utf16() {
        h = (h ^ u as u32).wrapping_mul(16_777_619);
    }
    to_base36(h as u64)
}

pub fn to_base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A new block id: a UUID.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// An id a block may have: it goes into file names, so letters, digits, dashes and underscores only.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The name a note's file may have: ASCII letters, digits and dashes.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 100 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn valid_sha(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A JSON number as JavaScript reads it: a whole number stays whole.
pub fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// The JSON a note's file holds, written as the Swift app wrote it (keys sorted, `/` escaped, what isn't ASCII as it is).
pub fn swift_json(v: &Value) -> Vec<u8> {
    let mut out = String::new();
    write_json(v, &mut out);
    out.into_bytes()
}

fn write_json(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => write_str(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(x, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            // Foundation sorts keys by their characters' code, which for UTF-16 text is what this does for the BMP.
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_str(k, out);
                out.push(':');
                write_json(&m[*k], out);
            }
            out.push('}');
        }
    }
}

fn write_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Reads a file, nothing if it isn't there.
pub fn read_opt(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// JSON the way Foundation's `JSONSerialization` prints it with `.prettyPrinted, .sortedKeys, .withoutEscapingSlashes`: two
/// spaces, `"key" : value`, keys sorted. (An empty list or object is an empty line between the brackets.)
pub fn pretty(v: &Value) -> String {
    fn go(v: &Value, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth + 1);
        let end = "  ".repeat(depth);
        match v {
            Value::Array(l) => {
                if l.is_empty() {
                    out.push_str("[\n\n");
                    out.push_str(&end);
                    out.push(']');
                    return;
                }
                out.push_str("[\n");
                for (i, x) in l.iter().enumerate() {
                    out.push_str(&pad);
                    go(x, depth + 1, out);
                    out.push_str(if i + 1 < l.len() { ",\n" } else { "\n" });
                }
                out.push_str(&end);
                out.push(']');
            }
            Value::Object(o) => {
                if o.is_empty() {
                    out.push_str("{\n\n");
                    out.push_str(&end);
                    out.push('}');
                    return;
                }
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort();
                out.push_str("{\n");
                for (i, k) in keys.iter().enumerate() {
                    out.push_str(&pad);
                    out.push_str(&Value::String((*k).clone()).to_string());
                    out.push_str(" : ");
                    go(&o[*k], depth + 1, out);
                    out.push_str(if i + 1 < keys.len() { ",\n" } else { "\n" });
                }
                out.push_str(&end);
                out.push('}');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut s = String::new();
    go(v, 0, &mut s);
    s
}

/// A compact JSON with keys sorted and no escaped slashes (a note's metadata line).
pub fn sorted_compact(v: &Value) -> String {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys.iter().map(|k| format!("{}:{}", Value::String((*k).clone()), sorted_compact(&o[*k]))).collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(l) => format!("[{}]", l.iter().map(sorted_compact).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

/// The first `n` UTF-16 units of a text, as JavaScript's `slice(0, n)` gives them (no ellipsis, nothing folded).
pub fn cut16(s: &str, n: usize) -> String {
    slice16(s, 0, n).to_owned()
}

/// The name a file's bytes go by.
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    orbiterm_base::text::hex(Sha256::digest(data))
}
