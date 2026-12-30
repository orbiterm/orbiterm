// The finished layers one over the other, as the browser lays its canvases: premultiplied, bottom first, each with its opacity.
// Kit prelude first. t0 = the 3D scene, t1 = the cracks, t2 = the glass, t3 = the cockpit frame.
struct Params {
    opacity: vec4<f32>,
    size: vec4<f32>,                 // the cracks' picture size in pixels
    over: array<vec4<f32>, 9>,       // each hit: box (x, y, w, h); centre (x, y), reach, alpha; phases (3) and the crack scale
}
@group(1) @binding(0) var<uniform> U: Params;
@group(1) @binding(1) var t0: texture_2d<f32>;
@group(1) @binding(2) var s0: sampler;
@group(1) @binding(3) var t1: texture_2d<f32>;
@group(1) @binding(4) var s1: sampler;
@group(1) @binding(5) var t2: texture_2d<f32>;
@group(1) @binding(6) var s2: sampler;
@group(1) @binding(7) var t3: texture_2d<f32>;
@group(1) @binding(8) var s3: sampler;
// The three hits' crack pictures (straight alpha), drawn here while they grow: a soft noisy disc lets more of them show.
@group(1) @binding(9) var b0: texture_2d<f32>;
@group(1) @binding(10) var bs0: sampler;
@group(1) @binding(11) var b1: texture_2d<f32>;
@group(1) @binding(12) var bs1: sampler;
@group(1) @binding(13) var b2: texture_2d<f32>;
@group(1) @binding(14) var bs2: sampler;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> VOut {
    var o: VOut;
    o.clip = vec4(position.xy, 0.0, 1.0);
    o.uv = vec2(position.x * 0.5 + 0.5, 0.5 - position.y * 0.5);
    return o;
}

fn erf(x: f32) -> f32 {
    let a = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * exp(-a * a);
    return sign(x) * y;
}

// One hit's cracks at this pixel, premultiplied: the picture times the soft disc (cracks.js drawHealing: radius with the shape's
// bumps, a noisy edge, blurred by sigma 13 u).
fn hit_pixel(i: u32, px: vec2<f32>) -> vec4<f32> {
    let bx = U.over[i * 3u];
    let c = U.over[i * 3u + 1u];
    let p = U.over[i * 3u + 2u];
    if (c.w <= 0.0) { return vec4(0.0); }
    let local = px - bx.xy;
    if (local.x < 0.0 || local.y < 0.0 || local.x >= bx.z || local.y >= bx.w) { return vec4(0.0); }
    let uv = local / bx.zw;
    var s: vec4<f32>;
    switch i {
        case 0u: { s = textureSampleLevel(b0, bs0, uv, 0.0); }
        case 1u: { s = textureSampleLevel(b1, bs1, uv, 0.0); }
        default: { s = textureSampleLevel(b2, bs2, uv, 0.0); }
    }
    var m = 1.0;
    if (c.z >= 0.0) {
        let d = px - c.xy;
        let a = atan2(d.y, d.x);
        let shape = 1.0 + 0.07 * sin(2.0 * a + p.x) + 0.05 * sin(3.0 * a + p.y) + 0.03 * sin(5.0 * a + p.z);
        let noise = 0.5 * sin(7.0 * a + p.x) + 0.35 * sin(13.0 * a + p.y) + 0.25 * sin(23.0 * a + p.z);
        let r = max(c.z * shape + p.w * 24.0 * noise, 1.0);
        m = 0.5 + 0.5 * erf((r - length(d)) / (13.0 * p.w * 1.41421356));
    }
    let k = m * c.w;
    return vec4(s.rgb * s.a * k, s.a * k);
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    var c = textureSampleLevel(t0, s0, v.uv, 0.0) * U.opacity.x;
    let k = textureSampleLevel(t1, s1, v.uv, 0.0);   // the cracks come straight from a canvas, not premultiplied
    let kp = vec4(k.rgb * k.a, k.a);
    // the hits that are growing (or all grown, before the sealant takes over), over what the canvas drew
    let px = v.uv * U.size.xy;
    var g = vec4(0.0);
    for (var i = 0u; i < 3u; i++) {
        let h = hit_pixel(i, px);
        g = h + g * (1.0 - h.a);
    }
    let kq = g + kp * (1.0 - g.a);
    c = kq * U.opacity.y + c * (1.0 - kq.a * U.opacity.y);
    c = textureSampleLevel(t2, s2, v.uv, 0.0) * U.opacity.z + c * (1.0 - textureSampleLevel(t2, s2, v.uv, 0.0).a * U.opacity.z);
    c = textureSampleLevel(t3, s3, v.uv, 0.0) * U.opacity.w + c * (1.0 - textureSampleLevel(t3, s3, v.uv, 0.0).a * U.opacity.w);
    return c;
}
