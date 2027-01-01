//! Her one downloaded file: "ORBP", u32 count, then per entry u8 key length, key, u32 offset, u32 length; every entry is
//! XOR-ed with a fixed key.

use anyhow::{Result, bail};
use std::collections::HashMap;

const KEY: &[u8] = b"orbiterm-viktoria-motion-pack-1";

/// The entries by name (`model`, `fbx:idle`, `greet`, ...), de-obfuscated in memory only.
pub fn read(pak: &[u8]) -> Result<HashMap<String, Vec<u8>>> {
    if pak.len() < 8 || &pak[..4] != b"ORBP" {
        bail!("bad magic");
    }
    let u32_at = |p: usize| -> Result<usize> {
        let b = pak.get(p..p + 4).ok_or_else(|| anyhow::anyhow!("short file"))?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let count = u32_at(4)?;
    let mut out = HashMap::new();
    let mut p = 8;
    for _ in 0..count {
        let kl = *pak.get(p).ok_or_else(|| anyhow::anyhow!("short file"))? as usize;
        p += 1;
        let key = String::from_utf8_lossy(pak.get(p..p + kl).ok_or_else(|| anyhow::anyhow!("short file"))?).into_owned();
        p += kl;
        let (off, len) = (u32_at(p)?, u32_at(p + 4)?);
        p += 8;
        let raw = pak.get(off..off + len).ok_or_else(|| anyhow::anyhow!("entry out of range"))?;
        out.insert(key, raw.iter().enumerate().map(|(j, b)| b ^ KEY[j % KEY.len()]).collect());
    }
    Ok(out)
}
