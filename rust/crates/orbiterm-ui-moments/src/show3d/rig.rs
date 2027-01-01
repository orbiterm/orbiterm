//! Where the ship's engines and muzzles are (the named empties of ship.glb) and how big it is once scaled to its length.

use glam::DVec3;
use serde_json::Value;

pub struct Rig {
    pub engines: Vec<DVec3>,
    pub muzzles: Vec<DVec3>,
    /// What to multiply the model by, and what to subtract from it first (its bounding box centre), to seat it at the origin.
    pub scale: f64,
    pub center: DVec3,
}

fn vec3(v: Option<&Value>) -> Option<DVec3> {
    let a = v?.as_array()?;
    Some(DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?))
}

impl Rig {
    /// The defaults the scene falls back on when the model has no named empties (in units of the ship's length).
    fn fallback(length: f64) -> (Vec<DVec3>, Vec<DVec3>) {
        let e = [[-0.14, 0.0, -0.5], [0.14, 0.0, -0.5]].map(|v| DVec3::from_array(v) * length);
        let m = [[-0.3, 0.0, 0.3], [0.3, 0.0, 0.3], [0.0, 0.0, 0.5]].map(|v| DVec3::from_array(v) * length);
        (e.to_vec(), m.to_vec())
    }

    /// Reads the GLB's JSON chunk; the nose is +z. Every mesh node's bounding box (from its position accessor) gives the size.
    pub fn from_glb(glb: &[u8], length: f64) -> Option<Rig> {
        let len = u32::from_le_bytes(glb.get(12..16)?.try_into().ok()?) as usize;
        let j: Value = serde_json::from_slice(glb.get(20..20 + len)?).ok()?;
        let nodes = j["nodes"].as_array()?;
        let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        for n in nodes {
            let Some(mesh) = n["mesh"].as_u64() else { continue };
            let t = vec3(n.get("translation")).unwrap_or(DVec3::ZERO);
            let s = vec3(n.get("scale")).unwrap_or(DVec3::ONE);
            for p in j["meshes"][mesh as usize]["primitives"].as_array()? {
                let acc = &j["accessors"][p["attributes"]["POSITION"].as_u64()? as usize];
                let norm = |v: DVec3| match acc["componentType"].as_u64() {
                    Some(5122) if acc["normalized"].as_bool() == Some(true) => v / 32767.0,
                    Some(5120) if acc["normalized"].as_bool() == Some(true) => v / 127.0,
                    _ => v,
                };
                let (amin, amax) = (norm(vec3(acc.get("min"))?), norm(vec3(acc.get("max"))?));
                lo = lo.min(t + amin * s);
                hi = hi.max(t + amax * s);
            }
        }
        let size = hi - lo;
        let center = (lo + hi) / 2.0;
        let scale = length / size.z;
        let mut found: [Vec<(u32, DVec3)>; 2] = [vec![], vec![]];
        for n in nodes {
            let Some(name) = n["name"].as_str() else { continue };
            for (k, prefix) in ["engine_", "muzzle_"].iter().enumerate() {
                if let Some(rest) = name.strip_prefix(prefix) {
                    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if let (Ok(i), Some(t)) = (digits.parse::<u32>(), vec3(n.get("translation"))) {
                        found[k].push((i, (t - center) * scale));
                    }
                }
            }
        }
        let (mut engines, mut muzzles) = Rig::fallback(length);
        for (k, f) in found.iter_mut().enumerate() {
            if !f.is_empty() {
                f.sort_by_key(|x| x.0);
                let v: Vec<DVec3> = f.iter().map(|x| x.1).collect();
                if k == 0 { engines = v } else { muzzles = v }
            }
        }
        Some(Rig { engines, muzzles, scale, center })
    }
}
