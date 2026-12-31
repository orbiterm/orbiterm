//! A decoder for EXT_meshopt_compression: vertex buffers (codec version 0), index buffers (versions 0 and 1) and the
//! octahedral and exponential filters. Pure Rust, no C++.

use anyhow::{bail, ensure, Result};

fn unzigzag8(v: u8) -> u8 {
    (0u8.wrapping_sub(v & 1)) ^ (v >> 1)
}

fn decode_group(data: &[u8], pos: &mut usize, out: &mut [u8], bits_log2: u8) -> Result<()> {
    match bits_log2 {
        0 => out.fill(0),
        1 => {
            ensure!(*pos + 4 <= data.len(), "meshopt: truncated");
            let mut var = *pos + 4;
            for k in 0..4 {
                let b = data[*pos + k];
                for j in 0..4 {
                    let e = (b >> (6 - 2 * j)) & 3;
                    out[k * 4 + j] = if e == 3 {
                        ensure!(var < data.len(), "meshopt: truncated");
                        var += 1;
                        data[var - 1]
                    } else {
                        e
                    };
                }
            }
            *pos = var;
        }
        2 => {
            ensure!(*pos + 8 <= data.len(), "meshopt: truncated");
            let mut var = *pos + 8;
            for k in 0..8 {
                let b = data[*pos + k];
                for j in 0..2 {
                    let e = (b >> (4 - 4 * j)) & 15;
                    out[k * 2 + j] = if e == 15 {
                        ensure!(var < data.len(), "meshopt: truncated");
                        var += 1;
                        data[var - 1]
                    } else {
                        e
                    };
                }
            }
            *pos = var;
        }
        _ => {
            ensure!(*pos + 16 <= data.len(), "meshopt: truncated");
            out.copy_from_slice(&data[*pos..*pos + 16]);
            *pos += 16;
        }
    }
    Ok(())
}

/// Vertex data: `count` vertices of `stride` bytes.
pub fn decode_vertices(data: &[u8], count: usize, stride: usize) -> Result<Vec<u8>> {
    ensure!(stride > 0 && stride % 4 == 0 && stride <= 256, "meshopt: bad stride");
    ensure!(!data.is_empty() && data[0] & 0xf0 == 0xa0, "meshopt: not a vertex buffer");
    let version = data[0] & 0x0f;
    if version != 0 {
        bail!("meshopt: vertex codec version {version} is not supported");
    }
    ensure!(data.len() >= 1 + stride, "meshopt: truncated");
    let tail = &data[data.len() - stride..];
    let end = data.len() - stride;
    let mut last: Vec<u8> = tail.to_vec();
    let block = ((8192 / stride) & !15).min(256).max(16);
    let mut out = vec![0u8; count * stride];
    let mut pos = 1usize;
    let mut v0 = 0usize;
    let data = &data[..end];
    let mut col = vec![0u8; 256];
    while v0 < count {
        let n = block.min(count - v0);
        let padded = (n + 15) & !15;
        for k in 0..stride {
            let header_size = (padded / 16 + 3) / 4;
            ensure!(pos + header_size <= data.len(), "meshopt: truncated");
            let header = pos;
            pos += header_size;
            for g in 0..padded / 16 {
                let bits = (data[header + g / 4] >> ((g % 4) * 2)) & 3;
                decode_group(data, &mut pos, &mut col[g * 16..g * 16 + 16], bits)?;
            }
            let mut p = last[k];
            for j in 0..n {
                p = unzigzag8(col[j]).wrapping_add(p);
                out[(v0 + j) * stride + k] = p;
            }
        }
        last.copy_from_slice(&out[(v0 + n - 1) * stride..(v0 + n) * stride]);
        v0 += n;
    }
    Ok(out)
}

fn vbyte(data: &[u8], pos: &mut usize) -> Result<u32> {
    ensure!(*pos < data.len(), "meshopt: truncated");
    let lead = data[*pos];
    *pos += 1;
    if lead < 128 {
        return Ok(lead as u32);
    }
    let mut result = (lead & 127) as u32;
    let mut shift = 7;
    for _ in 0..4 {
        ensure!(*pos < data.len(), "meshopt: truncated");
        let g = data[*pos];
        *pos += 1;
        result |= ((g & 127) as u32) << shift;
        shift += 7;
        if g < 128 {
            break;
        }
    }
    Ok(result)
}

fn decode_index(data: &[u8], pos: &mut usize, last: u32) -> Result<u32> {
    let v = vbyte(data, pos)?;
    let d = (v >> 1) ^ 0u32.wrapping_sub(v & 1);
    Ok(last.wrapping_add(d))
}

/// Triangle indices (`count` of them, a multiple of 3), as u32.
pub fn decode_triangles(data: &[u8], count: usize) -> Result<Vec<u32>> {
    ensure!(count % 3 == 0, "meshopt: index count");
    ensure!(data.len() >= 1 + count / 3 + 16, "meshopt: truncated");
    ensure!(data[0] & 0xf0 == 0xe0, "meshopt: not an index buffer");
    let version = data[0] & 0x0f;
    ensure!(version <= 1, "meshopt: index codec version {version}");
    let fecmax = if version >= 1 { 13 } else { 15 };
    let mut edge = [[u32::MAX; 2]; 16];
    let mut vert = [u32::MAX; 16];
    let (mut eo, mut vo) = (0usize, 0usize);
    let (mut next, mut last) = (0u32, 0u32);
    let mut code = 1usize;
    let mut pos = 1 + count / 3;
    let safe_end = data.len() - 16;
    let aux = &data[safe_end..];
    let mut out = Vec::with_capacity(count);
    macro_rules! push_edge {
        ($a:expr, $b:expr) => {
            edge[eo] = [$a, $b];
            eo = (eo + 1) & 15;
        };
    }
    macro_rules! push_vert {
        ($v:expr, $cond:expr) => {
            vert[vo] = $v;
            vo = (vo + $cond as usize) & 15;
        };
    }
    for _ in (0..count).step_by(3) {
        ensure!(pos <= safe_end, "meshopt: truncated");
        let codetri = data[code];
        code += 1;
        let (a, b, c);
        if codetri < 0xf0 {
            let fe = (codetri >> 4) as usize;
            let [ea, eb] = edge[(eo.wrapping_sub(1).wrapping_sub(fe)) & 15];
            a = ea;
            b = eb;
            let fec = (codetri & 15) as i32;
            if fec < fecmax {
                let cf = vert[(vo.wrapping_sub(1 + fec as usize)) & 15];
                c = if fec == 0 { next } else { cf };
                next += (fec == 0) as u32;
                push_vert!(c, fec == 0);
            } else {
                c = if fec != 15 {
                    last = (last as i64 + (fec - (fec ^ 3)) as i64) as u32;
                    last
                } else {
                    last = decode_index(data, &mut pos, last)?;
                    last
                };
                push_vert!(c, true);
            }
            push_edge!(c, b);
            push_edge!(a, c);
        } else if codetri < 0xfe {
            let ca = aux[(codetri & 15) as usize];
            let feb = (ca >> 4) as usize;
            let fec = (ca & 15) as usize;
            a = next;
            next += 1;
            b = if feb == 0 { next } else { vert[(vo.wrapping_sub(feb)) & 15] };
            next += (feb == 0) as u32;
            c = if fec == 0 { next } else { vert[(vo.wrapping_sub(fec)) & 15] };
            next += (fec == 0) as u32;
            push_vert!(a, true);
            push_vert!(b, feb == 0);
            push_vert!(c, fec == 0);
            push_edge!(b, a);
            push_edge!(c, b);
            push_edge!(a, c);
        } else {
            ensure!(pos < safe_end + 1 && pos < data.len(), "meshopt: truncated");
            let ca = data[pos];
            pos += 1;
            // three new vertices behind 0xfe start a new primitive's numbering (gltfpack packs all meshes into one stream)
            if codetri == 0xfe && ca == 0 {
                next = 0;
            }
            let fea = if codetri == 0xfe { 0 } else { 15 };
            let feb = (ca >> 4) as usize;
            let fec = (ca & 15) as usize;
            let mut aa = if fea == 0 { next } else { 0 };
            next += (fea == 0) as u32;
            let mut bb = if feb == 0 { next } else { 0 };
            next += (feb == 0) as u32;
            let mut cc = if fec == 0 { next } else { 0 };
            next += (fec == 0) as u32;
            if fea == 15 {
                last = decode_index(data, &mut pos, last)?;
                aa = last;
            }
            if feb == 15 {
                last = decode_index(data, &mut pos, last)?;
                bb = last;
            } else if feb != 0 {
                bb = vert[(vo.wrapping_sub(feb)) & 15];
            }
            if fec == 15 {
                last = decode_index(data, &mut pos, last)?;
                cc = last;
            } else if fec != 0 {
                cc = vert[(vo.wrapping_sub(fec)) & 15];
            }
            push_vert!(aa, true);
            push_vert!(bb, feb == 0 || feb == 15);
            push_vert!(cc, fec == 0 || fec == 15);
            a = aa;
            b = bb;
            c = cc;
            push_edge!(b, a);
            push_edge!(c, b);
            push_edge!(a, c);
        }
        out.extend_from_slice(&[a, b, c]);
    }
    Ok(out)
}

/// Applies one of the extension's filters in place.
pub fn filter(name: &str, data: &mut [u8], count: usize, stride: usize) -> Result<()> {
    match name {
        "NONE" => {}
        "OCTAHEDRAL" if stride == 4 || stride == 8 => {
            for i in 0..count {
                let v = &mut data[i * stride..(i + 1) * stride];
                if stride == 4 {
                    let (x, y, one) = (v[0] as i8 as f32, v[1] as i8 as f32, v[2] as i8 as f32);
                    let (nx, ny, nz) = oct(x / one, y / one, 127.0);
                    v[0] = nx as i8 as u8;
                    v[1] = ny as i8 as u8;
                    v[2] = nz as i8 as u8;
                } else {
                    let r = |o: usize| i16::from_le_bytes([v[o], v[o + 1]]) as f32;
                    let (x, y, one) = (r(0), r(2), r(4));
                    let (nx, ny, nz) = oct(x / one, y / one, 32767.0);
                    v[0..2].copy_from_slice(&(nx as i16).to_le_bytes());
                    v[2..4].copy_from_slice(&(ny as i16).to_le_bytes());
                    v[4..6].copy_from_slice(&(nz as i16).to_le_bytes());
                }
            }
        }
        "EXPONENTIAL" => {
            for w in data.chunks_exact_mut(4).take(count * stride / 4) {
                let v = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
                let e = (v as i32) >> 24;
                let m = ((v << 8) as i32) >> 8;
                w.copy_from_slice(&((m as f32) * (2.0f32).powi(e)).to_le_bytes());
            }
        }
        other => bail!("meshopt: filter {other} is not supported"),
    }
    Ok(())
}

fn oct(mut x: f32, mut y: f32, max: f32) -> (i32, i32, i32) {
    let z = 1.0 - x.abs() - y.abs();
    let t = if z >= 0.0 { 0.0 } else { z };
    x += if x >= 0.0 { t } else { -t };
    y += if y >= 0.0 { t } else { -t };
    let l = (x * x + y * y + z * z).sqrt();
    let s = max / l;
    let r = |v: f32| (v * s + if v >= 0.0 { 0.5 } else { -0.5 }) as i32;
    (r(x), r(y), r(z))
}
