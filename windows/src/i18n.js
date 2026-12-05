'use strict';
// The app's UI language on Windows (contract: araştırma/multi-language/CONTRACT.md §4). Reads the same catalogs as the
// Mac: the web folder's i18n/<lang>/<namespace>.json, merged under "<namespace>." as one flat dictionary per language.
// The choice lives in settings.json ("language": "system" | a language code). main.js calls init() once with its own
// settings object (a second writer of the file would be overwritten by its in-memory copy) and the web folder.
const fs = require('fs');
const path = require('path');
const { EventEmitter } = require('events');

const ev = new EventEmitter();
let settings = null;
let webDir = null;
const cache = {};
let languagesCache = null;
const warned = new Set();

function init(opts) {
  settings = opts.settings;
  webDir = opts.web;
  languagesCache = null;
  for (const k of Object.keys(cache)) delete cache[k];
}

function languages() {
  if (languagesCache) return languagesCache;
  let list = [];
  try {
    list = JSON.parse(fs.readFileSync(path.join(webDir, 'i18n', 'languages.json'), 'utf8'));
  } catch {}
  if (!Array.isArray(list) || !list.length) list = [{ code: 'en', name: 'English' }, { code: 'tr', name: 'Türkçe' }];
  return (languagesCache = list);
}

function dictionary(code) {
  if (cache[code]) return cache[code];
  const all = {};
  if (webDir) {
    const dir = path.join(webDir, 'i18n', code);
    let files = [];
    try {
      files = fs.readdirSync(dir).filter((f) => f.endsWith('.json')).sort();
    } catch {}
    for (const file of files) {
      const ns = file.slice(0, -5);
      try {
        const obj = JSON.parse(fs.readFileSync(path.join(dir, file), 'utf8'));
        for (const [k, v] of Object.entries(obj)) if (typeof v === 'string') all[`${ns}.${k}`] = v;
      } catch (e) {
        console.error(`i18n: ${code}/${file} unreadable:`, e.message);
      }
    }
  }
  return (cache[code] = all);
}

const has = (code) => languages().some((l) => l.code === code);

function setting() {
  const v = settings && settings.get('language');
  return v === 'system' || has(v) ? v : 'system';
}

function systemLang() {
  let prefs = [];
  try {
    prefs = require('electron').app.getPreferredSystemLanguages();
  } catch {}
  if (!prefs.length) prefs = [Intl.DateTimeFormat().resolvedOptions().locale || 'en'];
  for (const p of prefs) {
    const code = String(p).split(/[-_]/)[0].toLowerCase();
    if (has(code)) return code;
  }
  return 'en';
}

function lang() {
  const s = setting();
  return s === 'system' ? systemLang() : s;
}

const LOCALES = { en: 'en-US', tr: 'tr-TR' };
const locale = () => LOCALES[lang()] || lang();

const rules = {};
function plural(code, n) {
  try {
    return (rules[code] = rules[code] || new Intl.PluralRules(LOCALES[code] || code)).select(n);
  } catch {
    return n === 1 ? 'one' : 'other';
  }
}

function lookup(key, count) {
  const l = lang();
  for (const code of l === 'en' ? ['en'] : [l, 'en']) {
    const d = dictionary(code);
    if (count !== undefined) {
      const s = d[`${key}_${plural(code, count)}`] ?? d[`${key}_other`];
      if (typeof s === 'string') return s;
    }
    if (typeof d[key] === 'string') return d[key];
  }
  return null;
}

function t(key, params) {
  const count = params && typeof params.count === 'number' ? params.count : undefined;
  const raw = lookup(key, count);
  if (raw === null) {
    if (!warned.has(key)) {
      warned.add(key);
      console.warn('i18n: missing key', key);
    }
    return key;
  }
  return raw.replace(/\{(\w+)\}/g, (m, k) => {
    if (!params || params[k] === undefined || params[k] === null) return m;
    return k === 'count' && typeof params[k] === 'number' ? new Intl.NumberFormat(locale()).format(params[k]) : String(params[k]);
  });
}

function setSetting(v) {
  const next = v === 'system' || has(v) ? v : 'system';
  if (!settings || next === setting()) return;
  settings.set('language', next);
  ev.emit('change', next);
}

// What the preload hands to the page as window.__i18n (English always goes: it is the fallback).
function boot() {
  const l = lang();
  const out = { setting: setting(), lang: l, languages: languages(), en: dictionary('en') };
  if (l !== 'en') out[l] = dictionary(l);
  return out;
}

module.exports = { init, t, lang, locale, setting, setSetting, boot, languages, on: (name, fn) => ev.on(name, fn) };
