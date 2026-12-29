//! Matrices, angles and turns, in the order FBX applies them.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Order {
    Xyz,
    Yxz,
    Zxy,
    Zyx,
    Yzx,
    Xzy,
}

pub(super) fn euler_order(v: Option<f64>) -> Order {
    let n = v.unwrap_or(0.0);
    let n = if n == 0.0 || n.is_nan() { 0 } else { n as i64 };
    match n {
        0 | 6 => Order::Zyx,
        1 => Order::Yzx,
        2 => Order::Xzy,
        3 => Order::Zxy,
        4 => Order::Yxz,
        5 => Order::Xyz,
        _ => Order::Xyz,
    }
}

#[derive(Clone, Default)]
pub(super) struct TransformData {
    pub(super) inherit: i64,
    pub(super) order: Option<Order>,
    pub(super) translation: Option<[f64; 3]>,
    pub(super) pre: Option<[f64; 3]>,
    pub(super) rot: Option<[f64; 3]>,
    pub(super) post: Option<[f64; 3]>,
    pub(super) scale: Option<[f64; 3]>,
    pub(super) scaling_offset: Option<[f64; 3]>,
    pub(super) scaling_pivot: Option<[f64; 3]>,
    pub(super) rotation_offset: Option<[f64; 3]>,
    pub(super) rotation_pivot: Option<[f64; 3]>,
}

pub(super) fn transform_data(props: &HashMap<String, PVal>) -> TransformData {
    let vec = |k: &str| props.get(k).and_then(|p| p.vec);
    TransformData {
        inherit: props.get("InheritType").and_then(|p| p.num).map_or(0, |n| if n.is_nan() { 0 } else { n as i64 }),
        order: Some(props.get("RotationOrder").map_or(Order::Zyx, |p| euler_order(p.num))),
        translation: vec("Lcl_Translation"),
        pre: vec("PreRotation"),
        rot: vec("Lcl_Rotation"),
        post: vec("PostRotation"),
        scale: vec("Lcl_Scaling"),
        scaling_offset: vec("ScalingOffset"),
        scaling_pivot: vec("ScalingPivot"),
        rotation_offset: vec("RotationOffset"),
        rotation_pivot: vec("RotationPivot"),
    }
}

pub(super) type M = [f64; 16];

pub(super) const IDENT: M = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

pub(super) const DEG: f64 = std::f64::consts::PI / 180.0;

pub(super) fn mul(a: &M, b: &M) -> M {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

/// All zeros when the matrix cannot be inverted.
pub(super) fn invert(m: &M) -> M {
    let a = |r: usize, c: usize| m[c * 4 + r];
    let mut cof = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            let mut s = [[0.0; 3]; 3];
            let mut ri = 0;
            for rr in (0..4).filter(|&x| x != r) {
                let mut ci = 0;
                for cc in (0..4).filter(|&x| x != c) {
                    s[ri][ci] = a(rr, cc);
                    ci += 1;
                }
                ri += 1;
            }
            let d = s[0][0] * (s[1][1] * s[2][2] - s[1][2] * s[2][1]) - s[0][1] * (s[1][0] * s[2][2] - s[1][2] * s[2][0])
                + s[0][2] * (s[1][0] * s[2][1] - s[1][1] * s[2][0]);
            cof[r * 4 + c] = if (r + c) % 2 == 0 { d } else { -d };
        }
    }
    let det: f64 = (0..4).map(|c| a(0, c) * cof[c]).sum();
    if det == 0.0 {
        return [0.0; 16];
    }
    let mut o = [0.0; 16];
    for i in 0..16 {
        o[i] = cof[i] / det;
    }
    o
}

pub(super) fn translation(v: [f64; 3]) -> M {
    let mut m = IDENT;
    m[12] = v[0];
    m[13] = v[1];
    m[14] = v[2];
    m
}

pub(super) fn scaling(v: [f64; 3]) -> M {
    let mut m = IDENT;
    m[0] = v[0];
    m[5] = v[1];
    m[10] = v[2];
    m
}

pub(super) fn col_len(m: &M, c: usize) -> f64 {
    (m[c * 4] * m[c * 4] + m[c * 4 + 1] * m[c * 4 + 1] + m[c * 4 + 2] * m[c * 4 + 2]).sqrt()
}

pub(super) fn extract_rotation(m: &M) -> M {
    let mut o = IDENT;
    for c in 0..3 {
        let s = 1.0 / col_len(m, c);
        for r in 0..3 {
            o[c * 4 + r] = m[c * 4 + r] * s;
        }
    }
    o
}

pub(super) fn rotation_from_euler(e: [f64; 3], order: Order) -> M {
    let (a, b) = (e[0].cos(), e[0].sin());
    let (c, d) = (e[1].cos(), e[1].sin());
    let (ee, f) = (e[2].cos(), e[2].sin());
    let mut t = IDENT;
    match order {
        Order::Xyz => {
            let (ae, af, be, bf) = (a * ee, a * f, b * ee, b * f);
            t[0] = c * ee;
            t[4] = -c * f;
            t[8] = d;
            t[1] = af + be * d;
            t[5] = ae - bf * d;
            t[9] = -b * c;
            t[2] = bf - ae * d;
            t[6] = be + af * d;
            t[10] = a * c;
        }
        Order::Yxz => {
            let (ce, cf, de, df) = (c * ee, c * f, d * ee, d * f);
            t[0] = ce + df * b;
            t[4] = de * b - cf;
            t[8] = a * d;
            t[1] = a * f;
            t[5] = a * ee;
            t[9] = -b;
            t[2] = cf * b - de;
            t[6] = df + ce * b;
            t[10] = a * c;
        }
        Order::Zxy => {
            let (ce, cf, de, df) = (c * ee, c * f, d * ee, d * f);
            t[0] = ce - df * b;
            t[4] = -a * f;
            t[8] = de + cf * b;
            t[1] = cf + de * b;
            t[5] = a * ee;
            t[9] = df - ce * b;
            t[2] = -a * d;
            t[6] = b;
            t[10] = a * c;
        }
        Order::Zyx => {
            let (ae, af, be, bf) = (a * ee, a * f, b * ee, b * f);
            t[0] = c * ee;
            t[4] = be * d - af;
            t[8] = ae * d + bf;
            t[1] = c * f;
            t[5] = bf * d + ae;
            t[9] = af * d - be;
            t[2] = -d;
            t[6] = b * c;
            t[10] = a * c;
        }
        Order::Yzx => {
            let (ac, ad, bc, bd) = (a * c, a * d, b * c, b * d);
            t[0] = c * ee;
            t[4] = bd - ac * f;
            t[8] = bc * f + ad;
            t[1] = f;
            t[5] = a * ee;
            t[9] = -b * ee;
            t[2] = -d * ee;
            t[6] = ad * f + bc;
            t[10] = ac - bd * f;
        }
        Order::Xzy => {
            let (ac, ad, bc, bd) = (a * c, a * d, b * c, b * d);
            t[0] = c * ee;
            t[4] = -f;
            t[8] = d * ee;
            t[1] = ac * f + bd;
            t[5] = a * ee;
            t[9] = ad * f - bc;
            t[2] = bc * f - ad;
            t[6] = b * ee;
            t[10] = bd * f + ac;
        }
    }
    t
}

pub(super) fn euler_from_matrix(m: &M, order: Order) -> [f64; 3] {
    let (m11, m12, m13) = (m[0], m[4], m[8]);
    let (m21, m22, m23) = (m[1], m[5], m[9]);
    let (m31, m32, m33) = (m[2], m[6], m[10]);
    let cl = |v: f64| v.clamp(-1.0, 1.0);
    let lim = 0.9999999;
    let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
    match order {
        Order::Xyz => {
            y = cl(m13).asin();
            if m13.abs() < lim {
                x = (-m23).atan2(m33);
                z = (-m12).atan2(m11);
            } else {
                x = m32.atan2(m22);
            }
        }
        Order::Yxz => {
            x = (-cl(m23)).asin();
            if m23.abs() < lim {
                y = m13.atan2(m33);
                z = m21.atan2(m22);
            } else {
                y = (-m31).atan2(m11);
            }
        }
        Order::Zxy => {
            x = cl(m32).asin();
            if m32.abs() < lim {
                y = (-m31).atan2(m33);
                z = (-m12).atan2(m22);
            } else {
                z = m21.atan2(m11);
            }
        }
        Order::Zyx => {
            y = (-cl(m31)).asin();
            if m31.abs() < lim {
                x = m32.atan2(m33);
                z = m21.atan2(m11);
            } else {
                z = (-m12).atan2(m22);
            }
        }
        Order::Yzx => {
            z = cl(m21).asin();
            if m21.abs() < lim {
                x = (-m23).atan2(m22);
                y = (-m31).atan2(m11);
            } else {
                y = m13.atan2(m33);
            }
        }
        Order::Xzy => {
            z = (-cl(m12)).asin();
            if m12.abs() < lim {
                x = m32.atan2(m22);
                y = m13.atan2(m11);
            } else {
                x = (-m23).atan2(m33);
            }
        }
    }
    [x, y, z]
}

pub(super) fn quat_from_euler(e: [f64; 3], order: Order) -> Q {
    let (c1, c2, c3) = ((e[0] / 2.0).cos(), (e[1] / 2.0).cos(), (e[2] / 2.0).cos());
    let (s1, s2, s3) = ((e[0] / 2.0).sin(), (e[1] / 2.0).sin(), (e[2] / 2.0).sin());
    match order {
        Order::Xyz => [s1 * c2 * c3 + c1 * s2 * s3, c1 * s2 * c3 - s1 * c2 * s3, c1 * c2 * s3 + s1 * s2 * c3, c1 * c2 * c3 - s1 * s2 * s3],
        Order::Yxz => [s1 * c2 * c3 + c1 * s2 * s3, c1 * s2 * c3 - s1 * c2 * s3, c1 * c2 * s3 - s1 * s2 * c3, c1 * c2 * c3 + s1 * s2 * s3],
        Order::Zxy => [s1 * c2 * c3 - c1 * s2 * s3, c1 * s2 * c3 + s1 * c2 * s3, c1 * c2 * s3 + s1 * s2 * c3, c1 * c2 * c3 - s1 * s2 * s3],
        Order::Zyx => [s1 * c2 * c3 - c1 * s2 * s3, c1 * s2 * c3 + s1 * c2 * s3, c1 * c2 * s3 - s1 * s2 * c3, c1 * c2 * c3 + s1 * s2 * s3],
        Order::Yzx => [s1 * c2 * c3 + c1 * s2 * s3, c1 * s2 * c3 + s1 * c2 * s3, c1 * c2 * s3 - s1 * s2 * c3, c1 * c2 * c3 - s1 * s2 * s3],
        Order::Xzy => [s1 * c2 * c3 - c1 * s2 * s3, c1 * s2 * c3 - s1 * c2 * s3, c1 * c2 * s3 + s1 * s2 * c3, c1 * c2 * c3 + s1 * s2 * s3],
    }
}

pub(super) fn quat_mul(a: Q, b: Q) -> Q {
    let (ax, ay, az, aw) = (a[0], a[1], a[2], a[3]);
    let (bx, by, bz, bw) = (b[0], b[1], b[2], b[3]);
    [
        ax * bw + aw * bx + ay * bz - az * by,
        ay * bw + aw * by + az * bx - ax * bz,
        az * bw + aw * bz + ax * by - ay * bx,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

pub(super) fn quat_dot(a: Q, b: Q) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

pub(super) fn quat_slerp(a: Q, qb: Q, t: f64) -> Q {
    if t == 0.0 {
        return a;
    }
    if t == 1.0 {
        return qb;
    }
    let mut cos_half = quat_dot(a, qb);
    let mut r = qb;
    if cos_half < 0.0 {
        r = [-qb[0], -qb[1], -qb[2], -qb[3]];
        cos_half = -cos_half;
    }
    if cos_half >= 1.0 {
        return a;
    }
    let sqr_sin = 1.0 - cos_half * cos_half;
    if sqr_sin <= f64::EPSILON {
        let s = 1.0 - t;
        let mut o = [0.0; 4];
        for i in 0..4 {
            o[i] = s * a[i] + t * r[i];
        }
        let l = quat_dot(o, o).sqrt();
        return if l == 0.0 { [0.0, 0.0, 0.0, 1.0] } else { [o[0] / l, o[1] / l, o[2] / l, o[3] / l] };
    }
    let sin_half = sqr_sin.sqrt();
    let half = sin_half.atan2(cos_half);
    let ra = ((1.0 - t) * half).sin() / sin_half;
    let rb = (t * half).sin() / sin_half;
    let mut o = [0.0; 4];
    for i in 0..4 {
        o[i] = a[i] * ra + r[i] * rb;
    }
    o
}

pub(super) fn compose(p: [f64; 3], q: Q, s: [f64; 3]) -> M {
    let [x, y, z, w] = q;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    [
        (1.0 - (yy + zz)) * s[0],
        (xy + wz) * s[0],
        (xz - wy) * s[0],
        0.0,
        (xy - wz) * s[1],
        (1.0 - (xx + zz)) * s[1],
        (yz + wx) * s[1],
        0.0,
        (xz + wy) * s[2],
        (yz - wx) * s[2],
        (1.0 - (xx + yy)) * s[2],
        0.0,
        p[0],
        p[1],
        p[2],
        1.0,
    ]
}

pub(super) fn quat_from_matrix(m: &M) -> Q {
    let (m11, m12, m13) = (m[0], m[4], m[8]);
    let (m21, m22, m23) = (m[1], m[5], m[9]);
    let (m31, m32, m33) = (m[2], m[6], m[10]);
    let trace = m11 + m22 + m33;
    if trace > 0.0 {
        let s = 0.5 / (trace + 1.0).sqrt();
        [(m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s]
    } else if m11 > m22 && m11 > m33 {
        let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
        [0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s]
    } else if m22 > m33 {
        let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
        [(m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s]
    } else {
        let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
        [(m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s]
    }
}

/// Position, rotation and scale of a matrix.
pub(super) fn decompose(m: &M) -> ([f64; 3], Q, [f64; 3]) {
    let (mut sx, sy, sz) = (col_len(m, 0), col_len(m, 1), col_len(m, 2));
    let det = m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2]) + m[8] * (m[1] * m[6] - m[5] * m[2]);
    if det < 0.0 {
        sx = -sx;
    }
    let mut r = *m;
    for i in 0..3 {
        r[i] /= sx;
        r[4 + i] /= sy;
        r[8 + i] /= sz;
    }
    ([m[12], m[13], m[14]], quat_from_matrix(&r), [sx, sy, sz])
}

pub(super) fn deg3(v: [f64; 3]) -> [f64; 3] {
    [v[0] * DEG, v[1] * DEG, v[2] * DEG]
}

/// The local matrix FBX asks for, given the parent's local and world matrices.
pub(super) fn generate_transform(td: &TransformData, parent_local: &M, parent_world: &M) -> M {
    let order = td.order.unwrap_or(Order::Xyz);
    let t_m = td.translation.map_or(IDENT, translation);
    let pre_m = td.pre.map_or(IDENT, |v| rotation_from_euler(deg3(v), order));
    let rot_m = td.rot.map_or(IDENT, |v| rotation_from_euler(deg3(v), order));
    let post_m = td.post.map_or(IDENT, |v| invert(&rotation_from_euler(deg3(v), order)));
    let scale_m = td.scale.map_or(IDENT, scaling);
    let scaling_offset = td.scaling_offset.map_or(IDENT, translation);
    let scaling_pivot = td.scaling_pivot.map_or(IDENT, translation);
    let rotation_offset = td.rotation_offset.map_or(IDENT, translation);
    let rotation_pivot = td.rotation_pivot.map_or(IDENT, translation);

    let (parent_lx, parent_gx) = (*parent_local, *parent_world);

    let llrm = mul(&mul(&pre_m, &rot_m), &post_m);
    let parent_grm = extract_rotation(&parent_gx);
    let mut parent_tm = IDENT;
    parent_tm[12..15].copy_from_slice(&parent_gx[12..15]);
    let parent_grsm = mul(&invert(&parent_tm), &parent_gx);
    let parent_gsm = mul(&invert(&parent_grm), &parent_grsm);

    let global_rs = match td.inherit {
        0 => mul(&mul(&mul(&parent_grm, &llrm), &parent_gsm), &scale_m),
        1 => mul(&mul(&mul(&parent_grm, &parent_gsm), &llrm), &scale_m),
        _ => {
            let parent_lsm = scaling([col_len(&parent_lx, 0), col_len(&parent_lx, 1), col_len(&parent_lx, 2)]);
            let gsm_no_local = mul(&parent_gsm, &invert(&parent_lsm));
            mul(&mul(&mul(&parent_grm, &llrm), &gsm_no_local), &scale_m)
        }
    };

    let mut l = translation([0.0; 3]);
    for part in [&t_m, &rotation_offset, &rotation_pivot, &pre_m, &rot_m, &post_m, &invert(&rotation_pivot), &scaling_offset, &scaling_pivot, &scale_m, &invert(&scaling_pivot)] {
        l = mul(&l, part);
    }
    let mut local_t = IDENT;
    local_t[12..15].copy_from_slice(&l[12..15]);
    let global_translation = mul(&parent_gx, &local_t);
    let mut global_t = IDENT;
    global_t[12..15].copy_from_slice(&global_translation[12..15]);

    let transform = mul(&global_t, &global_rs);
    mul(&invert(&parent_gx), &transform)
}
