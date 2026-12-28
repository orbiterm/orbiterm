'use strict';
// UI language for every page (contract: araştırma/multi-language/CONTRACT.md §2). Native injects window.__i18n =
// { setting, lang, en: {flat full keys}, <lang>: {...} } before this runs. Load it as the first script of a page.
(() => {
  if (window.I18N) return;
  const LOCALES = { en: 'en-US', tr: 'tr-TR' };
  // Inline tags a catalog line may carry (no attributes); q and small for the messages' "you said <q>…</q>" lines.
  const ALLOWED = 'b|strong|em|i|code|kbd|br|q|small';
  const seed = window.__i18n || {};
  let setting = seed.setting || 'system';
  let lang = seed.lang || 'en';
  let en = seed.en || {};
  let cur = seed[lang] || (lang === 'en' ? en : {});
  const warned = new Set();

  const localeOf = (l) => LOCALES[l] || l;
  const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

  // The catalog entry for a key: the language's own, else English; count picks key_one / key_other by Intl.PluralRules.
  const rules = {};
  const rule = (l, n) => {
    try { return (rules[l] = rules[l] || new Intl.PluralRules(localeOf(l))).select(n); } catch { return n === 1 ? 'one' : 'other'; }
  };
  const lookup = (key, count) => {
    for (const [dict, l] of [[cur, lang], [en, 'en']]) {
      if (count !== undefined) {
        const v = dict[key + '_' + rule(l, count)];
        if (typeof v === 'string') return v;
        const o = dict[key + '_other'];
        if (typeof o === 'string') return o;
      }
      const v = dict[key];
      if (typeof v === 'string') return v;
    }
    return null;
  };
  const missing = (key) => {
    if (warned.has(key)) return;
    warned.add(key);
    console.warn('i18n: missing key', key);
  };
  const fill = (s, params, escape) => s.replace(/\{(\w+)\}/g, (m, k) => {
    if (!params || params[k] === undefined || params[k] === null) return m;
    const v = params[k];
    if (k === 'count' && typeof v === 'number') return escape ? esc(fmtNumber(v)) : fmtNumber(v);
    return escape ? esc(v) : String(v);
  });

  function t(key, params) {
    const raw = lookup(key, params && typeof params.count === 'number' ? params.count : undefined);
    if (raw === null) { missing(key); return key; }
    return fill(raw, params, false);
  }
  function html(key, params) {
    const raw = lookup(key, params && typeof params.count === 'number' ? params.count : undefined);
    if (raw === null) { missing(key); return esc(key); }
    // Catalog text is escaped, then only the allowed tags come back; params are escaped as they go in.
    const safe = esc(raw).replace(new RegExp('&lt;(/?)(' + ALLOWED + ')\\s*/?&gt;', 'gi'), (m, close, tag) =>
      tag.toLowerCase() === 'br' ? '<br>' : '<' + close + tag.toLowerCase() + '>');
    return fill(safe, params, true);
  }
  const has = (key) => typeof cur[key] === 'string' || typeof en[key] === 'string'
    || typeof cur[key + '_other'] === 'string' || typeof en[key + '_other'] === 'string';

  function toDate(d) { return d instanceof Date ? d : new Date(d); }
  function fmtDate(d, opts) { return new Intl.DateTimeFormat(localeOf(lang), opts).format(toDate(d)); }
  // Kept by language and options: making one is slow, and the top bar's rolling numbers ask on every frame.
  const numFormats = new Map();
  function fmtNumber(n, opts) {
    const key = opts ? lang + JSON.stringify(opts) : lang;
    let f = numFormats.get(key);
    if (!f) numFormats.set(key, (f = new Intl.NumberFormat(localeOf(lang), opts)));
    return f.format(n);
  }
  function fmtRelative(d) {
    const date = toDate(d), now = new Date();
    const sec = Math.max(0, Math.round((now - date) / 1000));
    if (sec < 60) return t('common.time.now');
    const min = Math.floor(sec / 60);
    if (min < 60) return t('common.time.min', { count: min });
    const hour = Math.floor(min / 60);
    if (hour < 24) return t('common.time.hour', { count: hour });
    const startOf = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
    const days = Math.round((startOf(now) - startOf(date)) / 86400000);
    if (days === 1) return t('common.time.yesterday');
    if (days < 30) return t('common.time.day', { count: Math.max(days, 1) });
    return fmtDate(date, { year: 'numeric', month: 'short', day: 'numeric' });
  }

  const ATTRS = '[data-i18n],[data-i18n-html],[data-i18n-title],[data-i18n-placeholder],[data-i18n-aria-label]';
  // `skip`: elements already filled (the first pass below), left as the page's scripts may have set them since.
  function apply(root, skip) {
    root = root || document;
    const each = (attr, fn) => root.querySelectorAll('[' + attr + ']').forEach((el) => { if (!(skip && skip.has(el))) fn(el, el.getAttribute(attr)); });
    const paramsOf = (el) => { try { return JSON.parse(el.getAttribute('data-i18n-params') || 'null') || undefined; } catch { return undefined; } };
    each('data-i18n', (el, k) => { el.textContent = t(k, paramsOf(el)); });
    each('data-i18n-html', (el, k) => { el.innerHTML = html(k, paramsOf(el)); });
    each('data-i18n-title', (el, k) => el.setAttribute('title', t(k)));
    each('data-i18n-placeholder', (el, k) => el.setAttribute('placeholder', t(k)));
    each('data-i18n-aria-label', (el, k) => el.setAttribute('aria-label', t(k)));
  }

  // Resolved once, while this script is the one running (document.currentScript is null later).
  const scriptSrc = document.currentScript && document.currentScript.src;
  const langsUrl = () => new URL('i18n/languages.json', listLanguages.base || location.href).href;
  const listLanguages = () => {
    if (listLanguages.cache) return listLanguages.cache;
    let list = [{ code: 'en', name: 'English' }, { code: 'tr', name: 'Türkçe' }];
    // Native sends the list with the dictionaries; the file is the fallback.
    if (Array.isArray(seed.languages) && seed.languages.length) return (listLanguages.cache = seed.languages);
    try {
      const x = new XMLHttpRequest();
      x.open('GET', langsUrl(), false);
      x.send();
      const parsed = JSON.parse(x.responseText);
      if (Array.isArray(parsed) && parsed.length) list = parsed;
    } catch {}
    return (listLanguages.cache = list);
  };
  if (scriptSrc) listLanguages.base = scriptSrc;

  // Asks the app to keep the choice, rebuild its menus and load every page again (the dashboard's handler).
  function setLanguage(v) {
    const h = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.theme;
    if (!h) { console.warn('i18n: no native bridge'); return Promise.resolve(false); }
    return Promise.resolve(h.postMessage({ type: 'setLanguage', value: String(v) }));
  }

  const I = {
    lang, locale: localeOf(lang), setting,
    languages: listLanguages,
    t, html, has, fmtDate, fmtNumber, fmtRelative, apply, setLanguage,
    // Windows only: a page that stays open takes new dictionaries without reloading (main.js sends them).
    _set(d) {
      if (!d) return;
      setting = I.setting = d.setting || 'system';
      lang = I.lang = d.lang || 'en';
      I.locale = localeOf(lang);
      en = d.en || {};
      cur = d[lang] || (lang === 'en' ? en : {});
      if (document.documentElement) document.documentElement.lang = lang;
      apply(document);
    },
  };
  window.I18N = I;
  window.t = t;
  if (document.documentElement) document.documentElement.lang = lang;
  else document.addEventListener('readystatechange', () => { document.documentElement.lang = lang; }, { once: true });
  // The pages load this script after their markup: what is parsed already is filled now, before the page's own scripts run
  // and write into it; at DOMContentLoaded only what came after, so a text or title a script set meanwhile isn't put back.
  if (document.readyState === 'loading') {
    const early = new WeakSet();
    if (document.body) {
      apply(document);
      document.querySelectorAll(ATTRS).forEach((el) => early.add(el));
    }
    document.addEventListener('DOMContentLoaded', () => apply(document, early));
  } else apply(document);
})();
