import * as THREE from 'three';
import { printBadge, printLines } from './ascii.js';
import { TAU } from './util.js';

// The session hexagon of the dashboard (same look as the old 2D map), drawn into canvas
// textures that are shown as camera-facing sprites.
export const ICON = { size: 256, hex: 82 };

function hexPath(x, cx, cy, r) {
  x.beginPath();
  for (let k = 0; k < 6; k++) {
    const a = -Math.PI / 2 + (k * Math.PI) / 3;
    const px = cx + Math.cos(a) * r, py = cy + Math.sin(a) * r;
    if (k) x.lineTo(px, py);
    else x.moveTo(px, py);
  }
  x.closePath();
}

function texture(canvas) {
  const t = new THREE.CanvasTexture(canvas);
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 4;
  return t;
}

export class SessionIcon {
  constructor() {
    this.canvas = document.createElement('canvas');
    this.canvas.width = this.canvas.height = ICON.size;
    this.x = this.canvas.getContext('2d');
    this.texture = texture(this.canvas);
    this.key = '';
  }
  // R: shared helpers from app.js; s: session; hue: session colour (css string)
  // ascii: { back, dots } on a map drawn in characters: a box of them instead of the hexagon; in dots: a badge (ascii.js)
  draw(R, s, hue, ascii) {
    const st = R.STATUS[s.status] || R.STATUS.busy;
    const pct = s.ctxMax ? Math.min(1, s.ctx / s.ctxMax) : 0;
    const name = R.clipT(s.name, 11);
    const label = s.status === 'waiting' ? '! ' + st.label : st.label;
    // 1% rounding on the context ring: the arc's end angle moves by at most ~3.6°, invisible on a 164 px hexagon, and
    // the 256² CanvasTexture no longer uploads on every thousand-token tick.
    const key = [name, label, st.color, pct.toFixed(2), hue, ascii?.back, ascii?.dots].join('|');
    if (key === this.key) return;
    this.key = key;
    const x = this.x, c = ICON.size / 2, r = ICON.hex;
    x.clearRect(0, 0, ICON.size, ICON.size);
    if (ascii?.dots) {
      const badge = { letter: [...name.replace(/^[^\p{L}\p{N}]+/u, '')][0]?.toUpperCase() || '?', name, label: s.ctxMax ? `${label} ${Math.round(pct * 100)}%` : label };
      printBadge(x, ICON.size, { ...badge, color: st.color, full: pct, fullColor: R.ctxColor(pct), call: s.status === 'waiting' || s.status === 'idle' }, ascii.back);
      this.texture.needsUpdate = true;
      return;
    }
    if (ascii) {
      const wide = 11, pad = (t) => [...t].slice(0, wide).join('').padEnd(wide), full = Math.round(pct * wide);
      const side = ['│', st.color];
      printLines(x, ICON.size, [
        [['┌' + '─'.repeat(wide + 2) + '┐', st.color]],
        [side, [` ${pad(name)} `, '#fff8f0'], side],
        [side, [` ${pad(label)} `, st.color], side],
        [side, [' ' + '█'.repeat(full), R.ctxColor(pct)], ['░'.repeat(wide - full) + ' ', R.hexA(hue, 0.7)], side],
        [['└' + '─'.repeat(wide + 2) + '┘', st.color]],
      ], 27, ascii.back);
      this.texture.needsUpdate = true;
      return;
    }
    // context window usage ring
    x.lineWidth = 8;
    x.strokeStyle = 'rgba(255,255,255,0.08)';
    x.beginPath();
    x.arc(c, c, r + 25, 0, TAU);
    x.stroke();
    if (pct > 0) {
      x.strokeStyle = R.ctxColor(pct);
      x.beginPath();
      x.arc(c, c, r + 25, -Math.PI / 2, -Math.PI / 2 + pct * TAU);
      x.stroke();
    }
    hexPath(x, c, c, r);
    x.fillStyle = 'rgba(18,10,4,0.96)';
    x.fill();
    x.lineWidth = 7;
    x.strokeStyle = st.color;
    x.stroke();
    hexPath(x, c, c, r * 0.74);
    x.lineWidth = 3.5;
    x.strokeStyle = R.hexA(hue, 0.6);
    x.stroke();
    x.textAlign = 'center';
    x.textBaseline = 'middle';
    let fs = 31;
    x.font = `700 ${fs}px ${R.FONT}`;
    while (fs > 16 && x.measureText(name).width > r * 1.62) x.font = `700 ${--fs}px ${R.FONT}`;
    x.fillStyle = '#fff8f0';
    x.fillText(name, c, c - r * 0.13);
    let ls = 21;
    x.font = `${ls}px ${R.FONT}`;
    while (ls > 12 && x.measureText(label).width > r * 1.62) x.font = `${--ls}px ${R.FONT}`;
    x.fillStyle = st.color;
    x.fillText(label, c, c + r * 0.31);
    this.texture.needsUpdate = true;
  }
  dispose() {
    this.texture.dispose();
  }
}

// Soft white hexagon outline; tinted and drawn additively behind an icon as its glow.
export function hexGlowTexture() {
  const c = document.createElement('canvas');
  c.width = c.height = ICON.size;
  const x = c.getContext('2d'), m = ICON.size / 2;
  x.strokeStyle = '#fff';
  x.shadowColor = '#fff';
  x.lineWidth = 10;
  for (const blur of [34, 18, 8]) {
    x.shadowBlur = blur;
    hexPath(x, m, m, ICON.hex);
    x.stroke();
  }
  return texture(c);
}

// Subagent hexagons (small, violet): running, finished and parked (no writes for a while, nothing open) variants.
export function droneTextures(ascii) {
  if (ascii) {
    const box = (mark, color) => {
      const c = document.createElement('canvas');
      c.width = c.height = 128;
      if (ascii.dots) {
        const x = c.getContext('2d');
        x.fillStyle = color;
        x.fillRect(40, 40, 48, 48);
        x.fillStyle = '#110d18';
        x.font = '700 40px Menlo, "DejaVu Sans Mono", "Cascadia Mono", Consolas, monospace';
        x.textAlign = 'center';
        x.textBaseline = 'middle';
        x.fillText(mark, 64, mark === '*' ? 72 : 66);
        return texture(c);
      }
      printLines(c.getContext('2d'), 128, [[['┌─┐', color]], [['│', color], [mark, color], ['│', color]], [['└─┘', color]]], 30, ascii.back);
      return texture(c);
    };
    return { running: box('*', '#b98aff'), done: box('v', '#3dffa8'), parked: box('=', '#8f7bc4') };
  }
  const parked = () => {
    const c = document.createElement('canvas');
    c.width = c.height = 128;
    const x = c.getContext('2d'), m = 64, r = 40;
    hexPath(x, m, m, r);
    x.fillStyle = 'rgba(12,8,22,0.55)';
    x.fill();
    x.lineWidth = 5;
    x.strokeStyle = 'rgba(157,107,255,0.7)';
    x.stroke();
    x.fillStyle = 'rgba(157,107,255,0.8)';
    x.fillRect(m - 12, m - 13, 8, 26);
    x.fillRect(m + 4, m - 13, 8, 26);
    return texture(c);
  };
  const make = (running) => {
    const c = document.createElement('canvas');
    c.width = c.height = 128;
    const x = c.getContext('2d'), m = 64, r = 40;
    hexPath(x, m, m, r);
    x.fillStyle = running ? 'rgba(12,7,26,0.95)' : 'rgba(12,8,6,0.9)';
    x.fill();
    x.lineWidth = 6;
    x.strokeStyle = running ? '#9d6bff' : '#5c4d40';
    x.stroke();
    if (!running) {
      x.fillStyle = '#3dffa8';
      x.font = '700 40px "SF Mono", Menlo, monospace';
      x.textAlign = 'center';
      x.textBaseline = 'middle';
      x.fillText('✓', m, m + 2);
    } else {
      hexPath(x, m, m, r * 0.55);
      x.fillStyle = 'rgba(157,107,255,0.55)';
      x.fill();
    }
    return texture(c);
  };
  return { running: make(true), done: make(false), parked: parked() };
}
