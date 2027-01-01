// Prepended by the kit to every shader (custom ones too). Group 0 and group 2 are the kit's; group 1 is the material's.

struct Globals {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    inv_view: mat4x4<f32>,
    camera_pos: vec4<f32>,      // xyz, world space
    viewport: vec2<f32>,        // device pixels of the target
    time: f32,                  // seconds, as given to render()
    exposure: f32,
    fog_color: vec4<f32>,       // rgb linear; a = 1 when fog is on
    fog_range: vec4<f32>,       // x near, y far
    tone: u32,                  // 0 none 1 linear 2 reinhard 3 neutral 4 aces 5 agx
    srgb_out: u32,              // 1: finish_color() also encodes sRGB
    ortho: u32,                 // 1 for an orthographic camera
    pixel_ratio: f32,
}
@group(0) @binding(0) var<uniform> G: Globals;

struct DirL { dir: vec4<f32>, color: vec4<f32> }                       // dir: towards the light
struct PointL { pos: vec4<f32>, color: vec4<f32> }                     // pos.w distance, color.w decay
struct SpotL { pos: vec4<f32>, dir: vec4<f32>, color: vec4<f32>, cone: vec4<f32> } // dir.w decay, pos.w distance, cone = (coneCos, penumbraCos)
struct HemiL { dir: vec4<f32>, sky: vec4<f32>, ground: vec4<f32> }
struct Lights {
    ambient: vec4<f32>,
    counts: vec4<u32>,          // dirs, points, spots, hemis
    dirs: array<DirL, 8>,
    points: array<PointL, 16>,
    spots: array<SpotL, 8>,
    hemis: array<HemiL, 2>,
}
@group(0) @binding(1) var<uniform> L: Lights;
@group(0) @binding(2) var dfg_lut: texture_2d<f32>;
@group(0) @binding(3) var dfg_samp: sampler;

struct Object {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,    // upper 3x3 is the normal matrix
    color: vec4<f32>,           // per-object tint (1 unless set)
    flags: u32,                 // bit 0 skinned, bit 1 instanced, bit 2 instance colours
    inst_base: u32,             // index of this draw's first instance matrix in M
    joint_base: u32,            // index of its first joint matrix in M
    col_base: u32,              // instance colours: M[col_base + i / 4][i % 4].xyz
}
@group(2) @binding(0) var<uniform> O: Object;
// Joint matrices (world(joint) * inverse_bind * bind_matrix, in WORLD space: a skinned mesh ignores O.model, as in three),
// then instance matrices and colours, all in one array.
@group(2) @binding(1) var<storage, read> M: array<mat4x4<f32>>;

fn skin_matrix(idx: vec4<u32>, w: vec4<f32>) -> mat4x4<f32> {
    return M[O.joint_base + idx.x] * w.x + M[O.joint_base + idx.y] * w.y
         + M[O.joint_base + idx.z] * w.z + M[O.joint_base + idx.w] * w.w;
}

fn instance_matrix(i: u32) -> mat4x4<f32> {
    return M[O.inst_base + i];
}

// Points: draw 6 vertices per point; point attributes are read per instance. corner is in -1..1, y up.
fn point_corner(vertex_index: u32) -> vec2<f32> {
    var c = array<vec2<f32>, 6>(
        vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0),
        vec2(-1.0, 1.0), vec2(1.0, -1.0), vec2(1.0, 1.0));
    return c[vertex_index];
}
// gl_PointCoord: 0..1, origin top left, y down.
fn point_coord(corner: vec2<f32>) -> vec2<f32> {
    return vec2(corner.x * 0.5 + 0.5, 0.5 - corner.y * 0.5);
}
// Move a clip-space position by half a square of size_px device pixels towards `corner`.
fn point_clip(clip: vec4<f32>, corner: vec2<f32>, size_px: f32) -> vec4<f32> {
    return vec4(clip.xy + corner * size_px / G.viewport * clip.w, clip.zw);
}

fn srgb_oetf(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = pow(c, vec3(0.41666)) * 1.055 - vec3(0.055);
    return select(hi, lo, c <= vec3(0.0031308));
}

fn tm_neutral(color_in: vec3<f32>) -> vec3<f32> {
    let start = 0.8 - 0.04;
    let desat = 0.15;
    var color = color_in * G.exposure;
    let x = min(color.r, min(color.g, color.b));
    var offset = 0.04;
    if (x < 0.08) { offset = x - 6.25 * x * x; }
    color -= offset;
    let peak = max(color.r, max(color.g, color.b));
    if (peak < start) { return color; }
    let d = 1.0 - start;
    let new_peak = 1.0 - d * d / (peak + d - start);
    color *= new_peak / peak;
    let g = 1.0 - 1.0 / (desat * (peak - new_peak) + 1.0);
    return mix(color, vec3(new_peak), g);
}

fn rrt_odt_fit(v: vec3<f32>) -> vec3<f32> {
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return a / b;
}
fn tm_aces(color_in: vec3<f32>) -> vec3<f32> {
    let in_m = mat3x3<f32>(vec3(0.59719, 0.07600, 0.02840), vec3(0.35458, 0.90834, 0.13383), vec3(0.04823, 0.01566, 0.83777));
    let out_m = mat3x3<f32>(vec3(1.60475, -0.10208, -0.00327), vec3(-0.53108, 1.10813, -0.07276), vec3(-0.07367, -0.00605, 1.07602));
    var c = color_in * G.exposure / 0.6;
    c = in_m * c;
    c = rrt_odt_fit(c);
    c = out_m * c;
    return clamp(c, vec3(0.0), vec3(1.0));
}

fn agx_contrast(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
}
fn tm_agx(color_in: vec3<f32>) -> vec3<f32> {
    let to2020 = mat3x3<f32>(vec3(0.6274, 0.0691, 0.0164), vec3(0.3293, 0.9195, 0.0880), vec3(0.0433, 0.0113, 0.8956));
    let from2020 = mat3x3<f32>(vec3(1.6605, -0.1246, -0.0182), vec3(-0.5876, 1.1329, -0.1006), vec3(-0.0728, -0.0083, 1.1187));
    let inset = mat3x3<f32>(vec3(0.856627153315983, 0.137318972929847, 0.11189821299995), vec3(0.0951212405381588, 0.761241990602591, 0.0767994186031903), vec3(0.0482516061458583, 0.101439036467562, 0.811302368396859));
    let outset = mat3x3<f32>(vec3(1.1271005818144368, -0.1413297634984383, -0.14132976349843826), vec3(-0.11060664309660323, 1.157823702216272, -0.11060664309660294), vec3(-0.016493938717834573, -0.016493938717834257, 1.2519364065950405));
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    var c = color_in * G.exposure;
    c = to2020 * c;
    c = inset * c;
    c = max(c, vec3(1e-10));
    c = log2(c);
    c = (c - min_ev) / (max_ev - min_ev);
    c = clamp(c, vec3(0.0), vec3(1.0));
    c = agx_contrast(c);
    c = outset * c;
    c = pow(max(vec3(0.0), c), vec3(2.2));
    c = from2020 * c;
    return clamp(c, vec3(0.0), vec3(1.0));
}

// What three's <tonemapping_fragment> + <colorspace_fragment> do: call it on the last colour of a shader
// (rgb linear). When the target is a linear HDR target (composer) it returns the colour unchanged.
fn finish_color(rgb: vec3<f32>) -> vec3<f32> {
    return finish_color_t(rgb, true);
}
// Same; `tone` false skips the tone mapping (three's toneMapped: false) and keeps the encoding.
fn finish_color_t(rgb: vec3<f32>, tone: bool) -> vec3<f32> {
    var c = rgb;
    switch select(0u, G.tone, tone) {
        case 1u: { c = clamp(c * G.exposure, vec3(0.0), vec3(1.0)); }
        case 2u: { let e = c * G.exposure; c = clamp(e / (vec3(1.0) + e), vec3(0.0), vec3(1.0)); }
        case 3u: { c = tm_neutral(c); }
        case 4u: { c = tm_aces(c); }
        case 5u: { c = tm_agx(c); }
        default: {}
    }
    if (G.srgb_out == 1u) { c = srgb_oetf(clamp(c, vec3(0.0), vec3(1.0))); }
    return c;
}

// Fog as three applies it: last, on the encoded colour (G.fog_color is already in the output encoding).
fn apply_fog(rgb: vec3<f32>, view_depth: f32) -> vec3<f32> {
    return mix(rgb, G.fog_color.rgb, fog_factor(view_depth));
}
fn fog_factor(view_depth: f32) -> f32 {
    if (G.fog_color.a < 0.5) { return 0.0; }
    return smoothstep(G.fog_range.x, G.fog_range.y, view_depth);
}
