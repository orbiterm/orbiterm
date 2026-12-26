'use strict';
// MATRIX's falling digits, in the two gutters matrix.css leaves beside the dashboard (and, on Windows, the terminal). It runs only while that theme is on
// and the page is in sight, at 15 frames a second; still for those who asked for less motion, or nobody at the computer.
(() => {
  const root = document.documentElement;
  const GLYPHS = '0123456789ABCDEF<>/{}[]=+*#$;:';
  const CELL = 14, STEP_MS = 66;
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  let cv = null, x = null, cols = [], rows = 0, timer = 0;

  const glyph = () => GLYPHS[(Math.random() * GLYPHS.length) | 0];
  const newCol = (px, anywhere) => {
    const len = 8 + ((Math.random() * 20) | 0);
    return {
      px, len, speed: 0.25 + Math.random() * 0.6,
      y: anywhere ? Math.random() * (rows + len) : -Math.random() * 12,
      text: Array.from({ length: rows + 1 }, glyph),
    };
  };
  function layout() {
    const dpr = Math.min(devicePixelRatio || 1, 2);
    cv.width = Math.round(innerWidth * dpr);
    cv.height = Math.round(innerHeight * dpr);
    x.setTransform(dpr, 0, 0, dpr, 0, 0);
    rows = Math.ceil(innerHeight / CELL);
    const app = document.getElementById('app'), term = document.getElementById('term');
    const room = (app ? parseFloat(getComputedStyle(app).paddingLeft) : term ? parseFloat(getComputedStyle(term).marginLeft) : 0) - 6;
    cols = [];
    for (let i = 0; (i + 1) * CELL <= room; i++) {
      cols.push(newCol(4 + i * CELL, true), newCol(innerWidth - 4 - (i + 1) * CELL, true));
    }
  }
  function draw() {
    x.clearRect(0, 0, innerWidth, innerHeight);
    x.font = `${CELL}px "Matrix Mono", Consolas, monospace`;
    x.textBaseline = 'top';
    cols.forEach((c, i) => {
      const head = Math.floor(c.y);
      for (let k = 0; k < c.len; k++) {
        const r = head - k;
        if (r < 0 || r > rows) continue;
        x.fillStyle = k === 0 ? '#eafff0' : `rgba(0,255,65,${(1 - k / c.len).toFixed(2)})`;
        x.fillText(c.text[r], c.px, r * CELL);
      }
      c.y += c.speed;
      c.text[(Math.random() * c.text.length) | 0] = glyph();
      if (head - c.len > rows) cols[i] = newCol(c.px, false);
    });
  }
  function sync() {
    const on = getComputedStyle(root).getPropertyValue('--theme-id').trim() === 'matrix';
    if (on && !cv) {
      cv = document.createElement('canvas');
      cv.id = 'matrix-rain';
      cv.setAttribute('aria-hidden', 'true');
      x = cv.getContext('2d');
      document.body.appendChild(cv);
      layout();
      draw();
    } else if (!on && cv) {
      cv.remove();
      cv = x = null;
    }
    const run = on && !document.hidden && !calm.matches && root.dataset.idle !== '10m';
    if (run && !timer) timer = setInterval(draw, STEP_MS);
    if (!run && timer) { clearInterval(timer); timer = 0; }
  }
  addEventListener('atalay:state', (e) => { if (e.detail.name === 'idle') sync(); });
  addEventListener('themechange', sync);
  addEventListener('resize', () => { if (cv) { layout(); draw(); } });
  document.addEventListener('visibilitychange', sync);
  calm.addEventListener('change', sync);
  sync();
})();
