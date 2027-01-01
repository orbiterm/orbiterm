// Basic, Standard and Physical materials, lines and the depth-only occluder. Prelude is prepended.

struct VIn {
    @builtin(instance_index) iid: u32,
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) col: vec4<f32>,
    @location(4) sidx: vec4<f32>,
    @location(5) sw: vec4<f32>,
}
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) wpos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) col: vec4<f32>,
    @location(4) vdepth: f32,
}

fn inv_scale2(m: mat3x3<f32>) -> vec3<f32> {
    return vec3(1.0 / max(dot(m[0], m[0]), 1e-12), 1.0 / max(dot(m[1], m[1]), 1e-12), 1.0 / max(dot(m[2], m[2]), 1e-12));
}

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    var world: mat4x4<f32>;
    var nrm_m: mat3x3<f32>;
    var tint = O.color;
    if ((O.flags & 1u) != 0u) {
        let idx = vec4<u32>(vec4<i32>(round(v.sidx)));
        world = skin_matrix(idx, v.sw);
        let m3 = mat3x3<f32>(world[0].xyz, world[1].xyz, world[2].xyz);
        nrm_m = m3;
        let sc = inv_scale2(m3);
        nrm_m = mat3x3<f32>(m3[0] * sc.x, m3[1] * sc.y, m3[2] * sc.z);
    } else if ((O.flags & 2u) != 0u) {
        world = O.model * instance_matrix(v.iid);
        let m3 = mat3x3<f32>(world[0].xyz, world[1].xyz, world[2].xyz);
        let sc = inv_scale2(m3);
        nrm_m = mat3x3<f32>(m3[0] * sc.x, m3[1] * sc.y, m3[2] * sc.z);
        if ((O.flags & 4u) != 0u) {
            let c = M[O.col_base + v.iid / 4u][v.iid % 4u];
            tint = vec4(tint.rgb * c.rgb, tint.a);
        }
    } else {
        world = O.model;
        nrm_m = mat3x3<f32>(O.normal_mat[0].xyz, O.normal_mat[1].xyz, O.normal_mat[2].xyz);
    }
    let wp = world * vec4(v.pos, 1.0);
    o.wpos = wp.xyz;
    var n = nrm_m * v.nrm;
    if ((U.flags.x & F_BACK) != 0u) { n = -n; }
    o.nrm = n;
    o.uv = v.uv;
    o.col = vec4(v.col.rgb * tint.rgb, v.col.a * tint.a);
    let vp = G.view * wp;
    o.vdepth = -vp.z;
    o.clip = G.proj * vp;
    return o;
}

fn ddx3(v: vec3<f32>) -> vec3<f32> { return dpdx(v); }
fn ddy3(v: vec3<f32>) -> vec3<f32> { return -dpdy(v); }   // GL's y is up

fn pow2(x: f32) -> f32 { return x * x; }
fn pow4(x: f32) -> f32 { let x2 = x * x; return x2 * x2; }
fn sat(x: f32) -> f32 { return clamp(x, 0.0, 1.0); }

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
    let f = f_schlick(f0, f90, vh);
    return f * (v_ggx(alpha, nl, nv) * d_ggx(alpha, nh));
}

fn multiscatter(fab: vec2<f32>, spec: vec3<f32>, f90: f32) -> array<vec3<f32>, 2> {
    let fss_ess = spec * fab.x + vec3(f90 * fab.y);
    let ess = fab.x + fab.y;
    let ems = 1.0 - ess;
    let favg = spec + (vec3(1.0) - spec) * 0.047619;
    let fms = fss_ess * favg / (vec3(1.0) - ems * favg);
    return array<vec3<f32>, 2>(fss_ess, fms * ems);
}

struct Lit { dir: vec3<f32>, color: vec3<f32> }

fn dist_atten(d: f32, cutoff: f32, decay: f32) -> f32 {
    var f = 1.0 / max(pow(d, decay), 0.01);
    if (cutoff > 0.0) { f *= pow2(sat(1.0 - pow4(d / cutoff))); }
    return f;
}

fn env_sample(dir: vec3<f32>, rough: f32) -> vec3<f32> {
    return env_light(t_env, s_env, dir, rough) * U.env.x;
}

@fragment
fn fs_main(v: VOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let fl = U.flags.x;
    var dcol = vec4(U.color.rgb * v.col.rgb, U.color.a * v.col.a);
    if ((fl & F_MAP) != 0u) { dcol *= textureSample(t_map, s_map, slot_uv(v.uv, 0u)); }
    if ((fl & F_ALPHAMAP) != 0u) { dcol.a *= textureSample(t_alpha, s_alpha, slot_uv(v.uv, 6u)).g; }
    if ((fl & F_ALPHA_TEST) != 0u && dcol.a < U.params.z) { discard; }

    let view_dir = select(normalize(G.camera_pos.xyz - v.wpos), normalize((G.inv_view * vec4(0.0, 0.0, 1.0, 0.0)).xyz), G.ortho == 1u);
    var out_rgb: vec3<f32>;

    if (U.flags.y == 0u) {
        out_rgb = dcol.rgb;
    } else {
        var rough = U.params.x;
        var metal = U.params.y;
        if ((fl & F_ROUGH) != 0u) { rough *= textureSample(t_rough, s_rough, slot_uv(v.uv, 2u)).g; }
        if ((fl & F_METAL) != 0u) { metal *= textureSample(t_metal, s_metal, slot_uv(v.uv, 3u)).b; }

        let face = select(-1.0, 1.0, front);
        var normal = normalize(v.nrm);
        if ((fl & F_FLAT) != 0u) {
            normal = normalize(cross(ddx3(v.wpos), ddy3(v.wpos)));
        } else if ((fl & F_DOUBLE) != 0u) {
            normal = normal * face;
        }
        let non_perturbed = normal;
        if ((fl & F_NORMAL) != 0u) {
            let nuv = slot_uv(v.uv, 4u);
            let q0 = ddx3(v.wpos);
            let q1 = ddy3(v.wpos);
            let st0 = vec2(dpdx(nuv.x), dpdx(nuv.y));
            let st1 = vec2(-dpdy(nuv.x), -dpdy(nuv.y));
            let q1perp = cross(q1, normal);
            let q0perp = cross(normal, q0);
            let t = q1perp * st0.x + q0perp * st1.x;
            let b = q1perp * st0.y + q0perp * st1.y;
            let det = max(dot(t, t), dot(b, b));
            let sc = select(inverseSqrt(det), 0.0, det == 0.0);
            var mapn = textureSample(t_normal, s_normal, nuv).xyz * 2.0 - 1.0;
            mapn = vec3(mapn.xy * U.nscale.xy, mapn.z);
            let turn = select(1.0, face, (fl & F_DOUBLE) != 0u) * sc;
            normal = normalize(mat3x3<f32>(t * turn, b * turn, normal) * mapn);
        }
        var emissive = U.emissive.rgb;
        if ((fl & F_EMIS) != 0u) { emissive *= textureSample(t_emis, s_emis, slot_uv(v.uv, 1u)).rgb; }

        // lights_physical_fragment
        let dxy = max(abs(ddx3(non_perturbed)), abs(ddy3(non_perturbed)));
        let geometry_roughness = max(max(dxy.x, dxy.y), dxy.z);
        let roughness = min(max(rough, 0.0525) + geometry_roughness, 1.0);
        let diffuse_color = dcol.rgb;
        let diffuse_contrib = diffuse_color * (1.0 - metal);
        var spec_color = vec3(0.04);
        var f90 = 1.0;
        if (U.flags.y == 2u) {
            let ior = U.params2.z;
            let k = pow2((ior - 1.0) / (ior + 1.0));
            f90 = mix(U.params2.w, 1.0, metal);
            spec_color = min(vec3(k) * U.spec.rgb, vec3(1.0)) * U.params2.w;
        }
        let spec_blended = mix(spec_color, diffuse_color, metal);

        let nv = sat(dot(normal, view_dir));
        let dfg = textureSampleLevel(dfg_lut, dfg_samp, vec2(roughness, nv), 0.0).rg;
        let ess_ms = dfg.x + dfg.y;
        let ms_comp = vec3(1.0) + spec_blended * (1.0 / ess_ms - 1.0);

        var cc = 0.0;
        var cc_rough = 0.0;
        if (U.flags.y == 2u && U.params2.x > 0.0) {
            cc = sat(U.params2.x);
            cc_rough = min(max(U.params2.y, 0.0525) + geometry_roughness, 1.0);
        }

        var direct_diffuse = vec3(0.0);
        var direct_spec = vec3(0.0);
        var cc_direct = vec3(0.0);
        var li: Lit;
        // point lights
        for (var i = 0u; i < L.counts.y; i++) {
            let p = L.points[i];
            let lv = p.pos.xyz - v.wpos;
            let d = length(lv);
            li.dir = lv / d;
            li.color = p.color.rgb * dist_atten(d, p.pos.w, p.color.w);
            // RE_Direct_Physical
            let nl = sat(dot(normal, li.dir));
            let irr = nl * li.color;
            if (cc > 0.0) {
                let nlcc = sat(dot(non_perturbed, li.dir));
                cc_direct += nlcc * li.color * brdf_ggx(li.dir, view_dir, non_perturbed, vec3(0.04), 1.0, cc_rough);
            }
            direct_spec += irr * brdf_ggx(li.dir, view_dir, normal, spec_blended, f90, roughness) * ms_comp;
            let h = normalize(li.dir + view_dir);
            let fr = f_schlick(spec_color, f90, sat(dot(view_dir, h)));
            direct_diffuse += irr * (diffuse_contrib / 3.141592653589793) * (vec3(1.0) - fr);
        }
        for (var i = 0u; i < L.counts.z; i++) {
            let s = L.spots[i];
            let lv = s.pos.xyz - v.wpos;
            li.dir = normalize(lv);
            let ac = dot(li.dir, s.dir.xyz);
            let sa = smoothstep(s.cone.x, s.cone.y, ac);
            li.color = vec3(0.0);
            if (sa > 0.0) {
                li.color = s.color.rgb * sa * dist_atten(length(lv), s.pos.w, s.dir.w);
            }
            let nl = sat(dot(normal, li.dir));
            let irr = nl * li.color;
            if (cc > 0.0) {
                let nlcc = sat(dot(non_perturbed, li.dir));
                cc_direct += nlcc * li.color * brdf_ggx(li.dir, view_dir, non_perturbed, vec3(0.04), 1.0, cc_rough);
            }
            direct_spec += irr * brdf_ggx(li.dir, view_dir, normal, spec_blended, f90, roughness) * ms_comp;
            let h = normalize(li.dir + view_dir);
            let fr = f_schlick(spec_color, f90, sat(dot(view_dir, h)));
            direct_diffuse += irr * (diffuse_contrib / 3.141592653589793) * (vec3(1.0) - fr);
        }
        for (var i = 0u; i < L.counts.x; i++) {
            let dl = L.dirs[i];
            li.dir = dl.dir.xyz;
            li.color = dl.color.rgb;
            let nl = sat(dot(normal, li.dir));
            let irr = nl * li.color;
            if (cc > 0.0) {
                let nlcc = sat(dot(non_perturbed, li.dir));
                cc_direct += nlcc * li.color * brdf_ggx(li.dir, view_dir, non_perturbed, vec3(0.04), 1.0, cc_rough);
            }
            direct_spec += irr * brdf_ggx(li.dir, view_dir, normal, spec_blended, f90, roughness) * ms_comp;
            let h = normalize(li.dir + view_dir);
            let fr = f_schlick(spec_color, f90, sat(dot(view_dir, h)));
            direct_diffuse += irr * (diffuse_contrib / 3.141592653589793) * (vec3(1.0) - fr);
        }

        // indirect
        var irradiance = L.ambient.rgb;
        for (var i = 0u; i < L.counts.w; i++) {
            let hl = L.hemis[i];
            irradiance += mix(hl.ground.rgb, hl.sky.rgb, 0.5 * dot(normal, hl.dir.xyz) + 0.5);
        }
        var ibl_irr = vec3(0.0);
        var radiance = vec3(0.0);
        var cc_radiance = vec3(0.0);
        if ((fl & F_ENV) != 0u) {
            ibl_irr = 3.141592653589793 * env_sample(normal, 1.0);
            var rv = reflect(-view_dir, normal);
            rv = normalize(mix(rv, normal, pow4(roughness)));
            radiance = env_sample(rv, roughness);
            if (cc > 0.0) {
                var rc = reflect(-view_dir, non_perturbed);
                rc = normalize(mix(rc, non_perturbed, pow4(cc_rough)));
                cc_radiance = env_sample(rc, cc_rough);
            }
        }
        // RE_IndirectDiffuse_Physical
        let ms_d = multiscatter(dfg, spec_color, f90);
        let indirect_diffuse0 = irradiance * (diffuse_contrib / 3.141592653589793) * (vec3(1.0) - ms_d[0] - ms_d[1]);
        // RE_IndirectSpecular_Physical
        var cc_indirect = vec3(0.0);
        if (cc > 0.0) {
            let nvcc = sat(dot(non_perturbed, view_dir));
            let fabcc = textureSampleLevel(dfg_lut, dfg_samp, vec2(cc_rough, nvcc), 0.0).rg;
            cc_indirect = cc_radiance * (vec3(0.04) * fabcc.x + vec3(1.0 * fabcc.y));
        }
        let m_d = multiscatter(dfg, spec_color, f90);
        let m_m = multiscatter(dfg, diffuse_color, f90);
        let single = mix(m_d[0], m_m[0], metal);
        let multi = mix(m_d[1], m_m[1], metal);
        let diffuse_energy = diffuse_contrib * (vec3(1.0) - m_d[0] - m_d[1]);
        let cos_irr = ibl_irr / 3.141592653589793;
        let indirect_spec = radiance * single + multi * cos_irr;
        let indirect_diffuse = indirect_diffuse0 + diffuse_energy * cos_irr;

        var ao = 1.0;
        var ind_d = indirect_diffuse;
        var ind_s = indirect_spec;
        if ((fl & F_AO) != 0u) {
            ao = (textureSample(t_ao, s_ao, slot_uv(v.uv, 5u)).r - 1.0) * U.params.w + 1.0;
            ind_d *= ao;
            ind_s *= pow(sat(nv + ao), exp2(-16.0 * roughness - 1.0)) - 1.0 + ao;
        }
        var outgoing = direct_diffuse + ind_d + direct_spec + ind_s + emissive;
        if (cc > 0.0) {
            let nvcc = sat(dot(non_perturbed, view_dir));
            let fcc = f_schlick(vec3(0.04), 1.0, nvcc);
            outgoing = outgoing * (vec3(1.0) - cc * fcc) + (cc_direct + cc_indirect) * cc;
        }
        out_rgb = outgoing;
    }
    var rgb = finish_color_t(out_rgb, (fl & F_TONE) != 0u);
    if ((fl & F_FOG) != 0u) { rgb = apply_fog(rgb, v.vdepth); }
    return vec4(rgb, dcol.a);
}
