'use strict';
// Makes web/mascot/kernel.vrm (MATRIX's KERNEL) from VRoid's sample model "Sakurada Fumiriya" (CC0, as its own file says):
// the knitted vest becomes a suit jacket, the colours are his own, the pictures are made smaller.
//   electron mac/tools/kernel-model/main.js <Sakurada_Fumiriya.vrm> <kernel.vrm>
const { app, BrowserWindow } = require('electron');
const fs = require('fs');
const [src, dst] = process.argv.slice(-2);

const b = fs.readFileSync(src), jl = b.readUInt32LE(12);
const g = JSON.parse(b.toString('utf8', 20, 20 + jl)), bin = Buffer.from(b.subarray(28 + jl));
const view = (i) => { const v = g.bufferViews[i]; return bin.subarray(v.byteOffset || 0, (v.byteOffset || 0) + v.byteLength); };
const SIZE = { 5126: 4, 5125: 4, 5123: 2, 5121: 1 }, COUNT = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4 };
function access(i) {
  const a = g.accessors[i], v = g.bufferViews[a.bufferView], n = COUNT[a.type], s = SIZE[a.componentType];
  const at = (k, j) => (v.byteOffset || 0) + (a.byteOffset || 0) + k * (v.byteStride || n * s) + j * s;
  return {
    count: a.count, def: a,
    get: (k, j = 0) => (s === 4 ? (a.componentType === 5126 ? bin.readFloatLE(at(k, j)) : bin.readUInt32LE(at(k, j))) : s === 2 ? bin.readUInt16LE(at(k, j)) : bin[at(k, j)]),
    set: (k, j, x) => bin.writeFloatLE(x, at(k, j)),
  };
}

// The vest: longer and a little wider, with squarer shoulders.
const mat = (re) => g.materials.findIndex((m) => re.test(m.name));
const tops = mat(/Tops/);
for (const m of g.meshes) for (const p of m.primitives) {
  if (p.material !== tops) continue;
  const pos = access(p.attributes.POSITION), nor = access(p.attributes.NORMAL), uv = access(p.attributes.TEXCOORD_0), idx = access(p.indices);
  const up = new Map(), find = (x) => { while (up.get(x) !== x) x = up.get(x); return x; };
  const tri = Array.from({ length: idx.count }, (_, k) => idx.get(k));
  tri.forEach((x) => up.set(x, x));
  for (let k = 0; k < tri.length; k += 3) { up.set(find(tri[k]), find(tri[k + 1])); up.set(find(tri[k + 1]), find(tri[k + 2])); }
  const low = new Map();
  for (const x of up.keys()) { const r = find(x), e = low.get(r) || [9, 0]; low.set(r, [Math.min(e[0], uv.get(x, 1)), Math.max(e[1], uv.get(x, 1))]); }
  for (const x of up.keys()) {
    if (low.get(find(x))[1] < 0.6) {
      // The shirt's short sleeves become the jacket's: closer to the arm, their ends under the long ones (kernel.js).
      const sx = Math.abs(pos.get(x, 0)), sy = pos.get(x, 1) - 1.535, sz = pos.get(x, 2) + 0.01, r = Math.hypot(sy, sz);
      if (sx > 0.19) {
        const k = Math.min(1, (0.06 - 0.024 * Math.min(1, (sx - 0.19) / 0.07)) / r);
        pos.set(x, 1, 1.535 + sy * k); pos.set(x, 2, -0.01 + sz * k);
      } else if (sx > 0.12) [0, 1, 2].forEach((j) => pos.set(x, j, pos.get(x, j) + nor.get(x, j) * 0.007));
      continue;
    }
    let [px, py, pz] = [0, 1, 2].map((j) => pos.get(x, j));
    const n = [0, 1, 2].map((j) => nor.get(x, j)), inner = uv.get(x, 1) > 0.957;
    const skirt = Math.max(0, Math.min(1, (1.27 - py) / 0.13)), out = inner ? 0.008 : 0.007 + 0.017 * skirt;
    px += n[0] * out; py += n[1] * out * (1 - skirt); pz += n[2] * out;
    if (Math.abs(px) > 0.1 && py > 1.5) py += 0.006;
    py -= skirt * 0.12;
    [px, py, pz].forEach((v, j) => pos.set(x, j, v));
  }
  for (const i of [p.attributes.POSITION]) { delete g.accessors[i].min; delete g.accessors[i].max; const a = access(i), mn = [9, 9, 9], mx = [-9, -9, -9]; for (let k = 0; k < a.count; k++) for (let j = 0; j < 3; j++) { const v = a.get(k, j); mn[j] = Math.min(mn[j], v); mx[j] = Math.max(mx[j], v); } Object.assign(g.accessors[i], { min: mn, max: mx }); }
}

// The materials' own tints (MToon's), which would colour the pictures again.
for (const m of g.extensions.VRM.materialProperties) {
  const v = m.vectorProperties;
  if (/HAIR/.test(m.name)) Object.assign(v, { _Color: [1, 1, 1, 1], _ShadeColor: [0.52, 0.62, 0.68, 1], _OutlineColor: [0.1, 0.16, 0.15, 1] });
  if (/CLOTH/.test(m.name)) Object.assign(v, { _Color: [1, 1, 1, 1], _ShadeColor: [0.5, 0.6, 0.58, 1], _OutlineColor: [0.01, 0.05, 0.03, 1] });
  if (/HAIR|CLOTH/.test(m.name)) v._RimColor = [0, 0, 0, 1];
}

// Runs in a page: each picture painted anew, by what it is.
function paint(name, url, max) {
  return new Promise((done, fail) => {
    const im = new Image();
    im.onerror = () => fail(new Error(name));
    im.onload = () => {
      const k = Math.min(1, max / Math.max(im.width, im.height)), c = document.createElement('canvas');
      c.width = Math.round(im.width * k); c.height = Math.round(im.height * k);
      const x = c.getContext('2d', { willReadFrequently: true });
      x.drawImage(im, 0, 0, c.width, c.height);
      const map = (f, r = [0, 0, c.width, c.height]) => { const d = x.getImageData(...r), a = d.data; for (let i = 0; i < a.length; i += 4) { const l = (a[i] * 0.3 + a[i + 1] * 0.59 + a[i + 2] * 0.11) / 255, o = f(l, a[i], a[i + 1], a[i + 2]); a[i] = o[0]; a[i + 1] = o[1]; a[i + 2] = o[2]; } x.putImageData(d, ...r.slice(0, 2)); };
      const ramp = (l, t, [r, gg, bb]) => { const v = Math.min(1.5, l / t); return [r * v, gg * v, bb * v]; };
      const SUIT = [22, 58, 40];
      if (/Tops/.test(name)) {
        const u = c.width / 1932, P = (...pts) => { x.beginPath(); pts.forEach(([a, q], i) => x[i ? 'lineTo' : 'moveTo'](a * u, q * u)); x.closePath(); };
        const R = (a, q, w, h) => [a * u, q * u, w * u, h * u].map(Math.round);
        map((l) => ramp(l, 0.22, SUIT), R(0, 703, 1932, 1229)); // the vest
        for (const r of [R(0, 0, 629, 704), R(1302, 0, 630, 704)]) map((l) => ramp(l, 0.85, SUIT), r); // the sleeves
        // no knitted edges: plain cloth over the hem and round the neck
        const cloth = x.createLinearGradient(0, 1700 * u, 0, 1870 * u);
        cloth.addColorStop(0, 'rgba(19,50,35,0)'); cloth.addColorStop(0.3, 'rgb(19,50,35)'); cloth.addColorStop(1, 'rgb(13,36,25)');
        x.fillStyle = cloth; x.fillRect(...R(131, 1700, 1669, 170));
        x.fillStyle = 'rgb(33,82,57)';
        for (const s of [0, 1]) { const q = (a) => (s ? 1931 - a : a); P([q(131), 705], [q(335), 705], [q(285), 775], [q(210), 818], [q(131), 832]); x.fill(); }
        x.lineJoin = 'round';
        // the shirt in a deeper opening, the tie down it
        P([786, 700], [1146, 700], [966, 1335]); x.fillStyle = '#e4ece8'; x.fill();
        const fold = x.createLinearGradient(800 * u, 0, 1132 * u, 0); fold.addColorStop(0, 'rgba(70,110,100,.55)'); fold.addColorStop(0.35, 'rgba(70,110,100,0)'); fold.addColorStop(0.65, 'rgba(70,110,100,0)'); fold.addColorStop(1, 'rgba(70,110,100,.55)'); x.fillStyle = fold; x.fill();
        P([944, 930], [988, 930], [1006, 1240], [966, 1312], [926, 1240]); x.fillStyle = '#12c04a'; x.fill(); x.strokeStyle = '#04591f'; x.lineWidth = 4 * u; x.stroke();
        x.save(); x.clip(); x.strokeStyle = 'rgba(190,255,205,.5)'; x.lineWidth = 7 * u; for (let q = 900; q < 1360; q += 62) { x.beginPath(); x.moveTo(900 * u, (q + 50) * u); x.lineTo(1030 * u, (q - 30) * u); x.stroke(); } x.restore();
        for (const s of [0, 1]) {
          const q = (a) => (s ? 1932 - a : a);
          P([q(748), 703], [q(676), 905], [q(742), 938], [q(700), 1000], [q(900), 1290], [q(966), 1360], [q(812), 703]);
          const sh = x.createLinearGradient(q(690) * u, 0, q(900) * u, 0); sh.addColorStop(0, 'rgb(40,98,68)'); sh.addColorStop(1, 'rgb(27,70,48)');
          x.shadowColor = 'rgba(0,0,0,.7)'; x.shadowBlur = 16 * u; x.shadowOffsetX = (s ? 1 : -1) * 5 * u; x.shadowOffsetY = 5 * u; x.fillStyle = sh; x.fill(); x.shadowColor = 'transparent';
          x.strokeStyle = 'rgb(7,22,14)'; x.lineWidth = 4 * u; x.stroke();
          x.beginPath(); x.moveTo(q(742) * u, 938 * u); x.lineTo(q(838) * u, 880 * u); x.stroke();
          // pockets
          x.fillStyle = 'rgb(24,63,43)'; P([q(690), 1530], [q(842), 1546], [q(842), 1584], [q(690), 1568]); x.fill(); x.stroke();
        }
        x.beginPath(); x.moveTo(966 * u, 1360 * u); x.lineTo(972 * u, 1640 * u); x.quadraticCurveTo(980 * u, 1780 * u, 1040 * u, 1880 * u); x.lineWidth = 6 * u; x.stroke();
        for (const q of [1392, 1530]) { x.beginPath(); x.arc(950 * u, q * u, 13 * u, 0, 7); x.fillStyle = '#0b1d14'; x.fill(); x.strokeStyle = '#1fd65a'; x.lineWidth = 3 * u; x.stroke(); }
        P([1108, 1078], [1204, 1062], [1206, 1086], [1110, 1102]); x.fillStyle = '#19c450'; x.fill(); // the pocket square
      } else if (/Matcap/.test(name)) map((l) => [l * 40, l * 75, l * 55]);
      else if (/spe/.test(name)) map((l) => [l * 60, l * 90, l * 80]);
      else if (/Bottoms/.test(name)) map((l) => ramp(l, 0.16, [16, 42, 30]));
      else if (/Accessory/.test(name)) map((l) => ramp(l, 0.5, [18, 192, 74]));
      else if (/Shoes/.test(name)) map((l) => ramp(l, 0.35, [20, 26, 23]));
      else if (/Hair/.test(name) && !/nml|spe|Matcap/.test(name)) map((l) => { const v = Math.min(1, 0.32 + l * 0.86); return [205 * v, 220 * v, 226 * v]; });
      else if (/Brow|Eyelash|Eyeline/.test(name)) map((l) => [30 + l * 60, 40 + l * 65, 42 + l * 65]);
      else if (/EyeIris/.test(name)) map((l) => ramp(l, 0.4, [18, 150, 80]));
      done(c.toDataURL('image/png').split(',')[1]);
    };
    im.src = url;
  });
}

app.whenReady().then(async () => {
  const w = new BrowserWindow({ show: false });
  await w.loadURL('about:blank');
  const made = new Map();
  for (const im of g.images) {
    if (/Thumbnail/.test(im.name)) { made.set(im.bufferView, Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64')); continue; }
    const url = `data:image/png;base64,${view(im.bufferView).toString('base64')}`;
    const max = /nml|spe|Matcap/.test(im.name) ? 512 : /Tops/.test(im.name) ? 2048 : 1024;
    made.set(im.bufferView, Buffer.from(await w.webContents.executeJavaScript(`(${paint})(${JSON.stringify(im.name)}, ${JSON.stringify(url)}, ${max})`), 'base64'));
  }
  const parts = []; let at = 0;
  g.bufferViews.forEach((v, i) => { const d = made.get(i) || Buffer.from(view(i)), pad = Buffer.alloc((4 - (d.length % 4)) % 4); v.byteOffset = at; v.byteLength = d.length; parts.push(d, pad); at += d.length + pad.length; });
  g.buffers = [{ byteLength: at }];
  Object.assign(g.extensions.VRM.meta, { title: 'KERNEL', reference: 'Made from VRoid\'s sample model Sakurada Fumiriya (CC0)' });
  let j = Buffer.from(JSON.stringify(g)); j = Buffer.concat([j, Buffer.alloc((4 - (j.length % 4)) % 4, 32)]);
  const head = Buffer.alloc(20), bh = Buffer.alloc(8);
  head.write('glTF', 0); head.writeUInt32LE(2, 4); head.writeUInt32LE(28 + j.length + at, 8); head.writeUInt32LE(j.length, 12); head.write('JSON', 16);
  bh.writeUInt32LE(at, 0); bh.write('BIN\0', 4, 'latin1');
  fs.writeFileSync(dst, Buffer.concat([head, j, bh, ...parts]));
  console.log('kernel.vrm', (fs.statSync(dst).size / 1e6).toFixed(1), 'MB');
  app.exit(0);
}).catch((e) => { console.error(e); app.exit(1); });
