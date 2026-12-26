import * as THREE from 'three';

// MATRIX's core as a flat picture, for the raid's pieces (core.js snapshot); on the map it is a model (skull3d.js).
// Its shape is drawn here in greys, small; each digit is as bright as the shape is under it.
const S = 512, COLS = 36, ROWS = 32, STEP_MS = 90;

function shape() {
  const c = document.createElement('canvas');
  c.width = COLS; c.height = ROWS;
  const x = c.getContext('2d', { willReadFrequently: true });
  x.scale(COLS / 100, ROWS / 100);
  const fill = (v, path) => { x.fillStyle = `rgb(${v},${v},${v})`; x.beginPath(); path(); x.fill(); };
  const oval = (cx, cy, rx, ry, a = 0) => () => x.ellipse(cx, cy, rx, ry, a, 0, Math.PI * 2);
  // jaw, then the cranium and the cheekbones over it
  fill(165, () => { x.moveTo(25, 60); x.lineTo(75, 60); x.lineTo(70, 88); x.lineTo(60, 98); x.lineTo(40, 98); x.lineTo(30, 88); });
  fill(215, oval(50, 36, 40, 34));
  fill(255, oval(50, 24, 27, 17));
  fill(235, oval(22, 61, 11, 8, 0.5));
  fill(235, oval(78, 61, 11, 8, -0.5));
  fill(215, () => x.rect(34, 55, 32, 18));
  // eyes, slanted; nose; the hollows under the cheeks
  fill(0, oval(32, 47, 12, 10, 0.22));
  fill(0, oval(68, 47, 12, 10, -0.22));
  fill(0, () => { x.moveTo(50, 55); x.lineTo(57, 68); x.lineTo(50, 66); x.lineTo(43, 68); });
  fill(25, oval(26, 75, 5, 7));
  fill(25, oval(74, 75, 5, 7));
  // teeth
  fill(255, () => x.rect(35, 74, 30, 14));
  fill(0, () => x.rect(34, 80, 32, 2.4));
  for (let i = 1; i < 6; i++) fill(20, () => x.rect(34.2 + i * 5, 74, 1.6, 14));
  const d = x.getImageData(0, 0, COLS, ROWS).data;
  return Float32Array.from({ length: COLS * ROWS }, (_, i) => d[i * 4] / 255);
}

export function buildSkull(size) {
  const light = shape();
  // The shape itself, soft, under the digits: from afar they are too small to carry it alone.
  const under = document.createElement('canvas');
  under.width = COLS; under.height = ROWS;
  const ux = under.getContext('2d'), px = ux.createImageData(COLS, ROWS);
  light.forEach((l, i) => px.data.set([0, 200, 55, l * l * 150], i * 4));
  ux.putImageData(px, 0, 0);
  const bits = Uint8Array.from(light, () => (Math.random() < 0.5 ? 0 : 1));
  const fall = Array.from({ length: COLS }, () => ({ at: Math.random() * ROWS, v: 5 + Math.random() * 9 }));
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = S;
  const x = canvas.getContext('2d');
  const map = new THREE.CanvasTexture(canvas);
  map.colorSpace = THREE.SRGBColorSpace;
  map.anisotropy = 4;
  const sprite = new THREE.Sprite(new THREE.SpriteMaterial({ map, transparent: true, depthWrite: false }));
  sprite.scale.setScalar(size);
  let last = -1e9;

  function draw(now) {
    if (now - last < STEP_MS) return;
    last = now;
    const w = S / COLS, h = S / ROWS;
    x.clearRect(0, 0, S, S);
    x.imageSmoothingEnabled = true;
    x.drawImage(under, 0, 0, S, S);
    x.font = `700 ${Math.round(h * 1.25)}px Consolas, Menlo, monospace`;
    x.textAlign = 'center';
    x.textBaseline = 'middle';
    for (let k = 0; k < 40; k++) bits[(Math.random() * bits.length) | 0] ^= 1;
    for (let c = 0; c < COLS; c++) {
      const head = (fall[c].at + (now / 1000) * fall[c].v) % (ROWS * 1.5);
      for (let r = 0; r < ROWS; r++) {
        const i = r * COLS + c, l = light[i];
        if (l < 0.06) continue;
        const behind = head - r, wave = behind >= 0 && behind < 9 ? 1 - behind / 9 : 0;
        const a = Math.min(1, l * (0.8 + 0.2 * wave));
        x.fillStyle = wave > 0.85 && l > 0.5 ? `rgba(215,255,225,${a})` : `rgba(0,255,65,${a})`;
        x.fillText(bits[i], (c + 0.5) * w, (r + 0.5) * h);
      }
    }
    map.needsUpdate = true;
  }
  return { sprite, canvas, draw };
}
