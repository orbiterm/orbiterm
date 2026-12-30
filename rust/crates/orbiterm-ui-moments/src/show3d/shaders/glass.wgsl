// The glass layer over the cracks: condensation fog, rime, pressure-loss haze, the explosive-decompression fog, vapour wisps,
// the seal front, the heat bloom and the plasma flash (GLASS_FS of glass.js). A full-screen pass; kit prelude first.
// Attribute: position (vec3, a quad in clip space).
struct Params {
    a: vec4<f32>,       // uT, aspect, number of hits, 0
    seal: vec4<f32>,    // seal from, seal to
    at: vec4<f32>,      // each hit's time
    prop: vec4<f32>,    // how long each takes to spread
    s: vec4<f32>,       // strength
    max_r: vec4<f32>,   // reach in screen heights
    core: array<vec4<f32>, 2>,  // the cores (x, y of 0 and 1), (x, y of 2 and 3), x in screen heights
}
@group(1) @binding(0) var<uniform> U: Params;
// The crack distance field of each hit: (distance in heights, layer + 1, radius 0..1, weight). RGBA16F, filtered.
@group(1) @binding(1) var t_field0: texture_2d<f32>;
@group(1) @binding(2) var s_field0: sampler;
@group(1) @binding(3) var t_field1: texture_2d<f32>;
@group(1) @binding(4) var s_field1: sampler;
@group(1) @binding(5) var t_field2: texture_2d<f32>;
@group(1) @binding(6) var s_field2: sampler;
@group(1) @binding(7) var t_field3: texture_2d<f32>;
@group(1) @binding(8) var s_field3: sampler;
// 9 x 40, RGBA32F, read with textureLoad: the vapour wisps' paths (x, y, alpha, width) per point, 10 rows per hit.
@group(1) @binding(9) var t_wisp: texture_2d<f32>;
@group(1) @binding(10) var s_wisp: sampler;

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

fn sm(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
fn sq(x: f32) -> f32 { return x * x; }

fn hash(p_in: vec2<f32>) -> f32 {
    var p = fract(p_in * vec2(123.34, 456.21));
    p = p + vec2(dot(p, p + vec2(45.32)));
    return fract(p.x * p.y);
}
fn vn(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}
fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var a = 0.5;
    var s = 0.0;
    for (var i = 0; i < 4; i++) {
        s += a * vn(p);
        p = p * 2.03;
        a = a * 0.5;
    }
    return s;
}

fn t_at(i: i32) -> f32 { return U.at[i]; }
fn t_prop(i: i32) -> f32 { return U.prop[i]; }
fn strength(i: i32) -> f32 { return U.s[i]; }
fn max_r(i: i32) -> f32 { return U.max_r[i]; }
fn core_of(i: i32) -> vec2<f32> {
    let c = U.core[i / 2];
    return select(c.xy, c.zw, (i & 1) == 1);
}

fn t_open(i: i32, r_n: f32) -> f32 { return t_at(i) + t_prop(i) * (1.0 - pow(1.0 - min(1.0, r_n / 1.2), 1.0 / 2.2)); }
fn t_close(r_n: f32) -> f32 { return mix(U.seal.x, U.seal.y, clamp(1.0 - r_n, 0.0, 1.0)); }
fn t_clr(r_n: f32) -> f32 { return U.seal.x + (0.30 + 0.32 * (1.0 - r_n)) * (U.seal.y - U.seal.x); }

fn over(s: vec4<f32>, dst: vec4<f32>) -> vec4<f32> { return s + (1.0 - s.a) * dst; }

fn field(i: i32, uv: vec2<f32>) -> vec4<f32> {
    switch i {
        case 0: { return textureSampleLevel(t_field0, s_field0, uv, 0.0); }
        case 1: { return textureSampleLevel(t_field1, s_field1, uv, 0.0); }
        case 2: { return textureSampleLevel(t_field2, s_field2, uv, 0.0); }
        default: { return textureSampleLevel(t_field3, s_field3, uv, 0.0); }
    }
}

fn hit_layer(i: i32, v_uv: vec2<f32>) -> vec4<f32> {
    let uT = U.a.x;
    let F = field(i, v_uv);
    let d = F.x;
    let r_n = F.z;
    let w = F.w;
    if (d > 0.26) { return vec4(0.0); }
    let p = v_uv * vec2(U.a.y, 1.0);
    let tO = t_open(i, r_n);
    let tC = t_clr(r_n);
    let age = uT - tO;
    if (age < 0.0) { return vec4(0.0); }
    let tCe = min(tC, 14400.0);
    let core = core_of(i);
    let dC = length(p - core);
    let coreW = exp(-dC / 0.07);
    let sealed = sm(tCe - 100.0, tCe + 500.0, uT);
    // A: condensation, a thin fogged band along the cracks, a short local fog flash at the cores only
    let R = (0.003 + 0.009 * (1.0 - exp(-age / 1500.0))) * (0.6 + 0.8 * w) * (1.0 + 1.2 * coreW);
    let e = R * (0.5 + 1.0 * fbm(p * 9.0));
    let flash = strength(i) * coreW * exp(-sq((uT - t_at(i) - 150.0) / 130.0));
    var aFog = (0.035 * pow(1.0 - sm(0.0, e, d), 2.2) * (0.85 + 0.3 * fbm(p * 9.0)) * (1.0 + 0.6 * coreW) + 0.07 * flash) * (1.0 - sealed);
    aFog = min(aFog, 0.04 + 0.05 * coreW);
    // B: rime hugging the crack line
    let prog = clamp((uT - 6300.0) / 5000.0, 0.0, 1.0);
    let rimeReach = 0.12 + 1.0 * pow(prog, 0.8);
    let gR = sm(tO + 250.0, tO + 2850.0, uT) * (1.0 - sm(tC - 700.0, tC - 300.0, uT)) * (1.0 - sm(rimeReach - 0.12, rimeReach, r_n));
    var aFr = 0.10 * (1.0 - sm(0.0, 0.0030 + 0.0026 * prog, d)) * (0.5 + 0.5 * fbm(p * 14.0 + vec2(uT * 0.00006))) * gR * sm(0.02, 0.06, dC);
    // pressure-loss fog hugging the cracks
    var aPf = 0.034 * (1.0 - 0.5 * sm(8000.0, 11400.0, uT)) * (0.2 + 0.8 * fbm(p * 11.0 + vec2(uT * 0.0013, -uT * 0.0009) + vec2(f32(i) * 5.0))) * (1.0 - sm(0.0, 0.03, d)) * sm(tO, tO + 600.0, uT) * (1.0 - sealed);
    // C: a faint frost bloom at the core
    var aCb = 0.0;
    let agH = uT - t_at(i);
    if (agH > 0.0 && uT < 8700.0) {
        aCb = 0.10 * exp(-dC / 0.035) * sm(0.0, 900.0, agH) * (1.0 - sm(2500.0, 5500.0, agH)) * (1.0 - sealed);
    }
    // seal front: a faint highlight with a darker wet edge, tip -> core from 11.4 s
    var aWet = 0.0;
    var aHi = 0.0;
    if (uT > U.seal.x - 50.0 && uT < U.seal.y + 200.0) {
        let hf = clamp((uT - U.seal.x) / (U.seal.y - U.seal.x), 0.0, 1.0);
        let rf = 1.0 - hf;
        let band = (1.0 - sm(0.02, 0.10, abs(r_n - rf))) * sm(0.10, 0.22, r_n) * (1.0 - sm(0.8, 0.92, hf));
        aWet = 0.20 * band * (1.0 - sm(0.0, 0.0045, d));
        aHi = 0.12 * band * (1.0 - sm(0.0, 0.0014, d)) * (1.0 - sm(0.55, 0.72, hf));
    }
    let tip = sm(0.07, 0.22, w);
    aFog *= tip;
    aFr *= tip;
    aPf *= tip;
    let hfG = clamp((uT - U.seal.x) / (U.seal.y - U.seal.x), 0.0, 1.0);
    let gone = 1.0 - sm(0.28, 0.46, hfG);
    aFog *= gone;
    aFr *= gone;
    aPf *= gone;
    aCb *= gone;
    var o = vec4(vec3(0.74, 0.82, 0.92) * aFr, aFr);
    o += (1.0 - o.a) * vec4(vec3(0.86, 0.89, 0.93) * aFog, aFog);
    o += (1.0 - o.a) * vec4(vec3(0.85, 0.88, 0.93) * aPf, aPf);
    o += (1.0 - o.a) * vec4(vec3(0.92, 0.95, 1.0) * aCb, aCb);
    o += (1.0 - o.a) * vec4(vec3(0.08, 0.10, 0.13) * aWet, aWet);
    o += (1.0 - o.a) * vec4(vec3(1.0) * aHi, aHi);
    let cap = 0.45;
    if (o.a > cap) { o = o * (cap / o.a); }
    return o * sm(20.0, 70.0, agH);
}

// distance to a segment, and where along it (h) in .y
fn sd_seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-9), 0.0, 1.0);
    return vec2(length(pa - ba * h), h);
}

fn wisp_at(i: i32, k: i32, j: i32) -> vec4<f32> {
    return textureLoad(t_wisp, vec2<i32>(j, i * 10 + k), 0);
}

fn vapour(i: i32, p: vec2<f32>) -> vec4<f32> {
    let uT = U.a.x;
    let core = core_of(i);
    let dc = p - core;
    let r = length(dc);
    let agH = uT - t_at(i);
    if (r > 0.27 || agH < 40.0 || uT > 8800.0) { return vec4(0.0); }
    var acc = 0.0;
    for (var k = 0; k < 10; k++) {
        let h0 = wisp_at(i, k, 0);
        if (h0.b <= 0.0) { continue; }
        let row = i * 10 + k;
        var prev = h0.xy;
        for (var j = 0; j < 8; j++) {
            let nxt = wisp_at(i, k, j + 1).xy;
            let sd = sd_seg(p, prev, nxt);
            let d = sd.x;
            let s = (f32(j) + sd.y) / 8.0;
            let w = mix(0.0009, 0.0074, s) * h0.a;
            if (d < w) {
                let edge = 1.0 - sm(0.15 * w, w, d);
                let nb = 0.7 + 0.3 * sm(0.1, 0.9, vn(vec2(s * 5.0 + f32(row) * 3.1, d / w * 0.8 + uT * 0.0007)));
                let a = h0.b * edge * nb * sm(0.0, 0.4, s) * (1.0 - sm(0.55, 1.0, s)) * 1.8;
                acc = 1.0 - (1.0 - acc) * (1.0 - a);
            }
            prev = nxt;
        }
    }
    // swirling fog cone at the hole
    let R = 0.074;
    let rot = agH * 0.0016 * (1.0 - clamp(r / R, 0.0, 1.0)) + f32(i);
    let q = mat2x2<f32>(cos(rot), -sin(rot), sin(rot), cos(rot)) * dc;
    let fog = 0.25 * pow(1.0 - sm(0.0, R, r), 1.6) * (0.4 + 0.6 * fbm(q * 34.0 + vec2(f32(i) * 5.0))) * sm(40.0, 180.0, agH) * (1.0 - sm(500.0, 1150.0, agH));
    let a = clamp(acc * (1.0 - 0.65 * sm(5500.0, 8600.0, uT)) + fog, 0.0, 0.3);
    return vec4(vec3(0.91, 0.95, 1.0) * a, a);
}

// explosive-decompression fog: traced back through the inflow to its source, streaks stretched along the flow
fn veil(i: i32, p: vec2<f32>) -> vec4<f32> {
    let uT = U.a.x;
    let core = core_of(i);
    let dc = p - core;
    let r = length(dc);
    let agH = uT - t_at(i);
    let Rs = select(0.39, 0.60, i >= 2);
    if (agH < 17.0 || agH > 1500.0 || r > Rs * 1.5 || uT > 8800.0) { return vec4(0.0); }
    let age = min(agH, 1300.0) / 1000.0;
    var d = dc;
    let dt = age / 8.0;
    for (var k = 0; k < 8; k++) {
        let rk = max(length(d), 1e-4);
        let v = 0.185 + 0.93 * exp(-rk / 0.09);
        let e = d / rk;
        let tg = vec2(-e.y, e.x);
        d = d + (e - 0.25 * tg) * v * dt;
    }
    let src = 1.0 - sm(0.55 * Rs, Rs, length(d));
    let sd = f32(i) * 7.3;
    var acc = 0.0;
    let dtl = 0.05;
    var ds = d;
    for (var k = 0; k < 7; k++) {
        var q = (core + ds) * 3.0 + vec2(sd, 1.7);
        let wp = vec2(vn(q * 0.6 + vec2(3.1, sd)), vn(q * 0.6 + vec2(7.7, 2.0 * sd))) - vec2(0.5);
        q = q + wp * 2.6;
        acc += 0.62 * vn(q) + 0.38 * vn(q * 2.1 + vec2(5.2, 1.3 + sd));
        let rk = max(length(ds), 1e-4);
        let v = 0.185 + 0.93 * exp(-rk / 0.09);
        let e = ds / rk;
        let tg = vec2(-e.y, e.x);
        ds = ds + (e - 0.25 * tg) * v * dtl;
    }
    let n = clamp(0.5 + (acc / 7.0 - 0.5) * 2.3, 0.0, 1.0);
    let cov = 0.42 + 0.58 * sm(0.10, 0.85, n);
    let form = sm(17.0, 120.0, agH);
    let clear = 1.0 - sm(780.0, 1300.0, agH);
    let dens = 1.0 + 0.5 * exp(-r / 0.045) * (1.0 - sm(500.0, 1300.0, agH));
    var a = 0.31 * cov * src * form * clear * dens * sm(0.005, 0.03, r);
    a = min(a, select(0.30, 0.35, r < 0.056));
    let col = 1.0 - sm(0.02, 0.04, r);
    let collar = 0.05 * col * (1.0 - sm(1300.0, 1500.0, agH)) * form;
    a = max(a, collar);
    return vec4(vec3(0.875, 0.91, 0.949) * a, a);
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let uT = U.a.x;
    let n = i32(U.a.z);
    var o = vec4(0.0);
    let p = v.uv * vec2(U.a.y, 1.0);
    for (var i = 0; i < 4; i++) {
        if (i >= n) { break; }
        o = over(hit_layer(i, v.uv), o);
    }
    for (var i = 0; i < 4; i++) {
        if (i >= n) { break; }
        o = over(veil(i, p), o);
        o = over(vapour(i, p), o);
    }
    for (var i = 0; i < 4; i++) {
        if (i >= n) { break; }
        let age = uT - t_at(i);
        if (age < 0.0 || age > 700.0) { continue; }
        let r = length(p - core_of(i));
        let s = strength(i);
        // heat bloom in the glass: one soft gradient, orange to dull red, gone by ~560 ms
        {
            let hR = (0.045 + 0.04 * s) * (1.0 + age / 500.0);
            let ht = select(0.45, 0.30 + 0.15 * age / 120.0, age < 120.0) * (1.0 - sm(120.0, 560.0, age));
            let hd = pow(1.0 - sm(0.0, hR, r), 1.7);
            let hc = mix(vec3(1.0, 0.52, 0.16), vec3(0.52, 0.1, 0.06), sm(20.0, 400.0, age));
            let a = ht * hd * (0.6 + 0.4 * s);
            o = over(vec4(hc * a, a), o);
        }
        // plasma flash on the glass: one soft white-blue disk, full strength on the contact frame, 40 ms decay
        {
            let R = 0.05 * (1.0 + s);
            let dk = 1.0 - sm(0.0, R, r);
            let a = 0.9 * dk * dk * exp(-age / 40.0);
            o = over(vec4(vec3(0.82, 0.9, 1.0) * a, a), o);
        }
    }
    return o;
}
