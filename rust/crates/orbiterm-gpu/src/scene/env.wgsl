// Reading an environment: three's CubeUV picture (768 x 1024). Every roughness level is a block of six faces with a
// border of one texel: 256, 128, 64, 32 and 16 wide, then six more of 16.
fn env_face(d: vec3<f32>) -> f32 {
    let a = abs(d);
    if (a.x > a.z && a.x > a.y) { return select(3.0, 0.0, d.x > 0.0); }
    if (a.x <= a.z && a.z > a.y) { return select(5.0, 2.0, d.z > 0.0); }
    return select(4.0, 1.0, d.y > 0.0);
}
// Where a direction is on its face, 0..1.
fn env_uv(d: vec3<f32>, face: f32) -> vec2<f32> {
    var uv = vec2(d.x, d.y) / abs(d.z);
    if (face == 0.0) { uv = vec2(d.z, d.y) / abs(d.x); }
    else if (face == 1.0) { uv = vec2(-d.x, -d.z) / abs(d.y); }
    else if (face == 2.0) { uv = vec2(-d.x, d.y) / abs(d.z); }
    else if (face == 3.0) { uv = vec2(-d.z, d.y) / abs(d.x); }
    else if (face == 4.0) { uv = vec2(-d.x, d.z) / abs(d.y); }
    return 0.5 * (uv + 1.0);
}
// One level: `mip` 8 is the sharp one, -2 the roughest.
fn env_level(t: texture_2d<f32>, s: sampler, dir: vec3<f32>, mip: f32) -> vec3<f32> {
    let face = env_face(dir);
    let size = round(exp2(max(mip, 4.0)));
    var uv = env_uv(dir, face) * (size - 2.0) + 1.0;
    let row = select(0.0, 1.0, face > 2.0);
    uv += vec2((face - row * 3.0) * size + max(4.0 - mip, 0.0) * 48.0, row * size + 4.0 * (256.0 - size));
    return textureSampleLevel(t, s, uv / vec2(768.0, 1024.0), 0.0).rgb;
}
fn env_mip(r: f32) -> f32 {
    if (r >= 0.8) { return (1.0 - r) / 0.2 - 2.0; }
    if (r >= 0.4) { return (0.8 - r) * 3.0 / 0.4 - 1.0; }
    if (r >= 0.305) { return (0.4 - r) / 0.095 + 2.0; }
    if (r >= 0.21) { return (0.305 - r) / 0.095 + 3.0; }
    return -2.0 * log2(1.16 * max(r, 0.0001));
}
// The light that comes from `dir`, as a surface of this roughness gathers it.
fn env_light(t: texture_2d<f32>, s: sampler, dir: vec3<f32>, rough: f32) -> vec3<f32> {
    let mip = clamp(env_mip(rough), -2.0, 8.0);
    let whole = floor(mip);
    return mix(env_level(t, s, dir, whole), env_level(t, s, dir, whole + 1.0), mip - whole);
}
