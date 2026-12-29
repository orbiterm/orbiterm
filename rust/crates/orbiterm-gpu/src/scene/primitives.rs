//! Geometry builders with three's vertices, normals, uvs and index order.
use super::{Geometry, Topology};
use glam::{Mat3, Mat4, Vec2, Vec3};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

#[derive(Default)]
struct Buf {
    pos: Vec<Vec3>,
    nrm: Vec<Vec3>,
    uv: Vec<Vec2>,
    idx: Vec<u32>,
}

impl Buf {
    fn vertex(&mut self, p: Vec3, n: Vec3, uv: Vec2) {
        self.pos.push(p);
        self.nrm.push(n);
        self.uv.push(uv);
    }
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.idx.extend([a, b, c]);
    }
    fn geometry(self) -> Geometry {
        Geometry::from_mesh(&self.pos, &self.nrm, &self.uv, self.idx)
    }
}

pub fn box_geometry(width: f32, height: f32, depth: f32, ws: u32, hs: u32, ds: u32) -> Geometry {
    let mut b = Buf::default();
    let (ws, hs, ds) = (ws.max(1), hs.max(1), ds.max(1));
    // (u, v, w axis, udir, vdir, width, height, depth, gridX, gridY)
    let planes: [(usize, usize, usize, f32, f32, f32, f32, f32, u32, u32); 6] = [
        (2, 1, 0, -1.0, -1.0, depth, height, width, ds, hs),
        (2, 1, 0, 1.0, -1.0, depth, height, -width, ds, hs),
        (0, 2, 1, 1.0, 1.0, width, depth, height, ws, ds),
        (0, 2, 1, 1.0, -1.0, width, depth, -height, ws, ds),
        (0, 1, 2, 1.0, -1.0, width, height, depth, ws, hs),
        (0, 1, 2, -1.0, -1.0, width, height, -depth, ws, hs),
    ];
    for (u, v, w, udir, vdir, pw, ph, pd, gx, gy) in planes {
        let base = b.pos.len() as u32;
        let (sw, sh) = (pw / gx as f32, ph / gy as f32);
        let (wh, hh, dh) = (pw / 2.0, ph / 2.0, pd / 2.0);
        for iy in 0..=gy {
            let y = iy as f32 * sh - hh;
            for ix in 0..=gx {
                let x = ix as f32 * sw - wh;
                let mut p = [0.0f32; 3];
                p[u] = x * udir;
                p[v] = y * vdir;
                p[w] = dh;
                let mut n = [0.0f32; 3];
                n[w] = if pd > 0.0 { 1.0 } else { -1.0 };
                b.vertex(Vec3::from(p), Vec3::from(n), Vec2::new(ix as f32 / gx as f32, 1.0 - iy as f32 / gy as f32));
            }
        }
        for iy in 0..gy {
            for ix in 0..gx {
                let a = base + ix + (gx + 1) * iy;
                let bb = base + ix + (gx + 1) * (iy + 1);
                let c = base + ix + 1 + (gx + 1) * (iy + 1);
                let d = base + ix + 1 + (gx + 1) * iy;
                b.tri(a, bb, d);
                b.tri(bb, c, d);
            }
        }
    }
    b.geometry()
}

pub fn cylinder(radius_top: f32, radius_bottom: f32, height: f32, radial: u32, height_segs: u32, open_ended: bool) -> Geometry {
    let mut b = Buf::default();
    let (radial, hsegs) = (radial.max(3), height_segs.max(1));
    let half = height / 2.0;
    let slope = (radius_bottom - radius_top) / height;
    let mut rows: Vec<Vec<u32>> = vec![];
    let mut index = 0u32;
    for y in 0..=hsegs {
        let v = y as f32 / hsegs as f32;
        let radius = v * (radius_bottom - radius_top) + radius_top;
        let mut row = vec![];
        for x in 0..=radial {
            let u = x as f32 / radial as f32;
            let theta = u * TAU;
            let (s, c) = theta.sin_cos();
            b.vertex(Vec3::new(radius * s, -v * height + half, radius * c), Vec3::new(s, slope, c).normalize(), Vec2::new(u, 1.0 - v));
            row.push(index);
            index += 1;
        }
        rows.push(row);
    }
    for x in 0..radial as usize {
        for y in 0..hsegs as usize {
            let (a, bb, c, d) = (rows[y][x], rows[y + 1][x], rows[y + 1][x + 1], rows[y][x + 1]);
            if radius_top > 0.0 || y != 0 {
                b.tri(a, bb, d);
            }
            if radius_bottom > 0.0 || y != hsegs as usize - 1 {
                b.tri(bb, c, d);
            }
        }
    }
    if !open_ended {
        for (top, radius) in [(true, radius_top), (false, radius_bottom)] {
            if radius <= 0.0 {
                continue;
            }
            let sign = if top { 1.0 } else { -1.0 };
            let start = index;
            for _ in 1..=radial {
                b.vertex(Vec3::new(0.0, half * sign, 0.0), Vec3::new(0.0, sign, 0.0), Vec2::splat(0.5));
                index += 1;
            }
            let end = index;
            for x in 0..=radial {
                let u = x as f32 / radial as f32;
                let theta = u * TAU;
                let (s, c) = theta.sin_cos();
                b.vertex(
                    Vec3::new(radius * s, half * sign, radius * c),
                    Vec3::new(0.0, sign, 0.0),
                    Vec2::new(c * 0.5 + 0.5, s * 0.5 * sign + 0.5),
                );
                index += 1;
            }
            for x in 0..radial {
                let (c, i) = (start + x, end + x);
                if top {
                    b.tri(i, i + 1, c);
                } else {
                    b.tri(i + 1, i, c);
                }
            }
        }
    }
    b.geometry()
}

pub fn cone(radius: f32, height: f32, radial: u32, height_segs: u32, open_ended: bool) -> Geometry {
    cylinder(0.0, radius, height, radial, height_segs, open_ended)
}

pub fn sphere(radius: f32, width_segs: u32, height_segs: u32) -> Geometry {
    let mut b = Buf::default();
    let (ws, hs) = (width_segs.max(3), height_segs.max(2));
    let mut grid: Vec<Vec<u32>> = vec![];
    let mut index = 0u32;
    for iy in 0..=hs {
        let v = iy as f32 / hs as f32;
        let u_off = if iy == 0 {
            0.5 / ws as f32
        } else if iy == hs {
            -0.5 / ws as f32
        } else {
            0.0
        };
        let mut row = vec![];
        for ix in 0..=ws {
            let u = ix as f32 / ws as f32;
            let p = Vec3::new(-radius * (u * TAU).cos() * (v * PI).sin(), radius * (v * PI).cos(), radius * (u * TAU).sin() * (v * PI).sin());
            b.vertex(p, p.normalize_or_zero(), Vec2::new(u + u_off, 1.0 - v));
            row.push(index);
            index += 1;
        }
        grid.push(row);
    }
    for iy in 0..hs as usize {
        for ix in 0..ws as usize {
            let (a, bb, c, d) = (grid[iy][ix + 1], grid[iy][ix], grid[iy + 1][ix], grid[iy + 1][ix + 1]);
            if iy != 0 {
                b.tri(a, bb, d);
            }
            if iy != hs as usize - 1 {
                b.tri(bb, c, d);
            }
        }
    }
    b.geometry()
}

pub fn torus(radius: f32, tube: f32, radial_segs: u32, tubular_segs: u32) -> Geometry {
    let mut b = Buf::default();
    let (rs, ts) = (radial_segs.max(3), tubular_segs.max(3));
    for j in 0..=rs {
        for i in 0..=ts {
            let u = i as f32 / ts as f32 * TAU;
            let v = j as f32 / rs as f32 * TAU;
            let p = Vec3::new((radius + tube * v.cos()) * u.cos(), (radius + tube * v.cos()) * u.sin(), tube * v.sin());
            let c = Vec3::new(radius * u.cos(), radius * u.sin(), 0.0);
            b.vertex(p, (p - c).normalize(), Vec2::new(i as f32 / ts as f32, j as f32 / rs as f32));
        }
    }
    for j in 1..=rs {
        for i in 1..=ts {
            let a = (ts + 1) * j + i - 1;
            let bb = (ts + 1) * (j - 1) + i - 1;
            let c = (ts + 1) * (j - 1) + i;
            let d = (ts + 1) * j + i;
            b.tri(a, bb, d);
            b.tri(bb, c, d);
        }
    }
    b.geometry()
}

pub fn circle(radius: f32, segments: u32) -> Geometry {
    let mut b = Buf::default();
    let segments = segments.max(3);
    b.vertex(Vec3::ZERO, Vec3::Z, Vec2::splat(0.5));
    for s in 0..=segments {
        let seg = s as f32 / segments as f32 * TAU;
        let (sn, cs) = seg.sin_cos();
        b.vertex(Vec3::new(radius * cs, radius * sn, 0.0), Vec3::Z, Vec2::new((cs + 1.0) / 2.0, (sn + 1.0) / 2.0));
    }
    for i in 1..=segments {
        b.tri(i, i + 1, 0);
    }
    b.geometry()
}

pub fn plane(width: f32, height: f32, ws: u32, hs: u32) -> Geometry {
    let mut b = Buf::default();
    let (gx, gy) = (ws.max(1), hs.max(1));
    let (sw, sh) = (width / gx as f32, height / gy as f32);
    for iy in 0..=gy {
        let y = iy as f32 * sh - height / 2.0;
        for ix in 0..=gx {
            let x = ix as f32 * sw - width / 2.0;
            b.vertex(Vec3::new(x, -y, 0.0), Vec3::Z, Vec2::new(ix as f32 / gx as f32, 1.0 - iy as f32 / gy as f32));
        }
    }
    for iy in 0..gy {
        for ix in 0..gx {
            let a = ix + (gx + 1) * iy;
            let bb = ix + (gx + 1) * (iy + 1);
            let c = ix + 1 + (gx + 1) * (iy + 1);
            let d = ix + 1 + (gx + 1) * iy;
            b.tri(a, bb, d);
            b.tri(bb, c, d);
        }
    }
    b.geometry()
}

pub fn ring(inner: f32, outer: f32, theta_segs: u32, phi_segs: u32) -> Geometry {
    let mut b = Buf::default();
    let (ts, ps) = (theta_segs.max(3), phi_segs.max(1));
    let mut radius = inner;
    let step = (outer - inner) / ps as f32;
    for _ in 0..=ps {
        for i in 0..=ts {
            let seg = i as f32 / ts as f32 * TAU;
            let p = Vec3::new(radius * seg.cos(), radius * seg.sin(), 0.0);
            b.vertex(p, Vec3::Z, Vec2::new((p.x / outer + 1.0) / 2.0, (p.y / outer + 1.0) / 2.0));
        }
        radius += step;
    }
    for j in 0..ps {
        let level = j * (ts + 1);
        for i in 0..ts {
            let seg = i + level;
            let (a, bb, c, d) = (seg, seg + ts + 1, seg + ts + 2, seg + 1);
            b.tri(a, bb, d);
            b.tri(bb, c, d);
        }
    }
    b.geometry()
}

/// Rotate `points` (x = radius, y = height) around the Y axis.
pub fn lathe(points: &[Vec2], segments: u32) -> Geometry {
    let mut b = Buf::default();
    let n = points.len();
    let segments = segments.max(1);
    let mut init = vec![Vec3::ZERO; n];
    let mut prev = Vec3::ZERO;
    for j in 0..n.saturating_sub(1) + 1 {
        if j == 0 {
            let (dx, dy) = (points[1].x - points[0].x, points[1].y - points[0].y);
            let nrm = Vec3::new(dy, -dx, 0.0);
            prev = nrm;
            init[0] = nrm.normalize_or_zero();
        } else if j == n - 1 {
            init[j] = prev;
        } else {
            let (dx, dy) = (points[j + 1].x - points[j].x, points[j + 1].y - points[j].y);
            let nrm = Vec3::new(dy, -dx, 0.0);
            let cur = nrm;
            init[j] = (nrm + prev).normalize_or_zero();
            prev = cur;
        }
    }
    for i in 0..=segments {
        let phi = i as f32 / segments as f32 * TAU;
        let (s, c) = phi.sin_cos();
        for j in 0..n {
            let p = Vec3::new(points[j].x * s, points[j].y, points[j].x * c);
            let nr = Vec3::new(init[j].x * s, init[j].y, init[j].x * c);
            b.vertex(p, nr, Vec2::new(i as f32 / segments as f32, j as f32 / (n - 1) as f32));
        }
    }
    for i in 0..segments {
        for j in 0..(n - 1) as u32 {
            let base = j + i * n as u32;
            let (a, bb, c, d) = (base, base + n as u32, base + n as u32 + 1, base + 1);
            b.tri(a, bb, d);
            b.tri(c, d, bb);
        }
    }
    b.geometry()
}

/// three r186's CapsuleGeometry(radius, height, capSegments, radialSegments, 1).
pub fn capsule(radius: f32, length: f32, cap_segs: u32, radial_segs: u32) -> Geometry {
    let mut b = Buf::default();
    let height = length.max(0.0);
    let cap = cap_segs.max(1);
    let radial = radial_segs.max(3);
    let hsegs = 1u32;
    let half = height / 2.0;
    let cap_arc = (PI / 2.0) * radius;
    let total = 2.0 * cap_arc + height;
    let nv = cap * 2 + hsegs;
    let per_row = radial + 1;
    for iy in 0..=nv {
        let (profile_y, profile_r, ny, arc);
        if iy <= cap {
            let p = iy as f32 / cap as f32;
            let a = p * PI / 2.0;
            profile_y = -half - radius * a.cos();
            profile_r = radius * a.sin();
            ny = -radius * a.cos();
            arc = p * cap_arc;
        } else if iy <= cap + hsegs {
            let p = (iy - cap) as f32 / hsegs as f32;
            profile_y = -half + p * height;
            profile_r = radius;
            ny = 0.0;
            arc = cap_arc + p * height;
        } else {
            let p = (iy - cap - hsegs) as f32 / cap as f32;
            let a = p * PI / 2.0;
            profile_y = half + radius * a.sin();
            profile_r = radius * a.cos();
            ny = radius * a.sin();
            arc = cap_arc + height + p * cap_arc;
        }
        let v = (arc / total).clamp(0.0, 1.0);
        let u_off = if iy == 0 {
            0.5 / radial as f32
        } else if iy == nv {
            -0.5 / radial as f32
        } else {
            0.0
        };
        for ix in 0..=radial {
            let u = ix as f32 / radial as f32;
            let theta = u * TAU;
            let (s, c) = theta.sin_cos();
            b.vertex(
                Vec3::new(-profile_r * c, profile_y, profile_r * s),
                Vec3::new(-profile_r * c, ny, profile_r * s).normalize_or_zero(),
                Vec2::new(u + u_off, v),
            );
        }
        if iy > 0 {
            let prev = (iy - 1) * per_row;
            for ix in 0..radial {
                let (i1, i2, i3, i4) = (prev + ix, prev + ix + 1, iy * per_row + ix, iy * per_row + ix + 1);
                b.tri(i1, i2, i3);
                b.tri(i2, i4, i3);
            }
        }
    }
    b.geometry()
}

fn polyhedron(vertices: &[f32], indices: &[u32], radius: f32, detail: u32) -> Geometry {
    let mut buf: Vec<Vec3> = vec![];
    let get = |i: u32| Vec3::new(vertices[i as usize * 3], vertices[i as usize * 3 + 1], vertices[i as usize * 3 + 2]);
    for f in indices.chunks(3) {
        let (a, b, c) = (get(f[0]), get(f[1]), get(f[2]));
        let cols = detail + 1;
        let mut v: Vec<Vec<Vec3>> = vec![];
        for i in 0..=cols {
            let aj = a.lerp(c, i as f32 / cols as f32);
            let bj = b.lerp(c, i as f32 / cols as f32);
            let rows = cols - i;
            let mut row = vec![];
            for j in 0..=rows {
                if j == 0 && i == cols {
                    row.push(aj);
                } else {
                    row.push(aj.lerp(bj, j as f32 / rows as f32));
                }
            }
            v.push(row);
        }
        for i in 0..cols as usize {
            for j in 0..(2 * (cols as usize - i) - 1) {
                let k = j / 2;
                if j % 2 == 0 {
                    buf.extend([v[i][k + 1], v[i + 1][k], v[i][k]]);
                } else {
                    buf.extend([v[i][k + 1], v[i + 1][k + 1], v[i + 1][k]]);
                }
            }
        }
    }
    for p in buf.iter_mut() {
        *p = p.normalize() * radius;
    }
    let azimuth = |v: Vec3| v.z.atan2(-v.x);
    let inclination = |v: Vec3| (-v.y).atan2((v.x * v.x + v.z * v.z).sqrt());
    let mut uvs: Vec<Vec2> = buf
        .iter()
        .map(|v| Vec2::new(azimuth(*v) / TAU + 0.5, 1.0 - (inclination(*v) / PI + 0.5)))
        .collect();
    for (tri, uv) in buf.chunks(3).zip(uvs.chunks_mut(3)) {
        let centroid = (tri[0] + tri[1] + tri[2]) / 3.0;
        let azi = azimuth(centroid);
        for k in 0..3 {
            if azi < 0.0 && uv[k].x == 1.0 {
                uv[k].x -= 1.0;
            }
            if tri[k].x == 0.0 && tri[k].z == 0.0 {
                uv[k].x = azi / TAU + 0.5;
            }
        }
    }
    for uv in uvs.chunks_mut(3) {
        let (max, min) = (uv[0].x.max(uv[1].x).max(uv[2].x), uv[0].x.min(uv[1].x).min(uv[2].x));
        if max > 0.9 && min < 0.1 {
            for u in uv.iter_mut() {
                if u.x < 0.2 {
                    u.x += 1.0;
                }
            }
        }
    }
    let normals: Vec<Vec3> = if detail == 0 {
        buf.chunks(3).flat_map(|t| std::iter::repeat_n((t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero(), 3)).collect()
    } else {
        buf.iter().map(|p| p.normalize_or_zero()).collect()
    };
    Geometry::from_mesh_unindexed(&buf, &normals, &uvs)
}

pub fn octahedron(radius: f32, detail: u32) -> Geometry {
    let v = [1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0];
    let i = [0, 2, 4, 0, 4, 3, 0, 3, 5, 0, 5, 2, 1, 2, 5, 1, 5, 3, 1, 3, 4, 1, 4, 2];
    polyhedron(&v, &i, radius, detail)
}

pub fn icosahedron(radius: f32, detail: u32) -> Geometry {
    let t = (1.0 + 5.0f32.sqrt()) / 2.0;
    let v = [
        -1.0, t, 0.0, 1.0, t, 0.0, -1.0, -t, 0.0, 1.0, -t, 0.0, 0.0, -1.0, t, 0.0, 1.0, t, 0.0, -1.0, -t, 0.0, 1.0, -t, t, 0.0, -1.0, t, 0.0, 1.0, -t, 0.0, -1.0, -t, 0.0, 1.0,
    ];
    let i = [
        0, 11, 5, 0, 5, 1, 0, 1, 7, 0, 7, 10, 0, 10, 11, 1, 5, 9, 5, 11, 4, 11, 10, 2, 10, 7, 6, 7, 1, 8, 3, 9, 4, 3, 4, 2, 3, 2, 6, 3, 6, 8, 3, 8, 9, 4, 9, 5, 2, 4, 11, 6, 2, 10,
        8, 6, 7, 9, 8, 1,
    ];
    polyhedron(&v, &i, radius, detail)
}

fn positions_of(g: &Geometry) -> Vec<Vec3> {
    g.attribute("position").map(|a| a.data.chunks(3).map(|c| Vec3::new(c[0], c[1], c[2])).collect()).unwrap_or_default()
}

/// Edges between faces whose angle is more than `threshold_deg` (three's EdgesGeometry), as line segments.
pub fn edges(source: &Geometry, threshold_deg: f32) -> Geometry {
    let pos = positions_of(source);
    let idx: Vec<u32> = source.indices().unwrap_or_else(|| (0..pos.len() as u32).collect());
    let threshold_dot = threshold_deg.to_radians().cos();
    let key = |p: Vec3| ((p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64, (p.z * 1e4).round() as i64);
    struct Edge {
        a: Vec3,
        b: Vec3,
        normal: Vec3,
        open: bool,
    }
    let mut map: HashMap<((i64, i64, i64), (i64, i64, i64)), usize> = HashMap::new();
    let mut list: Vec<Edge> = vec![];
    let mut out: Vec<Vec3> = vec![];
    for tri in idx.chunks_exact(3) {
        let v = [pos[tri[0] as usize], pos[tri[1] as usize], pos[tri[2] as usize]];
        let n = (v[2] - v[1]).cross(v[0] - v[1]).normalize_or_zero();
        if n == Vec3::ZERO {
            continue;
        }
        for j in 0..3 {
            let (a, b) = (v[j], v[(j + 1) % 3]);
            let (ka, kb) = (key(a), key(b));
            let rev = (kb, ka);
            let fwd = (ka, kb);
            if let Some(&ri) = map.get(&rev) {
                if list[ri].open {
                    if n.dot(list[ri].normal) <= threshold_dot {
                        out.push(list[ri].a);
                        out.push(list[ri].b);
                    }
                    list[ri].open = false;
                }
            } else if !map.contains_key(&fwd) {
                map.insert(fwd, list.len());
                list.push(Edge { a, b, normal: n, open: true });
            }
        }
    }
    for e in list.iter().filter(|e| e.open) {
        out.push(e.a);
        out.push(e.b);
    }
    let g = Geometry::new(Topology::Lines);
    g.set_attribute("position", 3, out.iter().flat_map(|p| p.to_array()).collect(), false);
    g
}

/// Merge geometries (same attributes) into one, each with its transform baked in.
pub fn merge(parts: &[(&Geometry, Mat4)]) -> Geometry {
    let mut b = Buf::default();
    let mut topology = Topology::Triangles;
    for (g, m) in parts {
        topology = g.topology();
        let base = b.pos.len() as u32;
        let pos = positions_of(g);
        let nm = Mat3::from_mat4(*m).inverse().transpose();
        let nrm: Vec<Vec3> = g
            .attribute("normal")
            .map(|a| a.data.chunks(3).map(|c| (nm * Vec3::new(c[0], c[1], c[2])).normalize_or_zero()).collect())
            .unwrap_or_else(|| vec![Vec3::Z; pos.len()]);
        let uv: Vec<Vec2> =
            g.attribute("uv").map(|a| a.data.chunks(2).map(|c| Vec2::new(c[0], c[1])).collect()).unwrap_or_else(|| vec![Vec2::ZERO; pos.len()]);
        b.pos.extend(pos.iter().map(|p| m.transform_point3(*p)));
        b.nrm.extend(nrm);
        b.uv.extend(uv);
        match g.indices() {
            Some(i) => b.idx.extend(i.iter().map(|i| i + base)),
            None => b.idx.extend((0..pos.len() as u32).map(|i| i + base)),
        }
    }
    let out = Geometry::from_mesh(&b.pos, &b.nrm, &b.uv, b.idx);
    if topology != Topology::Triangles {
        out.0.lock().topology = topology;
    }
    out
}
