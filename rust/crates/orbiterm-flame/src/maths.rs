//! The pages' fire shader (fire.js) on the processor: the same noise, the same tongues, for a still picture and for the
//! full-screen flames (`orbiterm-ui-moments`). The graphics card runs `shader.wgsl`, the same lines.

use crate::Look;

fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn hash(x: f32, y: f32) -> f32 {
    let (mut px, mut py) = (fract(x * 123.34), fract(y * 456.21));
    let s = px * (px + 45.32) + py * (py + 45.32);
    px += s;
    py += s;
    fract(px * py)
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    mix(mix(hash(ix, iy), hash(ix + 1.0, iy), ux), mix(hash(ix, iy + 1.0), hash(ix + 1.0, iy + 1.0), ux), uy)
}

fn fbm(mut x: f32, mut y: f32) -> f32 {
    let (mut v, mut a) = (0.0, 0.5);
    for _ in 0..3 {
        v += a * noise(x, y);
        (x, y, a) = (x * 2.1 + 13.1, y * 2.1 + 13.1, a * 0.5);
    }
    v
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn tongues(qx: f32, qy: f32, d: f32, speed: f32, t: f32) -> f32 {
    let (px, py) = (qx + (qy * 0.8 - t * 6.0).sin() * 0.1, qy * 0.42 - t * speed);
    let bend = fbm(px * 0.7 + t * 0.5, py * 0.7 + t * 0.5) * 0.9;
    fbm(px + bend, py) * 1.5 - d - 0.05
}

/// How far a pixel is from the burning edges, 0 at one and 1 at its reach: `reach` is the bottom's, the sides' and the top's in
/// canvas pixels (0: that edge doesn't burn), `mound` 1 for a fire tallest in the middle of a canvas `res` wide.
pub fn distance(reach: [f32; 3], mound: f32, res: (f32, f32), x: f32, y: f32) -> f32 {
    let mut d: f32 = 9.0;
    if reach[0] > 0.0 {
        let hump = mix(1.0, (3.14159 * x / res.0).sin().max(0.0).powf(0.7).max(0.001), mound);
        d = d.min(y / (reach[0] * hump));
    }
    if reach[1] > 0.0 {
        d = d.min(x.min(res.0 - x) / reach[1]);
    }
    if reach[2] > 0.0 {
        d = d.min((res.1 - y) / reach[2]);
    }
    d
}

/// One pixel, premultiplied RGBA 0 to 1. `x`, `y`: canvas pixels from the lower left; `d`: [`distance`]; `k`: how far it has
/// caught; `t`: the noise's clock in seconds; `scale`: the size of the tongues in canvas pixels; `embers`: from the look.
pub fn pixel(look: &Look, x: f32, y: f32, d: f32, k: f32, t: f32, scale: f32) -> [f32; 4] {
    if d > 1.5 {
        return [0.0; 4];
    }
    let pal = &look.pal;
    let mix3 = |a: [f32; 3], b: [f32; 3], k: f32| [mix(a[0], b[0], k), mix(a[1], b[1], k), mix(a[2], b[2], k)];
    let (qx, qy, fade) = (x / scale, y / scale, (1.0 - k) * 0.9);
    let back = tongues(qx, qy, d, 2.7, t) - fade;
    let front = tongues(qx * 1.3 + 7.3, qy * 1.3 + 7.3, d * 1.5, 3.5, t) - fade;
    let (behind, before) = (smooth(0.0, 0.06, back), smooth(0.0, 0.06, front));
    let mut c = mix3(pal[0], pal[1], smooth(0.0, 0.45, back));
    c = mix3(c, mix3(pal[2], pal[3], smooth(0.05, 0.5, front)), before);
    let mut a = (behind * 0.9).max(before);
    let base = smooth(0.22, 0.0, d) * k;
    c = mix3(c, pal[4], base * (1.0 - before) * 0.6);
    a = a.max(base * 0.75);
    let (cx, cy) = (x / (scale * 0.85), (y - t * scale * 2.4) / (scale * 0.85));
    let (ix, iy) = (cx.floor(), cy.floor());
    let (ox, oy) = (hash(ix + 3.1, iy + 3.1) - 0.5, hash(ix + 7.7, iy + 7.7) - 0.5);
    let far = ((cx - ix - 0.5 + ox * 0.6).powi(2) + (cy - iy - 0.5 + oy * 0.6).powi(2)).sqrt();
    let step = if hash(ix, iy) >= 1.0 - look.embers { 1.0 } else { 0.0 };
    let ember = step * smooth(0.13, 0.0, far) * (1.5 - d).clamp(0.0, 1.0) * k;
    c = mix3(c, pal[5], ember);
    a = a.max(ember) * k;
    [c[0] * a, c[1] * a, c[2] * a, a]
}

/// One frame of a fire that has fully caught, on a `w` by `h` canvas (1 pixel = 1 card pixel): fire.js `still`.
pub fn still(w: u32, h: u32, reach: f32, scale: f32, look: &Look, t: f32, mound: bool, dress: crate::Dress) -> image::RgbaImage {
    let reach = reach * look.tall;
    let mut out = image::RgbaImage::new(w, h);
    for (x, y, p) in out.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32 + 0.5, (h - y) as f32 - 0.5);
        let d = distance([reach, 0.0, 0.0], if mound { 1.0 } else { 0.0 }, (w as f32, h as f32), fx, fy);
        let keep = dress.keep(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32);
        let v = pixel(look, fx, fy, d, 1.0, t, scale).map(|c| c * keep);
        // Straight alpha, as a picture file holds it.
        let a = v[3];
        p.0 = if a > 0.0 { [v[0] / a, v[1] / a, v[2] / a, a].map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8) } else { [0; 4] };
    }
    out
}

impl crate::Dress {
    /// What of a pixel is left: `x`, `y` from the upper left of a canvas `w` by `h` (the shader's last lines).
    pub fn keep(&self, x: f32, y: f32, w: f32, h: f32) -> f32 {
        let mut keep = self.opacity;
        if self.mask > 0.0 {
            keep *= (y / h / self.mask).clamp(0.0, 1.0);
        }
        if self.gap > 0.0 && ((x / self.gap / 6.0).fract() > 5.0 / 6.0 || (y / self.gap / 8.0).fract() > 7.0 / 8.0) {
            return 0.0;
        }
        if self.radius > 0.0 {
            let (ex, ey) = ((x - w / 2.0).abs() - (w / 2.0 - self.radius), (y - h / 2.0).abs() - (h / 2.0 - self.radius));
            let outside = ex.max(0.0).hypot(ey.max(0.0)) + ex.max(ey).min(0.0) - self.radius;
            keep *= (0.5 - outside).clamp(0.0, 1.0);
        }
        keep
    }
}
