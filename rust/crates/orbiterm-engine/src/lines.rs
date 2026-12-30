//! Reading the files the AIs write a JSON line at a time: one buffer, used again for every file, that hands out whole
//! lines as slices. A transcript is never held whole.

use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::sync::LazyLock;

use memchr::memmem::Finder;

/// What the buffer starts with, and shrinks back to after a longer line.
const USUAL: usize = 256 << 10;
/// How much of a line tells its type.
const HEAD: usize = 600;

/// The first `n` bytes of a line.
pub fn head(line: &[u8], n: usize) -> &[u8] {
    &line[..line.len().min(n)]
}

pub fn has(hay: &[u8], needle: &[u8]) -> bool {
    memchr::memmem::find(hay, needle).is_some()
}

#[derive(Default)]
pub struct LineReader {
    buf: Vec<u8>,
}

impl LineReader {
    /// Reads `file` from `from` up to `to` and gives `each` every whole line but the empty ones and those `skip` (asked
    /// with the line's head) turns down; a skipped line longer than the buffer isn't kept either. `cut`: `from` is in the
    /// middle of a line, whose rest is passed over. Returns where the unfinished line at the end begins, to go on from.
    pub fn read(&mut self, file: &mut File, from: u64, to: u64, cut: bool, skip: impl Fn(&[u8]) -> bool, mut each: impl FnMut(&[u8])) -> u64 {
        if to <= from || file.seek(SeekFrom::Start(from)).is_err() {
            return from;
        }
        let first = usize::try_from(to - from).unwrap_or(USUAL).clamp(4 << 10, USUAL);
        if self.buf.len() < first {
            self.buf.resize(first, 0);
        }
        // `have`: what the buffer holds of an unfinished line; `at`: where the file is read next; `done`: the end of the
        // last whole line.
        let (mut have, mut at, mut done, mut dropping) = (0usize, from, from, cut);
        while at < to {
            if have == self.buf.len() {
                if skip(head(&self.buf, HEAD)) {
                    dropping = true;
                    have = 0;
                } else {
                    let more = self.buf.len() * 2;
                    self.buf.resize(more, 0);
                }
            }
            let want = (self.buf.len() - have).min(usize::try_from(to - at).unwrap_or(usize::MAX));
            let n = match file.read(&mut self.buf[have..have + want]) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => {
                    tracing::debug!("reading on stopped: {e}");
                    break;
                }
            };
            at += n as u64;
            let end = have + n;
            let (mut start, mut look) = (0usize, have);
            if dropping {
                let Some(nl) = memchr::memchr(b'\n', &self.buf[..end]) else {
                    have = 0;
                    continue;
                };
                dropping = false;
                (start, look) = (nl + 1, nl + 1);
                done = at - (end - start) as u64;
            }
            while let Some(nl) = memchr::memchr(b'\n', &self.buf[look..end]) {
                let line = &self.buf[start..look + nl];
                if !line.is_empty() && !skip(head(line, HEAD)) {
                    each(line);
                }
                start = look + nl + 1;
                look = start;
                done = at - (end - start) as u64;
            }
            self.buf.copy_within(start..end, 0);
            have = end - start;
        }
        if self.buf.len() > USUAL {
            self.buf.truncate(USUAL);
            self.buf.shrink_to(USUAL);
        }
        done
    }

    /// Gives the buffer's memory back (after the first index).
    pub fn release(&mut self) {
        self.buf = Vec::new();
    }
}

/// The records of a Claude transcript nothing here reads: attachments, file snapshots, progress (most of a busy day's
/// bytes along with the screenshots). Told from the head alone, before any parsing.
pub fn unread_record(head: &[u8]) -> bool {
    static TYPE: LazyLock<Finder> = LazyLock::new(|| Finder::new(b"\"type\":\""));
    const SKIP: [&[u8]; 6] = [b"attachment\"", b"file-history-snapshot\"", b"progress\"", b"queue-operation\"", b"permission-mode\"", b"atis-latch\""];
    TYPE.find_iter(head).any(|at| {
        let kind = &head[at + 8..];
        SKIP.iter().any(|s| kind.starts_with(s))
    })
}
