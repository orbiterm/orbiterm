import * as THREE from 'three';

// KERNEL, who stands in for Viktoria with MATRIX on (mascot.js loads his model, kernel.vrm, in place of hers): what the
// model doesn't have is made here, once, in its rest pose. The jacket's long sleeves (cut from his arms' own skin, so they
// bend with it) and cuffs, angular emerald glasses and a light pistol. An original character on VRoid's CC0 sample body
// (mac/tools/kernel-model).
export function createKernel(vrm) {
  const bone = (n) => vrm.humanoid.getRawBoneNode(n);
  const v0 = vrm.meta?.metaVersion === '0';
  vrm.scene.updateMatrixWorld(true);
  const P = (n) => bone(n).getWorldPosition(new THREE.Vector3());

  // ---- sleeves ----
  const meshes = [];
  vrm.scene.traverse((o) => o.isSkinnedMesh && meshes.push(o));
  const named = (re) => meshes.filter((m) => [].concat(m.material).some((x) => re.test(x.name)));
  const cloth = [].concat(named(/Tops/)[0]?.material || [])[0];
  const wrist = Math.abs(P('rightHand').x), elbow = Math.abs(P('rightLowerArm').x);
  function sleeve(from, to, grow, color) {
    for (const m of named(/Body.*SKIN/)) {
      const g = m.geometry, pos = g.attributes.position, nor = g.attributes.normal, idx = g.index, keep = [];
      for (let k = 0; k < idx.count; k += 3) {
        const t = [idx.getX(k), idx.getX(k + 1), idx.getX(k + 2)];
        if (t.every((i) => { const x = Math.abs(pos.getX(i)); return x > from && x < to && pos.getY(i) > 1.3; })) keep.push(...t);
      }
      if (!keep.length) continue;
      const own = new THREE.BufferGeometry();
      for (const [n, a] of Object.entries(g.attributes)) own.setAttribute(n, a);
      const p = pos.clone();
      for (const i of new Set(keep)) {
        const x = Math.abs(pos.getX(i)), bend = Math.sin(x * 95) * 0.0016 * Math.exp(-(((x - elbow) / 0.09) ** 2)); // creases at the elbow
        const r = grow(x) + bend;
        p.setXYZ(i, pos.getX(i), pos.getY(i) + nor.getY(i) * r, pos.getZ(i) + nor.getZ(i) * r);
      }
      own.setAttribute('position', p);
      own.setIndex(keep);
      const c = document.createElement('canvas');
      c.width = c.height = 4;
      const q = c.getContext('2d');
      q.fillStyle = color;
      q.fillRect(0, 0, 4, 4);
      const map = new THREE.CanvasTexture(c);
      map.colorSpace = THREE.SRGBColorSpace;
      const mat = cloth.clone();
      mat.map = map;
      if ('shadeMultiplyTexture' in mat) mat.shadeMultiplyTexture = map;
      mat.normalMap = null;
      mat.side = THREE.DoubleSide;
      const s = new THREE.SkinnedMesh(own, mat);
      s.bind(m.skeleton, m.bindMatrix);
      s.frustumCulled = false;
      m.parent.add(s);
    }
  }
  sleeve(0.2, wrist - 0.012, (x) => 0.0125 + 0.004 * Math.max(0, (x - elbow) / (wrist - elbow)), 'rgb(24,62,43)');
  sleeve(wrist - 0.05, wrist + 0.006, () => 0.0095, 'rgb(228,236,232)');

  // ---- things hung on bones ----
  const toon = (color, emissive = 0) => new THREE.MeshToonMaterial({ color, emissive });
  const neon = new THREE.MeshBasicMaterial({ color: 0x00ff41 });
  const hang = (o, name) => { o.updateMatrixWorld(true); bone(name).attach(o); o.traverse((x) => { x.frustumCulled = false; }); };

  // the glasses: sharp six-sided lenses in thin frames, a little wrapped round the face
  const glasses = new THREE.Group();
  const face = P('head');
  glasses.position.set(0, face.y + 0.057, -0.018);
  glasses.scale.setScalar(1.17);
  const frame = toon(0x101a15, 0x050a07);
  const lensMat = new THREE.MeshPhysicalMaterial({ color: 0x00331a, emissive: 0x003d1c, roughness: 0.12, metalness: 0.2, transparent: true, opacity: 0.86, side: THREE.DoubleSide });
  const outline = [[0.006, 0.008], [0.016, 0.0165], [0.056, 0.019], [0.063, 0.008], [0.05, -0.0135], [0.018, -0.0145]];
  for (const s of [-1, 1]) {
    const eye = new THREE.Group();
    const pts = outline.map(([x, y]) => new THREE.Vector2(x * s, y));
    eye.add(new THREE.Mesh(new THREE.ShapeGeometry(new THREE.Shape(pts)), lensMat));
    const path = new THREE.CurvePath(), at = pts.map((p) => new THREE.Vector3(p.x, p.y, 0));
    at.forEach((p, i) => path.add(new THREE.LineCurve3(p, at[(i + 1) % at.length])));
    eye.add(new THREE.Mesh(new THREE.TubeGeometry(path, 90, 0.0016, 6, true), frame));
    const brow = new THREE.CurvePath();
    brow.add(new THREE.LineCurve3(at[1], at[2]));
    const edge = new THREE.Mesh(new THREE.TubeGeometry(brow, 8, 0.0019, 6), neon);
    edge.position.z = 0.0008;
    eye.add(edge);
    const glint = new THREE.Mesh(new THREE.ShapeGeometry(new THREE.Shape([[0.024, 0.013], [0.031, 0.0135], [0.023, -0.011], [0.02, -0.011]].map(([x, y]) => new THREE.Vector2(s * x, y)))), new THREE.MeshBasicMaterial({ color: 0x9dffc0, transparent: true, opacity: 0.5, side: THREE.DoubleSide }));
    glint.position.z = 0.0012;
    eye.add(glint);
    eye.position.z = 0.1205;
    eye.rotation.y = s * 0.27;
    glasses.add(eye);
    const a = new THREE.Vector3(s * 0.0605, 0.012, 0.1045), b = new THREE.Vector3(s * 0.1, 0.006, 0.0);
    glasses.add(new THREE.Mesh(new THREE.TubeGeometry(new THREE.LineCurve3(a, b), 4, 0.0018, 6), frame));
  }
  glasses.add(new THREE.Mesh(new THREE.TubeGeometry(new THREE.LineCurve3(new THREE.Vector3(-0.007, 0.008, 0.119), new THREE.Vector3(0.007, 0.008, 0.119)), 3, 0.0018, 6), frame));
  hang(glasses, 'head');

  // the light pistol: x along the barrel, y up
  const gun = new THREE.Group(), muzzle = new THREE.Object3D();
  const plate = (pts, depth, mat, bevel = 0.002) => {
    const g = new THREE.ExtrudeGeometry(new THREE.Shape(pts.map(([x, y]) => new THREE.Vector2(x, y))), { depth, bevelEnabled: true, bevelSize: bevel, bevelThickness: bevel, bevelSegments: 2 });
    const m = new THREE.Mesh(g.translate(0, 0, -depth / 2), mat);
    gun.add(m);
    return m;
  };
  const shell = toon(0xd8e4de), body = toon(0x24312a), black = toon(0x0c120f);
  plate([[-0.045, 0.014], [-0.034, 0.041], [0.075, 0.041], [0.112, 0.033], [0.118, 0.016], [0.05, 0.012]], 0.02, shell);
  plate([[-0.04, 0.016], [0.095, 0.014], [0.088, 0.002], [0.03, -0.002], [-0.036, 0.002]], 0.017, body);
  plate([[-0.036, 0.006], [0.0, 0.004], [-0.012, -0.07], [-0.044, -0.066]], 0.018, black, 0.003);
  plate([[0.004, 0.002], [0.034, 0.0], [0.03, -0.024], [0.002, -0.026], [0.003, -0.022], [0.026, -0.02], [0.03, -0.002]], 0.006, body, 0.001);
  plate([[0.012, 0.002], [0.017, 0.002], [0.012, -0.016], [0.008, -0.015]], 0.004, neon, 0.0005);
  plate([[-0.02, 0.026], [0.09, 0.026], [0.096, 0.022], [-0.022, 0.022]], 0.0235, neon, 0.0004);
  plate([[-0.03, 0.043], [-0.024, 0.049], [-0.016, 0.043]], 0.008, black, 0.001);
  const ring = new THREE.Mesh(new THREE.TorusGeometry(0.0085, 0.0028, 8, 20).rotateY(Math.PI / 2), neon);
  ring.position.set(0.12, 0.0265, 0);
  gun.add(ring);
  muzzle.position.set(0.128, 0.0265, 0);
  gun.add(muzzle);
  // In the rest pose (arms out, palms down) the thumb's side is the front: the grip goes to the back, across the palm.
  const out = P('rightHand').sub(P('rightLowerArm')).setY(0).normalize();
  const down = new THREE.Vector3(0, 0, -1);
  gun.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(out, down.clone().negate(), out.clone().cross(down.clone().negate())));
  gun.position.copy(P('rightHand')).addScaledVector(out, 0.075).add(new THREE.Vector3(0, -0.022, 0.022));
  hang(gun, 'rightHand');

  // his fingers round the grip, the first one on the trigger
  const curl = [];
  for (const [f, a] of [['Index', [0.55, 0.75, 0.4]], ['Middle', [1.25, 1.35, 0.8]], ['Ring', [1.3, 1.35, 0.8]], ['Little', [1.35, 1.35, 0.8]]]) {
    ['Proximal', 'Intermediate', 'Distal'].forEach((j, i) => { const b = bone(`right${f}${j}`); if (b) curl.push([b, new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 0, 1), (v0 ? -1 : 1) * a[i])]); });
  }

  const A = new THREE.Vector3(), B = new THREE.Vector3(), D = new THREE.Vector3(), last = new THREE.Vector3();
  const q = new THREE.Quaternion(), w = new THREE.Quaternion(), rest = new THREE.Quaternion(), part = new THREE.Quaternion();
  let blend = 0, recoil = 0;
  // Turns bone `b` in the world by `q`, `k` of the way.
  function turn(b, k) {
    part.slerpQuaternions(rest, q, k);
    b.getWorldQuaternion(w).premultiply(part);
    b.parent.getWorldQuaternion(part).invert();
    b.quaternion.copy(part.multiply(w));
    b.updateMatrixWorld(true);
  }
  function point(b, end, dir, k) {
    b.getWorldPosition(A);
    q.setFromUnitVectors(end.getWorldPosition(B).sub(A).normalize(), dir);
    turn(b, k);
  }

  return {
    /** After the model's own update, every frame: the pistol's arm goes to `target` (world x, y), or back when null. */
    aim(dt, target) {
      for (const [b, c] of curl) b.quaternion.copy(c);
      if (target) last.set(target.x, target.y, 0);
      blend += ((target ? 1 : 0) - blend) * Math.min(1, dt * 9);
      recoil *= Math.exp(-dt * 12);
      if (blend < 0.01) return;
      const arm = bone('rightUpperArm'), fore = bone('rightLowerArm'), hand = bone('rightHand');
      vrm.scene.updateMatrixWorld(true);
      arm.getWorldPosition(D);
      D.set(last.x - D.x, last.y - D.y, 0).normalize();
      D.z = 0.4;
      D.y += recoil * 0.3;
      const dir = D.normalize().clone();
      point(arm, fore, dir, blend);
      point(fore, hand, dir, blend);
      // the pistol upright: half the turn in the forearm, the rest in the wrist
      for (const [b, k] of [[fore, 0.5], [hand, 1]]) {
        const up = new THREE.Vector3(0, 1, 0).applyQuaternion(gun.getWorldQuaternion(w)).projectOnPlane(dir).normalize();
        const want = new THREE.Vector3(0, 1, 0).projectOnPlane(dir).normalize();
        q.setFromAxisAngle(dir, Math.atan2(up.clone().cross(want).dot(dir), up.dot(want)));
        turn(b, k * blend);
      }
      const along = new THREE.Vector3(1, 0, 0).applyQuaternion(gun.getWorldQuaternion(w));
      q.setFromUnitVectors(along, dir);
      turn(hand, blend);
    },
    kick() { recoil = 1; },
    muzzle: (v) => muzzle.getWorldPosition(v),
  };
}
