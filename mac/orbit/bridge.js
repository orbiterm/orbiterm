import * as THREE from 'three';
import { clamp, damp, easeInOut, rng } from './util.js';

// The bridge between a chat and the chat it gave work to (a session with `helperOf`), after the look of Bjørn Staal's
// "Entangled": round each planet a hollow shell of fine particles in its own colour, dark inside, bright only along its
// limb and its folds; inside it, round the planet's icon, a small ball of the other one's colour; and between the two a
// thin waist where each colour's sheet leaves its own shell and opens onto its ball in the other one.
// It is dim on purpose. The particles are laid over each other (not added up), so however many pile up a spot never gets
// brighter than their own colour, which stays under the map's bloom; and they are drawn under the icons. Added up, they
// flared and washed the planets' names out.
// Every particle's place is worked out in the vertex shader from a few static attributes and the uniforms below. JS
// only moves a handful of numbers per bridge per frame. The geometry is shared, built with the first bridge and freed
// with the last, so a map with no helper holds nothing.
const COUNT = { sph: 26000, core: 8000, tube: 12000 }; // by quality: see build()
const T = { sphA: 0, sphB: 1, coreA: 2, coreB: 3, fwd: 4, back: 5 };
// The shell's radius round a planet of scale 1, in world units (the icon's outer ring is about 44), and the ball's in it.
export const SHELL = 58;
const BALL = 0.72;
const GLOW = 0.34; // the particles' own luminance (linear); the bloom starts at 0.6
const BIRTH_MS = 3000, PULSE_MS = 1300, END_MS = 2500, LEAVE_MS = 1800;
const WAIT_COLOR = '#ff2e63'; // the map's own "needs you"

const VERT = /* glsl */ `
  attribute vec4 aR;
  attribute vec4 aQ;
  uniform vec3 uA, uB, uFwd, uCA, uCB, uCW;
  uniform float uRA, uRB, uBDim, uTime, uPhase, uBirth, uWait, uPulse, uDissolve, uSwell, uAppear, uCalm, uFocal, uGain, uHot;
  varying vec3 vC;
  varying float vA;

  float wob(vec3 p) {
    return sin(p.x * 2.1 + sin(p.y * 1.7 + p.z)) * sin(p.y * 2.3 + sin(p.z * 1.3 + p.x)) * sin(p.z * 1.9 + sin(p.x * 1.1));
  }
  // Pushes evenly spread directions along the sphere until the sheet folds over itself: where it folds the particles
  // crowd into the bright creases, and what they left goes dark.
  vec3 crease(vec3 d, float s, float t) {
    vec3 q = d * 1.7 + s + t * 0.05;
    vec3 e = normalize(d + 0.5 * vec3(sin(q.y * 1.9 + 1.4 * sin(q.z * 1.3)), sin(q.z * 1.7 + 1.5 * sin(q.x * 1.5)), sin(q.x * 2.1 + 1.3 * sin(q.y * 1.2))));
    q = e * 3.1 + s * 1.7 - t * 0.06;
    return normalize(e + 0.24 * vec3(sin(q.z * 2.0 + 1.2 * sin(q.y * 1.6)), sin(q.x * 1.8 + 1.4 * sin(q.z * 1.4)), sin(q.y * 2.2 + 1.1 * sin(q.x * 1.7))));
  }

  void main() {
    float type = aR.x, r1 = aR.y, r2 = aR.z, r3 = aR.w, r4 = aQ.x, r5 = aQ.y, r6 = aQ.z, r7 = aQ.w;
    vec3 ab = uB - uA;
    float L = max(length(ab), 1.0);
    vec3 ax = ab / L;
    vec3 p1 = normalize(cross(ax, uFwd) + vec3(0.0001));
    vec3 p2 = cross(ax, p1);
    float rA = uRA * (1.0 + 0.06 * uSwell), rB = uRB;
    float t = uTime;

    vec3 pos = uA, col = uCA;
    // Most are wide and faint and melt into silk; the rest are fine and draw the creases.
    bool fine = r6 > 0.66;
    float alpha = fine ? 0.15 : 0.017, size = fine ? 1.1 : 6.0, travel = 0.0, u = 0.5, tube = 0.0;

    if (type < 3.5) {
      // A shell, or the other planet's ball inside one.
      bool ball = type > 1.5;
      bool isA = type < 0.5 || (type > 1.5 && type < 2.5);
      float R = (isA ? rA : rB) * (ball ? ${BALL.toFixed(2)} : 1.0);
      float seed = type * 7.3;
      vec3 d = r2 < 0.42 ? position : crease(position, seed, t);
      float rr = R * (0.975 + 0.04 * wob(d * 1.5 + vec3(seed + t * 0.09)) + 0.012 * (r1 - 0.5));
      // a little dust drifts off the shell
      if (r3 > 0.93 && !ball) {
        rr *= 1.0 + 0.34 * r4 * r4;
        alpha *= fine ? 0.6 : 0.4;
      }
      pos = (isA ? uA : uB) + d * rr;
      col = isA != ball ? uCA : uCB;
      // Light runs along the limb, stronger in some places than in others, and is paler there.
      float limb = 1.0 - abs(dot(d, uFwd));
      float lit = smoothstep(-0.25, 0.55, wob(d * 1.1 + vec3(seed * 2.0 - t * 0.08)));
      alpha *= (0.4 + 0.6 * lit) * (0.45 + 0.55 * limb * limb) + 0.9 * lit * smoothstep(0.7, 1.0, limb);
      col = mix(col, vec3(uHot), 0.3 * lit * smoothstep(0.8, 1.0, limb) * (fine ? 1.0 : 0.3));
      travel = isA ? 0.0 : 1.0;
    } else {
      // The sheets of the bridge: each leaves its own shell, narrows to the waist and opens onto its ball in the other one.
      tube = 1.0;
      bool fwd = type < 4.5;
      u = fract(r1 + uPhase * (0.7 + 0.6 * r2)); // along the sheet, from its own shell
      float R0 = fwd ? rA : rB, R1 = (fwd ? rB : rA) * ${BALL.toFixed(2)};
      float x = mix(R0 * 0.8, L - R1 * 0.42, u), waist = 0.17 * min(rA, rB);
      float left = 1.0 - u;
      float rad = waist + (R0 * 0.58 - waist) * left * left * left * left + (R1 * 0.9 - waist) * pow(u, 2.6);
      rad *= 1.0 + uDissolve * 2.2;
      float boost = uPulse < 0.0 ? 0.0 : exp(-pow(((fwd ? u : left) - (1.0 - uPulse)) / 0.09, 2.0));
      rad *= 1.0 - 0.3 * boost;
      // round the axis: the same crowding as the shell's, into long streaks that slowly wind
      float phi = r3 * 6.2832;
      phi += 0.42 * sin(phi * 3.0 + u * 2.4 + type * 2.0) + 0.16 * sin(phi * 7.0 - u * 3.0 + t * 0.1) + t * 0.12 + u * 1.1;
      vec3 side = (p1 * cos(t * 0.1) + p2 * sin(t * 0.1)) * waist * 0.55 * (fwd ? 1.0 : -1.0) * (1.0 - pow(abs(2.0 * u - 1.0), 2.0));
      vec3 from = fwd ? uA : uB, to = fwd ? ax : -ax;
      pos = from + to * x + side + (p1 * cos(phi) + p2 * sin(phi)) * rad * (0.97 + 0.05 * r4);
      col = fwd ? uCA : uCB;
      col = mix(col, uCW, uWait * 0.92);
      col = mix(col, mix(uCB, vec3(uHot), 0.3), boost);
      // the waist is narrow, so the same particles would crowd there: thinner by as much
      alpha *= 0.75 * clamp(rad / (R0 * 0.42), 0.26, 1.0) * (1.0 + 3.0 * boost);
      alpha *= smoothstep(0.0, 0.1, u) * smoothstep(1.0, 0.9, u);
      alpha *= r6 > 1.0 - 0.45 * uWait ? 0.0 : 1.0;
      float at = fwd ? u : left, front = smoothstep(0.5, 0.92, uBirth) * 1.12;
      alpha *= smoothstep(front, front - 0.12, at);
    }

    // A few grains of each sheet catch the light.
    if (r5 > 0.988) {
      col = mix(col, vec3(uHot), 0.5);
      alpha = max(alpha, 0.42 * step(0.002, alpha));
      size = 1.1;
    }

    // Birth: what is at B comes out of A on an arc, a particle at a time.
    if (travel > 0.5) {
      vec3 st = uA + (vec3(r4, r5, r6) * 2.0 - 1.0) * rA * 0.5;
      float e = clamp((uBirth - 0.22 - 0.3 * r7) / 0.46, 0.0, 1.0);
      float es = e * e * (3.0 - 2.0 * e);
      vec3 ctrl = (uA + uB) * 0.5 + p1 * L * 0.4 * (0.6 + 0.8 * r2) + p2 * (r3 - 0.5) * L * 0.25;
      st += (vec3(sin(t * 3.0 + r1 * 40.0), cos(t * 2.3 + r2 * 40.0), sin(t * 2.7 + r3 * 40.0))) * rA * 0.05 * (1.0 - es);
      pos = mix(mix(st, ctrl, es), mix(ctrl, pos, es), es);
      alpha *= smoothstep(0.02, 0.2, uBirth) * mix(0.5, 1.0, es);
    } else if (type > 1.5 && type < 2.5) {
      alpha *= smoothstep(0.05, 0.25, uBirth);
    }

    // A helper going back into its giver dims as it shrinks, or its shell would thicken as it gets denser.
    if ((type > 0.5 && type < 1.5) || (type > 2.5 && type < 3.5)) alpha *= uBDim;

    // The end: the whole thing loosens and drifts apart, a particle at a time.
    float sd = clamp(uDissolve * (tube > 0.5 ? 1.45 : 1.05) - r7 * 0.45, 0.0, 1.0);
    if (uCalm < 0.5) {
      vec3 out0 = normalize(pos - (uA + uB) * 0.5 + vec3(0.0001));
      vec3 rv = normalize(vec3(r4, r5, r6) - 0.5 + vec3(0.0001));
      pos += (out0 * 0.5 + rv * 0.8 + vec3(sin(t * 0.7 + r1 * 30.0), cos(t * 0.6 + r2 * 30.0), 0.0) * 0.3) * sd * sd * (26.0 + 46.0 * r1);
      alpha *= 1.0 - smoothstep(0.3, 1.0, sd);
    } else {
      alpha *= 1.0 - uDissolve;
    }

    vec4 mv = modelViewMatrix * vec4(pos, 1.0);
    // Never finer than the screen shows: a particle that would be is drawn at that size, thinner by as much.
    float px = size * (1.0 - 0.35 * sd) * uFocal / max(1.0, -mv.z), shown = clamp(px, 1.6, 24.0);
    gl_PointSize = shown;
    gl_Position = projectionMatrix * mv;
    vC = col;
    vA = min(0.9, alpha * uAppear * uGain * min(1.0, (px * px) / (shown * shown)));
  }`;

const FRAG = /* glsl */ `
  varying vec3 vC;
  varying float vA;
  void main() {
    float d = length(gl_PointCoord - 0.5) * 2.0;
    float a = smoothstep(1.0, 0.0, d) * vA;
    if (a < 0.002) discard;
    gl_FragColor = vec4(vC * a, a);
  }`;

// ---------- shared geometry ----------
let GEO = null, GEO_N = 0, GEO_Q = 0;
function unit(r) {
  const z = r() * 2 - 1, a = r() * Math.PI * 2, s = Math.sqrt(1 - z * z);
  return [Math.cos(a) * s, z, Math.sin(a) * s];
}
function build(q) {
  const r = rng(46);
  const c = (k) => Math.max(40, Math.round(k * q));
  const pos = [], aR = [], aQ = [];
  const add = (p, type, a, b, c2, d, e, f, g) => {
    pos.push(p[0], p[1], p[2]);
    aR.push(type, a, b, c2);
    aQ.push(d, e, f, g);
  };
  const sph = c(COUNT.sph), core = c(COUNT.core), tube = c(COUNT.tube);
  for (const type of [T.sphA, T.sphB]) for (let i = 0; i < sph; i++) add(unit(r), type, r(), r(), r(), r(), r(), r(), r());
  for (const type of [T.coreA, T.coreB]) for (let i = 0; i < core; i++) add(unit(r), type, r(), r(), r(), r(), r(), r(), r());
  for (const type of [T.fwd, T.back]) for (let i = 0; i < tube; i++) add([0, 0, 0], type, r(), r(), r(), r(), r(), r(), r());
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.BufferAttribute(new Float32Array(pos), 3));
  g.setAttribute('aR', new THREE.BufferAttribute(new Float32Array(aR), 4));
  g.setAttribute('aQ', new THREE.BufferAttribute(new Float32Array(aQ), 4));
  return g;
}
function geoTake(q) {
  if (GEO && GEO_Q !== q && GEO_N === 0) {
    GEO.dispose();
    GEO = null;
  }
  if (!GEO) {
    GEO = build(q);
    GEO_Q = q;
  }
  GEO_N++;
  return GEO;
}
function geoFree() {
  if (--GEO_N <= 0) {
    GEO_N = 0;
    GEO.dispose();
    GEO = null;
  }
}

// ---------- colours ----------
function level(c) {
  return c.multiplyScalar(clamp(GLOW / (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b + 0.01), 0.2, 2));
}
const _h = {}, _h2 = {};
// The two planets' colours made apart: if they are alike in hue and lightness, one goes lighter and the other darker.
// On a light page the particles are drawn dark (they can't glow there) and kept in a band that shows on it.
function colours(a, b, light, outA, outB) {
  outA.copy(a);
  outB.copy(b);
  a.getHSL(_h, THREE.SRGBColorSpace);
  b.getHSL(_h2, THREE.SRGBColorSpace);
  const dh = Math.abs(_h.h - _h2.h), hue = Math.min(dh, 1 - dh);
  let la = _h.l, lb = _h2.l;
  if ((hue < 0.07 || (_h.s < 0.2 && _h2.s < 0.2)) && Math.abs(la - lb) < 0.16) {
    la = clamp(la - 0.1, 0.2, 0.9);
    lb = clamp(lb + 0.14, 0.2, 0.92);
  }
  if (!light) {
    // deep rather than pastel: how bright they get is level()'s
    la = Math.min(la, 0.58);
    lb = Math.min(lb, lb > la ? 0.66 : 0.58);
  } else {
    la = clamp(la * 0.62, 0.16, 0.42);
    lb = clamp(lb * 0.62 + (lb > la ? 0.04 : 0), 0.16, 0.46);
  }
  outA.setHSL(_h.h, Math.max(_h.s, light ? 0.55 : 0.4), la, THREE.SRGBColorSpace);
  outB.setHSL(_h2.h, Math.max(_h2.s, light ? 0.55 : 0.4), lb, THREE.SRGBColorSpace);
  // Every colour as bright as the next: green would shine where violet stays dim.
  if (!light) for (const c of [outA, outB]) level(c);
}

class Bridge {
  constructor(set, giver, helper, now, instant) {
    this.set = set;
    this.g = giver;
    this.h = helper;
    this.status = helper.status;
    this.t0 = now;
    this.last = now;
    this.phase = 0;
    this.speed = set.reduced ? 0 : 0.15;
    this.wait = this.status === 'waiting' ? 1 : 0;
    this.stage = 'work'; // work → (pulse →) end, or leave
    this.stageAt = now;
    this.dissolve = 0;
    this.swell = 0;
    this.pulse = -1;
    this.birthMs = instant || set.reduced ? 0 : BIRTH_MS;
    this.A = giver.pos.clone();
    this.rA = 1;
    this.B = helper.pos.clone();
    this.rB = 1;
    this.mat = new THREE.ShaderMaterial({
      vertexShader: VERT,
      fragmentShader: FRAG,
      transparent: true,
      depthWrite: false,
      uniforms: {
        uA: { value: new THREE.Vector3() }, uB: { value: new THREE.Vector3() }, uFwd: { value: new THREE.Vector3(0, 0, -1) },
        uCA: { value: new THREE.Color() }, uCB: { value: new THREE.Color() }, uCW: { value: new THREE.Color(WAIT_COLOR) },
        uRA: { value: 1 }, uRB: { value: 1 }, uBDim: { value: 1 }, uTime: { value: 0 }, uPhase: { value: 0 }, uBirth: { value: 1 }, uWait: { value: 0 },
        uPulse: { value: -1 }, uDissolve: { value: 0 }, uSwell: { value: 0 }, uAppear: { value: 0 }, uCalm: { value: 0 },
        uFocal: { value: 1000 }, uGain: { value: 1 }, uHot: { value: 0.5 },
      },
    });
    this.mat.blending = THREE.CustomBlending;
    this.mat.blendEquation = THREE.AddEquation;
    this.points = new THREE.Points(set.geo, this.mat);
    this.points.frustumCulled = false;
    this.points.renderOrder = 1; // under the planets' icons and their glow (index.js: 2 and 3), so their names stay clear
    set.scene.add(this.points);
    this.paint();
    this.pokeFor(this.birthMs + 400);
  }

  pokeFor(ms) {
    this.set.poke(ms);
  }

  paint() {
    const light = this.set.light;
    colours(this.g.hue, this.h.hue, light, this.mat.uniforms.uCA.value, this.mat.uniforms.uCB.value);
    const m = this.mat, w = m.uniforms.uCW.value.set(WAIT_COLOR);
    if (light) w.multiplyScalar(0.62);
    else level(w);
    m.uniforms.uHot.value = light ? 0.1 : 0.55;
    m.blendSrc = THREE.OneFactor;
    m.blendDst = THREE.OneMinusSrcAlphaFactor;
    m.uniforms.uGain.value = light ? 1.6 : 1;
  }

  // The helper finished its turn: the answer runs back into the giver, then the bridge dissolves.
  finish(now) {
    if (this.stage !== 'work') return;
    this.stage = 'pulse';
    this.stageAt = now;
    this.pokeFor(PULSE_MS + END_MS + 200);
  }
  // The helper chat closed: it goes back into the giver (the helper's own flight does the moving).
  close(now) {
    if (this.stage === 'leave' || this.stage === 'end') return;
    this.stage = 'close';
    this.stageAt = now;
    this.pokeFor(2800);
  }
  // The giver went first, or the helper ended without a result: the bridge just loosens.
  release(now) {
    if (this.stage === 'leave' || this.stage === 'end') return;
    this.stage = 'leave';
    this.stageAt = now;
    this.pokeFor(LEAVE_MS + 200);
  }
  get over() {
    return this.stage === 'pulse' || this.stage === 'close' || this.stage === 'end' || this.stage === 'leave';
  }

  update(now, cam) {
    const dt = clamp((now - this.last) / 1000, 0, 0.3);
    this.last = now;
    const reduced = this.set.reduced, u = this.mat.uniforms;
    const g = this.g, h = this.h;
    // The giver's place is kept once it is going; the helper's is followed to its end (it flies into the giver).
    if (!g.dying) {
      this.A.copy(g.pos);
      this.rA = g.scale;
    }
    this.B.copy(h.pos);
    this.rB = h.scale;
    const rad = this.set.radius;
    u.uA.value.copy(this.A);
    u.uB.value.copy(this.B);
    u.uRA.value = rad * this.rA;
    u.uRB.value = rad * this.rB;
    u.uBDim.value = h.dying ? clamp((this.rB / (h.dieScale || 1)) * 1.6, 0, 1) : 1;
    u.uFwd.value.copy(cam.fwd);
    u.uFocal.value = cam.focal;
    u.uCalm.value = reduced ? 1 : 0;

    const age = now - this.t0, st = now - this.stageAt;
    u.uAppear.value = reduced ? clamp(age / 400, 0, 1) : clamp(age / 500, 0, 1);
    u.uBirth.value = this.birthMs ? clamp(age / this.birthMs, 0, 1) : 1;

    // Calm: working flows at a gentle pace; waiting slows and thins it; ending slows it.
    const waiting = this.status === 'waiting' && this.stage === 'work';
    this.wait += ((waiting ? 1 : 0) - this.wait) * damp(3, dt);
    const target = reduced ? 0 : this.stage === 'work' ? 0.15 - 0.105 * this.wait : this.stage === 'pulse' ? 0.2 : 0.07;
    this.speed += (target - this.speed) * damp(2.2, dt);
    this.phase += this.speed * dt;
    u.uPhase.value = this.phase;
    u.uTime.value = reduced ? 0 : (now - this.t0) / 1000;
    u.uWait.value = this.wait;

    let dissolve = 0, pulse = -1, swell = 0;
    if (this.stage === 'pulse') {
      if (!reduced) {
        pulse = easeInOut(clamp(st / PULSE_MS, 0, 1));
        swell = Math.sin(Math.PI * clamp((st - PULSE_MS * 0.85) / 800, 0, 1));
      }
      dissolve = clamp((st - (reduced ? 0 : PULSE_MS * 1.1)) / (reduced ? 700 : END_MS), 0, 1);
      if (st > PULSE_MS * 1.1 + END_MS) this.stage = 'gone';
    } else if (this.stage === 'close') {
      dissolve = clamp((st - 900) / 1100, 0, 1);
      if (dissolve >= 1) this.stage = 'gone';
    } else if (this.stage === 'leave') {
      dissolve = clamp(st / (reduced ? 700 : LEAVE_MS), 0, 1);
      if (dissolve >= 1) this.stage = 'gone';
    }
    u.uPulse.value = pulse;
    u.uSwell.value = swell;
    u.uDissolve.value = dissolve;
    return this.stage !== 'gone';
  }

  dispose() {
    this.set.scene.remove(this.points);
    this.mat.dispose();
    geoFree();
  }
}

export function makeBridges(scene, poke) {
  const media = window.matchMedia?.('(prefers-reduced-motion: reduce)');
  const set = {
    scene,
    poke,
    geo: null,
    radius: SHELL,
    light: false,
    reduced: !!media?.matches,
    low: false,
  };
  const live = new Map(); // helper node -> its bridge, while it takes new news
  const fading = []; // bridges that are ending
  media?.addEventListener?.('change', (e) => (set.reduced = e.matches));

  function make(giver, helper, now, instant) {
    set.geo = geoTake(set.low ? 0.4 : 1);
    return new Bridge(set, giver, helper, now, instant);
  }
  function retire(n, b) {
    if (live.get(n) === b) live.delete(n);
    if (!fading.includes(b)) fading.push(b);
  }

  return {
    // After every state from the app: which helpers need a bridge, and what stage each is at. `instant`: the map is
    // just starting, so what is working already is shown at once, without its birth.
    sync(nodes, now, instant) {
      for (const n of nodes.values()) {
        const g = n.giver, b = live.get(n);
        const working = g && !g.dying && !n.dying && n.onJob;
        if (!b) {
          if (working) live.set(n, make(g, n, now, instant));
          continue;
        }
        b.status = n.status;
        if (n.dying) b.close(now);
        else if (!g || g.dying) b.release(now);
        else if (n.status === 'idle' && !n.onJob) b.finish(now);
        else if (n.status === 'ended') b.release(now);
        else if (b.over) {
          // A new job: the old one ends as it is, a new bridge forms.
          retire(n, b);
          if (working) live.set(n, make(g, n, now, false));
        }
        if (b.over && live.get(n) === b) retire(n, b);
      }
      for (const [n, b] of [...live]) if (!nodes.has(n.sid)) {
        b.release(now);
        retire(n, b);
      }
    },
    update(now, cam) {
      for (const b of live.values()) if (b.update(now, cam) === false) this.drop(b);
      for (const b of [...fading]) if (b.update(now, cam) === false) this.drop(b);
    },
    drop(b) {
      const i = fading.indexOf(b);
      if (i >= 0) fading.splice(i, 1);
      for (const [n, x] of live) if (x === b) live.delete(n);
      b.dispose();
      // The last bridge took the shared geometry with it (geoFree): its arrays (about 2 MB) must not stay here.
      if (!live.size && !fading.length) set.geo = null;
    },
    // The theme (theme.js): a light page can't take glowing particles, so they are drawn dark there.
    paint(theme) {
      const c = theme.bg;
      set.light = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b > 0.18;
      for (const b of [...live.values(), ...fading]) b.paint();
    },
    // Fewer particles in the map's low-quality modes (power save, behind another app): the next bridges take them.
    quality(low) {
      set.low = !!low;
    },
    get count() {
      return live.size + fading.length;
    },
  };
}
