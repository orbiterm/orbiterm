// The cockpit frame: three's MeshStandardMaterial with the original's hooks (per-vertex roughness, metal, cavity and env factors,
// a window wash, a narrow key on the ring, a red alert light, the ship's spill, a vignette), in WGSL. Kit prelude first.
// Attributes: position, normal, color (vec3), aPN (vec2), aMat (vec4: rough, metal, cavity, env), aH (vec3: height, key, o + d).
// The environment (the cabin room) is the material's env map, which the kit gives to a custom material at bindings 21 / 22.
struct Params {
    res: vec4<f32>,         // the target's size in pixels
    vig: vec4<f32>,         // vignette: x, y scale, from, to
    side: vec4<f32>,        // uSideDir.xy, uWinPhi, 0
    win_col: vec4<f32>,     // rgb, uWin
    alert_pos: vec4<f32>,   // view-space position, uKey
    alert_col: vec4<f32>,   // rgb, uAlert
    spill_pos: vec4<f32>,   // view-space position, 0
    spill_col: vec4<f32>,   // rgb, uSpill
}
@group(1) @binding(0) var<uniform> U: Params;
@group(1) @binding(22) var t_env: texture_2d<f32>;
@group(1) @binding(21) var s_env: sampler;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) vpos: vec3<f32>,     // view space
    @location(1) vnrm: vec3<f32>,     // view space
    @location(2) wnrm: vec3<f32>,
    @location(3) col: vec3<f32>,
    @location(4) pn: vec2<f32>,
    @location(5) mat: vec4<f32>,
    @location(6) h: vec3<f32>,
    @location(7) obj: vec3<f32>,
    @location(8) win_l: vec3<f32>,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) color: vec3<f32>,
           @location(3) a_pn: vec2<f32>, @location(4) a_mat: vec4<f32>, @location(5) a_h: vec3<f32>) -> VOut {
    var o: VOut;
    let mv = G.view * O.model;
    let vp = mv * vec4(position, 1.0);
    o.vpos = vp.xyz;
    let wn = normalize((O.normal_mat * vec4(normal, 0.0)).xyz);
    o.wnrm = wn;
    o.vnrm = normalize((G.view * vec4(wn, 0.0)).xyz);
    o.col = color;
    o.pn = a_pn;
    o.mat = a_mat;
    o.h = a_h;
    o.obj = position;
    let phi = U.side.z;
    let wl = normalize(vec3(-a_pn * cos(phi), -sin(phi)));
    o.win_l = (mv * vec4(wl, 0.0)).xyz;
    o.clip = G.proj * vp;
    return o;
}

fn ck_hash(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
fn ck_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(ck_hash(i), ck_hash(i + vec2(1.0, 0.0)), f.x), mix(ck_hash(i + vec2(0.0, 1.0)), ck_hash(i + vec2(1.0, 1.0)), f.x), f.y);
}
fn ck_smudge(p: vec3<f32>) -> f32 { return 0.65 * ck_noise(p.xy * 7.0 + vec2(3.1)) + 0.35 * ck_noise(p.xy * 13.0 - vec2(7.7)); }

fn sat(x: f32) -> f32 { return clamp(x, 0.0, 1.0); }
fn sm(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
fn f_schlick(f0: vec3<f32>, f90: f32, dot_vh: f32) -> vec3<f32> {
    let fresnel = exp2((-5.55473 * dot_vh - 6.98316) * dot_vh);
    return f0 * (1.0 - fresnel) + vec3(f90 * fresnel);
}
fn v_ggx(alpha: f32, dot_nl: f32, dot_nv: f32) -> f32 {
    let a2 = alpha * alpha;
    let gv = dot_nl * sqrt(a2 + (1.0 - a2) * dot_nv * dot_nv);
    let gl = dot_nv * sqrt(a2 + (1.0 - a2) * dot_nl * dot_nl);
    return 0.5 / max(gv + gl, 1e-6);
}
fn d_ggx(alpha: f32, dot_nh: f32) -> f32 {
    let a2 = alpha * alpha;
    let denom = dot_nh * dot_nh * (a2 - 1.0) + 1.0;
    return a2 / (3.141592653589793 * denom * denom);
}
fn brdf_ggx(l: vec3<f32>, v: vec3<f32>, n: vec3<f32>, f0: vec3<f32>, f90: f32, roughness: f32) -> vec3<f32> {
    let alpha = roughness * roughness;
    let h = normalize(l + v);
    let nl = sat(dot(n, l));
    let nv = sat(dot(n, v));
    let nh = sat(dot(n, h));
    let vh = sat(dot(v, h));
    return f_schlick(f0, f90, vh) * (v_ggx(alpha, nl, nv) * d_ggx(alpha, nh));
}
fn multiscatter(fab: vec2<f32>, spec: vec3<f32>, f90: f32) -> array<vec3<f32>, 2> {
    let fss_ess = spec * fab.x + vec3(f90 * fab.y);
    let ess = fab.x + fab.y;
    let ems = 1.0 - ess;
    let favg = spec + (vec3(1.0) - spec) * 0.047619;
    let fms = fss_ess * favg / (vec3(1.0) - ems * favg);
    return array<vec3<f32>, 2>(fss_ess, fms * ems);
}

// RE_Direct_Physical with a roughness of its own (the original's softer copies of the material)
struct Surf {
    n: vec3<f32>, v: vec3<f32>, diffuse_contrib: vec3<f32>, spec_color: vec3<f32>, spec_blended: vec3<f32>, ms_comp: vec3<f32>,
}
fn direct(s: Surf, l: vec3<f32>, color: vec3<f32>, rough: f32, diff: ptr<function, vec3<f32>>, spec: ptr<function, vec3<f32>>) {
    let irr = sat(dot(s.n, l)) * color;
    *spec += irr * brdf_ggx(l, s.v, s.n, s.spec_blended, 1.0, rough) * s.ms_comp;
    let h = normalize(l + s.v);
    let fr = f_schlick(s.spec_color, 1.0, sat(dot(s.v, h)));
    *diff += irr * (s.diffuse_contrib / 3.141592653589793) * (vec3(1.0) - fr);
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let ck_s = ck_smudge(v.obj);
    let diffuse_color = v.col * (0.9 + 0.2 * ck_s);
    let rough_f = v.mat.x * (0.88 + 0.24 * ck_s);
    let metal = v.mat.y;
    let n = normalize(v.vnrm);
    let view_dir = normalize(-v.vpos);
    let dxy = max(abs(dpdx(n)), abs(-dpdy(n)));
    let geometry_roughness = max(max(dxy.x, dxy.y), dxy.z);
    let roughness = min(max(rough_f, 0.0525) + geometry_roughness, 1.0);
    let diffuse_contrib = diffuse_color * (1.0 - metal);
    let spec_color = vec3(0.04);
    let spec_blended = mix(spec_color, diffuse_color, metal);
    let nv = sat(dot(n, view_dir));
    let dfg = textureSampleLevel(dfg_lut, dfg_samp, vec2(roughness, nv), 0.0).rg;
    let ms_comp = vec3(1.0) + spec_blended * (1.0 / max(dfg.x + dfg.y, 1e-3) - 1.0);
    var s = Surf(n, view_dir, diffuse_contrib, spec_color, spec_blended, ms_comp);

    var d_diff = vec3(0.0);
    var d_spec = vec3(0.0);
    let paint = select(1.0, 0.12, v.h.y < -0.5);
    let side_dir = U.side.xy;
    let side = mix(0.42, 1.0, clamp(0.5 + 0.5 * dot(normalize(v.pn), side_dir), 0.0, 1.0));
    let fall = 0.22 + 0.78 * exp(-v.h.x * 2.4);
    let win_dir = normalize(v.win_l);
    let win_rgb = U.win_col.rgb;
    // broad wash: the whole window is a big area light right behind the sleeve
    direct(s, win_dir, win_rgb * (U.win_col.a * side * fall), max(roughness, 0.62), &d_diff, &d_spec);
    // narrow key on the machined ring only
    if (v.h.y > 0.0) { direct(s, win_dir, win_rgb * (U.alert_pos.w * v.h.y * side * side), roughness, &d_diff, &d_spec); }
    if (U.alert_col.a > 0.0) {
        let la = U.alert_pos.xyz - v.vpos;
        let da = length(la);
        direct(s, la / da, U.alert_col.rgb * (U.alert_col.a * paint * sm(0.06, 0.4, v.h.x) / (0.25 + da * da)), max(roughness, 0.74), &d_diff, &d_spec);
    }
    if (U.spill_col.a > 0.0) {
        let ls = U.spill_pos.xyz - v.vpos;
        let ds = length(ls);
        direct(s, ls / ds, U.spill_col.rgb * (U.spill_col.a * paint / (0.2 + ds * ds)), max(roughness, 0.62), &d_diff, &d_spec);
    }

    // indirect: the cabin room, scaled by the vertex's env factor
    let wn = normalize(v.wnrm);
    let wv = normalize(G.camera_pos.xyz - (G.inv_view * vec4(v.vpos, 1.0)).xyz);
    let ibl_irr = 3.141592653589793 * env_light(t_env, s_env, wn, 1.0) * v.mat.w;
    var rv = reflect(-wv, wn);
    rv = normalize(mix(rv, wn, pow(roughness, 4.0)));
    let radiance = env_light(t_env, s_env, rv, roughness) * v.mat.w;
    let m_d = multiscatter(dfg, spec_color, 1.0);
    let m_m = multiscatter(dfg, diffuse_color, 1.0);
    let single = mix(m_d[0], m_m[0], metal);
    let multi = mix(m_d[1], m_m[1], metal);
    let diffuse_energy = diffuse_contrib * (vec3(1.0) - m_d[0] - m_d[1]);
    let cos_irr = ibl_irr / 3.141592653589793;
    let ind_spec = radiance * single + multi * cos_irr;
    let ind_diff = diffuse_energy * cos_irr;

    let cav = v.mat.z;
    var out_rgb = (d_diff + ind_diff + d_spec + ind_spec) * cav;
    let sc = v.clip.xy / U.res.xy * 2.0 - vec2(1.0);
    let rr = length(sc * U.vig.xy);
    out_rgb *= 1.0 - sm(U.vig.z, U.vig.w, rr);
    return vec4(finish_color(out_rgb), 1.0);
}
