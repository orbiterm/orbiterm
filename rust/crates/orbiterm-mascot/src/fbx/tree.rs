//! The file's own tree: records and their values, as FBX 7 writes them.
use super::*;

pub(super) enum Prop {
    Num(f64),
    Bool,
    Str(String),
    Arr(Vec<f64>),
    Other,
}

impl Prop {
    pub(super) fn num(&self) -> Option<f64> {
        match self {
            Prop::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub(super) fn str(&self) -> Option<&str> {
        match self {
            Prop::Str(s) => Some(s),
            _ => None,
        }
    }
}

pub(super) struct RawNode {
    pub(super) name: String,
    pub(super) props: Vec<Prop>,
    pub(super) children: Vec<RawNode>,
}

pub(super) struct Reader<'a> {
    pub(super) b: &'a [u8],
    pub(super) p: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.p.checked_add(n).filter(|&e| e <= self.b.len()).ok_or_else(|| anyhow!("fbx: file ends early"))?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    pub(super) fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub(super) fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub(super) fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    /// Text up to the first zero byte (names look like `mixamorig:Hips\0\x01Model`).
    pub(super) fn string(&mut self, n: usize) -> Result<String> {
        let s = self.take(n)?;
        let s = s.iter().position(|&c| c == 0).map_or(s, |z| &s[..z]);
        Ok(String::from_utf8_lossy(s).into_owned())
    }
}

pub(super) fn decode_array(kind: u8, data: &[u8], n: usize) -> Result<Vec<f64>> {
    let size = match kind {
        b'b' | b'c' => 1,
        b'f' | b'i' => 4,
        _ => 8,
    };
    let need = n.checked_mul(size).ok_or_else(|| anyhow!("fbx: array too long"))?;
    if data.len() < need {
        bail!("fbx: array data too short");
    }
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let c = &data[k * size..(k + 1) * size];
        out.push(match kind {
            b'b' | b'c' => (c[0] & 1) as f64,
            b'f' => f32::from_le_bytes(c.try_into().unwrap()) as f64,
            b'i' => i32::from_le_bytes(c.try_into().unwrap()) as f64,
            b'd' => f64::from_le_bytes(c.try_into().unwrap()),
            _ => i64::from_le_bytes(c.try_into().unwrap()) as f64,
        });
    }
    Ok(out)
}

/// `keep` is false for arrays nobody reads (meshes), they are skipped without decoding.
pub(super) fn parse_prop(r: &mut Reader, keep: bool) -> Result<Prop> {
    let t = r.u8()?;
    Ok(match t {
        b'C' => { r.u8()?; Prop::Bool },
        b'D' => Prop::Num(f64::from_le_bytes(r.take(8)?.try_into().unwrap())),
        b'F' => Prop::Num(f32::from_le_bytes(r.take(4)?.try_into().unwrap()) as f64),
        b'I' => Prop::Num(i32::from_le_bytes(r.take(4)?.try_into().unwrap()) as f64),
        b'L' => Prop::Num(i64::from_le_bytes(r.take(8)?.try_into().unwrap()) as f64),
        b'Y' => Prop::Num(i16::from_le_bytes(r.take(2)?.try_into().unwrap()) as f64),
        b'R' => {
            let n = r.u32()? as usize;
            r.take(n)?;
            Prop::Other
        }
        b'S' => {
            let n = r.u32()? as usize;
            Prop::Str(r.string(n)?)
        }
        b'b' | b'c' | b'd' | b'f' | b'i' | b'l' => {
            let n = r.u32()? as usize;
            let encoding = r.u32()?;
            let clen = r.u32()? as usize;
            let size = match t {
                b'b' | b'c' => 1,
                b'f' | b'i' => 4,
                _ => 8,
            };
            if encoding == 0 {
                let raw = r.take(n.checked_mul(size).ok_or_else(|| anyhow!("fbx: array too long"))?)?;
                if keep { Prop::Arr(decode_array(t, raw, n)?) } else { Prop::Other }
            } else {
                let raw = r.take(clen)?;
                if keep {
                    let data = miniz_oxide::inflate::decompress_to_vec_zlib(raw).map_err(|e| anyhow!("fbx: inflate failed: {e:?}"))?;
                    Prop::Arr(decode_array(t, &data, n)?)
                } else {
                    Prop::Other
                }
            }
        }
        _ => bail!("fbx: unknown property type {}", t as char),
    })
}

pub(super) fn parse_node(r: &mut Reader, version: u32) -> Result<Option<RawNode>> {
    let (end, nprops) = if version >= 7500 {
        let e = r.u64()?;
        let n = r.u64()?;
        r.u64()?;
        (e, n)
    } else {
        let e = r.u32()? as u64;
        let n = r.u32()? as u64;
        r.u32()?;
        (e, n)
    };
    let nlen = r.u8()? as usize;
    let name = r.string(nlen)?;
    if end == 0 {
        return Ok(None);
    }
    if end > r.b.len() as u64 {
        bail!("fbx: node ends past the file");
    }
    let keep = name == "KeyTime" || name == "KeyValueFloat";
    let mut props = Vec::new();
    for _ in 0..nprops {
        props.push(parse_prop(r, keep)?);
    }
    let mut children = Vec::new();
    while end > r.p as u64 {
        if let Some(c) = parse_node(r, version)? {
            children.push(c);
        }
    }
    Ok(Some(RawNode { name, props, children }))
}

pub(super) fn end_of_content(r: &Reader) -> bool {
    let (off, size) = (r.p, r.b.len());
    if size % 16 == 0 { ((off + 160 + 16) & !0xf) >= size } else { off + 160 + 16 >= size }
}
