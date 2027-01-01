//! The animation curves as tracks of moves and turns.
use super::*;

pub(super) fn generate_tracks(model: &RawModel, id: f64, attr: &str, cn: &CurveNode, objs: &[Obj], by_id: &HashMap<Id, usize>) -> Vec<Track> {
    let obj = by_id.get(&id_key(id)).map(|&i| &objs[i]).filter(|o| o.reached);
    let matrix = obj.map_or(IDENT, |o| o.matrix);
    let order = obj.and_then(|o| o.td.order).unwrap_or(Order::Xyz);
    let (initial_pos, _, initial_scale) = decompose(&matrix);
    let name = &model.name;
    let vec = |k: &str| model.props.get(k).and_then(|p| p.vec);

    let mut tracks = Vec::new();
    match attr {
        "T" => tracks.extend(vector_track(name, cn, initial_pos, TrackKind::Position)),
        "R" => tracks.extend(rotation_track(name, cn, vec("PreRotation"), vec("PostRotation"), order)),
        "S" => tracks.extend(vector_track(name, cn, initial_scale, TrackKind::Scale)),
        _ => {}
    }
    tracks
}

/// All axes' times merged, sorted, without duplicates.
pub(super) fn times_for_all_axes(cn: &CurveNode) -> Vec<f64> {
    let mut times: Vec<f64> = Vec::new();
    for c in [&cn.x, &cn.y, &cn.z].into_iter().flatten() {
        times.extend_from_slice(&c.times);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    times.dedup_by(|b, a| *a == *b);
    times
}

pub(super) fn vector_track(name: &str, cn: &CurveNode, initial: [f64; 3], kind: TrackKind) -> Option<Track> {
    let times = times_for_all_axes(cn);
    let axes = [&cn.x, &cn.y, &cn.z];
    // first index of each time, per axis
    let lookups: Vec<Option<HashMap<u64, usize>>> = axes
        .iter()
        .map(|c| {
            c.as_ref().map(|c| {
                let mut m = HashMap::new();
                for (i, t) in c.times.iter().enumerate() {
                    m.entry(if *t == 0.0 { 0.0f64.to_bits() } else { t.to_bits() }).or_insert(i);
                }
                m
            })
        })
        .collect();
    let mut prev = initial;
    let mut idx = [None::<usize>; 3];
    let mut values = Vec::with_capacity(times.len() * 3);
    for &t in &times {
        let key = if t == 0.0 { 0.0f64.to_bits() } else { t.to_bits() };
        for a in 0..3 {
            if let Some(l) = &lookups[a] {
                idx[a] = l.get(&key).copied();
            }
            if let Some(i) = idx[a] {
                if let Some(v) = axes[a].as_ref().and_then(|c| c.values.get(i)) {
                    prev[a] = *v;
                }
            }
            values.push(prev[a] as f32);
        }
    }
    if times.is_empty() {
        return None;
    }
    Some(Track { node: name.to_string(), kind, times: times.iter().map(|&t| t as f32).collect(), values })
}

/// Euler curves with big jumps (180 degrees or more between keys) get extra keys so the quaternions follow the path.
pub(super) fn interpolate_rotations(cx: &Curve, cy: &Curve, cz: &Curve, order: Order) -> (Vec<f64>, Vec<f64>) {
    let mut times = Vec::new();
    let mut values = Vec::new();
    let get = |v: &Vec<f64>, i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    if cx.times.is_empty() {
        return (times, values);
    }
    times.push(cx.times[0]);
    values.push(get(&cx.values, 0) * DEG);
    values.push(get(&cy.values, 0) * DEG);
    values.push(get(&cz.values, 0) * DEG);

    for i in 1..cx.values.len() {
        let init = [get(&cx.values, i - 1), get(&cy.values, i - 1), get(&cz.values, i - 1)];
        if init.iter().any(|v| v.is_nan()) {
            continue;
        }
        let cur = [get(&cx.values, i), get(&cy.values, i), get(&cz.values, i)];
        if cur.iter().any(|v| v.is_nan()) {
            continue;
        }
        let span = [(cur[0] - init[0]).abs(), (cur[1] - init[1]).abs(), (cur[2] - init[2]).abs()];
        if span[0] >= 180.0 || span[1] >= 180.0 || span[2] >= 180.0 {
            let max_span = span[0].max(span[1]).max(span[2]);
            let n = max_span / 180.0;
            let q1 = quat_from_euler(deg3(init), order);
            let mut q2 = quat_from_euler(deg3(cur), order);
            if quat_dot(q1, q2) != 0.0 {
                q2 = [-q2[0], -q2[1], -q2[2], -q2[3]];
            }
            let t0 = get(&cx.times, i - 1);
            let span_t = get(&cx.times, i) - t0;
            let mut t = 0.0;
            while t < 1.0 {
                let q = quat_slerp(q1, q2, t);
                times.push(t0 + t * span_t);
                let e = euler_from_matrix(&compose([0.0; 3], q, [1.0; 3]), order);
                values.extend_from_slice(&e);
                t += 1.0 / n;
            }
        } else {
            times.push(get(&cx.times, i));
            values.push(cur[0] * DEG);
            values.push(cur[1] * DEG);
            values.push(cur[2] * DEG);
        }
    }
    (times, values)
}

pub(super) fn rotation_track(name: &str, cn: &CurveNode, pre: Option<[f64; 3]>, post: Option<[f64; 3]>, order: Order) -> Option<Track> {
    let (Some(cx), Some(cy), Some(cz)) = (&cn.x, &cn.y, &cn.z) else { return None };
    let (times, values) = interpolate_rotations(cx, cy, cz, order);
    let pre_q = pre.map(|v| quat_from_euler(deg3(v), order));
    let post_q = post.map(|v| {
        let q = quat_from_euler(deg3(v), order);
        [-q[0], -q[1], -q[2], q[3]]
    });
    let mut out: Vec<f64> = Vec::with_capacity(values.len() / 3 * 4);
    for i in (0..values.len()).step_by(3) {
        let mut q = quat_from_euler([values[i], values[i + 1], values[i + 2]], order);
        if let Some(p) = pre_q {
            q = quat_mul(p, q);
        }
        if let Some(p) = post_q {
            q = quat_mul(q, p);
        }
        if i > 2 {
            let k = (i - 3) / 3 * 4;
            let prev = [out[k], out[k + 1], out[k + 2], out[k + 3]];
            if quat_dot(prev, q) < 0.0 {
                q = [-q[0], -q[1], -q[2], -q[3]];
            }
        }
        out.extend_from_slice(&q);
    }
    if times.is_empty() {
        return None;
    }
    Some(Track {
        node: name.to_string(),
        kind: TrackKind::Quaternion,
        times: times.iter().map(|&t| t as f32).collect(),
        values: out.iter().map(|&v| v as f32).collect(),
    })
}
