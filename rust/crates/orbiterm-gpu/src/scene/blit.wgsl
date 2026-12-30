// Full screen helpers: mip generation and copies.
struct FOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> FOut {
    // One big triangle; uv (0,0) is the top left.
    let p = vec2(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: FOut;
    o.pos = vec4(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2(p.x, 1.0 - p.y);
    return o;
}
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@fragment
fn fs_blit(v: FOut) -> @location(0) vec4<f32> {
    return textureSampleLevel(src, samp, v.uv, 0.0);
}
