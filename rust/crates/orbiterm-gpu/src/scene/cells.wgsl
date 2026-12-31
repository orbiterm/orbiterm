// A finished picture in cells (cells.rs), after post.wgsl. Two draws: one pixel a cell (its colour, and which character or
// how large a square stands there), then the cells themselves on the frame.
// P.a.xy: a cell's size on the frame. P.b.xy: the picture's size in cells. P.c.rgb: what lies under them.

fn strength(c: vec3<f32>) -> f32 {
    let l = max(c.r, max(c.g, c.b));
    return l * l;
}
// The light's own colour, darker where there is little of it.
fn lit(sum: vec3<f32>, w: f32, floor_: f32, k: f32) -> vec3<f32> {
    let c = sum / w;
    return c / max(0.001, max(c.r, max(c.g, c.b))) * mix(floor_, 1.0, k);
}

// The characters: RAMP by how dense the light is, LINES where it lies along a line ( - / | \ _ ). `RAMP` is how many the
// first has.
const RAMP = 14.0;

@fragment
fn fs_pick_letters(v: FOut) -> @location(0) vec4<f32> {
    let cell = floor(v.pos.xy);
    var sum = vec3(0.0);
    var w = 0.0;
    var top = 0.0;
    var mean = vec2(0.0);
    var cov = vec3(0.0); // xx, yy, xy
    for (var j = 0; j < 6; j++) {
        for (var i = 0; i < 4; i++) {
            let at = (vec2(f32(i), f32(j)) + 0.5) / vec2(4.0, 6.0);
            let c = smp(t0, (cell + at) / P.b.xy).rgb;
            let l = strength(c);
            // y goes up here, as the light lies on the page
            let p = vec2(at.x - 0.5, 0.5 - at.y) * vec2(P.a.x / P.a.y, 1.0);
            sum += c * l;
            w += l;
            top = max(top, l);
            mean += p * l;
            cov += vec3(p * p, p.x * p.y) * l;
        }
    }
    if (top < 0.004) { return vec4(0.0); }
    mean /= w;
    cov = cov / w - vec3(mean * mean, mean.x * mean.y);
    let bright = sqrt(top);
    let fill = w / 24.0 / top;
    // how much longer than wide the light in the cell is, and which way it lies
    let d = cov.x - cov.y;
    let e = sqrt(d * d + 4.0 * cov.z * cov.z);
    let lies = e / max(1e-5, cov.x + cov.y);
    var n: f32;
    if (bright > 0.2 && fill < 0.5 && lies > 0.62) {
        let a = 0.5 * atan2(2.0 * cov.z, d); // -90..90 degrees
        var k = select(3.0, 1.0, a > 0.0);
        if (abs(a) < 0.3) { k = select(0.0, 4.0, mean.y < -0.22); } else if (abs(a) > 1.2) { k = 2.0; }
        n = RAMP + k;
    } else {
        let s = bright * mix(0.45, 1.0, smoothstep(0.0, 0.7, fill));
        n = clamp(floor(pow(s, 0.85) * RAMP), 1.0, RAMP - 1.0);
    }
    return vec4(lit(sum, w, 0.42, smoothstep(0.05, 0.75, bright)), n / 255.0);
}

@fragment
fn fs_letters(v: FOut) -> @location(0) vec4<f32> {
    let p = floor(v.pos.xy);
    let cell = floor(p / P.a.xy);
    let at = p - cell * P.a.xy;
    let t = textureLoad(t0, vec2<i32>(cell), 0);
    let n = floor(t.a * 255.0 + 0.5);
    var ink = 0.0;
    if (n > 0.5) { ink = textureLoad(t1, vec2<i32>(vec2(n * P.a.x + at.x, at.y)), 0).a; }
    return vec4(mix(P.c.rgb, t.rgb, ink), 1.0);
}

@fragment
fn fs_pick_dots(v: FOut) -> @location(0) vec4<f32> {
    let cell = floor(v.pos.xy);
    var sum = vec3(0.0);
    var w = 0.0;
    var top = 0.0;
    for (var j = 0; j < 3; j++) {
        for (var i = 0; i < 3; i++) {
            let c = smp(t0, (cell + (vec2(f32(i), f32(j)) + 0.5) / 3.0) / P.b.xy).rgb;
            let l = strength(c);
            sum += c * l;
            w += l;
            top = max(top, l);
        }
    }
    if (top < 0.003) { return vec4(0.0); }
    let s = sqrt(top) * mix(0.62, 1.0, smoothstep(0.0, 0.6, w / 9.0 / top));
    return vec4(lit(sum, w, 0.34, smoothstep(0.04, 0.7, s)), clamp(ceil(s * 3.4), 1.0, 3.0) / 3.0);
}

// Each a small square as large as the light is strong, in whole pixels.
@fragment
fn fs_dots(v: FOut) -> @location(0) vec4<f32> {
    let p = floor(v.pos.xy);
    let cell = floor(p / P.a.xy);
    let at = p - cell * P.a.xy;
    let t = textureLoad(t0, vec2<i32>(cell), 0);
    let n = floor(t.a * 3.0 + 0.5);
    let side = floor((1.0 + n) * P.a.x / 6.0 + 0.01);
    let on = n > 0.5 && at.x < side && at.y < side;
    return vec4(select(P.c.rgb, t.rgb, on), 1.0);
}
