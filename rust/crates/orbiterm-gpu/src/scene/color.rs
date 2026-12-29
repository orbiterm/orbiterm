use glam::Vec3;

/// A colour in the linear working space (like three's `Color` with colour management on).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c < 0.04045 { c * 0.0773993808 } else { ((c * 0.9478672986 + 0.0521327014).powf(2.4)).max(0.0) }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c < 0.0031308 { c * 12.92 } else { 1.055 * c.max(0.0).powf(1.0 / 2.4) - 0.055 }
}

impl Color {
    pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0 };
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0 };
    /// Already linear.
    pub const fn linear(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }
    /// sRGB components 0..1 (what `color.set(0xff8800)` or `setRGB(.., SRGBColorSpace)` means).
    pub fn srgb(r: f32, g: f32, b: f32) -> Self {
        Self { r: srgb_to_linear(r), g: srgb_to_linear(g), b: srgb_to_linear(b) }
    }
    /// `0xRRGGBB` in sRGB, like `new THREE.Color(0xff8800)`.
    pub fn hex(hex: u32) -> Self {
        Self::srgb(((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0)
    }
    pub fn to_srgb(self) -> [f32; 3] {
        [linear_to_srgb(self.r), linear_to_srgb(self.g), linear_to_srgb(self.b)]
    }
    pub fn to_vec3(self) -> Vec3 {
        Vec3::new(self.r, self.g, self.b)
    }
    pub fn scale(self, k: f32) -> Self {
        Self { r: self.r * k, g: self.g * k, b: self.b * k }
    }
    pub fn lerp(self, o: Color, t: f32) -> Self {
        Self { r: self.r + (o.r - self.r) * t, g: self.g + (o.g - self.g) * t, b: self.b + (o.b - self.b) * t }
    }
}

impl From<Vec3> for Color {
    fn from(v: Vec3) -> Self {
        Self { r: v.x, g: v.y, b: v.z }
    }
}
