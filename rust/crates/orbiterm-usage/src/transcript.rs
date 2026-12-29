//! Reading the AIs' transcripts cheaply: whole lines through one buffer kept from file to file, only the lines that hold
//! what is looked for, and of a Claude reply only the few fields that count it (its text and its images are skipped over,
//! never copied or decoded).

use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::borrow::Cow;
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use crate::prices::Spent;

/// A line this long without its end is given up on (no record comes near it): the reader goes on after it rather than
/// hold more and more of it.
const LINE_MAX: usize = 64 << 20;
const CHUNK: usize = 1 << 20;
/// From this size on a file's bytes are read past the system's file cache: gigabytes of old transcripts, read once, would
/// push out of it what the programs in use need.
const UNCACHED: u64 = 8 << 20;

/// The buffer the lines are read through, one for a whole pass: it grows for a long line (a screenshot's is some megabytes)
/// and goes at the pass's end.
#[derive(Default)]
pub struct Lines {
    buf: Vec<u8>,
    /// Whether the last file could be read to its end.
    pub whole: bool,
}

impl Lines {
    /// Hands the whole lines in [from, size) to `body`, in blocks that each end with a line break (`skip`: from after the
    /// first line break, `from` being anywhere in a line). Returns where the next read goes on: a line still being written
    /// is left for it.
    pub fn read(&mut self, file: &File, from: u64, size: u64, skip: bool, mut body: impl FnMut(&[u8])) -> u64 {
        let mut file = file;
        self.whole = false;
        if file.seek(SeekFrom::Start(from)).is_err() {
            return from;
        }
        #[cfg(target_os = "macos")]
        if size.saturating_sub(from) >= UNCACHED {
            use std::os::fd::AsRawFd;
            // SAFETY: a flag on an open file of ours; when it is refused the file is read as usual.
            unsafe { libc::fcntl(file.as_raw_fd(), libc::F_NOCACHE, 1) };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = UNCACHED;
        let (mut pos, mut held, mut done, mut skip) = (from, 0usize, from, skip);
        while pos < size {
            if held == self.buf.len() {
                if held >= LINE_MAX {
                    (held, done, skip) = (0, pos, true);
                } else {
                    self.buf.resize((held * 2).max(CHUNK), 0);
                }
            }
            let want = (self.buf.len() - held).min(usize::try_from(size - pos).unwrap_or(usize::MAX));
            let n = match file.read(&mut self.buf[held..held + want]) {
                Ok(0) => return done,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    tracing::debug!("a transcript could not be read to its end: {e}");
                    return done;
                }
            };
            pos += n as u64;
            let filled = held + n;
            let Some(last) = memchr::memrchr(b'\n', &self.buf[held..filled]).map(|p| held + p) else {
                held = filled;
                continue;
            };
            let mut start = 0;
            if skip {
                start = memchr::memchr(b'\n', &self.buf[..=last]).map_or(last, |p| p) + 1;
                skip = false;
            }
            if start <= last {
                body(&self.buf[start..=last]);
            }
            self.buf.copy_within(last + 1..filled, 0);
            held = filled - last - 1;
            done = pos - held as u64;
        }
        self.whole = true;
        done
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        self.buf = Vec::new();
        // The Mac's allocator keeps what a pass freed for itself, counted as the app's memory.
        #[cfg(target_os = "macos")]
        // SAFETY: it only gives back pages nothing uses.
        unsafe {
            unsafe extern "C" {
                fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
            }
            malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
        }
    }
}

/// The lines of a block in which `find` finds something.
pub fn lines_with<'a>(block: &'a [u8], find: impl Fn(&[u8]) -> Option<usize>, mut body: impl FnMut(&'a [u8])) {
    let mut at = 0;
    while let Some(hit) = block.get(at..).and_then(&find).map(|h| at + h) {
        let start = memchr::memrchr(b'\n', &block[at..hit]).map_or(at, |p| at + p + 1);
        let end = memchr::memchr(b'\n', &block[hit..]).map_or(block.len(), |p| hit + p);
        body(&block[start..end]);
        at = end + 1;
    }
}

// MARK: a Claude reply

/// A string as it lies in the line, None for anything else.
#[derive(Default)]
pub struct Text<'a>(pub Option<Cow<'a, str>>);

impl Text<'_> {
    pub fn get(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

/// A JSON number as an integer, 0 for anything else (`support::int`).
#[derive(Clone, Copy, Default)]
pub struct Int(pub i64);

fn drain_map<'de, A: MapAccess<'de>>(mut m: A) -> Result<(), A::Error> {
    while m.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
    Ok(())
}

fn drain_seq<'de, A: SeqAccess<'de>>(mut s: A) -> Result<(), A::Error> {
    while s.next_element::<IgnoredAny>()?.is_some() {}
    Ok(())
}

impl<'de: 'a, 'a> Deserialize<'de> for Text<'a> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<'a>(std::marker::PhantomData<&'a ()>);
        impl<'de: 'a, 'a> Visitor<'de> for V<'a> {
            type Value = Text<'a>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a value")
            }
            fn visit_borrowed_str<E>(self, s: &'de str) -> Result<Text<'a>, E> {
                Ok(Text(Some(Cow::Borrowed(s))))
            }
            fn visit_str<E>(self, s: &str) -> Result<Text<'a>, E> {
                Ok(Text(Some(Cow::Owned(s.to_owned()))))
            }
            fn visit_unit<E>(self) -> Result<Text<'a>, E> {
                Ok(Text(None))
            }
            fn visit_bool<E>(self, _: bool) -> Result<Text<'a>, E> {
                Ok(Text(None))
            }
            fn visit_i64<E>(self, _: i64) -> Result<Text<'a>, E> {
                Ok(Text(None))
            }
            fn visit_u64<E>(self, _: u64) -> Result<Text<'a>, E> {
                Ok(Text(None))
            }
            fn visit_f64<E>(self, _: f64) -> Result<Text<'a>, E> {
                Ok(Text(None))
            }
            fn visit_map<A: MapAccess<'de>>(self, m: A) -> Result<Text<'a>, A::Error> {
                drain_map(m).map(|()| Text(None))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, s: A) -> Result<Text<'a>, A::Error> {
                drain_seq(s).map(|()| Text(None))
            }
        }
        d.deserialize_any(V(std::marker::PhantomData))
    }
}

impl<'de> Deserialize<'de> for Int {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Int;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a value")
            }
            fn visit_i64<E>(self, n: i64) -> Result<Int, E> {
                Ok(Int(n))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Int, E> {
                Ok(Int(i64::try_from(n).unwrap_or(i64::MAX)))
            }
            fn visit_f64<E>(self, n: f64) -> Result<Int, E> {
                Ok(Int(n as i64))
            }
            fn visit_bool<E>(self, b: bool) -> Result<Int, E> {
                Ok(Int(i64::from(b)))
            }
            fn visit_str<E>(self, _: &str) -> Result<Int, E> {
                Ok(Int(0))
            }
            fn visit_unit<E>(self) -> Result<Int, E> {
                Ok(Int(0))
            }
            fn visit_map<A: MapAccess<'de>>(self, m: A) -> Result<Int, A::Error> {
                drain_map(m).map(|()| Int(0))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, s: A) -> Result<Int, A::Error> {
                drain_seq(s).map(|()| Int(0))
            }
        }
        d.deserialize_any(V)
    }
}

/// What a reply used, from its `usage` object.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Usage<'a> {
    pub input_tokens: Int,
    pub output_tokens: Int,
    pub cache_read_input_tokens: Int,
    pub cache_creation_input_tokens: Int,
    pub cache_creation: Option<CacheCreation>,
    pub output_tokens_details: Option<OutputDetails>,
    #[serde(borrow)]
    pub speed: Text<'a>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct CacheCreation {
    pub ephemeral_1h_input_tokens: Int,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct OutputDetails {
    pub thinking_tokens: Int,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Message<'a> {
    #[serde(borrow)]
    pub id: Text<'a>,
    #[serde(borrow)]
    pub model: Text<'a>,
    #[serde(borrow)]
    pub usage: Option<Usage<'a>>,
}

/// One line of Claude Code's transcript, the fields that count a reply.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Reply<'a> {
    #[serde(rename = "type", borrow)]
    pub kind: Text<'a>,
    #[serde(borrow)]
    pub cwd: Text<'a>,
    #[serde(borrow)]
    pub timestamp: Text<'a>,
    #[serde(rename = "isApiErrorMessage")]
    pub api_error: Option<bool>,
    #[serde(rename = "perTurnEffort", borrow)]
    pub turn_effort: Text<'a>,
    #[serde(borrow)]
    pub effort: Text<'a>,
    #[serde(borrow)]
    pub message: Option<Message<'a>>,
}

impl Usage<'_> {
    pub fn spent(&self) -> Spent {
        Spent {
            input: self.input_tokens.0,
            output: self.output_tokens.0,
            read: self.cache_read_input_tokens.0,
            written: self.cache_creation_input_tokens.0,
            written_1h: self.cache_creation.as_ref().map_or(0, |c| c.ephemeral_1h_input_tokens.0),
            fast: self.speed.get() == Some("fast"),
        }
    }

    pub fn from_value(u: &Value) -> Usage<'static> {
        let int = |v: Option<&Value>| Int(crate::support::int(v));
        Usage {
            input_tokens: int(u.get("input_tokens")),
            output_tokens: int(u.get("output_tokens")),
            cache_read_input_tokens: int(u.get("cache_read_input_tokens")),
            cache_creation_input_tokens: int(u.get("cache_creation_input_tokens")),
            cache_creation: u.get("cache_creation").map(|c| CacheCreation { ephemeral_1h_input_tokens: int(c.get("ephemeral_1h_input_tokens")) }),
            output_tokens_details: u.get("output_tokens_details").map(|d| OutputDetails { thinking_tokens: int(d.get("thinking_tokens")) }),
            speed: owned(u.get("speed")),
        }
    }
}

fn owned(v: Option<&Value>) -> Text<'static> {
    Text(v.and_then(Value::as_str).map(|s| Cow::Owned(s.to_owned())))
}

/// A line as a reply (any record reads as one: its `kind` says what it is), None when it isn't JSON.
pub fn reply(line: &[u8]) -> Option<Reply<'_>> {
    if let Ok(r) = serde_json::from_slice::<Reply>(line) {
        return Some(r);
    }
    // A field written twice or as something else than expected: read whole, as the Swift app reads every line.
    let rec: Value = serde_json::from_slice(line).ok().filter(Value::is_object)?;
    Some(Reply {
        kind: owned(rec.get("type")),
        cwd: owned(rec.get("cwd")),
        timestamp: owned(rec.get("timestamp")),
        api_error: rec.get("isApiErrorMessage").and_then(Value::as_bool),
        turn_effort: owned(rec.get("perTurnEffort")),
        effort: owned(rec.get("effort")),
        message: rec.get("message").filter(|m| m.is_object()).map(|m| Message {
            id: owned(m.get("id")),
            model: owned(m.get("model")),
            usage: m.get("usage").filter(|u| u.is_object()).map(Usage::from_value),
        }),
    })
}
