// Makes an environment (three's PMREMGenerator): a pass draws one level's block of six faces.
struct Pass {
    origin: vec2<f32>,  // of the block, in texels
    size: f32,          // of a face
    step: f32,          // 0 the scene's faces, 1 blur, 2 rougher, 3 copy
    mip: f32,           // the level it reads
    amount: f32,        // the blur's sigma, or the roughness to add
}
@group(0) @binding(0) var<uniform> P: Pass;
@group(0) @binding(1) var faces: texture_2d_array<f32>;
@group(0) @binding(2) var from_t: texture_2d<f32>;
@group(0) @binding(3) var from_s: sampler;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    return vec4(f32((vi << 1u) & 2u) * 2.0 - 1.0, f32(vi & 2u) * 2.0 - 1.0, 0.0, 1.0);
}

const PI: f32 = 3.141592653589793;

fn face_dir(face: i32, u: f32, v: f32) -> vec3<f32> {
    if (face == 0) { return vec3(1.0, v, u); }
    if (face == 1) { return vec3(-u, 1.0, -v); }
    if (face == 2) { return vec3(-u, v, 1.0); }
    if (face == 3) { return vec3(-1.0, v, -u); }
    if (face == 4) { return vec3(-u, -1.0, v); }
    return vec3(u, v, -1.0);
}

fn radical_inverse(bits_in: u32) -> f32 {
    var bits = bits_in;
    bits = (bits << 16u) | (bits >> 16u);
    bits = ((bits & 0x55555555u) << 1u) | ((bits & 0xAAAAAAAAu) >> 1u);
    bits = ((bits & 0x33333333u) << 2u) | ((bits & 0xCCCCCCCCu) >> 2u);
    bits = ((bits & 0x0F0F0F0Fu) << 4u) | ((bits & 0xF0F0F0F0u) >> 4u);
    bits = ((bits & 0x00FF00FFu) << 8u) | ((bits & 0xFF00FF00u) >> 8u);
    return f32(bits) * 2.3283064365386963e-10;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy - P.origin;
    let cell = floor(p / P.size);
    let face = i32(cell.x + cell.y * 3.0);
    let q = p - cell * P.size;
    if (P.step == 0.0) {
        // The atlas has its rows from the bottom up.
        return vec4(textureLoad(faces, vec2<i32>(i32(q.x), i32(P.size) - 1 - i32(q.y)), face, 0).rgb, 1.0);
    }
    let uv = (q - 1.0) / (P.size - 2.0) * 2.0 - 1.0;
    let n = normalize(face_dir(face, uv.x, uv.y));
    if (P.step == 3.0 || P.amount < 0.001) {
        return vec4(env_level(from_t, from_s, n, P.mip), 1.0);
    }
    let up = select(vec3(1.0, 0.0, 0.0), vec3(0.0, 0.0, 1.0), abs(n.z) < 0.999);
    let tx = normalize(cross(up, n));
    let ty = cross(n, tx);
    var sum = vec3(0.0);
    var weight = 0.0;
    if (P.step == 1.0) {
        // A Gaussian on the sphere: 20 samples on a golden-angle spiral, cut off at three sigma.
        let sigma = P.amount;
        let far = min(3.0 * sigma, PI);
        let cut = 1.0 - exp(-0.5 * far * far / (sigma * sigma));
        for (var i = 0; i < 20; i++) {
            let theta = sigma * sqrt(-2.0 * log(1.0 - (f32(i) + 0.5) / 20.0 * cut));
            let phi = f32(i) * 2.39996322973;
            let w = sin(theta) / theta;
            sum += w * env_level(from_t, from_s, cos(theta) * n + sin(theta) * (cos(phi) * tx + sin(phi) * ty), P.mip);
            weight += w;
        }
    } else {
        // GGX's visible normals, seen from straight above.
        let alpha = P.amount * P.amount;
        for (var i = 0u; i < 256u; i++) {
            let r = sqrt(f32(i) / 256.0);
            let phi = 2.0 * PI * radical_inverse(i);
            let t = r * vec2(cos(phi), sin(phi));
            let h = normalize(vec3(alpha * t, sqrt(max(0.0, 1.0 - dot(t, t)))));
            let l = normalize(2.0 * h.z * (tx * h.x + ty * h.y + n * h.z) - n);
            let w = max(dot(n, l), 0.0);
            sum += w * env_level(from_t, from_s, l, P.mip);
            weight += w;
        }
    }
    return vec4(sum / max(weight, 0.0001), 1.0);
}
