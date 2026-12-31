//! A small, read-only reader for a LevelDB folder: what Electron keeps a page's local storage in. Only what is needed: the tables
//! (with Snappy blocks), the write-ahead logs and the manifest that says which of them are alive. It reads a folder that is a COPY
//! (the owner may still be running); nothing is written, and a file that doesn't parse is skipped, never trusted.

use anyhow::{Result, bail};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What the reader will take of one file or one block: a local storage is small, a bigger file is not one.
const MAX_FILE: u64 = 256 << 20;
const MAX_BLOCK: usize = 64 << 20;
const MAGIC: u64 = 0xdb47_7524_8b80_fb57;

/// The newest value of every key that is alive in the folder.
pub fn read_all(dir: &Path) -> Result<BTreeMap<Vec<u8>, Vec<u8>>> {
    let mut tables: Vec<(u64, std::path::PathBuf)> = Vec::new();
    let mut logs: Vec<(u64, std::path::PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        let number = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u64>().ok());
        match (number, path.extension().and_then(|e| e.to_str())) {
            (Some(n), Some("ldb" | "sst")) => tables.push((n, path)),
            (Some(n), Some("log")) => logs.push((n, path)),
            _ => {}
        }
    }
    // The manifest names the tables alive and the first log that counts; without it (or when the owner merged tables while they were
    // copied, and one of its is not here) every file is read, the newest write wins.
    if let Some((live, first_log)) = manifest(dir).filter(|(live, _)| live.iter().all(|n| tables.iter().any(|(t, _)| t == n))) {
        tables.retain(|(n, _)| live.contains(n));
        logs.retain(|(n, _)| *n >= first_log);
    }
    let mut newest: BTreeMap<Vec<u8>, (u64, bool, Vec<u8>)> = BTreeMap::new();
    let mut keep = |key: Vec<u8>, seq: u64, put: bool, value: Vec<u8>| {
        if !newest.get(&key).is_some_and(|(s, ..)| *s >= seq) {
            newest.insert(key, (seq, put, value));
        }
    };
    for (_, path) in &tables {
        let Some(bytes) = read_small(path) else { continue };
        if let Err(e) = table(&bytes, &mut |k, v| {
            if let Some((user, seq, put)) = internal(k) {
                keep(user.to_vec(), seq, put, v.to_vec());
            }
        }) {
            tracing::debug!("a LevelDB table was left out: {e}");
        }
    }
    logs.sort();
    for (_, path) in &logs {
        let Some(bytes) = read_small(path) else { continue };
        for record in log_records(&bytes) {
            batch(&record, &mut |seq, put, k, v| keep(k.to_vec(), seq, put, v.to_vec()));
        }
    }
    Ok(newest.into_iter().filter(|(_, (_, put, _))| *put).map(|(k, (_, _, v))| (k, v)).collect())
}

fn read_small(path: &Path) -> Option<Vec<u8>> {
    if std::fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    std::fs::read(path).ok()
}

fn varint(b: &[u8], at: &mut usize) -> Option<u64> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*at)?;
        *at += 1;
        out |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(out);
        }
    }
    None
}

fn slice<'a>(b: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    let n = usize::try_from(varint(b, at)?).ok()?;
    let end = at.checked_add(n).filter(|e| *e <= b.len())?;
    let out = &b[*at..end];
    *at = end;
    Some(out)
}

/// A key as the tables keep it: the user's key, then the sequence number and the kind (1 put, 0 delete) in 8 bytes.
fn internal(k: &[u8]) -> Option<(&[u8], u64, bool)> {
    let at = k.len().checked_sub(8)?;
    let tail = u64::from_le_bytes(k[at..].try_into().ok()?);
    Some((&k[..at], tail >> 8, tail & 0xff == 1))
}

// ---------- the log format (the write-ahead logs and the manifest) ----------

/// The records of a log: 32 KB blocks of fragments, put together. A torn end (a write that was cut) is left out.
fn log_records(b: &[u8]) -> Vec<Vec<u8>> {
    const BLOCK: usize = 32768;
    let (mut out, mut pending) = (Vec::new(), Vec::new());
    let mut at = 0;
    while at < b.len() {
        let room = BLOCK - at % BLOCK;
        if room < 7 {
            at += room;
            continue;
        }
        let Some(head) = b.get(at..at + 7) else { break };
        let (len, kind) = (usize::from(u16::from_le_bytes([head[4], head[5]])), head[6]);
        if kind == 0 && len == 0 {
            // Zero padding: the rest of this block is empty.
            at += room;
            continue;
        }
        let Some(data) = b.get(at + 7..at + 7 + len).filter(|_| len + 7 <= room) else { break };
        at += 7 + len;
        match kind {
            1 => out.push(data.to_vec()),
            2 => pending = data.to_vec(),
            3 => pending.extend_from_slice(data),
            4 => {
                pending.extend_from_slice(data);
                out.push(std::mem::take(&mut pending));
            }
            _ => break,
        }
    }
    out
}

/// One write batch: its sequence number, then puts and deletes.
fn batch(b: &[u8], each: &mut dyn FnMut(u64, bool, &[u8], &[u8])) {
    let (Some(seq), Some(count)) = (b.get(..8), b.get(8..12)) else { return };
    let seq = u64::from_le_bytes(seq.try_into().unwrap_or_default());
    let count = u32::from_le_bytes(count.try_into().unwrap_or_default());
    let mut at = 12;
    for i in 0..u64::from(count) {
        let Some(kind) = b.get(at).copied() else { return };
        at += 1;
        let Some(key) = slice(b, &mut at) else { return };
        match kind {
            1 => {
                let Some(value) = slice(b, &mut at) else { return };
                each(seq.wrapping_add(i), true, key, value);
            }
            0 => each(seq.wrapping_add(i), false, key, &[]),
            _ => return,
        }
    }
}

/// The tables alive and the first log number that counts, from the manifest `CURRENT` names.
fn manifest(dir: &Path) -> Option<(BTreeSet<u64>, u64)> {
    let current = std::fs::read_to_string(dir.join("CURRENT")).ok()?;
    let bytes = read_small(&dir.join(current.trim()))?;
    let (mut live, mut log) = (BTreeSet::new(), 0u64);
    for record in log_records(&bytes) {
        let (mut at, b) = (0, &record[..]);
        while at < b.len() {
            match varint(b, &mut at)? {
                1 => {
                    slice(b, &mut at)?;
                }
                2 => log = varint(b, &mut at)?,
                3 | 4 | 9 => {
                    varint(b, &mut at)?;
                }
                5 => {
                    varint(b, &mut at)?;
                    slice(b, &mut at)?;
                }
                6 => {
                    varint(b, &mut at)?;
                    live.remove(&varint(b, &mut at)?);
                }
                7 => {
                    varint(b, &mut at)?;
                    live.insert(varint(b, &mut at)?);
                    varint(b, &mut at)?;
                    slice(b, &mut at)?;
                    slice(b, &mut at)?;
                }
                _ => return None,
            }
        }
    }
    Some((live, log))
}

// ---------- the table format ----------

fn handle(b: &[u8], at: &mut usize) -> Option<(usize, usize)> {
    Some((usize::try_from(varint(b, at)?).ok()?, usize::try_from(varint(b, at)?).ok()?))
}

/// Every entry (internal key, value) of a table, in order.
fn table(b: &[u8], each: &mut dyn FnMut(&[u8], &[u8])) -> Result<()> {
    let Some(footer) = b.len().checked_sub(48).map(|s| &b[s..]) else { bail!("too short") };
    if u64::from_le_bytes(footer[40..48].try_into()?) != MAGIC {
        bail!("not a table");
    }
    let mut at = 0;
    handle(footer, &mut at); // the metaindex
    let Some((off, size)) = handle(footer, &mut at) else { bail!("no index") };
    let index = block(b, off, size)?;
    let mut handles = Vec::new();
    entries(&index, &mut |_, v| {
        let mut at = 0;
        if let Some(h) = handle(v, &mut at) {
            handles.push(h);
        }
    })?;
    for (off, size) in handles {
        match block(b, off, size) {
            Ok(data) => {
                if let Err(e) = entries(&data, &mut |k, v| each(k, v)) {
                    tracing::debug!("a LevelDB block was left out: {e}");
                }
            }
            Err(e) => tracing::debug!("a LevelDB block was left out: {e}"),
        }
    }
    Ok(())
}

/// A block's contents: the bytes, then a type (0 plain, 1 Snappy) and a checksum.
fn block(b: &[u8], off: usize, size: usize) -> Result<Vec<u8>> {
    let end = off.checked_add(size).filter(|e| b.len().checked_sub(5).is_some_and(|last| *e <= last));
    let Some(end) = end else { bail!("block past the end") };
    match b[end] {
        0 => Ok(b[off..end].to_vec()),
        1 => snappy(&b[off..end]),
        t => bail!("block type {t}"),
    }
}

/// The key-value entries of a block (keys are shared with the entry before).
fn entries(b: &[u8], each: &mut dyn FnMut(&[u8], &[u8])) -> Result<()> {
    let Some(tail) = b.len().checked_sub(4) else { bail!("empty block") };
    let restarts = u32::from_le_bytes(b[tail..].try_into()?) as usize;
    let Some(limit) = restarts.checked_mul(4).and_then(|r| tail.checked_sub(r)) else { bail!("bad restarts") };
    let (mut at, mut key) = (0, Vec::new());
    while at < limit {
        let (Some(shared), Some(fresh), Some(len)) = (varint(b, &mut at), varint(b, &mut at), varint(b, &mut at)) else { bail!("cut entry") };
        let (shared, fresh, len) = (shared as usize, fresh as usize, len as usize);
        let (Some(k_end), true) = (at.checked_add(fresh), shared <= key.len()) else { bail!("bad entry") };
        let Some(v_end) = k_end.checked_add(len).filter(|e| *e <= limit) else { bail!("entry past the end") };
        key.truncate(shared);
        key.extend_from_slice(&b[at..k_end]);
        each(&key, &b[k_end..v_end]);
        at = v_end;
    }
    Ok(())
}

/// Raw Snappy (no framing): a length, then literals and copies.
fn snappy(b: &[u8]) -> Result<Vec<u8>> {
    let mut at = 0;
    let Some(total) = varint(b, &mut at).map(|n| n as usize).filter(|n| *n <= MAX_BLOCK) else { bail!("bad length") };
    let mut out: Vec<u8> = Vec::with_capacity(total);
    while at < b.len() {
        let tag = b[at];
        at += 1;
        let (len, offset) = match tag & 3 {
            0 => {
                let mut len = usize::from(tag >> 2);
                if len >= 60 {
                    let n = len - 59;
                    let Some(bytes) = b.get(at..at + n) else { bail!("cut literal") };
                    len = bytes.iter().rev().fold(0usize, |a, x| a << 8 | usize::from(*x));
                    at += n;
                }
                let len = len + 1;
                let Some(lit) = b.get(at..at.saturating_add(len)).filter(|_| out.len() + len <= total) else { bail!("cut literal") };
                out.extend_from_slice(lit);
                at += len;
                continue;
            }
            1 => {
                let Some(next) = b.get(at).copied() else { bail!("cut copy") };
                at += 1;
                (4 + usize::from((tag >> 2) & 7), usize::from(tag >> 5) << 8 | usize::from(next))
            }
            2 => {
                let Some(o) = b.get(at..at + 2) else { bail!("cut copy") };
                at += 2;
                (usize::from(tag >> 2) + 1, usize::from(u16::from_le_bytes([o[0], o[1]])))
            }
            _ => {
                let Some(o) = b.get(at..at + 4) else { bail!("cut copy") };
                at += 4;
                (usize::from(tag >> 2) + 1, u32::from_le_bytes([o[0], o[1], o[2], o[3]]) as usize)
            }
        };
        if offset == 0 || offset > out.len() || out.len() + len > total {
            bail!("bad copy");
        }
        let from = out.len() - offset;
        for i in 0..len {
            out.push(out[from + i]);
        }
    }
    if out.len() != total {
        bail!("short output");
    }
    Ok(out)
}
