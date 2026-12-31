//! Colour arithmetic: sRGB, mixed in Oklab so the steps look even (Themes.swift's).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Lab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

fn byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn gamma(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

impl Rgb {
    pub const BLACK: Rgb = Rgb { r: 0.0, g: 0.0, b: 0.0 };
    pub const WHITE: Rgb = Rgb { r: 1.0, g: 1.0, b: 1.0 };

    /// "#rrggbb" or "r, g, b".
    pub fn parse(s: &str) -> Option<Rgb> {
        let v = s.trim();
        if let Some(hex) = v.strip_prefix('#') {
            let n = (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok())??;
            return Some(Self::from_u32(n));
        }
        let parts: Vec<f64> = v.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        let [r, g, b] = parts[..] else { return None };
        Some(Rgb { r: r / 255.0, g: g / 255.0, b: b / 255.0 })
    }

    /// "rgba(r, g, b, a)": the colour and how strong it is.
    pub fn parse_rgba(s: &str) -> Option<(Rgb, f64)> {
        let (rgb, alpha) = s.trim().strip_prefix("rgba(")?.strip_suffix(')')?.rsplit_once(',')?;
        Some((Rgb::parse(rgb)?, alpha.trim().parse().ok()?))
    }

    pub fn from_u32(n: u32) -> Rgb {
        let c = |shift: u32| f64::from((n >> shift) & 0xff) / 255.0;
        Rgb { r: c(16), g: c(8), b: c(0) }
    }

    pub fn bytes(self) -> (u8, u8, u8) {
        (byte(self.r), byte(self.g), byte(self.b))
    }

    pub fn to_u32(self) -> u32 {
        let (r, g, b) = self.bytes();
        u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
    }

    pub fn hex(self) -> String {
        format!("#{:06x}", self.to_u32())
    }

    pub fn triplet(self) -> String {
        let (r, g, b) = self.bytes();
        format!("{r}, {g}, {b}")
    }

    pub fn luminance(self) -> f64 {
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    pub fn contrast(self, o: Rgb) -> f64 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    pub fn lab(self) -> Lab {
        let (r, g, b) = (linear(self.r), linear(self.g), linear(self.b));
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        Lab {
            l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        }
    }

    pub fn from_lab(lab: Lab) -> Rgb {
        let l = (lab.l + 0.3963377774 * lab.a + 0.2158037573 * lab.b).powi(3);
        let m = (lab.l - 0.1055613458 * lab.a - 0.0638541728 * lab.b).powi(3);
        let s = (lab.l - 0.0894841775 * lab.a - 1.2914855480 * lab.b).powi(3);
        Rgb {
            r: gamma(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
            g: gamma(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
            b: gamma(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s),
        }
    }

    /// `k` of the way from this colour to `o`.
    pub fn mix(self, o: Rgb, k: f64) -> Rgb {
        let (x, y) = (self.lab(), o.lab());
        Rgb::from_lab(Lab { l: x.l + (y.l - x.l) * k, a: x.a + (y.a - x.a) * k, b: x.b + (y.b - x.b) * k })
    }

    /// Two colours the eye takes for one.
    pub fn same(self, o: Rgb) -> bool {
        self.lab().distance(o.lab()) < 0.04
    }
}

impl Lab {
    pub fn chroma(self) -> f64 {
        self.a.hypot(self.b)
    }

    pub fn distance(self, o: Lab) -> f64 {
        ((self.l - o.l).powi(2) + (self.a - o.a).powi(2) + (self.b - o.b).powi(2)).sqrt()
    }

    /// Degrees between two hues, 180 when either is a grey.
    pub fn hue_distance(self, o: Lab) -> f64 {
        if self.chroma() <= 0.03 || o.chroma() <= 0.03 {
            return 180.0;
        }
        let d = (self.b.atan2(self.a) - o.b.atan2(o.a)).abs().to_degrees();
        if d > 180.0 { 360.0 - d } else { d }
    }
}
