// Writes the rules of highlight.js (what the old app colours and names code with) as data for orbiterm-ui-messages:
//   node packaging/highlight-rules.mjs
// Its regular expressions become plain ones over ASCII. The reader (src/text/highlight.rs) turns a letter outside ASCII into
// \x02, a space into \x0b and any other sign (and \0) into \x01 before it looks, so here each class is asked about one of each.
import { readFileSync, writeFileSync } from 'node:fs';

const web = new URL('../../mac/Resources/web/highlight.min.js', import.meta.url);
const out = new URL('../crates/orbiterm-ui-messages/data/highlight.json', import.meta.url);
const hljs = new Function(readFileSync(web, 'utf8') + ';return hljs')();

const patterns = [];
const known = new Map();

function classOf(src, flags) {
  const re = new RegExp(`^(?:${src})$`, flags.replace(/[mg]/g, ''));
  const has = (c) => re.test(c);
  const set = [];
  for (let i = 0; i < 128; i++) set.push(has(String.fromCharCode(i)));
  set[1] = has('→');
  set[2] = has('ş');
  set[11] ||= has(' ');
  const hex = (n) => `\\x${n.toString(16).padStart(2, '0')}`;
  const one = (n) => (/[0-9A-Za-z_ ]/.test(String.fromCharCode(n)) ? String.fromCharCode(n) : hex(n));
  let s = '';
  for (let i = 0; i < 128; i++) {
    if (!set[i]) continue;
    let j = i;
    while (set[j + 1]) j++;
    s += j - i > 1 ? `${one(i)}-${one(j)}` : j > i ? one(i) + one(j) : one(i);
    i = j;
  }
  return s ? `[${s}]` : '\\x00';
}

function plain(src, flags) {
  let s = '';
  for (let i = 0; i < src.length; ) {
    const rest = src.slice(i);
    let m;
    if ((m = /^\[(?:[^\\\]]|\\.)*\]/s.exec(rest))) s += classOf(m[0], flags);
    else if ((m = /^\\[pP]\{[^}]+\}|^\\u[0-9a-fA-F]{4}|^\\x[0-9a-fA-F]{2}|^\\[wWdDsS]/.exec(rest))) s += classOf(m[0], flags);
    else if ((m = /^\\([1-9]|[bB])/.exec(rest))) s += m[0];
    else if ((m = /^\\([nrt])/.exec(rest))) s += m[0];
    else if ((m = /^\\(.)/s.exec(rest))) s += /[A-Za-z0-9]/.test(m[1]) ? classOf(m[0], flags) : classOf(`\\${m[1]}`, flags.replace('u', '')).replace(/^\[([0-9A-Za-z_ ])\]$/, '$1');
    else if ((m = /^\./.exec(rest))) s += '[^\\n]';
    else if ((m = /^\(\?(?:[:=!]|<[=!])/.exec(rest))) s += m[0];
    else if ((m = /^\{\d+(?:,\d*)?\}\??/.exec(rest))) s += m[0];
    else if ((m = /^[()|^$*+?]/.exec(rest))) s += m[0];
    else if ((m = /^[{}\]]/.exec(rest))) s += `\\${m[0]}`;
    else if (/^[\x20-\x7e\n]/.test(rest)) (m = [rest[0]]), (s += /[#&~-]/.test(m[0]) ? `\\${m[0]}` : m[0]);
    else throw Error(`not known: ${rest.slice(0, 20)} in ${src}`);
    i += m[0].length;
  }
  return s;
}

function pattern(re, whole) {
  const flags = [...re.flags].filter((f) => f === 'i' || f === 'u').join('');
  const text = (flags.includes('i') ? '(?i)' : '') + plain(whole ?? re.source, flags);
  if (!known.has(text)) known.set(text, patterns.push(text) - 1);
  return known.get(text);
}

// What a rule asks besides its expression, by the words its function has.
function hook(f) {
  if (!f) return undefined;
  const s = String(f);
  if (s.includes('_beginMatch=')) return undefined; // every rule keeps its beginning
  if (s.includes('_beginMatch!==')) return 'same';
  if (s.includes('0!==e.index')) return 'first';
  if (s.includes('.input[t]')) return 'tag';
  throw Error(`not known: ${s}`);
}

const modes = [];
const ids = new Map();

function mode(m, lang) {
  if (ids.has(m)) return ids.get(m);
  const id = modes.push(null) - 1;
  ids.set(m, id);
  const re = (r) => new RegExp(typeof r === 'string' ? r : r.source, `m${lang.case_insensitive ? 'i' : ''}${lang.unicodeRegex ? 'u' : ''}`);
  const scope = (s) => (s?._multi ? Object.keys(s._emit).map((n) => [Number(n), s[n] ?? null]) : s?._wrap);
  const words = {};
  // One with a space in it (Rust's "drop ") is never found: words are looked up one by one.
  for (const [w, [s, r]] of Object.entries(m.keywords ?? {})) if (!w.includes(' ')) ((words[s] ??= {})[r] ??= []).push(w);
  modes[id] = {
    scope: m.scope,
    begin_scope: scope(m.beginScope),
    end_scope: scope(m.endScope),
    end: m.endRe && pattern(m.endRe),
    words: Object.keys(words).length ? Object.entries(words).flatMap(([s, by]) => Object.entries(by).map(([r, l]) => [s, Number(r), l.join(' ')])) : undefined,
    word: Object.keys(words).length ? pattern(m.keywordPatternRe) : undefined,
    relevance: m.relevance ?? 0,
    sub: m.subLanguage,
    starts: m.starts && mode(m.starts, lang),
    not_after_dot: m.__beforeBegin ? true : undefined,
    on_begin: hook(m['on:begin']),
    on_end: hook(m['on:end']),
    ...Object.fromEntries(['skip', 'excludeBegin', 'returnBegin', 'excludeEnd', 'returnEnd', 'endsParent', 'endsWithParent'].filter((k) => m[k]).map((k) => [k.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`), true])),
    rules: m.matcher.rules.map(([r, x]) => (x.type === 'begin' ? [pattern(re(r)), mode(x.rule, lang)] : [pattern(re(r)), x.type])),
  };
  return id;
}

const languages = {};
const aliases = {};
for (const name of hljs.listLanguages()) {
  hljs.highlight('', { language: name });
  const l = hljs.getLanguage(name);
  languages[name] = {
    any_case: l.case_insensitive || undefined,
    guessed: l.disableAutodetect ? false : undefined,
    names: l.classNameAliases && Object.keys(l.classNameAliases).length ? l.classNameAliases : undefined,
    top: mode(l, l),
  };
  for (const a of l.aliases ?? []) aliases[a.toLowerCase()] = name;
}
const notice = readFileSync(web, 'utf8').match(/^\/\*[\s\S]*?\*\//)[0].split('\n').slice(1, -1).map((s) => s.replace(/^ \* ?/, ''));
writeFileSync(out, JSON.stringify({ notice, languages, aliases, patterns, modes }));
console.log(`${Object.keys(languages).length} languages, ${modes.length} modes, ${patterns.length} patterns`);
