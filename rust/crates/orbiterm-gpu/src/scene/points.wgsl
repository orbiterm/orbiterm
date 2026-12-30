// Built-in Points: one square per point (attributes step per instance). Prelude and matu.wgsl come first.
struct POut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) col: vec4<f32>,
    @location(2) vdepth: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @location(0) pos: vec3<f32>, @location(1) col: vec4<f32>) -> POut {
    let corner = point_corner(vi);
    let mv = G.view * O.model * vec4(pos, 1.0);
    var size = U.spec.x * G.pixel_ratio;
    if (U.spec.y > 0.5 && G.ortho == 0u) { size *= (G.viewport.y * 0.5) / -mv.z; }
    var o: POut;
    o.clip = point_clip(G.proj * mv, corner, size);
    o.uv = point_coord(corner);
    o.col = col * O.color;
    o.vdepth = -mv.z;
    return o;
}

@fragment
fn fs_main(v: POut) -> @location(0) vec4<f32> {
    let fl = U.flags.x;
    var dcol = vec4(U.color.rgb * v.col.rgb, U.color.a * v.col.a);
    if ((fl & F_MAP) != 0u) { dcol *= textureSample(t_map, s_map, slot_uv(v.uv, 0u)); }
    if ((fl & F_ALPHA_TEST) != 0u && dcol.a < U.params.z) { discard; }
    var rgb = finish_color_t(dcol.rgb, (fl & F_TONE) != 0u);
    if ((fl & F_FOG) != 0u) { rgb = apply_fog(rgb, v.vdepth); }
    return vec4(rgb, dcol.a);
}
