//! Small helpers every part uses: easing, the seeded random numbers, colour conversions and the fonts.
use orbiterm_gpu::canvas::{Font, Paint};
use orbiterm_gpu::scene::Color;

pub const TAU: f32 = std::f32::consts::TAU;

pub fn clamp(v: f32, a: f32, b: f32) -> f32 {
    v.max(a).min(b)
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}
/// Frame-rate independent smoothing factor for `x += (target - x) * damp(rate, dt)`.
pub fn damp(rate: f32, dt: f32) -> f32 {
    1.0 - (-rate * dt).exp()
}

/// Deterministic random numbers so the backdrop looks the same on every load (mulberry32).
#[derive(Clone)]
pub struct Rng(u32);

impl Rng {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let s = self.0;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64 / 4294967296.0) as f32
    }
}
pub fn rng(seed: i32) -> Rng {
    Rng(seed as u32)
}

/// An sRGB colour as bytes, as three's `getHex()` gives it.
pub type Rgb8 = [u8; 3];

pub fn to_rgb8(c: Color) -> Rgb8 {
    let [r, g, b] = c.to_srgb();
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [q(r), q(g), q(b)]
}
pub fn hex8(hex: u32) -> Rgb8 {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}
/// A canvas paint from bytes and an alpha.
pub fn paint8(c: Rgb8, a: f32) -> Paint {
    Paint::Color(c, a)
}
/// A canvas paint from a colour of the scene (`rgba(c, a)` of theme.js).
pub fn paint(c: Color, a: f32) -> Paint {
    Paint::Color(to_rgb8(c), a)
}

/// three's `Color.getHSL(target, SRGBColorSpace)`: (h, s, l) all 0..1.
pub fn get_hsl(c: Color) -> (f32, f32, f32) {
    let [r, g, b] = c.to_srgb();
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (min + max) / 2.0;
    let (mut h, s);
    if min == max {
        h = 0.0;
        s = 0.0;
    } else {
        let d = max - min;
        s = if l <= 0.5 { d / (max + min) } else { d / (2.0 - max - min) };
        h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h /= 6.0;
    }
    (h, s, l)
}

/// three's `Color.setHSL(h, s, l, SRGBColorSpace)`.
pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
    let [r, g, b] = hsl_rgb(h, s, l);
    Color::srgb(r, g, b)
}

/// three's `Color.setHSL(h, s, l)` with no colour space: the numbers are the linear ones.
pub fn from_hsl_linear(h: f32, s: f32, l: f32) -> Color {
    let [r, g, b] = hsl_rgb(h, s, l);
    Color::linear(r, g, b)
}

fn hsl_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    let hue = |p: f32, q: f32, mut t: f32| {
        t = ((t % 1.0) + 1.0) % 1.0;
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * 6.0 * (2.0 / 3.0 - t)
        } else {
            p
        }
    };
    let h = ((h % 1.0) + 1.0) % 1.0;
    let s = clamp(s, 0.0, 1.0);
    let l = clamp(l, 0.0, 1.0);
    if s == 0.0 {
        return [l, l, l];
    }
    let q = if l <= 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    [hue(p, q, h + 1.0 / 3.0), hue(p, q, h), hue(p, q, h - 1.0 / 3.0)]
}

/// Luminance of a linear colour (the weights three's `getLuminance` uses).
pub fn luminance(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// The fonts the map's pictures are drawn in: the app's own (`R.FONT`) plain and bold. The caller loads them once.
#[derive(Clone)]
pub struct Fonts {
    pub regular: Font,
    pub bold: Font,
}
