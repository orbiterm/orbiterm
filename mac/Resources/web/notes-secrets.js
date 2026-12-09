'use strict';

// The secrets in a note's text, for notes.js to show as dots until the cursor is in them: the value after a password-like
// name and ":" or "=" (English and Turkish), and keys in the well-known formats the app already masks before text goes
// to an AI (windows/src/engine.js redact and mcpshared.js redactMore, the Mac's the same). Places { s, e } in the text, in
// order, none overlapping. A plain git hash (hex) is left alone: notes hold commits more often than keys.
//   node windows/tests/notes-secrets.selfcheck.js
(() => {
  // The name may be part of a longer one joined by "_", "." or "-" (db_password, TOKEN_SECRET), bounded so a long run of
  // letters can't backtrack for long; "bypass:" and "passport:" are not names. A quoted name ("password": in JSON) counts.
  // The value: quoted (spaces and all, only what's inside, an escaped quote kept in; no closing quote: to the line's end),
  // or up to the next space (quotes in it and all: it'sMyP@ss).
  const NAMED =
    /(^|[^\p{L}\p{N}])((?:[\p{L}\p{N}]{1,32}[_.-]){0,3}(?:password|passwd|pass|pwd|[sş][iİ]fre|parola|secret|token|api[ _-]?key)(?:s[iıİ]?|m)?(?:[_.-][\p{L}\p{N}]{1,32}){0,3}["'`]?[ \t]*[:=][ \t]*)(?:"((?:[^"\\\n]|\\[^\n]?)+)(?:"|(?=\n|$))|'((?:[^'\\\n]|\\[^\n]?)+)(?:'|(?=\n|$))|`((?:[^`\\\n]|\\[^\n]?)+)(?:`|(?=\n|$))|([^\s"'`]\S*))/giu;
  // (text before the value)(the value), or the whole match. Nothing unbounded before a literal: a long run of "a-a-a…"
  // would be tried again from each of its letters; a class that runs into the literal after it is bounded, and one that can
  // hold "-" starts after a character it can't hold (not \b, which comes again after every "-").
  const KEYS = [
    /-----BEGIN [A-Z ]{0,64}(?:PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----[\s\S]*?(?:-----END [A-Z ]{0,64}-----|$)/g,
    /(\b[a-zA-Z][a-zA-Z0-9+.-]{0,30}:\/\/[^\s:/@?#]{1,256}:)([^\s@/?#]{1,4096})@/g,
    // Only a value that looks made, not a word: long, or with a digit, a sign inside it or a capital past its first letter.
    /(\b[Bb][Ee][Aa][Rr][Ee][Rr][ \t]+)((?=[A-Za-z0-9._~+/=-]{20}|[A-Za-z]*(?:[0-9]|[._~+/=-][A-Za-z0-9._~+/=-])|[A-Za-z]*[a-z][A-Za-z]*[A-Z]|[A-Za-z]+[A-Z][A-Za-z]*[a-z])[A-Za-z0-9._~+/=-]{8,})/g,
    /sk-ant-[A-Za-z0-9_-]{10,}/g,
    /\bsk-[A-Za-z0-9_-]{20,}/g,
    /\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}/g,
    /\bgithub_pat_[A-Za-z0-9_]{20,}/g,
    /\blin_(?:api|oauth)_[A-Za-z0-9]{20,}/g,
    /\bxox[abprs]-[A-Za-z0-9-]{10,}/g,
    /\bAKIA[0-9A-Z]{16}\b/g,
    /(^|[^A-Za-z0-9_-])(eyJ[A-Za-z0-9_-]{8,512}\.[A-Za-z0-9_-]{8,8192}\.[A-Za-z0-9_-]{4,1024})/g,
    /\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{16,}/g,
    /\bwhsec_[A-Za-z0-9]{16,}/g,
    /\brpa_[A-Za-z0-9]{16,}/g,
    /\bAIza[0-9A-Za-z_-]{30,}/g,
    /\bGOCSPX-[A-Za-z0-9_-]{16,}/g,
    /\b(?:npm|pypi)_[A-Za-z0-9]{30,}/g,
    /\bglpat-[A-Za-z0-9_-]{16,}/g,
    /\bvercel_[A-Za-z0-9_]{20,}/g,
    /\bsbp_[a-f0-9]{30,}/g,
  ];
  function secretsIn(text) {
    const all = [];
    let m;
    NAMED.lastIndex = 0;
    while ((m = NAMED.exec(text))) {
      const v = m[3] ?? m[4] ?? m[5] ?? m[6];
      const s = m.index + m[1].length + m[2].length + (m[6] === undefined ? 1 : 0);
      all.push({ s, e: s + v.length });
    }
    for (const rx of KEYS) {
      rx.lastIndex = 0;
      while ((m = rx.exec(text))) {
        const s = m.index + (m[2] === undefined ? 0 : m[1].length);
        all.push({ s, e: s + (m[2] ?? m[0]).length });
      }
    }
    all.sort((a, b) => a.s - b.s || b.e - a.e);
    const out = [];
    for (const x of all) if (!out.length || x.s >= out[out.length - 1].e) out.push(x);
    return out;
  }
  // Where text is only read (previews, titles): its secrets as dots of one length, not even the length shown.
  secretsIn.veil = (text) => {
    let out = '';
    let at = 0;
    for (const k of secretsIn(text)) {
      out += text.slice(at, k.s) + '••••••••';
      at = k.e;
    }
    return out + text.slice(at);
  };
  if (typeof module === 'object' && module.exports) module.exports = secretsIn;
  else window.notesSecrets = secretsIn;
})();
