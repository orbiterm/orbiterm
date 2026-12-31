// Sprites: a camera-facing quad at the node's position, scaled by the node's scale. Prelude and matu.wgsl come first.
struct SOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) vdepth: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> SOut {
    var corners = array<vec2<f32>, 6>(
        vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(0.5, 0.5),
        vec2(-0.5, -0.5), vec2(0.5, 0.5), vec2(-0.5, 0.5));
    let p = corners[vi];
    var mv = G.view * O.model * vec4(0.0, 0.0, 0.0, 1.0);
    var scale = vec2(length(O.model[0].xyz), length(O.model[1].xyz));
    if (U.spec.w < 0.5 && G.ortho == 0u) { scale *= -mv.z; }
    let center = U.spec.xy;
    let aligned = (p - (center - vec2(0.5))) * scale;
    let rot = U.spec.z;
    let rotated = vec2(cos(rot) * aligned.x - sin(rot) * aligned.y, sin(rot) * aligned.x + cos(rot) * aligned.y);
    mv = vec4(mv.xy + rotated, mv.zw);
    var o: SOut;
    o.clip = G.proj * mv;
    o.uv = p + vec2(0.5);
    o.vdepth = -mv.z;
    return o;
}

@fragment
fn fs_main(v: SOut) -> @location(0) vec4<f32> {
    let fl = U.flags.x;
    var dcol = U.color;
    if ((fl & F_MAP) != 0u) { dcol *= textureSample(t_map, s_map, slot_uv(v.uv, 0u)); }
    if ((fl & F_ALPHA_TEST) != 0u && dcol.a < U.params.z) { discard; }
    var rgb = finish_color_t(dcol.rgb, (fl & F_TONE) != 0u);
    if ((fl & F_FOG) != 0u) { rgb = apply_fog(rgb, v.vdepth); }
    return vec4(rgb, dcol.a);
}
