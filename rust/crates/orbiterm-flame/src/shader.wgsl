// fire.js's fragment shader, line for line (y counted from the bottom as WebGL does).
struct U {
  res: vec2<f32>,
  t: f32,
  k: f32,
  reach: vec4<f32>,
  scale: f32,
  embers: f32,
  opacity: f32,
  mask: f32,
  radius: f32,
  gap: f32,
  pad1: f32,
  pad2: f32,
  pal: array<vec4<f32>, 6>,
}
@group(0) @binding(0) var<uniform> u: U;

// GLSL's smoothstep, also with the edges the other way round (the spec leaves that open).
fn sm(a: f32, b: f32, x: f32) -> f32 {
  let t = clamp((x - a) / (b - a), 0.0, 1.0);
  return t * t * (3.0 - 2.0 * t);
}
fn hash(p0: vec2<f32>) -> f32 {
  var p = fract(p0 * vec2<f32>(123.34, 456.21));
  p = p + vec2<f32>(dot(p, p + vec2<f32>(45.32)));
  return fract(p.x * p.y);
}
fn noise(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let w = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), w.x), mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), w.x), w.y);
}
fn fbm(p0: vec2<f32>) -> f32 {
  var p = p0;
  var v = 0.0;
  var a = 0.5;
  for (var i = 0; i < 3; i = i + 1) {
    v = v + a * noise(p);
    p = p * 2.1 + vec2<f32>(13.1);
    a = a * 0.5;
  }
  return v;
}
fn tongues(q: vec2<f32>, d: f32, speed: f32) -> f32 {
  let p = vec2<f32>(q.x + sin(q.y * 0.8 - u.t * 6.0) * 0.1, q.y * 0.42 - u.t * speed);
  let n = fbm(p + vec2<f32>(fbm(p * 0.7 + vec2<f32>(u.t * 0.5)) * 0.9, 0.0));
  return n * 1.5 - d - 0.05;
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
  let p = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
  return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
  let px = vec2<f32>(frag.x, u.res.y - frag.y);
  var d = 9.0;
  if (u.reach.x > 0.0) {
    let hump = mix(1.0, max(pow(max(sin(3.14159 * px.x / u.res.x), 0.000001), 0.7), 0.001), u.reach.w);
    d = min(d, px.y / (u.reach.x * hump));
  }
  if (u.reach.y > 0.0) { d = min(d, min(px.x, u.res.x - px.x) / u.reach.y); }
  if (u.reach.z > 0.0) { d = min(d, (u.res.y - px.y) / u.reach.z); }
  if (d > 1.5) { return vec4<f32>(0.0); }
  let q = px / u.scale;
  let fade = (1.0 - u.k) * 0.9;
  let back = tongues(q, d, 2.7) - fade;
  let front = tongues(q * 1.3 + vec2<f32>(7.3), d * 1.5, 3.5) - fade;
  let a_back = sm(0.0, 0.06, back);
  let a_front = sm(0.0, 0.06, front);
  var c = mix(u.pal[0].xyz, u.pal[1].xyz, sm(0.0, 0.45, back));
  c = mix(c, mix(u.pal[2].xyz, u.pal[3].xyz, sm(0.05, 0.5, front)), a_front);
  var a = max(a_back * 0.9, a_front);
  let base = sm(0.22, 0.0, d) * u.k;
  c = mix(c, u.pal[4].xyz, base * (1.0 - a_front) * 0.6);
  a = max(a, base * 0.75);
  let cell = vec2<f32>(px.x, px.y - u.t * u.scale * 2.4) / (u.scale * 0.85);
  let id = floor(cell);
  let off = vec2<f32>(hash(id + vec2<f32>(3.1)), hash(id + vec2<f32>(7.7))) - vec2<f32>(0.5);
  let ember = step(1.0 - u.embers, hash(id)) * sm(0.13, 0.0, length(fract(cell) - vec2<f32>(0.5) + off * 0.6)) * clamp(1.5 - d, 0.0, 1.0) * u.k;
  c = mix(c, u.pal[5].xyz, ember);
  a = max(a, ember);
  a = a * u.k;
  var out = vec4<f32>(c * a, a);
  // The canvas as the page lays it out: its opacity, a mask that fades its top, rounded corners.
  var keep = u.opacity;
  if (u.mask > 0.0) { keep = keep * clamp((1.0 - px.y / u.res.y) / u.mask, 0.0, 1.0); }
  if (u.radius > 0.0) {
    let half = u.res * 0.5;
    let e = abs(px - half) - (half - vec2<f32>(u.radius));
    keep = keep * clamp(0.5 - (length(max(e, vec2<f32>(0.0))) + min(max(e.x, e.y), 0.0) - u.radius), 0.0, 1.0);
  }
  if (u.gap > 0.0) {
    let within = fract(frag.xy / (u.gap * vec2<f32>(6.0, 8.0)));
    keep = keep * step(within.x, 5.0 / 6.0) * step(within.y, 7.0 / 8.0);
  }
  return out * keep;
}
