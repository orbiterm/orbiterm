// Group 1 of the built-in materials (mesh, sprite, points).
struct MatU {
    color: vec4<f32>,           // rgb linear, a opacity
    emissive: vec4<f32>,        // rgb * intensity
    params: vec4<f32>,          // roughness, metalness, alpha_test, ao_intensity
    params2: vec4<f32>,         // clearcoat, clearcoat_roughness, ior, specular_intensity
    spec: vec4<f32>,            // specular colour
    env: vec4<f32>,             // intensity (material * scene)
    nscale: vec4<f32>,          // normal scale xy
    flags: vec4<u32>,           // x: bits, y: kind (0 basic 1 standard 2 physical)
    xf: array<vec4<f32>, 7>,    // offset.xy repeat.zw of map, emissive, rough, metal, normal, ao, alpha
}
const F_MAP: u32 = 1u;
const F_VCOL: u32 = 2u;
const F_EMIS: u32 = 4u;
const F_ROUGH: u32 = 8u;
const F_METAL: u32 = 16u;
const F_NORMAL: u32 = 32u;
const F_AO: u32 = 64u;
const F_ALPHAMAP: u32 = 128u;
const F_ENV: u32 = 256u;
const F_FLAT: u32 = 512u;
const F_DOUBLE: u32 = 1024u;
const F_BACK: u32 = 2048u;
const F_TONE: u32 = 4096u;
const F_FOG: u32 = 8192u;
const F_ALPHA_TEST: u32 = 16384u;
const F_FLIP_SHIFT: u32 = 16u;       // bits 16..22: flip_y per texture slot

@group(1) @binding(0) var<uniform> U: MatU;
@group(1) @binding(1) var t_map: texture_2d<f32>;
@group(1) @binding(2) var s_map: sampler;
@group(1) @binding(3) var t_emis: texture_2d<f32>;
@group(1) @binding(4) var s_emis: sampler;
@group(1) @binding(5) var t_rough: texture_2d<f32>;
@group(1) @binding(6) var s_rough: sampler;
@group(1) @binding(7) var t_metal: texture_2d<f32>;
@group(1) @binding(8) var s_metal: sampler;
@group(1) @binding(9) var t_normal: texture_2d<f32>;
@group(1) @binding(10) var s_normal: sampler;
@group(1) @binding(11) var t_ao: texture_2d<f32>;
@group(1) @binding(12) var s_ao: sampler;
@group(1) @binding(13) var t_alpha: texture_2d<f32>;
@group(1) @binding(14) var s_alpha: sampler;
@group(1) @binding(15) var t_env: texture_2d<f32>;
@group(1) @binding(16) var s_env: sampler;

fn slot_uv(uv: vec2<f32>, i: u32) -> vec2<f32> {
    let x = U.xf[i];
    let t = uv * x.zw + x.xy;
    if (((U.flags.x >> (F_FLIP_SHIFT + i)) & 1u) != 0u) { return vec2(t.x, 1.0 - t.y); }
    return t;
}

