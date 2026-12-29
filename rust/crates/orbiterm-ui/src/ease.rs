//! CSS's easing for what is animated by hand. In a keyframe animation the curve runs between each two of its places, not over
//! all of it.

/// `cubic-bezier(x1, y1, x2, y2)` at time `t` (0..1).
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0.0 || t >= 1.0 {
        return t.clamp(0.0, 1.0);
    }
    let at = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

/// `ease`, what a transition without a curve of its own has.
pub fn ease(t: f32) -> f32 {
    bezier(0.25, 0.1, 0.25, 1.0, t)
}

pub fn ease_in(t: f32) -> f32 {
    bezier(0.42, 0.0, 1.0, 1.0, t)
}

pub fn ease_out(t: f32) -> f32 {
    bezier(0.0, 0.0, 0.58, 1.0, t)
}

pub fn ease_in_out(t: f32) -> f32 {
    bezier(0.42, 0.0, 0.58, 1.0, t)
}

/// The pages' own way to come to rest (`--bd-ease`, `--sl-ease`, …): fast, then slowly in.
pub fn rest(t: f32) -> f32 {
    bezier(0.22, 1.0, 0.36, 1.0, t)
}

/// Their spring without a bounce (`--bd-spring`, `--nf-spring`, …): SwiftUI's `.smooth` as a css `linear(…)`.
pub fn spring(t: f32) -> f32 {
    const PLACES: [f32; 25] = [0.0, 0.049, 0.157, 0.285, 0.411, 0.525, 0.624, 0.706, 0.772, 0.825, 0.866, 0.899, 0.924, 0.943, 0.957, 0.968, 0.976, 0.982, 0.987, 0.99, 0.993, 0.995, 0.996, 0.997, 1.0];
    let at = t.clamp(0.0, 1.0) * 24.0;
    let i = (at as usize).min(23);
    PLACES[i] + (PLACES[i + 1] - PLACES[i]) * (at - i as f32)
}

/// `steps(n)`.
pub fn stairs(n: f32) -> impl Fn(f32) -> f32 {
    move |t| ((t * n).floor() / n).min(1.0)
}

/// The two places `p` lies between, and how far from the first to the second.
fn between<T: Copy>(places: &[(f32, T)], ease: impl Fn(f32) -> f32, p: f32) -> Option<(T, T, f32)> {
    let after = places.iter().position(|x| x.0 >= p).unwrap_or(places.len().saturating_sub(1));
    let (a, b) = (places.get(after.saturating_sub(1))?, places.get(after)?);
    let k = if b.0 <= a.0 || p >= b.0 { 1.0 } else { ease(((p - a.0) / (b.0 - a.0)).max(0.0)) };
    Some((a.1, b.1, k))
}

/// Where an animation is `p` of the way through its places (part of the way, values), each two of them joined by `ease`.
pub fn frames<const N: usize>(places: &[(f32, [f32; N])], ease: impl Fn(f32) -> f32, p: f32) -> [f32; N] {
    between(places, ease, p).map_or([0.0; N], |(a, b, k)| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k))
}

/// The same for one value.
pub fn track(places: &[(f32, f32)], ease: impl Fn(f32) -> f32, p: f32) -> f32 {
    between(places, ease, p).map_or(0.0, |(a, b, k)| a + (b - a) * k)
}

/// The same, straight from place to place.
pub fn along(places: &[(f32, f32)], p: f32) -> f32 {
    track(places, |t| t, p)
}
