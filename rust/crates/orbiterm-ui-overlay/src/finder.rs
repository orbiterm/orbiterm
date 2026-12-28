//! Finder's sidebar favourites (finderFavorites in Overlay.swift), read every time the picker opens so it follows Finder. The
//! list is a keyed archive (.sfl4 on macOS 26, .sfl3 or .sfl2 before) of items that carry a bookmark; the path comes from the
//! bookmark's stored values, without resolving it. None when nothing can be read.

use crate::places::Place;
use orbiterm_base::paths;

/// A value of a binary property list.
#[derive(Clone, Debug)]
enum P {
    Int(i64),
    Data(Vec<u8>),
    Str(String),
    /// A reference into the archive's `$objects`.
    Uid(usize),
    List(Vec<P>),
    Dict(Vec<(String, P)>),
    Other,
}

impl P {
    fn get(&self, key: &str) -> Option<&P> {
        match self {
            P::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

fn be(b: &[u8]) -> Option<u64> {
    (b.len() <= 8).then(|| b.iter().fold(0u64, |a, x| (a << 8) | u64::from(*x)))
}

struct Reader<'a> {
    d: &'a [u8],
    refsize: usize,
    offsize: usize,
    table: usize,
    count: usize,
}

impl Reader<'_> {
    fn object(&self, i: usize, depth: usize) -> Option<P> {
        let d = self.d;
        let at = be(d.get(self.table + i * self.offsize..self.table + (i + 1) * self.offsize)?)? as usize;
        let m = *d.get(at)?;
        let (kind, n) = (m >> 4, (m & 15) as usize);
        // A size is in the marker, or an integer after it.
        let sized = || -> Option<(usize, usize)> {
            if n < 15 {
                return Some((n, at + 1));
            }
            let w = 1usize << (*d.get(at + 1)? & 15);
            Some((be(d.get(at + 2..at + 2 + w)?)? as usize, at + 2 + w))
        };
        let refs = |from: usize, k: usize| -> Option<Vec<usize>> {
            (0..k).map(|j| be(d.get(from + j * self.refsize..from + (j + 1) * self.refsize)?).map(|v| v as usize)).collect()
        };
        if depth > 16 {
            return None;
        }
        Some(match kind {
            0x1 => P::Int(be(d.get(at + 1..at + 1 + (1usize << n))?)? as i64),
            0x4 => {
                let (len, s) = sized()?;
                P::Data(d.get(s..s.checked_add(len)?)?.to_vec())
            }
            0x5 => {
                let (len, s) = sized()?;
                P::Str(String::from_utf8_lossy(d.get(s..s.checked_add(len)?)?).into_owned())
            }
            0x6 => {
                let (len, s) = sized()?;
                let units: Vec<u16> = d.get(s..s.checked_add(len.checked_mul(2)?)?)?.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                P::Str(String::from_utf16_lossy(&units))
            }
            0x8 => P::Uid(be(d.get(at + 1..at + 2 + n)?)? as usize),
            0xA => {
                let (len, s) = sized()?;
                P::List(refs(s, len)?.into_iter().filter(|r| *r < self.count).map(|r| self.object(r, depth + 1)).collect::<Option<_>>()?)
            }
            0xD => {
                let (len, s) = sized()?;
                let r = refs(s, len.checked_mul(2)?)?;
                let mut out = Vec::new();
                for j in 0..len {
                    let (k, v) = (*r.get(j)?, *r.get(len + j)?);
                    if k >= self.count || v >= self.count {
                        return None;
                    }
                    let P::Str(key) = self.object(k, depth + 1)? else { continue };
                    out.push((key, self.object(v, depth + 1)?));
                }
                P::Dict(out)
            }
            _ => P::Other,
        })
    }
}

/// A binary property list (bplist00), as a tree.
fn bplist(d: &[u8]) -> Option<P> {
    if d.len() < 40 || &d[..8] != b"bplist00" {
        return None;
    }
    let t = &d[d.len() - 32..];
    let (offsize, refsize) = (t[6] as usize, t[7] as usize);
    let (count, top, table) = (be(&t[8..16])? as usize, be(&t[16..24])? as usize, be(&t[24..32])? as usize);
    if offsize == 0 || refsize == 0 || count > d.len() || top >= count || table.checked_add(count.checked_mul(offsize)?)? > d.len() {
        return None;
    }
    Reader { d, refsize, offsize, table, count }.object(top, 0)
}

/// What the archive holds at `p`: a reference is looked up in `$objects`; an NSDictionary becomes a Dict (its NS.keys and
/// NS.objects), an NSArray a List, an NSData its bytes.
fn unarchive(objects: &[P], p: &P, depth: usize) -> P {
    if depth > 12 {
        return P::Other;
    }
    let P::Uid(i) = p else { return p.clone() };
    let Some(o) = objects.get(*i) else { return P::Other };
    let list = |v: Option<&P>| -> Vec<P> {
        match v {
            Some(P::List(l)) => l.iter().map(|x| unarchive(objects, x, depth + 1)).collect(),
            _ => Vec::new(),
        }
    };
    if let (Some(keys), Some(_)) = (o.get("NS.keys"), o.get("NS.objects")) {
        let _ = keys;
        let (keys, values) = (list(o.get("NS.keys")), list(o.get("NS.objects")));
        return P::Dict(keys.into_iter().zip(values).filter_map(|(k, v)| if let P::Str(k) = k { Some((k, v)) } else { None }).collect());
    }
    if o.get("NS.objects").is_some() {
        return P::List(list(o.get("NS.objects")));
    }
    if let Some(P::Data(d)) = o.get("NS.data") {
        return P::Data(d.clone());
    }
    o.clone()
}

/// The path and the name a bookmark stores: its table of contents holds the path's names (0x1004), the file's name (0x1020) and
/// the volume's path (0x2002).
fn bookmark(d: &[u8]) -> Option<(String, String)> {
    let u32_at = |at: usize| -> Option<usize> { Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize) };
    if d.get(..4)? != b"book" {
        return None;
    }
    let content = u32_at(12)?;
    let mut toc = content.checked_add(u32_at(content)?)?;
    let (mut path, mut name, mut volume) = (None, None, None);
    for _ in 0..4 {
        // size, magic, id, next table, count; then each entry: key, offset (from the content's start), reserved.
        if u32_at(toc + 4)? != 0xFFFF_FFFE {
            return None;
        }
        let count = u32_at(toc + 16)?;
        if count > 4096 {
            return None;
        }
        for i in 0..count {
            let e = toc + 20 + i * 12;
            let at = content.checked_add(u32_at(e + 4)?)?;
            match u32_at(e)? {
                0x1004 if path.is_none() => path = Some(item_list(d, content, at)?),
                0x1020 if name.is_none() => name = item_text(d, at),
                0x2002 if volume.is_none() => volume = item_list(d, content, at),
                _ => {}
            }
        }
        match u32_at(toc + 12)? {
            0 => break,
            next => toc = content.checked_add(next)?,
        }
    }
    let path = path?;
    let on_other_volume = volume.as_ref().is_some_and(|v| v.len() > 1);
    let full = if on_other_volume { [volume.unwrap_or_default(), path.clone()].concat() } else { path };
    let text = format!("/{}", full.join("/"));
    let name = name.unwrap_or_else(|| full.last().cloned().unwrap_or_default());
    Some((name, text))
}

/// A string item of a bookmark: its length, its type (0x0101), its bytes.
fn item_text(d: &[u8], at: usize) -> Option<String> {
    let len = u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize;
    let kind = u32::from_le_bytes(d.get(at + 4..at + 8)?.try_into().ok()?);
    (kind == 0x0101).then(|| d.get(at + 8..at + 8 + len).map(|b| String::from_utf8_lossy(b).into_owned()))?
}

/// An array item (0x0601): the offsets of its strings.
fn item_list(d: &[u8], content: usize, at: usize) -> Option<Vec<String>> {
    let len = u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize;
    if u32::from_le_bytes(d.get(at + 4..at + 8)?.try_into().ok()?) != 0x0601 {
        return None;
    }
    let from = at + 8;
    (0..len / 4)
        .map(|i| {
            let o = u32::from_le_bytes(d.get(from + i * 4..from + i * 4 + 4)?.try_into().ok()?) as usize;
            item_text(d, content.checked_add(o)?)
        })
        .collect()
}

/// The favourites of a list file's bytes: each item's name and path, in order, those hidden (visibility other than 0) left out.
pub fn parse(d: &[u8]) -> Option<Vec<(String, String)>> {
    let top = bplist(d)?;
    let objects = match top.get("$objects")? {
        P::List(l) => l.clone(),
        _ => return None,
    };
    let root = unarchive(&objects, top.get("$top")?.get("root")?, 0);
    let P::List(items) = root.get("items")? else { return None };
    Some(
        items
            .iter()
            .filter_map(|item| {
                if matches!(item.get("visibility"), Some(P::Int(v)) if *v != 0) {
                    return None;
                }
                let P::Data(b) = item.get("Bookmark")? else { return None };
                bookmark(b)
            })
            .collect(),
    )
}

/// Finder's favourites in its order, or None.
pub fn favorites() -> Option<Vec<Place>> {
    let base = paths::home().join("Library/Application Support/com.apple.sharedfilelist/com.apple.LSSharedFileList.FavoriteItems.");
    let data = ["sfl4", "sfl3", "sfl2"].iter().find_map(|ext| std::fs::read(format!("{}{ext}", base.display())).ok())?;
    let list: Vec<Place> = parse(&data)?
        .into_iter()
        .filter(|(_, path)| std::path::Path::new(path).is_dir())
        .map(|(name, path)| Place { name, path, icon: None, at: 0.0 })
        .collect();
    (!list.is_empty()).then_some(list)
}
