import * as THREE from 'three';
import { FullScreenQuad, Pass } from 'three/addons/postprocessing/Pass.js';

// The map in characters, for a theme that asks for it (--map: ascii, theme.js). The last step of the frame: the finished
// picture is cut into character cells; each cell takes its light's colour and a character, one that lies along the light
// where it's a line ( - / | \ _ ), else one as dense as the light is. Two draws: one pixel a cell (its colour, its
// character), then the characters themselves at the canvas's own sharpness. The scene needs no more than 1x under it, so
// this costs less than the map without it.
const RAMP = ' .,:;~=+*ox%#@';
const LINES = '-/|\\_';
const CHARS = RAMP + LINES;
export const CELL = { w: 6, h: 11 }; // CSS px
const DOT = 3; // a halftone cell's side, CSS px: up to two of dot, one of air

function atlas(dpr) {
  const w = Math.round(CELL.w * dpr), h = Math.round(CELL.h * dpr);
  const c = document.createElement('canvas');
  c.width = w * CHARS.length;
  c.height = h;
  const x = c.getContext('2d');
  x.fillStyle = '#fff';
  x.textAlign = 'center';
  x.textBaseline = 'middle';
  x.font = `700 ${CELL.h * dpr * 0.94}px Menlo, "DejaVu Sans Mono", "Cascadia Mono", Consolas, monospace`;
  [...CHARS].forEach((ch, i) => {
    x.save();
    x.beginPath();
    x.rect(i * w, 0, w, h);
    x.clip();
    x.fillText(ch, (i + 0.5) * w, h * 0.54);
    x.restore();
  });
  const t = new THREE.CanvasTexture(c);
  t.magFilter = t.minFilter = THREE.NearestFilter;
  t.generateMipmaps = false;
  return t;
}

const VERT = /* glsl */ `
  varying vec2 vUv;
  void main() { vUv = uv; gl_Position = vec4(position.xy, 0.0, 1.0); }`;

export class AsciiPass extends Pass {
  constructor() {
    super();
    this.dpr = 0;
    this.cells = new THREE.WebGLRenderTarget(1, 1, { minFilter: THREE.NearestFilter, magFilter: THREE.NearestFilter, depthBuffer: false });
    this.pick = new THREE.ShaderMaterial({
      uniforms: { tScene: { value: null }, grid: { value: new THREE.Vector2(1, 1) } },
      vertexShader: VERT,
      fragmentShader: /* glsl */ `
        uniform sampler2D tScene;
        uniform vec2 grid; // the picture's size in cells
        void main() {
          vec2 cell = floor(gl_FragCoord.xy);
          vec3 sum = vec3(0.0);
          float w = 0.0, top = 0.0;
          vec2 mean = vec2(0.0);
          vec3 cov = vec3(0.0); // xx, yy, xy
          for (int j = 0; j < 6; j++) for (int i = 0; i < 4; i++) {
            vec2 at = (vec2(float(i), float(j)) + 0.5) / vec2(4.0, 6.0);
            vec3 c = texture2D(tScene, (cell + at) / grid).rgb;
            float l = max(c.r, max(c.g, c.b));
            l = l * l;
            vec2 p = (at - 0.5) * vec2(${CELL.w}.0, ${CELL.h}.0) / ${CELL.h}.0;
            sum += c * l;
            w += l;
            top = max(top, l);
            mean += p * l;
            cov += vec3(p * p, p.x * p.y) * l;
          }
          if (top < 0.004) { gl_FragColor = vec4(0.0); return; }
          mean /= w;
          cov = cov / w - vec3(mean * mean, mean.x * mean.y);
          float bright = sqrt(top), fill = w / 24.0 / top;
          vec3 c = sum / w;
          c = c / max(0.001, max(c.r, max(c.g, c.b))) * mix(0.42, 1.0, smoothstep(0.05, 0.75, bright));
          // how much longer than wide the light in the cell is, and which way it lies
          float d = cov.x - cov.y, e = sqrt(d * d + 4.0 * cov.z * cov.z);
          float lies = e / max(1e-5, cov.x + cov.y);
          float n;
          if (bright > 0.2 && fill < 0.5 && lies > 0.62) {
            float a = 0.5 * atan(2.0 * cov.z, d); // -90..90 degrees
            float k = abs(a) < 0.3 ? (mean.y < -0.22 ? 4.0 : 0.0) : abs(a) > 1.2 ? 2.0 : a > 0.0 ? 1.0 : 3.0;
            n = ${RAMP.length}.0 + k;
          } else {
            float v = bright * mix(0.45, 1.0, smoothstep(0.0, 0.7, fill));
            n = clamp(floor(pow(v, 0.85) * ${RAMP.length}.0), 1.0, ${RAMP.length - 1}.0);
          }
          gl_FragColor = vec4(c, n / 255.0);
        }`,
      depthTest: false,
      depthWrite: false,
    });
    this.type = new THREE.ShaderMaterial({
      uniforms: { tCells: { value: this.cells.texture }, tChars: { value: null }, px: { value: new THREE.Vector2(1, 1) }, back: { value: new THREE.Color() } },
      vertexShader: VERT,
      fragmentShader: /* glsl */ `
        uniform sampler2D tCells, tChars;
        uniform vec2 px; // a cell's size on the canvas
        uniform vec3 back;
        void main() {
          vec2 p = gl_FragCoord.xy / px, f = fract(p);
          vec4 t = texelFetch(tCells, ivec2(floor(p)), 0);
          float n = floor(t.a * 255.0 + 0.5);
          float ink = n < 0.5 ? 0.0 : texture2D(tChars, vec2((n + f.x) / ${CHARS.length}.0, f.y)).a;
          gl_FragColor = vec4(mix(back, t.rgb, ink), 1.0);
        }`,
      depthTest: false,
      depthWrite: false,
    });
    this.quad = new FullScreenQuad();
  }

  // The empty map's colour, as the page has it (the passes before this one have already left linear light).
  paint(color) {
    color.getRGB(this.type.uniforms.back.value, THREE.SRGBColorSpace);
  }

  // The map's size in CSS px and the canvas's pixels for one of them.
  fit(w, h, dpr) {
    if (dpr !== this.dpr) {
      this.dpr = dpr;
      this.type.uniforms.tChars.value?.dispose();
      this.type.uniforms.tChars.value = atlas(dpr);
      this.type.uniforms.px.value.set(Math.round(CELL.w * dpr), Math.round(CELL.h * dpr));
    }
    const px = this.type.uniforms.px.value;
    const cols = (w * dpr) / px.x, rows = (h * dpr) / px.y;
    this.pick.uniforms.grid.value.set(cols, rows);
    this.cells.setSize(Math.ceil(cols), Math.ceil(rows));
  }

  render(renderer, writeBuffer, readBuffer) {
    this.pick.uniforms.tScene.value = readBuffer.texture;
    this.quad.material = this.pick;
    renderer.setRenderTarget(this.cells);
    this.quad.render(renderer);
    this.quad.material = this.type;
    renderer.setRenderTarget(this.renderToScreen ? null : writeBuffer);
    this.quad.render(renderer);
  }

  dispose() {
    this.cells.dispose();
    this.type.uniforms.tChars.value?.dispose();
    this.pick.dispose();
    this.type.dispose();
    this.quad.dispose();
  }
}

// The map in dots (--map: dots, Marcus7z): the same place in the frame, a halftone instead of characters. Each cell is one
// small square in its light's colour, as large as the light is strong, in whole pixels.
export class DotsPass extends Pass {
  constructor() {
    super();
    this.dpr = 0;
    this.cells = new THREE.WebGLRenderTarget(1, 1, { minFilter: THREE.NearestFilter, magFilter: THREE.NearestFilter, depthBuffer: false });
    this.pick = new THREE.ShaderMaterial({
      uniforms: { tScene: { value: null }, grid: { value: new THREE.Vector2(1, 1) } },
      vertexShader: VERT,
      fragmentShader: /* glsl */ `
        uniform sampler2D tScene;
        uniform vec2 grid; // the picture's size in cells
        void main() {
          vec2 cell = floor(gl_FragCoord.xy);
          vec3 sum = vec3(0.0);
          float w = 0.0, top = 0.0;
          for (int j = 0; j < 3; j++) for (int i = 0; i < 3; i++) {
            vec3 c = texture2D(tScene, (cell + (vec2(float(i), float(j)) + 0.5) / 3.0) / grid).rgb;
            float l = max(c.r, max(c.g, c.b));
            l = l * l;
            sum += c * l;
            w += l;
            top = max(top, l);
          }
          if (top < 0.003) { gl_FragColor = vec4(0.0); return; }
          float v = sqrt(top) * mix(0.62, 1.0, smoothstep(0.0, 0.6, w / 9.0 / top));
          vec3 c = sum / w;
          c = c / max(0.001, max(c.r, max(c.g, c.b))) * mix(0.34, 1.0, smoothstep(0.04, 0.7, v));
          gl_FragColor = vec4(c, clamp(ceil(v * 3.4), 1.0, 3.0) / 3.0);
        }`,
      depthTest: false,
      depthWrite: false,
    });
    this.type = new THREE.ShaderMaterial({
      uniforms: { tCells: { value: this.cells.texture }, px: { value: DOT }, back: { value: new THREE.Color() } },
      vertexShader: VERT,
      fragmentShader: /* glsl */ `
        uniform sampler2D tCells;
        uniform float px; // a cell's side on the canvas
        uniform vec3 back;
        void main() {
          vec2 cell = floor(gl_FragCoord.xy / px), at = gl_FragCoord.xy - cell * px;
          vec4 t = texelFetch(tCells, ivec2(cell), 0);
          float n = floor(t.a * 3.0 + 0.5), side = floor((1.0 + n) * px / 6.0 + 0.01);
          gl_FragColor = vec4(n > 0.5 && at.x < side && at.y < side ? t.rgb : back, 1.0);
        }`,
      depthTest: false,
      depthWrite: false,
    });
    this.quad = new FullScreenQuad();
  }

  paint(color) {
    color.getRGB(this.type.uniforms.back.value, THREE.SRGBColorSpace);
  }

  fit(w, h, dpr) {
    this.dpr = dpr;
    const px = (this.type.uniforms.px.value = Math.max(DOT, Math.round(DOT * dpr)));
    const cols = (w * dpr) / px, rows = (h * dpr) / px;
    this.pick.uniforms.grid.value.set(cols, rows);
    this.cells.setSize(Math.ceil(cols), Math.ceil(rows));
  }

  dispose() {
    this.cells.dispose();
    this.pick.dispose();
    this.type.dispose();
    this.quad.dispose();
  }
}
DotsPass.prototype.render = AsciiPass.prototype.render;

// ---------- the pictures with words on them, drawn as characters too ----------
const MONO = 'Menlo, "DejaVu Sans Mono", "Cascadia Mono", Consolas, monospace';

// Lines of characters into the middle of a canvas, each line a list of [text, colour]; `back` under them all.
export function printLines(x, size, lines, px, back) {
  x.font = `700 ${px}px ${MONO}`;
  const cw = x.measureText('M').width, ch = px * 1.18;
  const cols = Math.max(...lines.map((l) => l.reduce((n, [s]) => n + [...s].length, 0)));
  const left = (size - cols * cw) / 2, top = (size - lines.length * ch) / 2;
  if (back) {
    x.fillStyle = back;
    x.fillRect(left + cw * 0.4, top + ch * 0.4, (cols - 0.8) * cw, (lines.length - 0.8) * ch);
  }
  x.textAlign = 'left';
  x.textBaseline = 'middle';
  lines.forEach((l, i) => {
    let at = left;
    for (const [s, color] of l) {
      x.fillStyle = color;
      for (const c of s) {
        x.fillText(c, at, top + (i + 0.5) * ch);
        at += cw;
      }
    }
  });
}

// Characters round a circle: `count` of them from the top, each `[character, colour]` by its place (0..1).
export function printRing(x, cx, cy, r, count, px, at) {
  x.font = `700 ${px}px ${MONO}`;
  x.textAlign = 'center';
  x.textBaseline = 'middle';
  for (let i = 0; i < count; i++) {
    const [c, color] = at((i + 0.5) / count);
    const a = -Math.PI / 2 + ((i + 0.5) / count) * Math.PI * 2;
    x.fillStyle = color;
    x.fillText(c, cx + Math.cos(a) * r, cy + Math.sin(a) * r);
  }
}

// A session on Marcus7z's map, into the middle of a canvas: a filled square in the state's colour with the name's first
// letter in it, the name and the state under it, like a coin on a trading desk. How full its context is shows as the
// square's own level: the part it has left is darker. `call`: it wants you, so it stands in brackets.
export function printBadge(x, size, { letter, name, label, color, full, fullColor, call }, back) {
  const m = size / 2, side = 92, l = m - side / 2, t = 34;
  x.fillStyle = color;
  x.fillRect(l, t, side, side);
  x.fillStyle = 'rgba(17, 13, 24, 0.3)';
  x.fillRect(l, t, side, Math.round(side * (1 - full)));
  if (full > 0) {
    x.fillStyle = fullColor;
    x.fillRect(l - 14, t + Math.round(side * (1 - full)), 7, Math.round(side * full));
  }
  x.fillStyle = 'rgba(255, 255, 255, 0.16)';
  x.fillRect(l - 14, t, 7, Math.round(side * (1 - full)));
  x.textAlign = 'center';
  x.textBaseline = 'middle';
  x.font = `700 62px ${MONO}`;
  x.fillStyle = '#110d18';
  x.fillText(letter, m, t + side / 2 + 4);
  if (call) {
    x.strokeStyle = color;
    x.lineWidth = 6;
    for (const d of [-1, 1]) {
      x.beginPath();
      x.moveTo(m + d * (side / 2 + 20), t - 8);
      x.lineTo(m + d * (side / 2 + 32), t - 8);
      x.lineTo(m + d * (side / 2 + 32), t + side + 8);
      x.lineTo(m + d * (side / 2 + 20), t + side + 8);
      x.stroke();
    }
  }
  const line = (text, px, y, ink) => {
    x.font = `700 ${px}px ${MONO}`;
    const w = x.measureText(text).width + 14;
    x.fillStyle = back;
    x.fillRect(m - w / 2, y - px * 0.62, w, px * 1.24);
    x.fillStyle = ink;
    x.fillText(text, m, y + 1);
  };
  line(name, 31, t + side + 28, '#fff');
  line(label, 23, t + side + 60, color);
}
