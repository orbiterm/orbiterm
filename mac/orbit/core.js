import * as THREE from 'three';
import { printRing } from './ascii.js';
import { rgba } from './theme.js';
import { TAU } from './util.js';

// The activity core of the old 2D map (tools/min with tool-mix, ok-rate and cache rings), drawn
// into canvas textures and shown face-on at the centre of the atom. A solid disc behind it writes
// depth, so sessions and orbits passing behind the core are hidden like behind a planet. Its warm colours are the
// theme's (theme.js): paint() draws them again when it changes.
const S = 512, C = S / 2, RC = 118; // canvas size, core radius in canvas px
const k = RC / 55; // the 2D core radius was about 55 px

function canvas(size = S) {
  const c = document.createElement('canvas');
  c.width = c.height = size;
  return c;
}
function texture(c) {
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 4;
  return t;
}

export function buildCore(R, glowTex, radius, theme) {
  const world = (S / RC) * radius;
  const group = new THREE.Group();
  const sprite = (map, opts = {}) => {
    const s = new THREE.Sprite(new THREE.SpriteMaterial({ map, transparent: true, depthWrite: false, ...opts }));
    s.scale.setScalar(world);
    group.add(s);
    return s;
  };

  const halo = new THREE.Sprite(new THREE.SpriteMaterial({ map: glowTex, transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, opacity: 0.45 }));
  halo.scale.setScalar(radius * 3.4);
  group.add(halo);

  const oc = canvas(256), ox = oc.getContext('2d');
  const occluderTex = texture(oc);
  const occluder = sprite(occluderTex, { transparent: false, depthWrite: true, alphaTest: 0.5 });

  const tc = canvas(), tx = tc.getContext('2d');
  const ticksTex = texture(tc);
  const ticks = sprite(ticksTex, { blending: THREE.AdditiveBlending });

  const ac = canvas(), ax = ac.getContext('2d');
  ax.strokeStyle = 'rgba(157,107,255,0.7)';
  ax.lineWidth = 2.8;
  for (let j = 0; j < 3; j++) {
    ax.beginPath();
    ax.arc(C, C, RC + 27 * k, (j * TAU) / 3, (j * TAU) / 3 + 0.9);
    ax.stroke();
  }
  const arcs = sprite(texture(ac), { blending: THREE.AdditiveBlending });

  const bc = canvas(), bx = bc.getContext('2d');
  const bodyTex = texture(bc);
  const body = sprite(bodyTex, { toneMapped: false });

  const ring = (r, frac, col, rest, w, from = -Math.PI / 2) => {
    bx.lineWidth = w;
    bx.strokeStyle = rest;
    bx.beginPath();
    bx.arc(C, C, r, 0, TAU);
    bx.stroke();
    if (frac > 0) {
      bx.strokeStyle = col;
      bx.beginPath();
      bx.arc(C, C, r, from, from + Math.min(1, frac) * TAU);
      bx.stroke();
    }
  };
  let key = '', P;
  // The theme's colours (theme.js): the halo, the dark disc, the ticks, and the body on its next draw.
  function paint(theme) {
    P = theme;
    halo.material.color.copy(P.accent).multiplyScalar(1.3);
    ox.clearRect(0, 0, 256, 256);
    ox.fillStyle = rgba(P.tint('#0d0805'));
    ox.beginPath();
    ox.arc(128, 128, ((RC + 12 * k) / S) * 256, 0, TAU);
    ox.fill();
    occluderTex.needsUpdate = true;
    tx.clearRect(0, 0, S, S);
    tx.lineWidth = 2.4;
    for (let i = 0; i < 90; i++) {
      const a = (i / 90) * TAU, big = i % 5 === 0;
      tx.strokeStyle = rgba(P.soft, big ? 0.6 : 0.25);
      tx.beginPath();
      tx.moveTo(C + Math.cos(a) * (RC + 13 * k), C + Math.sin(a) * (RC + 13 * k));
      tx.lineTo(C + Math.cos(a) * (RC + (big ? 21 : 16) * k), C + Math.sin(a) * (RC + (big ? 21 : 16) * k));
      tx.stroke();
    }
    ticksTex.needsUpdate = true;
    key = '';
  }
  paint(theme);

  function draw(T, byCat, num) {
    const next = [T.tools, num.toFixed(1), T.okRate.toFixed(3), T.cacheHit.toFixed(2), P.ascii, P.dots, R.CATS.map((c) => byCat[c] || 0)].join('|');
    if (next === key) return;
    key = next;
    bx.clearRect(0, 0, S, S);
    const g = bx.createRadialGradient(C, C, 0, C, C, RC - 16 * k);
    g.addColorStop(0, rgba(P.accent, 0.2));
    g.addColorStop(1, rgba(P.accent, 0));
    bx.fillStyle = g;
    bx.beginPath();
    bx.arc(C, C, RC - 16 * k, 0, TAU);
    bx.fill();

    const total = R.CATS.reduce((a, c) => a + (byCat[c] || 0), 0);
    if (P.ascii) {
      // the three rings in characters: the tools' shares, the calls that worked, the cache
      const upTo = [];
      let sum = 0;
      for (const c of R.CATS) if (byCat[c]) upTo.push([(sum += byCat[c]) / total, R.CAT[c].color]);
      const dim = rgba(P.txt2, 0.35);
      const share = (u) => upTo.find(([to]) => u <= to)?.[1] || dim;
      if (P.dots) {
        // a halftone of squares on one grid: the shares a wide band, the calls and the cache a square each inside it; then
        // the dark middle the words stand on, in a thin line
        const g = Math.round(6.5 * k), side = Math.round(5 * k), out = Math.ceil((RC + 14 * k) / g);
        for (let j = -out; j <= out; j++) for (let i = -out; i <= out; i++) {
          const d = Math.hypot(i, j) * g, u = (Math.atan2(i, -j) / TAU + 1) % 1;
          if (d > RC + 14 * k || d < RC - 20 * k) continue;
          bx.fillStyle = d > RC - 6 * k ? share(u) : d > RC - 13 * k ? (u <= T.okRate ? '#b99bff' : '#ff5a6e') : u <= T.cacheHit ? '#ff4fae' : dim;
          // smaller squares here and there, as a halftone thins out
          const s = d > RC + 8 * k && (i * 7 + j * 13) % 3 === 0 ? Math.round(3 * k) : side;
          bx.fillRect(Math.round(C + i * g - s / 2), Math.round(C + j * g - s / 2), s, s);
        }
        bx.fillStyle = rgba(P.bg, 0.94);
        bx.beginPath();
        bx.arc(C, C, RC - 23 * k, 0, TAU);
        bx.fill();
        ring(RC - 23 * k, 1, '#f3cda0', '#f3cda0', 2 * k);
      } else {
      printRing(bx, C, C, RC + 5 * k, 72, 24, (u) => ['#', share(u)]);
      printRing(bx, C, C, RC - 6 * k, 60, 20, (u) => (u <= T.okRate ? ['=', '#5ff1c3'] : ['x', '#ff5a7d']));
      printRing(bx, C, C, RC - 14 * k, 52, 18, (u) => (u <= T.cacheHit ? ['+', rgba(P.accent)] : ['.', dim]));
      }
    }
    bx.lineWidth = 6 * k;
    if (P.ascii) ; else if (total) {
      let a0 = -Math.PI / 2;
      for (const c of R.CATS) {
        const v = byCat[c] || 0;
        if (!v) continue;
        const a1 = a0 + (v / total) * TAU;
        bx.strokeStyle = R.CAT[c].color;
        bx.beginPath();
        bx.arc(C, C, RC + 4 * k, a0 + 0.012, Math.max(a0 + 0.013, a1 - 0.012));
        bx.stroke();
        a0 = a1;
      }
    } else ring(RC + 4 * k, 0, '#000', 'rgba(255,255,255,0.06)', 6 * k);
    if (!P.ascii) {
      ring(RC - 6 * k, T.okRate, '#3dffa8', 'rgba(255,77,77,0.55)', 3 * k);
      ring(RC - 13 * k, T.cacheHit, rgba(P.accent), 'rgba(255,255,255,0.08)', 3 * k);
    }

    const small = Math.round(RC * 0.13);
    bx.textAlign = 'center';
    bx.textBaseline = 'alphabetic';
    bx.fillStyle = rgba(P.txt, 0.62);
    bx.font = `${small}px ${R.FONT}`;
    bx.fillText(window.t('orbit.callsToday', { n: T.tools }), C, C - RC * 0.36);
    bx.fillStyle = rgba(P.hi);
    bx.font = `700 ${Math.round(RC * 0.42)}px ${R.FONT}`;
    bx.fillText(num.toFixed(1), C, C + RC * 0.1);
    bx.fillStyle = rgba(P.soft, 0.92);
    bx.font = `${small}px ${R.FONT}`;
    bx.fillText(window.t('orbit.toolsMin'), C, C + RC * 0.3);
    bx.fillStyle = rgba(P.txt, 0.62);
    bx.fillText(window.t('orbit.okCache', { ok: (T.okRate * 100).toFixed(1), cache: (T.cacheHit * 100).toFixed(0) }), C, C + RC * 0.48);
    bodyTex.needsUpdate = true;
  }

  return {
    group,
    occluder,
    body,
    draw,
    paint,
    // How wide its pictures are, in pixels and on the map, and how far out its outermost marks (the arcs) reach.
    px: S,
    size: world,
    reach: ((RC + 30 * k) / S) * world,
    // The whole core as it looks at `now`, in one picture S wide (raid.js breaks it into pieces and puts it back
    // together): the dark disc, the ticks and the arcs turned as they are then, and the body.
    snapshot(x, now) {
      x.setTransform(1, 0, 0, 1, 0, 0);
      x.globalCompositeOperation = 'source-over';
      x.clearRect(0, 0, S, S);
      x.fillStyle = rgba(P.tint('#0d0805'));
      x.beginPath();
      x.arc(C, C, RC + 12 * k, 0, TAU);
      x.fill();
      x.globalCompositeOperation = 'lighter';
      for (const [pic, turn] of [[tc, now / 14000], [ac, -now / 6000]]) {
        x.setTransform(1, 0, 0, 1, C, C);
        x.rotate(turn);
        x.drawImage(pic, -C, -C);
      }
      x.setTransform(1, 0, 0, 1, 0, 0);
      x.globalCompositeOperation = 'source-over';
      x.drawImage(bc, 0, 0);
    },
    update(now, heat) {
      ticks.material.rotation = -now / 14000;
      arcs.material.rotation = now / 6000;
      halo.material.opacity = 0.14 + 0.08 * (0.5 + 0.5 * Math.sin(now / 700)) + 0.12 * heat;
    },
  };
}
