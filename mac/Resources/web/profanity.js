'use strict';

// The profanity filter for profile comments (araştırma/profil-imza/sozlesme.md "Küfür filtresi"): done for whoever reads, while the
// comment is drawn: a listed word shows as ♥♥♥ (Steam's). The stored text never changes. The app can turn it off
// (`content.filterProfanity`); orbiterm.dev keeps it on. The landing site uses a copy of this same file.
//
// Words are written plain (no capitals, no Turkish letters) and matched whatever way they are typed: i/ı/İ, s/ş, g/ğ,
// c/ç, o/ö, u/ü stand for each other. A word matches whole, never inside a longer one ("class" is safe); a word in
// STEMS also matches the endings people add ("fucking", "siktirgit"). Keep it short and sure: a wrong ♥♥♥ is worse than a miss.
// Starter list; add words here only.
(function (root) {
  const MASK = '♥♥♥';
  // Matched with endings (the stem, then any letters).
  const STEMS = [
    // English
    'fuck', 'shit', 'bitch', 'bastard', 'asshole', 'cunt', 'whore', 'slut', 'wank', 'twat', 'nigger', 'nigga', 'faggot',
    // Turkish
    'orospu', 'siktir', 'sikik', 'sikis', 'sikeyim', 'sikerim', 'sikim', 'yarrak', 'yarak', 'pezevenk', 'gavat', 'amcik', 'amina',
    'ibne', 'kahpe', 'serefsiz', 'gotveren', 'gotunu',
  ];
  // Matched only as the whole word (short, or common inside other words).
  const WORDS = ['dick', 'dicks', 'cock', 'cocks', 'pussy', 'retard', 'retarded', 'puşt', 'amk', 'aq', 'bok', 'sik', 'anani', 'ananı'];

  const MAP = { a: 'a', c: '[cç]', g: '[gğ]', i: '[iıİI]', o: '[oö]', s: '[sş]', u: '[uü]' };
  const SPECIAL = /[.*+?^${}()|[\]\\]/g;
  const spell = (w) => [...w.normalize('NFC')].map((ch) => {
    const k = ch.toLowerCase();
    if (k === 'ş') return '[sş]';
    if (k === 'ğ') return '[gğ]';
    if (k === 'ç') return '[cç]';
    if (k === 'ö') return '[oö]';
    if (k === 'ü') return '[uü]';
    if (k === 'ı') return '[iıİI]';
    return MAP[k] || ch.replace(SPECIAL, '\\$&');
  }).join('');

  const stems = STEMS;
  const whole = WORDS;
  const L = '[\\p{L}\\p{N}]';
  const RE = new RegExp(
    `(?<!${L})(?:(?:${stems.map(spell).join('|')})${L}*|(?:${whole.map(spell).join('|')})(?!${L}))`,
    'giu',
  );

  // With i/ı and s/ş standing for each other, "sik" and its stems are also how "sık" (often, tight: "sık sık", "sıkıştı")
  // and "şık" (smart) begin. Those spellings are left alone: a dotless ı right after s, or ş before the vowel.
  const SIK = /^(?:[sS]ı|[şŞ][iıİI])k/u;

  /** `text` with every listed word turned into ♥♥♥ (plain text in, plain text out). */
  function mask(text) {
    return String(text ?? '').replace(RE, (m) => (SIK.test(m) ? m : MASK));
  }
  root.Profanity = { mask, MASK };
})(typeof window !== 'undefined' ? window : globalThis);
