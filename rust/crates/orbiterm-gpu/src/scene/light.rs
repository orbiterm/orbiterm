use super::Color;

/// Units as in three r186 (physical): directional = illuminance, point/spot = candela, ambient/hemisphere = irradiance
/// (multiplied into the diffuse term as three does).
#[derive(Clone, Debug)]
pub enum LightKind {
    Ambient,
    /// Shines from the node's position towards `target` (world space).
    Directional { target: glam::Vec3 },
    /// `distance` 0 = no cut-off; `decay` 2 is physical, 0 none.
    Point { distance: f32, decay: f32 },
    Spot { distance: f32, decay: f32, angle: f32, penumbra: f32, target: glam::Vec3 },
    Hemisphere { ground: Color },
}

#[derive(Clone, Debug)]
pub struct Light {
    pub kind: LightKind,
    pub color: Color,
    pub intensity: f32,
}

impl Light {
    pub fn ambient(color: Color, intensity: f32) -> Light {
        Light { kind: LightKind::Ambient, color, intensity }
    }
    pub fn directional(color: Color, intensity: f32) -> Light {
        Light { kind: LightKind::Directional { target: glam::Vec3::ZERO }, color, intensity }
    }
    pub fn point(color: Color, intensity: f32, distance: f32, decay: f32) -> Light {
        Light { kind: LightKind::Point { distance, decay }, color, intensity }
    }
}
