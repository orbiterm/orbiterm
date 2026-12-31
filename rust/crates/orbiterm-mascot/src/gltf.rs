//! Reading a GLB: its JSON, its binary chunk and the accessors, images and node transforms of it.

use anyhow::{Context, Result, bail};
use orbiterm_gpu::{Mat4, Quat, Vec3};
use serde_json::Value;

pub struct Glb {
    pub json: Value,
    bin: Vec<u8>,
}

impl Glb {
    pub fn parse(bytes: &[u8]) -> Result<Glb> {
        if bytes.len() < 20 || &bytes[..4] != b"glTF" {
            bail!("not a GLB");
        }
        let u32_at = |p: usize| u32::from_le_bytes([bytes[p], bytes[p + 1], bytes[p + 2], bytes[p + 3]]) as usize;
        let mut p = 12;
        let mut json = None;
        let mut bin = Vec::new();
        while p + 8 <= bytes.len() {
            let len = u32_at(p);
            let kind = &bytes[p + 4..p + 8];
            let body = bytes.get(p + 8..p + 8 + len).context("short chunk")?;
            if kind == b"JSON" {
                json = Some(serde_json::from_slice::<Value>(body)?);
            } else if kind == b"BIN\0" {
                bin = body.to_vec();
            }
            p += 8 + len;
        }
        Ok(Glb { json: json.context("no JSON chunk")?, bin })
    }

    pub fn array(&self, key: &str) -> &[Value] {
        self.json.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    fn view(&self, index: usize) -> Result<(&[u8], usize)> {
        let v = self.array("bufferViews").get(index).context("no buffer view")?;
        let off = v.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let len = v.get("byteLength").and_then(Value::as_u64).context("view length")? as usize;
        let stride = v.get("byteStride").and_then(Value::as_u64).unwrap_or(0) as usize;
        Ok((self.bin.get(off..off + len).context("view out of range")?, stride))
    }

    /// The bytes of image `index` (png/jpeg).
    pub fn image(&self, index: usize) -> Result<&[u8]> {
        let im = self.array("images").get(index).context("no image")?;
        Ok(self.view(im.get("bufferView").and_then(Value::as_u64).context("image view")? as usize)?.0)
    }

    /// An accessor as floats (integers converted, `normalized` ones mapped to 0..1 / -1..1), with its component count.
    pub fn floats(&self, index: usize) -> Result<(Vec<f32>, usize)> {
        let a = self.array("accessors").get(index).context("no accessor")?;
        let count = a.get("count").and_then(Value::as_u64).context("count")? as usize;
        let comps = match a.get("type").and_then(Value::as_str).context("type")? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" | "MAT2" => 4,
            "MAT3" => 9,
            "MAT4" => 16,
            t => bail!("accessor type {t}"),
        };
        let ct = a.get("componentType").and_then(Value::as_u64).context("component type")?;
        let norm = a.get("normalized").and_then(Value::as_bool).unwrap_or(false);
        let size = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let mut out = vec![0.0f32; count * comps];
        if let Some(view) = a.get("bufferView").and_then(Value::as_u64) {
            let (data, stride) = self.view(view as usize)?;
            let base = a.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let stride = if stride == 0 { size * comps } else { stride };
            for i in 0..count {
                for c in 0..comps {
                    let p = base + i * stride + c * size;
                    let b = data.get(p..p + size).context("accessor out of range")?;
                    out[i * comps + c] = match ct {
                        5126 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                        5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                        5123 => {
                            let v = u16::from_le_bytes([b[0], b[1]]) as f32;
                            if norm { v / 65535.0 } else { v }
                        }
                        5122 => {
                            let v = i16::from_le_bytes([b[0], b[1]]) as f32;
                            if norm { (v / 32767.0).max(-1.0) } else { v }
                        }
                        5121 => {
                            let v = b[0] as f32;
                            if norm { v / 255.0 } else { v }
                        }
                        5120 => {
                            let v = b[0] as i8 as f32;
                            if norm { (v / 127.0).max(-1.0) } else { v }
                        }
                        _ => bail!("component type {ct}"),
                    };
                }
            }
        }
        Ok((out, comps))
    }

    /// An index accessor as u32.
    pub fn indices(&self, index: usize) -> Result<Vec<u32>> {
        let a = self.array("accessors").get(index).context("no accessor")?;
        let ct = a.get("componentType").and_then(Value::as_u64).unwrap_or(5125);
        let count = a.get("count").and_then(Value::as_u64).context("count")? as usize;
        let view = a.get("bufferView").and_then(Value::as_u64).context("index view")? as usize;
        let (data, stride) = self.view(view)?;
        let base = a.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let size = match ct {
            5121 => 1,
            5123 => 2,
            _ => 4,
        };
        let stride = if stride == 0 { size } else { stride };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let p = base + i * stride;
            let b = data.get(p..p + size).context("index out of range")?;
            out.push(match size {
                1 => b[0] as u32,
                2 => u16::from_le_bytes([b[0], b[1]]) as u32,
                _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            });
        }
        Ok(out)
    }
}

/// A node's local transform as three's GLTFLoader reads it (matrix or translation/rotation/scale).
pub fn node_trs(n: &Value) -> (Vec3, Quat, Vec3) {
    let f = |k: &str, n_: usize| -> Option<Vec<f32>> {
        let a = n.get(k)?.as_array()?;
        (a.len() == n_).then(|| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
    };
    if let Some(m) = f("matrix", 16) {
        let (s, r, t) = Mat4::from_cols_slice(&m).to_scale_rotation_translation();
        return (t, r, s);
    }
    let t = f("translation", 3).map_or(Vec3::ZERO, |v| Vec3::new(v[0], v[1], v[2]));
    let r = f("rotation", 4).map_or(Quat::IDENTITY, |v| Quat::from_xyzw(v[0], v[1], v[2], v[3]));
    let s = f("scale", 3).map_or(Vec3::ONE, |v| Vec3::new(v[0], v[1], v[2]));
    (t, r, s)
}
