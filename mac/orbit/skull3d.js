import * as THREE from 'three';

// MATRIX's core in 3D: a skull modelled here from a few soft shapes, its surface written in ones and zeros that run
// down it. It turns with the core's arcs (core.js).
const AROUND = 160, DOWN = 120;
const V = (x, y, z) => [x, y, z];
const SOLID = [ // centre, radii (y up, z to the front)
  [V(0, 0.3, -0.1), V(0.64, 0.58, 0.76)],
  [V(0, 0.2, 0.36), V(0.5, 0.36, 0.34)],
  [V(0, -0.14, 0.28), V(0.46, 0.46, 0.42)],
  [V(0.38, -0.12, 0.36), V(0.17, 0.1, 0.24)],
  [V(-0.38, -0.12, 0.36), V(0.17, 0.1, 0.24)],
  [V(0, -0.52, 0.24), V(0.38, 0.4, 0.44)],
];
const HOLLOW = [
  [V(0.23, 0.05, 0.68), V(0.18, 0.15, 0.27)],
  [V(-0.23, 0.05, 0.68), V(0.18, 0.15, 0.27)],
  [V(0, -0.17, 0.74), V(0.085, 0.14, 0.18)],
  [V(0.56, -0.36, 0.28), V(0.19, 0.15, 0.28)],
  [V(-0.56, -0.36, 0.28), V(0.19, 0.15, 0.28)],
];
const oval = (p, [c, r]) => {
  const k = Math.hypot((p[0] - c[0]) / r[0], (p[1] - c[1]) / r[1], (p[2] - c[2]) / r[2]);
  return (k - 1) * Math.min(...r);
};
const smin = (a, b, k) => {
  const h = Math.max(k - Math.abs(a - b), 0) / k;
  return Math.min(a, b) - h * h * k * 0.25;
};
const solid = (p) => SOLID.reduce((d, s) => smin(d, oval(p, s), 0.1), 9);
const carved = (p) => HOLLOW.reduce((d, s) => -smin(-d, oval(p, s), 0.05), solid(p));
// How far out the surface is from the middle along a direction (the first solid point coming in from outside).
function reach(dir, f) {
  const at = (t) => f([dir[0] * t, dir[1] * t - 0.1, dir[2] * t]);
  for (let t = 1.3; t > 0.05; t -= 0.02) {
    if (at(t) > 0) continue;
    let lo = t, hi = t + 0.02;
    for (let i = 0; i < 6; i++) { const m = (lo + hi) / 2; if (at(m) > 0) hi = m; else lo = m; }
    return lo;
  }
  return 0.05;
}
function geometry() {
  const g = new THREE.SphereGeometry(1, AROUND, DOWN), pos = g.attributes.position;
  const hollow = new Float32Array(pos.count);
  for (let i = 0; i < pos.count; i++) {
    const d = [pos.getX(i), pos.getY(i), pos.getZ(i)], r = reach(d, carved);
    hollow[i] = Math.min(1, Math.max(0, (reach(d, solid) - r) / 0.12));
    pos.setXYZ(i, d[0] * r, d[1] * r - 0.1, d[2] * r);
  }
  g.setAttribute('hollow', new THREE.BufferAttribute(hollow, 1));
  g.computeVertexNormals();
  return g;
}
function digits() {
  const c = document.createElement('canvas');
  c.width = 128; c.height = 64;
  const x = c.getContext('2d');
  x.fillStyle = '#fff';
  x.font = '700 66px Consolas, Menlo, monospace';
  x.textAlign = 'center';
  x.textBaseline = 'middle';
  x.fillText('0', 32, 34);
  x.fillText('1', 96, 34);
  const t = new THREE.CanvasTexture(c);
  t.generateMipmaps = false;
  t.minFilter = THREE.LinearFilter;
  return t;
}

export function buildSkull3D(radius) {
  const material = new THREE.ShaderMaterial({
    uniforms: { map: { value: digits() }, time: { value: 0 }, size: { value: radius } },
    // Drawn as if one radius nearer, so the core's flat disc, through the skull's middle, doesn't cut it.
    vertexShader: `
      attribute float hollow; uniform float size; varying vec3 vP; varying vec3 vN; varying float vH;
      void main() {
        vP = position; vH = hollow; vN = normalize(normalMatrix * normal);
        vec4 mv = modelViewMatrix * vec4(position, 1.0);
        gl_Position = projectionMatrix * mv;
        vec4 near = projectionMatrix * (mv + vec4(0.0, 0.0, size, 0.0));
        gl_Position.z = near.z / near.w * gl_Position.w;
      }`,
    fragmentShader: `
      uniform sampler2D map; uniform float time; varying vec3 vP; varying vec3 vN; varying float vH;
      float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
      void main() {
        vec2 g = vec2((atan(vP.x, vP.z) / 6.2831853 + 0.5) * 46.0, -vP.y * 15.0 + 20.0);
        vec2 cell = floor(g), f = fract(g);
        float bit = step(0.5, hash(cell + floor(time * 1.5 + hash(cell) * 9.0)));
        float ink = texture2D(map, vec2((f.x + bit) * 0.5, 1.0 - f.y)).a;
        float behind = mod(time * (5.0 + 8.0 * hash(vec2(cell.x, 3.0))) + 50.0 * hash(vec2(cell.x, 7.0)) - cell.y, 42.0);
        float wave = behind < 9.0 ? 1.0 - behind / 9.0 : 0.0;
        float light = 0.22 + 0.78 * max(dot(normalize(vN), normalize(vec3(-0.35, 0.45, 0.85))), 0.0);
        // teeth: a line between the rows and the gaps beside each
        float mouth = step(-0.66, vP.y) * step(vP.y, -0.36) * step(0.36, vP.z) * step(abs(vP.x), 0.25);
        float gap = max(step(0.8, fract(vP.x * 12.0 + 0.4)), step(abs(vP.y + 0.51), 0.02));
        light *= (1.0 - 0.94 * vH) * (1.0 - 0.85 * mouth * gap);
        vec3 green = vec3(0.0, 1.0, 0.055);
        vec3 col = green * light * (0.24 + ink * (0.85 + 0.6 * wave)) + vec3(0.6, 0.75, 0.62) * ink * light * smoothstep(0.8, 1.0, wave);
        gl_FragColor = vec4(col, 1.0);
      }`,
  });
  const mesh = new THREE.Mesh(geometry(), material);
  mesh.scale.setScalar(radius);
  return { mesh, update(now) { material.uniforms.time.value = (now / 1000) % 3600; } };
}
