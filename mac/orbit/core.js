import * as THREE from 'three';
import { printRing } from './ascii.js';
import { rgba } from './theme.js';
import { rng, TAU } from './util.js';

// The activity core of the old 2D map (tools/min with tool-mix, ok-rate and cache rings), drawn
// into canvas textures and shown face-on at the centre of the atom. A solid disc behind it writes
// depth, so sessions and orbits passing behind the core are hidden like behind a planet. Its warm colours are the
// theme's (theme.js): paint() draws them again when it changes.
const S = 512, C = S / 2, RC = 118; // canvas size, core radius in canvas px
const k = RC / 55; // the 2D core radius was about 55 px
// Marcus7z's core (THEME.dots) is a ring of strands round a dark middle, in a picture of its own: its side, the ring's
// middle line and half its width, the strands thrown off it (`rays`), all in the other canvases' px.
const RING = { size: 768, mid: RC * 1.62, half: RC * 0.48, from: RC * 2.16, to: RC * 2.62, strands: 360, rays: 90 };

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

  const rc = canvas(RING.size), rx = rc.getContext('2d');
  const strandsTex = texture(rc);
  const strands = sprite(strandsTex, { blending: THREE.AdditiveBlending, toneMapped: false });
  strands.scale.setScalar((world * RING.size) / S);

  const bc = canvas(), bx = bc.getContext('2d');
  const bodyTex = texture(bc);
  const body = sprite(bodyTex, { toneMapped: false });

  const ring = (r, frac, col, rest, w, from = -Math.PI / 2, y = C) => {
    bx.lineWidth = w;
    bx.strokeStyle = rest;
    bx.beginPath();
    bx.arc(C, y, r, 0, TAU);
    bx.stroke();
    if (frac > 0) {
      bx.strokeStyle = col;
      bx.beginPath();
      bx.arc(C, y, r, from, from + Math.min(1, frac) * TAU);
      bx.stroke();
    }
  };
  let key = '', ringKey = '', P;
  // The ring of Marcus7z's core, drawn smooth: the map's halftone (DotsPass) makes the dots of it. Each strand goes once
  // over the ring, turning a little as it goes, in the colour of a tool, by the tools' shares; as many red ones as there
  // are calls that failed. The rays are the last half hour, a minute to three of them, clockwise from the top.
  function drawStrands(share, ok, minutes) {
    const next = [share.key, ok.toFixed(2), minutes.join(',')].join('|');
    if (next === ringKey) return;
    ringKey = next;
    const m = RING.size / 2, r = rng(11), most = Math.max(1, ...minutes);
    rx.clearRect(0, 0, RING.size, RING.size);
    rx.lineWidth = 3.4;
    for (let i = 0; i < RING.strands; i++) {
      const a = (i / RING.strands) * TAU, pick = r(), glow = 0.25 + 0.75 * Math.pow(r(), 1.6), turn = 0.5 + r() * 0.35;
      rx.strokeStyle = r() > ok ? '#ff5a6e' : pick < 0.68 ? share.at(((i / RING.strands) + (r() - 0.5) * 0.05 + 1) % 1) : pick < 0.9 ? '#b99bff' : '#f4efff';
      for (let j = 0; j < 9; j++) {
        const p = (j / 9 - 0.5) * Math.PI, q = ((j + 1) / 9 - 0.5) * Math.PI;
        const at = (t) => [a - Math.PI / 2 + (turn * t) / Math.PI, RING.mid + Math.sin(t) * RING.half];
        const [a0, r0] = at(p), [a1, r1] = at(q);
        rx.globalAlpha = glow * (0.3 + 0.7 * Math.cos((p + q) / 2));
        rx.beginPath();
        rx.moveTo(m + Math.cos(a0) * r0, m + Math.sin(a0) * r0);
        rx.lineTo(m + Math.cos(a1) * r1, m + Math.sin(a1) * r1);
        rx.stroke();
      }
    }
    rx.lineWidth = 2.6;
    for (let i = 0; i < RING.rays; i++) {
      const a = (i / RING.rays) * TAU - Math.PI / 2, v = minutes.length ? minutes[Math.floor((i / RING.rays) * minutes.length)] / most : 0;
      const to = RING.from + (RING.to - RING.from) * (0.12 + 0.3 * r() + 0.58 * v), c = Math.cos(a), s = Math.sin(a);
      const fade = rx.createLinearGradient(m + c * RING.from, m + s * RING.from, m + c * to, m + s * to);
      fade.addColorStop(0, 'rgba(214, 200, 255, 0.75)');
      fade.addColorStop(1, 'rgba(214, 200, 255, 0.16)');
      rx.globalAlpha = 1;
      rx.strokeStyle = fade;
      rx.beginPath();
      rx.moveTo(m + c * RING.from, m + s * RING.from);
      rx.lineTo(m + c * to, m + s * to);
      rx.stroke();
      if (v > 0.6 || i % 11 === 0) {
        rx.fillStyle = '#fff';
        rx.fillRect(m + c * (to + 6) - 2, m + s * (to + 6) - 2, 4, 4);
      }
    }
    strandsTex.needsUpdate = true;
  }
  // The theme's colours (theme.js): the halo, the dark disc, the ticks, and the body on its next draw.
  function paint(theme) {
    P = theme;
    for (const o of [halo, ticks, arcs]) o.visible = !P.dots;
    strands.visible = P.dots;
    ringKey = '';
    halo.material.color.copy(P.accent).multiplyScalar(1.3);
    ox.clearRect(0, 0, 256, 256);
    ox.fillStyle = rgba(P.tint('#0d0805'));
    ox.beginPath();
    ox.arc(128, 128, ((P.dots ? RING.mid + RING.half : RC + 12 * k) / S) * 256, 0, TAU);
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

  // What stands in the ring: the calls a minute in a thin circle, the day's figures under it.
  function drawMiddle(T, num) {
    const y = C - RC * 0.3, r = RC * 0.6;
    bx.fillStyle = rgba(P.bg);
    bx.beginPath();
    bx.arc(C, C, RC * 1.1, 0, TAU);
    bx.fill();
    ring(r, 1, '#f3b98a', '#f3b98a', 1.6 * k, 0, y);
    bx.textAlign = 'center';
    bx.textBaseline = 'alphabetic';
    bx.fillStyle = '#8df0ff';
    bx.font = `700 ${Math.round(RC * (num < 100 ? 0.46 : 0.36))}px ${R.FONT}`;
    bx.fillText(num.toFixed(1), C, y + RC * 0.12);
    const small = (text, at, color, size = 0.145) => {
      bx.font = `700 ${Math.round(RC * size)}px ${R.FONT}`;
      bx.fillStyle = color;
      bx.fillText(text, C, at);
    };
    small(window.t('orbit.toolsMin'), y + RC * 0.34, rgba(P.txt, 0.7), 0.115);
    small(window.t('orbit.callsToday', { n: T.tools }), C + RC * 0.51, '#fff', 0.135);
    small(window.t('orbit.okCache', { ok: (T.okRate * 100).toFixed(1), cache: (T.cacheHit * 100).toFixed(0) }), C + RC * 0.68, rgba(P.txt2, 0.95), 0.108);
  }

  // minutes: the calls of each of the last minutes, oldest first (Marcus7z's rays)
  function draw(T, byCat, num, minutes = []) {
    const next = [T.tools, num.toFixed(1), T.okRate.toFixed(3), T.cacheHit.toFixed(2), P.ascii, P.dots, P.dots && minutes, R.CATS.map((c) => byCat[c] || 0)].join('|');
    if (next === key) return;
    key = next;
    bx.clearRect(0, 0, S, S);
    const total = R.CATS.reduce((a, c) => a + (byCat[c] || 0), 0);
    if (P.dots) {
      const upTo = [];
      let sum = 0;
      for (const c of R.CATS) if (byCat[c]) upTo.push([(sum += byCat[c]) / total, R.CAT[c].color]);
      drawStrands({ key: upTo.map(([to, c]) => to.toFixed(2) + c).join(), at: (u) => upTo.find(([to]) => u <= to)?.[1] || '#8d7fb8' }, T.okRate, minutes);
      drawMiddle(T, num);
      bodyTex.needsUpdate = true;
      return;
    }
    const g = bx.createRadialGradient(C, C, 0, C, C, RC - 16 * k);
    g.addColorStop(0, rgba(P.accent, 0.2));
    g.addColorStop(1, rgba(P.accent, 0));
    bx.fillStyle = g;
    bx.beginPath();
    bx.arc(C, C, RC - 16 * k, 0, TAU);
    bx.fill();

    if (P.ascii) {
      // the three rings in characters: the tools' shares, the calls that worked, the cache
      const upTo = [];
      let sum = 0;
      for (const c of R.CATS) if (byCat[c]) upTo.push([(sum += byCat[c]) / total, R.CAT[c].color]);
      const dim = rgba(P.txt2, 0.35);
      const share = (u) => upTo.find(([to]) => u <= to)?.[1] || dim;
      printRing(bx, C, C, RC + 5 * k, 72, 24, (u) => ['#', share(u)]);
      printRing(bx, C, C, RC - 6 * k, 60, 20, (u) => (u <= T.okRate ? ['=', '#5ff1c3'] : ['x', '#ff5a7d']));
      printRing(bx, C, C, RC - 14 * k, 52, 18, (u) => (u <= T.cacheHit ? ['+', rgba(P.accent)] : ['.', dim]));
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
    get size() {
      return P.dots ? (world * RING.size) / S : world;
    },
    get reach() {
      return ((P.dots ? RING.to + 8 : RC + 30 * k) / S) * world;
    },
    // The whole core as it looks at `now`, in one picture S wide (raid.js breaks it into pieces and puts it back
    // together): the dark disc, the ticks and the arcs turned as they are then, and the body.
    snapshot(x, now) {
      x.setTransform(1, 0, 0, 1, 0, 0);
      x.globalCompositeOperation = 'source-over';
      x.clearRect(0, 0, S, S);
      if (P.dots) {
        const w = (S * S) / RING.size; // the middle's picture in the ring's
        x.fillStyle = rgba(P.bg);
        x.beginPath();
        x.arc(C, C, ((RING.mid + RING.half) * S) / RING.size, 0, TAU);
        x.fill();
        x.setTransform(1, 0, 0, 1, C, C);
        x.rotate(now / 40000);
        x.drawImage(rc, -C, -C, S, S);
        x.setTransform(1, 0, 0, 1, 0, 0);
        x.drawImage(bc, C - w / 2, C - w / 2, w, w);
        return;
      }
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
      strands.material.rotation = -now / 40000;
      halo.material.opacity = 0.14 + 0.08 * (0.5 + 0.5 * Math.sin(now / 700)) + 0.12 * heat;
    },
  };
}
