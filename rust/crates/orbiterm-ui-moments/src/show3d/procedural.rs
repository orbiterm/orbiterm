//! The soft round pictures the flipbook sprites use besides the exhaust atlases: glow, core and the cold-gas jet (white, all in alpha).

fn radial(size: usize, stops: &[(f64, f64)]) -> Vec<u8> {
    let mut out = vec![0u8; size * size * 4];
    let half = size as f64 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f64 + 0.5 - half, y as f64 + 0.5 - half);
            let t = dx.hypot(dy) / half;
            let a = if t >= stops[stops.len() - 1].0 {
                stops[stops.len() - 1].1
            } else {
                let i = stops.iter().position(|s| s.0 > t).unwrap_or(stops.len() - 1);
                let (s0, s1) = (stops[i.saturating_sub(1)], stops[i]);
                if s1.0 == s0.0 { s1.1 } else { s0.1 + (s1.1 - s0.1) * (t - s0.0) / (s1.0 - s0.0) }
            };
            let a8 = (a * 255.0).round() as u8;
            let o = (y * size + x) * 4;
            let c = if a8 == 0 { 0 } else { 255 };
            out[o..o + 4].copy_from_slice(&[c, c, c, a8]);
        }
    }
    out
}

/// 256 x 256.
pub fn glow() -> Vec<u8> {
    radial(256, &[(0.0, 1.0), (0.08, 0.75), (0.2, 0.3), (0.4, 0.07), (0.6, 0.015), (0.8, 0.002), (1.0, 0.0)])
}

/// 256 x 256.
pub fn core() -> Vec<u8> {
    radial(256, &[(0.0, 1.0), (0.15, 1.0), (0.3, 0.35), (0.5, 0.05), (1.0, 0.0)])
}

/// 128 x 128: the nozzle at the bottom centre, +y up, half angle about 30 degrees.
pub fn jet() -> Vec<u8> {
    let s = 128usize;
    let mut out = vec![0u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let v = (s - 1 - y) as f64 / (s - 1) as f64;
            let xx = x as f64 / (s - 1) as f64 - 0.5;
            let sig = 0.03 + 0.32 * v;
            let a = (1.0 - v).powi(2) * (-(xx * xx) / (2.0 * sig * sig * 0.5)).exp() * (0.4 + 0.6 * (v * 12.0).min(1.0));
            let o = (y * s + x) * 4;
            out[o..o + 4].copy_from_slice(&[255, 255, 255, (255.0 * a.min(1.0)).round() as u8]);
        }
    }
    out
}
