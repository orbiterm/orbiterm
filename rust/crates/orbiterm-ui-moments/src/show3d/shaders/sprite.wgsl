// A flipbook billboard: a camera-facing quad at the node's position, one cell of an atlas (the original SPRITE_VS / SPRITE_FS).
// Kit prelude comes first. Attributes: position (vec3, the unit quad), uv (vec2, v up as in three).
struct Params {
    tint: vec4<f32>,    // rgb tint, a = intensity
    grid: vec4<f32>,    // columns, rows, frame, premultiplied (1 when the atlas colour already holds alpha)
    quad: vec4<f32>,    // scale x, scale y (world units), rotation, normal blend (1) or additive (0)
}
@group(1) @binding(0) var<uniform> U: Params;
@group(1) @binding(1) var t_map: texture_2d<f32>;
@group(1) @binding(2) var s_map: sampler;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>) -> VOut {
    var mv = G.view * O.model * vec4(0.0, 0.0, 0.0, 1.0);
    let c = cos(U.quad.z);
    let s = sin(U.quad.z);
    let q = position.xy * U.quad.xy;
    let p = vec2(c * q.x - s * q.y, s * q.x + c * q.y);
    mv = vec4(mv.xy + p, mv.zw);
    var o: VOut;
    o.clip = G.proj * mv;
    o.uv = uv;
    return o;
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let f = floor(U.grid.z);
    let col = f - U.grid.x * floor(f / U.grid.x);
    let row = floor(f / U.grid.x);
    // three flips the image (flipY): its first row is the top row of the picture
    let uv = vec2((col + v.uv.x) / U.grid.x, (row + 1.0 - v.uv.y) / U.grid.y);
    let t = textureSample(t_map, s_map, uv);
    let c = mix(t.rgb * t.a, t.rgb, U.grid.w) * U.tint.rgb * U.tint.a;
    if (U.quad.w > 0.5) { return vec4(c, t.a * U.tint.a); }
    return vec4(c, max(c.r, max(c.g, c.b)));
}
