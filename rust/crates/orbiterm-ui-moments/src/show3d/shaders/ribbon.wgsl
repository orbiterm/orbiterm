// Camera-facing additive streaks (trails): one draw call for all strands (the original RIB_VS / RIB_FS). Kit prelude first.
// Attributes: position (vec3), aUv (vec2), aCol (vec4: rgb, intensity), aPar (vec2: falloff along, across).
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) col: vec4<f32>,
    @location(2) par: vec2<f32>,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) a_uv: vec2<f32>, @location(2) a_col: vec4<f32>, @location(3) a_par: vec2<f32>) -> VOut {
    var o: VOut;
    o.clip = G.view_proj * O.model * vec4(position, 1.0);
    o.uv = a_uv;
    o.col = a_col;
    o.par = a_par;
    return o;
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let along = pow(max(1.0 - v.uv.x, 0.0), v.par.x) * smoothstep(0.0, 0.04, v.uv.x + 0.0001);
    let across = exp(-v.uv.y * v.uv.y * v.par.y);
    let k = along * across;
    let c = v.col.rgb * v.col.a * k + vec3(1.0, 0.85, 0.7) * v.col.a * 0.35 * k * k * k;
    return vec4(c, max(c.r, max(c.g, c.b)));
}
