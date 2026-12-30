// Post chain passes (bloom and output). Group 0 is the prelude's Globals only; group 1 is below.
struct PostP {
    a: vec4<f32>,   // threshold, smooth width, strength, radius
    b: vec4<f32>,   // 1/size.xy, direction.xy
    c: vec4<f32>,   // centre weight, pair count
    k: array<vec4<f32>, 12>, // x offset, y weight
}
@group(1) @binding(0) var<uniform> P: PostP;
@group(1) @binding(1) var t0: texture_2d<f32>;
@group(1) @binding(2) var t1: texture_2d<f32>;
@group(1) @binding(3) var t2: texture_2d<f32>;
@group(1) @binding(4) var t3: texture_2d<f32>;
@group(1) @binding(5) var t4: texture_2d<f32>;
@group(1) @binding(6) var ps: sampler;

struct FOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> FOut {
    let p = vec2(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: FOut;
    o.pos = vec4(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2(p.x, 1.0 - p.y);
    return o;
}

fn smp(t: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(t, ps, uv, 0.0);
}

@fragment
fn fs_high(v: FOut) -> @location(0) vec4<f32> {
    let texel = smp(t0, v.uv);
    let l = dot(texel.rgb, vec3(0.2126729, 0.7151522, 0.0721750));
    let a = smoothstep(P.a.x, P.a.x + P.a.y, l);
    return texel * a;
}

@fragment
fn fs_blur(v: FOut) -> @location(0) vec4<f32> {
    var sum = smp(t0, v.uv).rgb * P.c.x;
    let n = u32(P.c.y);
    for (var i = 0u; i < n; i++) {
        let off = P.b.zw * P.b.xy * P.k[i].x;
        sum += (smp(t0, v.uv + off).rgb + smp(t0, v.uv - off).rgb) * P.k[i].y;
    }
    return vec4(sum, 1.0);
}

fn lerp_bloom(f: f32) -> f32 {
    return mix(f, 1.2 - f, P.a.w);
}

@fragment
fn fs_comp(v: FOut) -> @location(0) vec4<f32> {
    let bloom = 3.0 * P.a.z * (
        lerp_bloom(1.0) * smp(t0, v.uv).rgb +
        lerp_bloom(0.8) * smp(t1, v.uv).rgb +
        lerp_bloom(0.6) * smp(t2, v.uv).rgb +
        lerp_bloom(0.4) * smp(t3, v.uv).rgb +
        lerp_bloom(0.2) * smp(t4, v.uv).rgb);
    return vec4(bloom, max(bloom.r, max(bloom.g, bloom.b)));
}

@fragment
fn fs_copy(v: FOut) -> @location(0) vec4<f32> {
    return smp(t0, v.uv);
}

@fragment
fn fs_out(v: FOut) -> @location(0) vec4<f32> {
    let c = smp(t0, v.uv);
    return vec4(finish_color_t(c.rgb, true), c.a);
}
