'use strict';
// Speed reading (RSVP): the AI's last reply one word (or a few) at a time, over one terminal pane. The Mac's
// SpeedReader.swift, rule for rule (araştırma/hizli-okuma/swiftread-kurallari.md, SwiftRead's legacy reader): the focus
// letter sits on the pane's centre, the pace is words per minute (25-2000, saved at once), and the keys belong to the
// reader while it is open. The reply comes from the app (term:readerText: the AI's own records, as Copy Last Reply reads
// them); the reader covers this pane's terminal area only and gives the terminal its keys back when it closes.
(() => {
  const tr = (k, p) => (window.t ? window.t(k, p) : k);
  const body = document.body;
  const termEl = document.getElementById('term');
  const btn = document.getElementById('readbtn');

  // ---------- the words (SpeedReaderText) ----------
  const WS = '\\t\\p{Zs}';
  const trimWs = (s) => s.replace(new RegExp(`^[${WS}]+|[${WS}]+$`, 'gu'), '');
  const trimSet = (s, set) => {
    let a = 0, b = s.length;
    while (a < b && set.includes(s[a])) a++;
    while (b > a && set.includes(s[b - 1])) b--;
    return s.slice(a, b);
  };
  const seg = typeof Intl !== 'undefined' && Intl.Segmenter ? new Intl.Segmenter(undefined, { granularity: 'grapheme' }) : null;
  // A string's characters as the user counts them (Swift's Character: a grapheme cluster).
  const graphemes = (s) => (/^[\x20-\x7e]*$/.test(s) || !seg ? Array.from(s) : Array.from(seg.segment(s), (x) => x.segment));
  const glen = (s) => (/^[\x20-\x7e]*$/.test(s) ? s.length : graphemes(s).length);
  const isSpace = (c) => /^\s+$/.test(c);

  /** A reply's markdown as the words to show: [{ text, style: normal|bold|code|card, paraEnd, marker }]. */
  function parse(markdown) {
    const out = [];
    const paragraphEnd = () => {
      if (out.length) out[out.length - 1].paraEnd = true;
    };
    const lines = markdown.replace(/\r\n/g, '\n').split('\n');
    let i = 0;
    while (i < lines.length) {
      const line = trimWs(lines[i]);
      const open = fence(line);
      if (open) {
        const first = ++i;
        // The same mark alone on its line, at least as long, closes it: a longer fence can hold shorter ones.
        const closes = (l) => l.length >= open.length && [...l].every((c) => c === open.mark);
        while (i < lines.length && !closes(trimWs(lines[i]))) i++;
        const block = lines.slice(first, i);
        i++;
        paragraphEnd();
        if (isWriting(open.tag, block)) {
          for (const t of parse(block.join('\n'))) out.push(t);
          paragraphEnd();
        } else out.push({ text: tr('chat.reader.code', { count: block.length }), style: 'card', paraEnd: true, marker: false });
        continue;
      }
      // A quote (a draft is often one) is read as its own text: its lists, headings and tables too.
      if (line.startsWith('>')) {
        const quote = [];
        for (; i < lines.length && trimWs(lines[i]).startsWith('>'); i++) quote.push(trimWs(lines[i]).replace(/^(>\s?)+/, ''));
        paragraphEnd();
        for (const t of parse(quote.join('\n'))) out.push(t);
        paragraphEnd();
        continue;
      }
      if (line === '') {
        paragraphEnd();
        i++;
        continue;
      }
      if (line.startsWith('|')) {
        let rows = 0;
        while (i < lines.length && trimWs(lines[i]).startsWith('|')) {
          if (trimSet(lines[i], '|: -\t') !== '') rows++;
          i++;
        }
        paragraphEnd();
        out.push({ text: tr('chat.reader.table', { count: rows }), style: 'card', paraEnd: true, marker: false });
        continue;
      }
      i++;
      if (line.length >= 3 && [...line].every((c) => '-*_= '.includes(c))) {
        paragraphEnd();
        continue;
      }
      let text = line;
      let bold = false;
      let m;
      if ((m = /^#{1,6}\s+/.exec(text))) {
        paragraphEnd();
        text = text.slice(m[0].length);
        bold = true;
      } else if ((m = /^[-*+]\s+/.exec(text))) {
        paragraphEnd();
        text = text.slice(m[0].length);
      } else if ((m = /^\d+[.)]\s+/.exec(text))) {
        paragraphEnd();
        // The number stays ("1."), and doesn't pause.
        out.push({ text: trimWs(m[0]), style: 'normal', paraEnd: false, marker: true });
        text = text.slice(m[0].length);
      }
      inline(text, bold, out);
      if (bold) paragraphEnd();
    }
    return out;
  }

  /** A fence's opening line: its mark, how many of them, and the word after (the language, if any). */
  function fence(line) {
    const m = /^(`{3,}|~{3,})(.*)$/.exec(line);
    // ```like this``` on one line is a code span.
    if (!m || (m[1][0] === '`' && m[2].includes('`'))) return null;
    return { mark: m[1][0], length: m[1].length, tag: (m[2].trim().split(/\s+/)[0] || '').toLowerCase() };
  }

  const PLAIN_WORD = /^[("'“‘«*_@#]*\p{L}[\p{L}\p{M}\p{N}'’-]*[)"'”’»*_.,!?:;…]*$/u;
  const SENTENCE_END = /[.!?…][)"'”’»*_]*$/u;
  const ADDRESS = /^(https?:\/\/|www\.)|^[^\s@]+@[^\s@]+\.\p{L}/u;
  const COLUMN_GAP = /\S(?: {3,}|\t)\S/;
  const COMMAND = /^[!$%]\s|^\{|\s(&&|\|\|)\s/;

  /** Whether a fenced block holds writing (a post, a message, a mail to copy), read like the rest of the reply, and not
   *  code, commands, output or columns, which stay a card. A language tells; without one the words do: nearly all of them
   *  plain, and a sentence that ends or a line of six words. Numbers, signs, links and addresses count for neither. */
  function isWriting(tag, lines) {
    if (tag === 'md' || tag === 'markdown') return true;
    if (!['', 'text', 'txt', 'plain', 'plaintext'].includes(tag)) return false;
    let words = 0, plain = 0, full = 0, columns = 0, sentence = false;
    for (const raw of lines) {
      const line = trimWs(raw);
      if (!line) continue;
      if (COMMAND.test(line)) return false;
      full++;
      if (COLUMN_GAP.test(line)) columns++;
      let n = 0, p = 0;
      for (const w of line.split(/\s+/)) {
        if (!/\p{L}/u.test(w) || ADDRESS.test(w)) continue;
        n++;
        if (!PLAIN_WORD.test(w)) continue;
        p++;
        if (SENTENCE_END.test(w)) sentence = true;
      }
      words += n;
      plain += p;
      if (n >= 6 && p * 20 >= n * 17) sentence = true;
    }
    return sentence && words >= 3 && plain * 4 >= words * 3 && columns * 2 <= full;
  }

  /** One line's words: emphasis, code spans and link syntax stripped, bold kept as a style. Like SwiftRead's legacy reader,
   *  bare URLs and numeric citations ([12]) are dropped. */
  function inline(s, bold0, out) {
    const text = s
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
      .replace(/https?:\/\/\S+|www\.\S+/g, '')
      .replace(/\[\d+\]/g, '');
    const chars = Array.from(text);
    let bold = bold0, inCode = false, word = '';
    const flush = () => {
      let w = word;
      word = '';
      if (!inCode) w = trimSet(w, '*_~');
      if (!w) return;
      out.push({ text: w, style: inCode ? 'code' : bold ? 'bold' : 'normal', paraEnd: false, marker: false });
    };
    let i = 0;
    while (i < chars.length) {
      const c = chars[i];
      if (c === '`') {
        flush();
        inCode = !inCode;
        i++;
        continue;
      }
      if (inCode) {
        if (isSpace(c)) flush();
        else word += c;
        i++;
        continue;
      }
      if ((c === '*' || c === '_') && i + 1 < chars.length && chars[i + 1] === c) {
        flush();
        bold = !bold;
        i += 2;
        continue;
      }
      if (isSpace(c)) flush();
      else word += c;
      i++;
    }
    flush();
  }

  /** The tokens grouped `chunk` at a time; a paragraph break ends a group early, a card is alone. */
  function makeUnits(tokens, chunk) {
    const out = [];
    let i = 0;
    while (i < tokens.length) {
      if (tokens[i].style === 'card') {
        out.push({ start: i, end: i + 1, text: tokens[i].text, style: 'card' });
        i++;
        continue;
      }
      let j = i;
      for (;;) {
        j++;
        if (j - i >= chunk || tokens[j - 1].paraEnd || j >= tokens.length || tokens[j].style === 'card') break;
      }
      const words = tokens.slice(i, j);
      out.push({ start: i, end: j, text: words.map((t) => t.text).join(' '), style: words.length === 1 ? words[0].style : 'normal' });
      i = j;
    }
    return out;
  }

  /** The letter on the centre line, counted from 0 among the characters of the unit (spaces not counted, punctuation counted):
   *  SwiftRead's rule (legacy/js/focus_anchor.js), floor(n / 2). Returns the position in `chars`. */
  function focusPosition(chars) {
    const letters = [];
    chars.forEach((c, k) => {
      if (!isSpace(c)) letters.push(k);
    });
    return letters.length ? letters[Math.floor(letters.length / 2)] : 0;
  }

  const sameTokens = (a, b) => a.length === b.length && a.every((t, k) => t.text === b[k].text && t.style === b[k].style && t.paraEnd === b[k].paraEnd && t.marker === b[k].marker);

  // ---------- the model ----------
  const WPM = [25, 2000], FONT = [10, 200], CHUNK = [1, 6];
  const clamp = (v, [lo, hi]) => Math.min(hi, Math.max(lo, v));
  const reduceMotion = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
  let paneShown = true;
  let keysNow = window.__keys || {};
  let R = null; // the open reader (null: closed)
  let opening = false;

  function createModel(prefs) {
    const M = {
      tokens: [], units: [], index: 0, playing: true, wpm: clamp(prefs.wpm || 275, WPM), fontSize: prefs.font ? clamp(prefs.font, FONT) : 0,
      chunk: prefs.chunk ? clamp(prefs.chunk, CHUNK) : 1, hint: null, busy: false, atEnd: false, empty: false, shownFont: 60,
      ai: 'claude', openedAt: Date.now(), maxToken: 0, reported: false, loading: false, closing: false,
      next: 0, closeWork: 0, hintWork: 0, emptyWork: 0, timer: 0,
    };
    return M;
  }
  const current = () => (R && R.m.units[R.m.index]) || null;
  const unitContaining = (t) => {
    const k = R.m.units.findIndex((u) => t < u.end);
    return k < 0 ? Math.max(0, R.m.units.length - 1) : k;
  };
  const setIndex = (v) => {
    const m = R.m;
    m.index = v;
    if (m.units[v]) m.maxToken = Math.max(m.maxToken, m.units[v].end - 1);
  };
  const remainingMinutes = () => {
    const m = R.m, u = m.units[m.index];
    return u ? (m.tokens.length - u.end) / m.wpm : 0;
  };
  const progress = () => (R.m.units.length > 1 ? R.m.index / (R.m.units.length - 1) : 0);
  const persist = (set) => atl.ask('term:readerPrefs', { set }).catch(() => {});

  /** Once, when the reader closes and showed a word: fire and forget, errors ignored. */
  function report() {
    const m = R.m;
    if (m.reported || !m.tokens.length) return;
    m.reported = true;
    const words = Math.min(100_000, m.tokens.length);
    atl.send('term:readerReport', {
      ai: m.ai, words, wordsRead: Math.min(words, m.maxToken + 1), wpm: m.wpm,
      ms: Math.min(86_400_000, Date.now() - m.openedAt), finished: m.maxToken >= m.tokens.length - 1,
    });
  }

  function start() {
    const m = R.m;
    m.openedAt = Date.now();
    m.timer = setInterval(tick, 1000);
    read();
  }
  function stopModel() {
    const m = R.m;
    clearTimeout(m.next);
    clearTimeout(m.closeWork);
    clearTimeout(m.hintWork);
    clearTimeout(m.emptyWork);
    clearInterval(m.timer);
    m.next = m.closeWork = m.hintWork = m.emptyWork = m.timer = 0;
    report();
  }

  // text
  function read() {
    const mine = R;
    if (!mine || mine.m.loading) return;
    mine.m.loading = true;
    atl.ask('term:readerText').then((r) => r || {}, () => ({})).then((r) => {
      if (R !== mine) return;
      mine.m.loading = false;
      if (['claude', 'codex', 'agy', 'cursor'].includes(r.ai)) mine.m.ai = r.ai;
      apply(typeof r.text === 'string' ? r.text : null, r.busy === true);
    });
  }
  function tick() {
    if (!R) return;
    if (!paneShown) return close();
    if (R.m.busy || !R.m.tokens.length) read();
  }
  function apply(text, b) {
    const m = R.m;
    m.busy = b;
    const t = text ? text.replace(/^[\s]+|[\s]+$/g, '') : '';
    const fresh = t ? parse(t) : [];
    if (!fresh.length) {
      // Nothing yet: while the AI is writing, wait for it; otherwise say so and leave.
      if (!m.tokens.length && !b && !m.empty) {
        m.empty = true;
        m.emptyWork = setTimeout(() => R && close(), 1200);
      }
      return render();
    }
    if (!m.tokens.length) {
      m.tokens = fresh;
      m.units = makeUnits(fresh, m.chunk);
      setIndex(0);
      schedule(true);
      return render();
    }
    if (!sameTokens(fresh, m.tokens)) {
      const old = m.tokens.length;
      const at = m.units[m.index] ? m.units[m.index].start : 0;
      m.tokens = fresh;
      m.units = makeUnits(fresh, m.chunk);
      setIndex(unitContaining(Math.min(at, fresh.length - 1)));
      if (m.atEnd && fresh.length > old) {
        // New words after the last one shown: on from there.
        m.atEnd = false;
        clearTimeout(m.closeWork);
        m.closeWork = 0;
        if (m.playing) {
          setIndex(unitContaining(old));
          schedule();
        }
        return render();
      }
    }
    if (m.atEnd && !b && m.playing && !m.closeWork) scheduleClose();
    render();
  }

  // time
  /** SwiftRead's legacy timing (app.js:2679-2889): the unit's base time is 60 / wpm, times 1 + the pauses, added up:
   *  +1.1 for . ! ? anywhere in the last word, else +0.9 for , ; : ) or a "(" at the next word; +0.5 for a number of three
   *  or more characters (then no other word pause); +0.5 * ceil(length / (8 * chunk)) for a long unit; +1.1 when a new
   *  paragraph (or a card) comes next. No pauses at all when chunk * wpm <= 100. */
  function multiplier(u) {
    const m = R.m;
    if (!(m.chunk * m.wpm > 100)) return 1;
    let mult = 1;
    const last = m.tokens[u.end - 1];
    if (last.paraEnd) mult += 1.1;
    if (u.style === 'card') return mult;
    let numberChars = 0;
    for (const t of m.tokens.slice(u.start, u.end)) if (/^\p{Nd}+([.,]\p{Nd}+)*$/u.test(t.text)) numberChars += glen(t.text);
    if (numberChars > 0) {
      // 1 and 2 characters: no pause.
      if (numberChars >= 3) mult += 0.5;
      return mult;
    }
    if (!last.marker) {
      if (/[.!?]/.test(last.text)) mult += 1.1;
      else if (/[,;:)]/.test(last.text) || (u.end < m.tokens.length && m.tokens[u.end].text.includes('('))) mult += 0.9;
    }
    const len = glen(u.text) + 1;
    if (len > 8 * m.chunk) mult += 0.5 * Math.ceil(len / (8 * m.chunk));
    return mult;
  }
  const duration = (u) => (60 / R.m.wpm) * multiplier(u);
  /** `plain`: the word on screen stays for the plain base time (when it opens and on resume), no pauses. */
  function schedule(plain = false) {
    const m = R.m;
    clearTimeout(m.next);
    const u = current();
    if (!m.playing || !u) return;
    const d = plain ? 60 / m.wpm : duration(u);
    m.next = setTimeout(advance, d * 1000);
  }
  function advance() {
    const m = R && R.m;
    if (!m || !m.playing) return;
    if (m.index + 1 < m.units.length) {
      setIndex(m.index + 1);
      schedule();
    } else {
      m.atEnd = true;
      if (!m.busy) scheduleClose();
    }
    render();
  }
  function scheduleClose() {
    const m = R.m;
    clearTimeout(m.closeWork);
    m.closeWork = setTimeout(() => R && close(), 600);
  }

  // controls
  const reclaim = () => {
    if (R && !R.m.closing) R.root.focus({ preventScroll: true });
  };
  function pause() {
    const m = R.m;
    m.playing = false;
    clearTimeout(m.next);
    clearTimeout(m.closeWork);
    m.closeWork = 0;
  }
  function togglePlay() {
    reclaim();
    const m = R.m;
    if (!m.units.length) return;
    if (m.playing) pause();
    else {
      m.playing = true;
      m.atEnd = false;
      schedule(true);
    }
    render();
  }
  function go(target) {
    const m = R.m;
    setIndex(Math.min(Math.max(0, target), m.units.length - 1));
    m.atEnd = false;
    clearTimeout(m.closeWork);
    m.closeWork = 0;
    if (m.playing) schedule();
    render();
  }
  /** Two seconds back or on (legacy movePacer): floor(wpm / 60 / chunk * 2) units; outside the text, nothing happens. */
  function move(seconds) {
    reclaim();
    const m = R.m;
    if (!m.units.length) return;
    const step = Math.floor((m.wpm / 60 / m.chunk) * seconds);
    const target = m.index + step;
    if (target < 0 || target >= m.units.length) return;
    go(target);
  }
  const back = () => move(-2);
  const forward = () => move(2);
  /** The mouse wheel: one unit per step, paused first. */
  function scroll(steps) {
    reclaim();
    const m = R.m;
    if (!m.units.length || steps === 0) return;
    if (m.playing) pause();
    go(m.index + steps);
  }
  /** A click on a word of the pause screen: stays paused. */
  function jump(t) {
    reclaim();
    if (!R.m.units.length) return;
    go(unitContaining(t));
  }
  /** Back to the first unit, and paused (legacy app.js:2400-2410). */
  function restart() {
    reclaim();
    if (!R.m.units.length) return;
    pause();
    go(0);
  }
  /** The progress slider: a place from 0 to 1 (the reader stays as it is, paused or not). */
  function seek(fraction) {
    reclaim();
    const m = R.m;
    if (m.units.length <= 1) return;
    go(Math.round(Math.min(1, Math.max(0, fraction)) * (m.units.length - 1)));
  }
  /** The keys 1-9 and 0: 0 % to 90 % of the text (legacy app.js:3443-3479), keeping the play state. */
  function seekDigit(digit) {
    reclaim();
    const m = R.m;
    if (!m.units.length) return;
    const n = digit === 0 ? 10 : digit;
    go(Math.round((n - 1) * 0.1 * (m.units.length - 1)));
  }
  /** The word's size, 10 to 200 in steps of 5; `effective` is what is shown now (when the size is automatic). */
  function bumpFont(delta, effective) {
    reclaim();
    const m = R.m;
    const v = clamp((m.fontSize === 0 ? effective : m.fontSize) + delta, FONT);
    if (v === m.fontSize) return;
    m.fontSize = v;
    persist({ font: v });
    render();
  }
  /** Words at a time, 1 to 6. The reader stays on the word it was on. */
  function bumpChunk(delta) {
    reclaim();
    const m = R.m;
    const v = clamp(m.chunk + delta, CHUNK);
    if (v === m.chunk) return;
    const at = m.units[m.index] ? m.units[m.index].start : 0;
    m.chunk = v;
    persist({ chunk: v });
    m.units = makeUnits(m.tokens, v);
    if (m.units.length) setIndex(unitContaining(at));
    m.atEnd = false;
    clearTimeout(m.closeWork);
    m.closeWork = 0;
    if (m.playing) schedule();
    flash(`${tr('chat.reader.chunk')} ${v}`);
  }
  function bump(delta) {
    reclaim();
    const m = R.m;
    const v = clamp(m.wpm + delta, WPM);
    if (v === m.wpm) return;
    m.wpm = v;
    persist({ wpm: v });
    flash(`${delta > 0 ? '+' : '−'} WPM (${v} WPM)`);
  }
  function flash(text) {
    const m = R.m;
    m.hint = text;
    clearTimeout(m.hintWork);
    m.hintWork = setTimeout(() => {
      if (!R) return;
      R.m.hint = null;
      render();
    }, 1200);
    render();
  }

  // ---------- the view (SpeedReaderView) ----------
  const KERN = 1.5;
  const MARGIN = 30;
  const SERIF = 'Georgia, "Times New Roman", serif';
  const MONO = '"Cascadia Mono", Consolas, monospace';
  const ctx2d = document.createElement('canvas').getContext('2d');
  const fontOf = (size, style) => (style === 'code' ? `400 ${size}px ${MONO}` : `${style === 'bold' ? 700 : 400} ${size}px ${SERIF}`);
  const widthCache = new Map();
  const width = (s, font) => {
    const key = `${font}\u0001${s}`;
    let v = widthCache.get(key);
    if (v === undefined) {
      ctx2d.font = font;
      v = ctx2d.measureText(s).width + KERN * glen(s);
      if (widthCache.size > 4000) widthCache.clear();
      widthCache.set(key, v);
    }
    return v;
  };
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const styleClass = (style) => (style === 'code' ? 'code' : style === 'bold' ? 'bold' : '');

  /** Where the shown unit sits: the focus letter on the pane's centre, shrunk when it would overflow the pane. */
  function layout(u, base, w) {
    if (u.style === 'card') {
      const size = Math.max(14, base * 0.6);
      const f = fontOf(size, 'normal');
      const total = width(u.text, f);
      return { size, style: 'normal', left: w / 2 - total / 2, total, pre: u.text, mid: '', post: '' };
    }
    const chars = graphemes(u.text);
    const at = focusPosition(chars);
    const pre = chars.slice(0, at).join(''), mid = chars[at] || '', post = chars.slice(at + 1).join('');
    const f0 = fontOf(base, u.style);
    const over = Math.max(width(pre, f0) + width(mid, f0) / 2, width(mid, f0) / 2 + width(post, f0));
    const limit = w * 0.46;
    const size = over > limit ? Math.max(10, (base * limit) / over) : base;
    const f = fontOf(size, u.style);
    const a = width(pre, f), mw = width(mid, f), total = width(u.text, f);
    return { size, style: u.style, left: w / 2 - (a + mw / 2), total, pre, mid, post };
  }

  const ICON = {
    up: '<svg viewBox="0 0 10 10" aria-hidden="true"><path d="M1.8 6.6 5 3.4l3.2 3.2" stroke-width="1.8"/></svg>',
    down: '<svg viewBox="0 0 10 10" aria-hidden="true"><path d="M1.8 3.4 5 6.6l3.2-3.2" stroke-width="1.8"/></svg>',
    x: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 3.5l9 9M12.5 3.5l-9 9" stroke-width="1.8"/></svg>',
    play: '<svg viewBox="0 0 24 24" aria-hidden="true"><path class="solid" d="M7 4.5v15l12.5-7.5z"/></svg>',
    pause: '<svg viewBox="0 0 24 24" aria-hidden="true"><rect class="solid" x="6" y="4.5" width="4" height="15" rx="0.8"/><rect class="solid" x="14" y="4.5" width="4" height="15" rx="0.8"/></svg>',
    back: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M11.5 6 5.5 12l6 6M18.5 6l-6 6 6 6" stroke-width="2.2"/></svg>',
    forward: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12.5 6l6 6-6 6M5.5 6l6 6-6 6" stroke-width="2.2"/></svg>',
    restart: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12a7 7 0 1 0 2.2-5.1M5 4.5v4.6h4.6" stroke-width="2.1"/></svg>',
  };
  const ib = (cls, act, icon, title) => `<button type="button" class="rd-ib ${cls}" data-act="${act}" title="${esc(title)}" aria-label="${esc(title)}" tabindex="-1">${icon}</button>`;
  const chevrons = (up, down, upHelp, downHelp) => `<span class="rd-chev">${ib('chev', up, ICON.up, upHelp)}${ib('chev', down, ICON.down, downHelp)}</span>`;

  const remainingText = () => {
    const m = remainingMinutes();
    return m < 1 ? tr('chat.reader.lessThanMin') : tr('chat.reader.minutes', { n: Math.round(m) });
  };

  function topBarHTML(w, effective) {
    const m = R.m;
    let h = '<div class="rd-topin">';
    if (w >= 300) h += `<span class="rem">${esc(remainingText())}</span>`;
    h += `<span class="grp"><span class="lbl">${esc(tr('chat.reader.wpm'))}</span><span class="val">${m.wpm}</span>${chevrons('wpm+', 'wpm-', tr('chat.reader.faster'), tr('chat.reader.slower'))}</span>`;
    if (w >= 440) h += `<span class="grp"><span class="lbl">${esc(tr('chat.reader.chunk'))}</span><span class="val">${m.chunk}</span>${chevrons('chunk+', 'chunk-', tr('chat.reader.moreWords'), tr('chat.reader.fewerWords'))}</span>`;
    if (w >= 580) h += `<span class="grp"><span class="lbl">${esc(tr('chat.reader.fontSize'))}</span><span class="val">${effective}</span>${chevrons('font+', 'font-', tr('chat.reader.bigger'), tr('chat.reader.smaller'))}</span>`;
    if (m.busy && w >= 720) h += `<span class="writing">${esc(tr('chat.reader.writing'))}</span>`;
    h += `<span class="sp"></span>${ib('x', 'close', ICON.x, tr('chat.reader.close'))}</div>`;
    return h;
  }

  const SLIDER_KNOB = 12;
  // The bottom bar's height (reader.css's .rd-bar.bottom, at the reader's bottom): the slider and the buttons sit inside it.
  const BOTTOM_BAR = 110;
  function bottomGeometry(w, h) {
    const side = Math.min(70, w * 0.1);
    const tw = Math.max(1, w - side * 2);
    return { tw, left: w / 2 - (tw + SLIDER_KNOB) / 2, sliderY: h - 60 };
  }
  function bottomHTML(w, h) {
    const m = R.m;
    const g = bottomGeometry(w, h);
    // In the bar's own coordinates: its top is the reader's h - BOTTOM_BAR.
    const y = g.sliderY - (h - BOTTOM_BAR);
    return `<div class="rd-slider" data-slider style="left:${g.left}px;top:${y - 12}px;width:${g.tw + SLIDER_KNOB}px">` +
      `<div class="track" style="left:${SLIDER_KNOB / 2}px;width:${g.tw}px"></div><div class="fill" style="left:${SLIDER_KNOB / 2}px"></div><div class="knob"></div></div>` +
      `<div class="rd-btns" style="left:${g.left}px;top:${y + 36 - 16}px;width:${g.tw + SLIDER_KNOB}px">` +
      `${ib('big', 'play', m.playing ? ICON.pause : ICON.play, tr('chat.reader.play'))}${ib('big', 'back', ICON.back, tr('chat.reader.back'))}` +
      `${ib('big', 'forward', ICON.forward, tr('chat.reader.forward'))}${ib('big', 'restart', ICON.restart, tr('chat.reader.restart'))}</div>`;
  }
  /** The knob and the filled part follow the place, in place (a drag on the slider must keep its element). */
  function moveKnob(w, h) {
    const g = bottomGeometry(w, h);
    const p = progress();
    const fill = R.bottom.querySelector('.fill'), knob = R.bottom.querySelector('.knob');
    if (!fill || !knob) return;
    fill.style.width = `${g.tw * p}px`;
    knob.style.left = `${SLIDER_KNOB / 2 + g.tw * p - SLIDER_KNOB / 2}px`;
  }

  /** Words of the pause screen: the centre line's neighbours and the text flowing above and below. */
  function pauseHTML(u, base, w, cy, top, bottom) {
    const m = R.m;
    const l = layout(u, base, w);
    const toks = m.tokens;
    const f = fontOf(l.size, 'normal');
    const sp = width(' ', f);
    const leftWords = [];
    let x = l.left - sp;
    let k = u.start - 1;
    while (k >= 0) {
      const ff = fontOf(l.size, toks[k].style);
      const ww = width(toks[k].text, ff);
      if (x - ww < MARGIN) break;
      leftWords.push({ i: k, x: x - ww / 2 });
      x -= ww + sp;
      k--;
    }
    const rightWords = [];
    x = l.left + l.total + sp;
    k = u.end;
    while (k < toks.length) {
      const ff = fontOf(l.size, toks[k].style);
      const ww = width(toks[k].text, ff);
      if (x + ww > w - MARGIN) break;
      rightWords.push({ i: k, x: x + ww / 2 });
      x += ww + sp;
      k++;
    }
    const firstShown = leftWords.length ? leftWords[leftWords.length - 1].i : u.start;
    const lastShown = rightWords.length ? rightWords[rightWords.length - 1].i : u.end - 1;
    const half = l.size * 0.6;
    const col = Math.max(60, w - MARGIN * 2);
    const aboveBottom = cy - half - 25;
    const belowTop = cy + half + 25;
    const aboveH = Math.max(0, aboveBottom - top);
    const belowH = Math.max(0, bottom - belowTop);
    const aboveFrom = Math.max(0, firstShown - 150), belowTo = Math.min(toks.length, lastShown + 1 + 150);
    const gap = width(' ', fontOf(16, 'normal'));
    const ctx = (wd) => `<span class="rd-ctx ${styleClass(toks[wd.i].style)}" data-tok="${wd.i}" style="left:${wd.x}px;top:${cy}px;font-size:${l.size}px">${esc(toks[wd.i].text)}</span>`;
    const flow = (from, to) => {
      let h = '';
      for (let i = from; i < to; i++) {
        if (i > from && toks[i - 1].paraEnd) h += '<span class="rd-br"></span>';
        h += `<span class="rd-flowword ${styleClass(toks[i].style)}" data-tok="${i}">${esc(toks[i].text)}</span>`;
      }
      return h;
    };
    let h = leftWords.map(ctx).join('') + rightWords.map(ctx).join('');
    if (aboveH > 24 && aboveFrom < firstShown) {
      h += `<div class="rd-flow above" style="left:${(w - col) / 2}px;top:${top}px;width:${col}px;height:${aboveH}px"><div class="rd-flowin" style="column-gap:${gap}px">${flow(aboveFrom, firstShown)}</div></div>`;
    }
    if (belowH > 24 && lastShown + 1 < belowTo) {
      h += `<div class="rd-flow below" style="left:${(w - col) / 2}px;top:${belowTop}px;width:${col}px;height:${belowH}px"><div class="rd-flowin" style="column-gap:${gap}px">${flow(lastShown + 1, belowTo)}</div></div>`;
    }
    return h;
  }

  let rafPending = 0;
  function render() {
    if (!R || R.m.closing) return;
    const { root, m } = R;
    const w = root.clientWidth, h = root.clientHeight;
    if (!w || !h) return;
    root.classList.toggle('playing', m.playing);
    const auto = Math.min(60, Math.min(72, Math.max(18, Math.min(w * 0.08, h * 0.18))));
    const base = m.fontSize > 0 ? m.fontSize : auto;
    m.shownFont = Math.round(base);
    const showTop = h >= 160, showBottom = h >= 220;
    // The reading area sits between the bars, reserved while they are hidden, so the word never jumps.
    const areaTop = showTop ? 64 : 8;
    const areaBottom = showBottom ? h - BOTTOM_BAR : h - 8;
    const cy = (areaTop + areaBottom) / 2;
    const u = current();
    let wordHTML = '';
    let pauseSig = '', topSig = '', bottomSig = '', hintHTML = '';
    if (m.empty) {
      const size = Math.max(12, Math.min(72, base) * 0.55);
      wordHTML = `<span class="rd-empty" style="left:${w / 2}px;top:${cy}px;font-size:${size}px">${esc(tr('chat.reader.empty'))}</span>`;
    } else if (u) {
      const l = layout(u, base, w);
      const flat = u.style === 'code' || u.style === 'card';
      const font = l.style === 'code' ? `font-family:${MONO}` : `font-family:${SERIF};font-weight:${l.style === 'bold' ? 700 : 400}`;
      wordHTML = `<span class="rd-word ${flat ? 'flat' : ''}" style="left:${l.left}px;top:${cy}px;font-size:${l.size}px;${font}">${esc(l.pre)}<span class="f">${esc(l.mid)}</span>${esc(l.post)}</span>`;
      if (m.atEnd && m.busy) {
        wordHTML += `<span class="rd-dots ${flat ? 'flat' : ''}" style="left:${l.left + l.total + l.size * 0.6}px;top:${cy}px;font-size:${l.size}px;${font}">…</span>`;
      }
      if (!m.playing) pauseSig = `${m.index}|${m.chunk}|${base}|${w}|${h}|${m.tokens.length}`;
      if (showTop) topSig = `${w}|${m.wpm}|${m.chunk}|${m.shownFont}|${m.busy}|${remainingText()}`;
      if (showBottom) bottomSig = `${w}|${h}|${m.playing}`;
      if (m.playing && m.hint) hintHTML = `<span class="rd-hint" style="left:${w / 2}px;top:${cy + base * 1.2 + 14}px">${esc(m.hint)}</span>`;
    } else if (m.busy) {
      wordHTML = `<span class="rd-blink" style="left:${w / 2}px;top:${cy}px;font-size:${base}px">…</span>`;
    }
    if (R.wordSig !== wordHTML) {
      R.word.innerHTML = wordHTML;
      R.wordSig = wordHTML;
    }
    if (R.pauseSig !== pauseSig) {
      if (pauseSig && u) {
        R.pause.innerHTML = pauseHTML(u, base, w, cy, areaTop, areaBottom);
      } else {
        // Playing again: the pause screen fades out (0.25 s) before it is emptied.
        const mine = R;
        clearTimeout(mine.clearT);
        mine.clearT = setTimeout(() => {
          if (R === mine && mine.root.classList.contains('playing')) mine.pause.innerHTML = '';
        }, 280);
      }
      R.pauseSig = pauseSig;
    }
    if (R.topSig !== topSig) {
      R.top.querySelector('.rd-bc').innerHTML = topSig ? topBarHTML(w, m.shownFont) : '';
      R.topSig = topSig;
    }
    R.top.hidden = !topSig;
    if (R.bottomSig !== bottomSig) {
      R.bottom.querySelector('.rd-bc').innerHTML = bottomSig ? bottomHTML(w, h) : '';
      R.bottomSig = bottomSig;
    }
    R.bottom.hidden = !bottomSig;
    if (bottomSig) moveKnob(w, h);
    if (R.hintHTML !== hintHTML) {
      R.hint.innerHTML = hintHTML;
      R.hintHTML = hintHTML;
    }
  }
  const renderSoon = () => {
    if (rafPending) return;
    rafPending = requestAnimationFrame(() => {
      rafPending = 0;
      render();
    });
  };

  // ---------- opening and closing ----------
  function place() {
    if (!R) return;
    const r = termEl.getBoundingClientRect();
    const s = R.root.style;
    s.left = `${r.left}px`;
    s.top = `${r.top}px`;
    s.width = `${r.width}px`;
    s.height = `${r.height}px`;
  }
  function focusTerm() {
    const ta = termEl.querySelector('.xterm-helper-textarea');
    if (ta && !document.hidden) ta.focus();
  }

  async function open() {
    if (R || opening) return;
    if (body.classList.contains('env-open')) return atl.send('term:bell');
    opening = true;
    let prefs = {};
    try {
      prefs = (await atl.ask('term:readerPrefs')) || {};
    } catch {}
    opening = false;
    if (R) return;
    const root = document.createElement('div');
    root.id = 'reader';
    root.tabIndex = -1;
    root.setAttribute('role', 'dialog');
    root.setAttribute('aria-label', tr('chat.help.speedRead.win'));
    root.innerHTML = '<div class="rd-pause rd-abs"></div><div class="rd-wordbox"></div>' +
      '<div class="rd-bar top"><div class="rd-bc"></div></div><div class="rd-bar bottom"><div class="rd-bc"></div></div><div class="rd-hintbox"></div>';
    const [pause, word, top, bottom, hint] = ['.rd-pause', '.rd-wordbox', '.rd-bar.top', '.rd-bar.bottom', '.rd-hintbox'].map((q) => root.querySelector(q));
    R = { root, pause, word, top, bottom, hint, m: createModel(prefs), wordSig: null, pauseSig: null, topSig: null, bottomSig: null, hintHTML: null };
    root.addEventListener('wheel', onWheel, { passive: false });
    document.body.appendChild(root);
    btn.classList.add('on');
    atl.send('term:readerState', { open: true });
    place();
    root.focus({ preventScroll: true });
    start();
    render();
    if (reduceMotion()) root.classList.add('on');
    else requestAnimationFrame(() => R && R.root === root && root.classList.add('on'));
  }
  function close() {
    const mine = R;
    if (!mine || mine.m.closing) return;
    mine.m.closing = true;
    stopModel();
    btn.classList.remove('on');
    atl.send('term:readerState', { open: false });
    const done = () => {
      mine.root.remove();
      if (R === mine) R = null;
      if (!R) focusTerm();
    };
    // Gone at once from here on (a key or a click during the fade belongs to nobody), the pane's terminal has the keys.
    R = null;
    mine.root.classList.remove('on');
    if (reduceMotion()) done();
    else setTimeout(done, 130);
    // The terminal takes the keys back now: the fade is only the picture.
    focusTerm();
  }
  const toggle = () => (R ? close() : open());

  // ---------- the keys and the pointer ----------
  // The keys Windows or the app keeps for the menu and the window (shortcuts.js's reserved ones), besides the app's own.
  const FIXED_KEYS = new Set(['ctrl+q', 'ctrl+m', 'ctrl+shift+i', 'alt+f4', 'ctrl+tab', 'ctrl+shift+tab']);
  const NAMED = { ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right', PageUp: 'pageup', PageDown: 'pagedown', Home: 'home', End: 'end', Enter: 'return', NumpadEnter: 'return', Tab: 'tab', Space: 'space', Insert: 'insert', Delete: 'delete', Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Backslash: '\\', Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Slash: '/', Backquote: '`', Escape: 'esc' };
  /** A key press as the app's combo (terminal.js's comboOf, shortcuts.js's): the key where it is; null without Ctrl or Alt (but F keys). */
  const comboOf = (e) => {
    if (e.metaKey) return null;
    let m;
    const c = e.code || '';
    const key = (m = /^Key([A-Z])$/.exec(c)) ? m[1].toLowerCase() : (m = /^(?:Digit|Numpad)([0-9])$/.exec(c)) ? m[1]
      : (m = /^F([1-9]|1[0-9]|2[0-4])$/.exec(c)) ? `f${m[1]}` : NAMED[c] || null;
    if (!key || (!e.ctrlKey && !e.altKey && !/^f\d+$/.test(key))) return null;
    return [e.ctrlKey && 'ctrl', e.altKey && 'alt', e.shiftKey && 'shift', key].filter(Boolean).join('+');
  };
  const MODIFIER_KEYS = new Set(['Shift', 'Control', 'Alt', 'AltGraph', 'Meta', 'OS', 'CapsLock', 'NumLock', 'ScrollLock', 'Fn', 'FnLock', 'Dead']);
  /** SwiftRead's legacy keys (settings_store.js:128-144), playing or paused; anything else closes the reader. */
  function handle(e) {
    const m = R.m;
    switch (e.key) {
      case ' ': return togglePlay();
      case 'Escape': return close();
      case 'ArrowLeft': return back();
      case 'ArrowRight': return forward();
      // ↑ and ↓ change the pace, = and - the word's size (Kerem, Dec 8: SwiftRead's legacy keys swapped).
      case 'ArrowUp': return bump(25);
      case 'ArrowDown': return bump(-25);
      default:
    }
    const key = (e.key || '').toLowerCase();
    switch (key) {
      case 'q': return close();
      case 'j': return back();
      case 'l': return forward();
      case ';': return restart();
      case '=': return bumpFont(5, m.shownFont);
      case '-': return bumpFont(-5, m.shownFont);
      case '[': return bumpChunk(-1);
      case ']': return bumpChunk(1);
      case '0': case '1': case '2': case '3': case '4': case '5': case '6': case '7': case '8': case '9': return seekDigit(Number(key));
      default: return close();
    }
  }
  // The reader owns the keyboard: none of them reach the terminal. Those with Ctrl (without AltGr) go on to the menu, which
  // takes the app's shortcuts (Ctrl+Shift+R closes it again), as the Mac's ⌘ keys do.
  addEventListener('keydown', (e) => {
    if (!R) return;
    if (R.m.closing || e.isComposing || e.keyCode === 229 || MODIFIER_KEYS.has(e.key)) {
      e.stopImmediatePropagation();
      return;
    }
    // An app shortcut or a fixed menu key goes on to the menu untouched (the terminal never gets it); a Ctrl+Alt that is none
    // of them is AltGr's, a character (the layout's "[" or "]"), and the reader's.
    const combo = comboOf(e);
    if (combo === 'ctrl+r') e.preventDefault();
    if (e.metaKey || (combo && ((keysNow.app || []).includes(combo) || FIXED_KEYS.has(combo))) || (e.ctrlKey && !e.altKey)) {
      e.stopImmediatePropagation();
      return;
    }
    e.preventDefault();
    e.stopImmediatePropagation();
    handle(e);
  }, true);
  for (const type of ['keypress', 'keyup', 'beforeinput', 'compositionstart']) {
    addEventListener(type, (e) => {
      if (R && !(type === 'keyup' && (e.ctrlKey || e.metaKey))) e.stopImmediatePropagation();
    }, true);
  }
  // Nothing is pasted or dropped into the terminal under the reader, and a button of the strip that gave the terminal the keys
  // gives them back to the reader.
  for (const type of ['paste', 'drop', 'dragover', 'dragenter']) {
    addEventListener(type, (e) => {
      if (!R) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    }, true);
  }
  addEventListener('focusin', (e) => {
    if (R && !R.m.closing && !R.root.contains(e.target)) R.root.focus({ preventScroll: true });
  });
  // The window got the keys back: the terminal's own handler takes them for itself, and the reader takes them again.
  addEventListener('focus', () => {
    if (R) setTimeout(() => R && !R.m.closing && R.root.focus({ preventScroll: true }), 0);
  });
  addEventListener('resize', () => {
    place();
    renderSoon();
  });
  new ResizeObserver(() => {
    place();
    renderSoon();
  }).observe(termEl);
  addEventListener('themechange', () => {
    widthCache.clear();
    if (R) {
      R.wordSig = R.pauseSig = R.topSig = R.bottomSig = R.hintHTML = null;
      render();
    }
  });

  document.addEventListener('click', (e) => {
    if (!R || !e.target.closest) return;
    const root = R.root;
    if (!root.contains(e.target)) return;
    const b = e.target.closest('[data-act]');
    if (b) {
      e.preventDefault();
      switch (b.dataset.act) {
        case 'close': return close();
        case 'play': return togglePlay();
        case 'back': return back();
        case 'forward': return forward();
        case 'restart': return restart();
        case 'wpm+': return bump(25);
        case 'wpm-': return bump(-25);
        case 'chunk+': return bumpChunk(1);
        case 'chunk-': return bumpChunk(-1);
        case 'font+': return bumpFont(5, R.m.shownFont);
        case 'font-': return bumpFont(-5, R.m.shownFont);
        default: return;
      }
    }
    const t = e.target.closest('[data-tok]');
    if (t && R.m.playing === false) return jump(Number(t.dataset.tok));
    if (e.target.closest('[data-slider]')) return;
    // A click on the empty area: play or pause.
    togglePlay();
  });
  // The slider: a click or a drag seeks, and stays paused if it was.
  document.addEventListener('pointerdown', (e) => {
    if (!R || e.button !== 0 || !e.target.closest) return;
    const s = e.target.closest('[data-slider]');
    if (!s || !R.root.contains(s)) return;
    e.preventDefault();
    const at = (ev) => {
      if (!R) return;
      const r = s.getBoundingClientRect();
      const tw = Math.max(1, r.width - SLIDER_KNOB);
      seek((ev.clientX - r.left - SLIDER_KNOB / 2) / tw);
    };
    try {
      s.setPointerCapture(e.pointerId);
    } catch {}
    at(e);
    const move = (ev) => at(ev);
    const up = () => {
      s.removeEventListener('pointermove', move);
      s.removeEventListener('pointerup', up);
      s.removeEventListener('pointercancel', up);
    };
    s.addEventListener('pointermove', move);
    s.addEventListener('pointerup', up);
    s.addEventListener('pointercancel', up);
  });
  // The mouse wheel / trackpad: one unit a step (a trackpad every 10 pixels), paused first. A wheel up reads on, as SwiftRead's.
  // On the reader itself, so the terminal's own wheel isn't held up by a listener that may prevent the scroll.
  let wheel = 0;
  const onWheel = (e) => {
    if (!R || R.m.closing) return;
    e.preventDefault();
    e.stopPropagation();
    const notch = e.deltaMode === 1 || (e.wheelDeltaY && e.wheelDeltaY % 120 === 0);
    wheel += -(e.deltaMode === 1 ? e.deltaY : notch ? e.deltaY / 100 : e.deltaY);
    const unit = notch ? 1 : 10;
    const steps = Math.trunc(wheel / unit);
    if (!steps) return;
    wheel -= steps * unit;
    scroll(steps);
  };

  // ---------- the button, the pane's state and the app's calls ----------
  let info = {};
  const paint = () => {
    const split = body.classList.contains('pane-split');
    btn.hidden = split ? !info.chat : info.canRead !== true;
    const label = keysNow.readLabel;
    btn.title = tr('chat.help.speedRead.win') + (label ? ` (${label})` : '');
    btn.setAttribute('aria-label', btn.title);
  };
  // One reader to a window (the Mac's toggleSpeedRead): the app decides, and tells this page to open or close.
  btn.addEventListener('click', () => atl.send('term:readerToggle', { button: true }));
  atl.on('term:info', (i) => {
    info = i || {};
    paint();
  });
  atl.on('term:pane', (p) => {
    paneShown = !p || p.shown !== false;
    paint();
  });
  atl.on('term:keys', (k) => {
    if (k) {
      keysNow = k;
      paint();
    }
  });
  // The pace set from outside (Settings sync): an open reader takes it.
  atl.on('term:readerWpm', (v) => {
    if (R && Number.isInteger(v) && v !== R.m.wpm) {
      R.m.wpm = clamp(v, WPM);
      render();
    }
  });
  // The menu's Speed-Read Last Reply, its key, and the window bar's "read": the same toggle.
  atl.on('term:do', (m) => {
    const action = typeof m === 'string' ? m : m && m.action;
    if (action === 'speedReadOpen') open();
    else if (action === 'speedReadClose') close();
  });
  paint();
  // The env view opens over the terminal: the reader gives way (its keys would swallow the view's).
  new MutationObserver(() => {
    if (R && body.classList.contains('env-open')) close();
  }).observe(body, { attributes: true, attributeFilter: ['class'] });

  // The page torn down with the reader open (its pane ended): its stats still go (the Mac's viewDidMoveToWindow(nil)).
  addEventListener('pagehide', () => {
    if (R) report();
  });

  window.SpeedReader = { toggle, isOpen: () => !!R, close };
})();
