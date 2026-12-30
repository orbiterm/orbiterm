//! What an MP4 or MOV says of itself: its length and the size it plays at. A WebM says neither here.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The largest movie box that is read (it holds the facts, a few KB; the pictures are in another).
const MOST: u64 = 32 << 20;

/// Seconds, and width and height in pixels, each if the file has it.
pub fn facts(path: &Path) -> (Option<f64>, Option<(u32, u32)>) {
    let moov = movie(path).unwrap_or_default();
    let mut out = (None, None);
    boxes(&moov, |kind, body| match kind {
        b"mvhd" => out.0 = seconds(body),
        b"trak" => boxes(body, |kind, head| {
            if kind == b"tkhd" && out.1.is_none() {
                out.1 = shown(head);
            }
        }),
        _ => {}
    });
    out
}

/// The content of the movie box: the file's outer boxes are passed by their heads until it comes.
fn movie(path: &Path) -> Option<Vec<u8>> {
    let mut f = File::open(path).ok()?;
    let mut at = 0u64;
    loop {
        let mut head = [0u8; 16];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut head).ok()?;
        let (size, from) = size_of(&head)?;
        if &head[4..8] == b"moov" {
            let mut body = Vec::new();
            f.seek(SeekFrom::Start(at + from)).ok()?;
            f.take((size - from).min(MOST)).read_to_end(&mut body).ok()?;
            return Some(body);
        }
        at = at.checked_add(size)?;
    }
}

/// A box's size with its head, and how long the head is.
fn size_of(head: &[u8]) -> Option<(u64, u64)> {
    let (size, from) = match int(head, 0)? {
        1 => (u64::from(int(head, 8)?) << 32 | u64::from(int(head, 12)?), 16),
        small => (u64::from(small), 8),
    };
    (size >= from).then_some((size, from))
}

/// Every box in `all`: its kind and its content.
fn boxes<'a>(mut all: &'a [u8], mut each: impl FnMut(&[u8], &'a [u8])) {
    while let Some((size, from)) = size_of(all)
        && let Some(whole) = usize::try_from(size).ok().and_then(|n| all.get(..n))
    {
        each(&whole[4..8], &whole[from as usize..]);
        all = &all[whole.len()..];
    }
}

fn int(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn seconds(mvhd: &[u8]) -> Option<f64> {
    let (scale, long) = match mvhd.first()? {
        1 => (int(mvhd, 20)?, u64::from(int(mvhd, 24)?) << 32 | u64::from(int(mvhd, 28)?)),
        _ => (int(mvhd, 12)?, u64::from(int(mvhd, 16)?)),
    };
    (scale > 0 && long > 0).then(|| long as f64 / f64::from(scale))
}

/// A picture track's size, turned as it plays (the head's matrix); a sound track has none.
fn shown(tkhd: &[u8]) -> Option<(u32, u32)> {
    let matrix = if *tkhd.first()? == 1 { 52 } else { 40 };
    let side = |at: usize| int(tkhd, matrix + at).map(|n| (f64::from(n) / 65536.0).round() as u32);
    let (w, h) = (side(36)?, side(40)?);
    let turned = int(tkhd, matrix)? == 0 && int(tkhd, matrix + 16)? == 0;
    (w > 0 && h > 0).then_some(if turned { (h, w) } else { (w, h) })
}
