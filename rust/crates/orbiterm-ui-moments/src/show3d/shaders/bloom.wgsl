// The dual-Kawase bloom of the show and its alpha-aware composite (PRE_FS, DOWN_FS, UP_FS, COMP_FS of the original).
// Kit prelude first. One quad in clip space: attribute position (vec3). `U.mode` picks the pass:
// 0 prefilter, 1 down, 2 up, 3 composite. t_a: the source (prefilter, down), the low level (up) or the scene (composite);
// t_b: the high level (up) or the bloom (composite).
struct Params {
    a: vec4<f32>,   // prefilter: texel.xy, threshold, knee | down, up: half texel.xy, mix low | composite: bloom amount, gain, 0, 0
    mode: vec4<u32>,
}
@group(1) @binding(0) var<uniform> U: Params;
@group(1) @binding(1) var t_a: texture_2d<f32>;
@group(1) @binding(2) var s_a: sampler;
@group(1) @binding(3) var t_b: texture_2d<f32>;
@group(1) @binding(4) var s_b: sampler;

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

fn pf(c_in: vec3<f32>) -> vec3<f32> {
    let c = min(c_in, vec3(40.0));
    let br = max(c.r, max(c.g, c.b));
    var rq = clamp(br - U.a.z + U.a.w, 0.0, 2.0 * U.a.w);
    rq = rq * rq / (4.0 * U.a.w + 1e-4);
    let w = max(rq, br - U.a.z) / max(br, 1e-4);
    return c * w;
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let uv = v.uv;
    switch U.mode.x {
        case 0u: {
            let t = U.a.xy;
            let a = pf(textureSampleLevel(t_a, s_a, uv + t * vec2(-0.5, -0.5), 0.0).rgb)
                  + pf(textureSampleLevel(t_a, s_a, uv + t * vec2(0.5, -0.5), 0.0).rgb)
                  + pf(textureSampleLevel(t_a, s_a, uv + t * vec2(-0.5, 0.5), 0.0).rgb)
                  + pf(textureSampleLevel(t_a, s_a, uv + t * vec2(0.5, 0.5), 0.0).rgb);
            return vec4(a * 0.25, 1.0);
        }
        case 1u: {
            let h = U.a.xy;
            var s = textureSampleLevel(t_a, s_a, uv, 0.0).rgb * 4.0;
            s += textureSampleLevel(t_a, s_a, uv - h, 0.0).rgb;
            s += textureSampleLevel(t_a, s_a, uv + h, 0.0).rgb;
            s += textureSampleLevel(t_a, s_a, uv + vec2(h.x, -h.y), 0.0).rgb;
            s += textureSampleLevel(t_a, s_a, uv - vec2(h.x, -h.y), 0.0).rgb;
            return vec4(s / 8.0, 1.0);
        }
        case 2u: {
            let h = U.a.xy;
            var s = textureSampleLevel(t_a, s_a, uv + vec2(-h.x * 2.0, 0.0), 0.0).rgb;
            s += textureSampleLevel(t_a, s_a, uv + vec2(-h.x, h.y), 0.0).rgb * 2.0;
            s += textureSampleLevel(t_a, s_a, uv + vec2(0.0, h.y * 2.0), 0.0).rgb;
            s += textureSampleLevel(t_a, s_a, uv + vec2(h.x, h.y), 0.0).rgb * 2.0;
            s += textureSampleLevel(t_a, s_a, uv + vec2(h.x * 2.0, 0.0), 0.0).rgb;
            s += textureSampleLevel(t_a, s_a, uv + vec2(h.x, -h.y), 0.0).rgb * 2.0;
            s += textureSampleLevel(t_a, s_a, uv + vec2(0.0, -h.y * 2.0), 0.0).rgb;
            s += textureSampleLevel(t_a, s_a, uv + vec2(-h.x, -h.y), 0.0).rgb * 2.0;
            return vec4(textureSampleLevel(t_b, s_b, uv, 0.0).rgb + s / 12.0 * U.a.z, 1.0);
        }
        default: {
            let s = textureSampleLevel(t_a, s_a, uv, 0.0) * U.a.y;
            let b = textureSampleLevel(t_b, s_b, uv, 0.0).rgb * U.a.x * U.a.y;
            var rgb = finish_color(s.rgb + b);
            rgb += vec3((hash(v.clip.xy) - 0.5) / 255.0);
            rgb = max(rgb, vec3(0.0));
            let cov = max(rgb.r, max(rgb.g, rgb.b));
            let a = clamp(max(s.a, cov), 0.0, 1.0);
            return vec4(min(rgb, vec3(a)), a);
        }
    }
}
