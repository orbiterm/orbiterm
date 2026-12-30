// MToon as three-vrm draws it (toon diffuse from the lights, ambient, rim, matcap, emissive, outline), written for the kit's
// custom material contract. Texture slots: 0 map, 1 shade multiply, 2 normal, 3 emissive, 4 matcap, 5 shading shift,
// 6 rim multiply, 7 outline width multiply.

struct U {
    color: vec4<f32>,     // rgb colour factor, a opacity
    shade: vec4<f32>,     // rgb shade colour, a shading shift
    misc: vec4<f32>,      // x toony, y rim fresnel power, z rim lift, w alpha cutoff (0 = none)
    emissive: vec4<f32>,  // rgb, a normal scale
    matcap: vec4<f32>,    // rgb factor, a outline lighting mix
    rim: vec4<f32>,       // rgb, a outline width
    outline: vec4<f32>,   // rgb colour, a flags: 1 outline pass, 2 opaque (alpha forced to 1), 8 two-sided
    has_a: vec4<f32>,     // 1 when slot 0..3 holds a real picture
    has_b: vec4<f32>,     // slots 4..7
    xf: array<vec4<f32>, 16>, // per slot two rows of the uv transform: (a b c _), (d e f _)
}
@group(1) @binding(0) var<uniform> U0: U;
@group(1) @binding(1) var t0: texture_2d<f32>;
@group(1) @binding(2) var s0: sampler;
@group(1) @binding(3) var t1: texture_2d<f32>;
@group(1) @binding(4) var s1: sampler;
@group(1) @binding(5) var t2: texture_2d<f32>;
@group(1) @binding(6) var s2: sampler;
@group(1) @binding(7) var t3: texture_2d<f32>;
@group(1) @binding(8) var s3: sampler;
@group(1) @binding(9) var t4: texture_2d<f32>;
@group(1) @binding(10) var s4: sampler;
@group(1) @binding(11) var t5: texture_2d<f32>;
@group(1) @binding(12) var s5: sampler;
@group(1) @binding(13) var t6: texture_2d<f32>;
@group(1) @binding(14) var s6: sampler;
@group(1) @binding(15) var t7: texture_2d<f32>;
@group(1) @binding(16) var s7: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) view_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

fn slot_uv(slot: u32, uv: vec2<f32>) -> vec2<f32> {
    let r0 = U0.xf[slot * 2u];
    let r1 = U0.xf[slot * 2u + 1u];
    return vec2(r0.x * uv.x + r0.y * uv.y + r0.z, r1.x * uv.x + r1.y * uv.y + r1.z);
}

fn has(slot: u32) -> bool {
    if (slot < 4u) {
        return U0.has_a[slot] > 0.5;
    }
    return U0.has_b[slot - 4u] > 0.5;
}

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) skin_index: vec4<f32>,
    @location(4) skin_weight: vec4<f32>,
) -> VOut {
    let sm = skin_matrix(vec4<u32>(skin_index), skin_weight);
    let n3 = mat3x3<f32>(sm[0].xyz, sm[1].xyz, sm[2].xyz);
    let n_obj = normalize(n3 * normalize(normal));
    var world = (sm * vec4(position, 1.0)).xyz;
    let n_view = normalize((G.view * vec4(n_obj, 0.0)).xyz);
    var o: VOut;
    o.uv = uv;
    if ((i32(U0.outline.w) & 1) != 0) {
        // Outline: push the point out along its normal by the width (times the picture's green channel).
        var width = U0.rim.w * length(n3 * normalize(normal));
        if (U0.has_b.w > 0.5) {
            width = width * textureSampleLevel(t7, s7, slot_uv(7u, uv), 0.0).g;
        }
        world = world + n_obj * width;
        o.view_pos = (G.view * vec4(world, 1.0)).xyz;
        var p = G.view_proj * vec4(world, 1.0);
        p.z = p.z + 1e-6 * p.w;
        o.pos = p;
    } else {
        o.view_pos = (G.view * vec4(world, 1.0)).xyz;
        o.pos = G.view_proj * vec4(world, 1.0);
    }
    o.normal = n_view;
    return o;
}

fn linearstep(a: f32, b: f32, t: f32) -> f32 {
    return clamp((t - a) / (b - a), 0.0, 1.0);
}

@fragment
fn fs_main(in: VOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let flags = i32(U0.outline.w);
    let is_outline = (flags & 1) != 0;
    let opaque = (flags & 2) != 0;
    let pi = 3.14159265358979;

    // Derivatives first, before any discard.
    let q0 = dpdx(in.view_pos);
    let q1 = dpdy(in.view_pos);
    let uv = in.uv;
    let nuv = slot_uv(2u, uv);
    let st0 = dpdx(nuv);
    let st1 = dpdy(nuv);

    var diffuse = vec4(U0.color.rgb, U0.color.a);
    if (has(0u)) {
        diffuse = diffuse * textureSample(t0, s0, slot_uv(0u, uv));
    }
    var shade_col = U0.shade.rgb;
    if (has(1u)) {
        shade_col = shade_col * textureSample(t1, s1, slot_uv(1u, uv)).rgb;
    }
    var shift = U0.shade.a;
    if (has(5u)) {
        shift = shift + textureSample(t5, s5, slot_uv(5u, uv)).r;
    }
    var emissive = U0.emissive.rgb;
    if (has(3u)) {
        emissive = emissive * textureSample(t3, s3, slot_uv(3u, uv)).rgb;
    }
    var map_n = vec3(0.0, 0.0, 1.0);
    if (has(2u)) {
        map_n = textureSample(t2, s2, nuv).xyz * 2.0 - 1.0;
        map_n = vec3(map_n.xy * U0.emissive.a, map_n.z);
    }
    let rim_tex = select(vec3(1.0), textureSample(t6, s6, slot_uv(6u, uv)).rgb, has(6u));

    if (U0.misc.w > 0.0 && diffuse.a < U0.misc.w) {
        discard;
    }

    let face = select(-1.0, 1.0, front);
    var normal = normalize(in.normal);
    if (!is_outline && U0.outline.w >= 8.0) {
        normal = normal * face;
    }
    if (is_outline) {
        normal = -normal;
    }
    if (has(2u)) {
        // Tangent frame from screen derivatives (three's getTangentFrame), with the face direction folded in for two-sided.
        let q1perp = cross(q1, normal);
        let q0perp = cross(normal, q0);
        let t = q1perp * st0.x + q0perp * st1.x;
        let b = q1perp * st0.y + q0perp * st1.y;
        let det = max(dot(t, t), dot(b, b));
        let sc = select(inverseSqrt(det), 0.0, det == 0.0);
        normal = normalize(t * sc * map_n.x + b * sc * map_n.y + normal * map_n.z);
    }

    // Lights.
    let toony = U0.misc.x;
    var direct = vec3(0.0);
    var spec = vec3(0.0);
    for (var i = 0u; i < L.counts.x; i = i + 1u) {
        let ld = normalize((G.view * vec4(L.dirs[i].dir.xyz, 0.0)).xyz);
        let lc = L.dirs[i].color.rgb;
        let dot_nl = clamp(dot(normal, ld), -1.0, 1.0);
        spec = spec + lc;
        let shading = linearstep(-1.0 + toony, 1.0 - toony, dot_nl + shift);
        direct = direct + lc * (mix(shade_col, diffuse.rgb, shading) / pi);
    }
    let irradiance = L.ambient.rgb;
    let indirect = irradiance * (diffuse.rgb / pi);
    spec = (spec + irradiance) / pi;
    var col = direct + indirect;

    // Rim and matcap.
    let view_dir = normalize(-in.view_pos);
    var rim = U0.rim.rgb * pow(clamp(1.0 - dot(view_dir, normal) + U0.misc.z, 0.0, 1.0), U0.misc.y);
    if (has(4u)) {
        let x = normalize(vec3(view_dir.z, 0.0, -view_dir.x));
        let y = cross(view_dir, x);
        let sphere = 0.5 + 0.5 * vec2(dot(x, normal), -dot(y, normal));
        rim = rim + U0.matcap.rgb * textureSample(t4, s4, slot_uv(4u, sphere)).rgb;
    }
    rim = rim * rim_tex;
    col = col + spec * rim;
    col = col + emissive;

    if (is_outline) {
        col = U0.outline.rgb * mix(vec3(1.0), col, U0.matcap.a);
    }
    var alpha = diffuse.a;
    if (opaque) {
        alpha = 1.0;
    }
    return vec4(finish_color(col), alpha);
}
