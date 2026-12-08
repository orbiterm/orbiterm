'use strict';

// Orbited (Orbiterm Wrapped): the season's story, a full-window overlay over the dashboard. Every card is a pure function of
// (time, data) drawn on one 1080x1920 canvas, so the story plays live in the app and the same code can later export a
// frame-exact PNG or MP4 on the user's own device. The data is the API's (`GET /v1/wrapped`): the entry (a top-bar
// button) stays hidden until Wrapped is live and has your numbers; it opens by itself once per season, and again when
// the API says it went live (`wrapped_live` on the socket). Everything lives in this one object (no globals).
window.Wrapped = (() => {
  const W = 1080, H = 1920, TRANS = 0.55;
  const C = { ink: '#0c0a12', cream: '#fff4e6', amber: '#ff9a1f', gold: '#ffd23f', ember: '#ff5a1f', ice: '#9fd0ff', violet: '#5b3cf5', rose: '#ff6b8b', lime: '#c8f25a', night: '#0b1030', coal: '#170b07', teal: '#2ee6c5', space: '#07060f' };

  // ---------- math ----------
  const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
  const lerp = (a, b, p) => a + (b - a) * p;
  const ease = {
    lin: (p) => p,
    out3: (p) => 1 - Math.pow(1 - p, 3),
    out5: (p) => 1 - Math.pow(1 - p, 5),
    inOut3: (p) => (p < 0.5 ? 4 * p * p * p : 1 - Math.pow(-2 * p + 2, 3) / 2),
    outExpo: (p) => (p >= 1 ? 1 : 1 - Math.pow(2, -10 * p)),
    outBack: (p) => { const c1 = 1.70158, c3 = c1 + 1; return 1 + c3 * Math.pow(p - 1, 3) + c1 * Math.pow(p - 1, 2); },
  };
  const seg = (t, a, b, e = ease.out3) => e(clamp((t - a) / (b - a)));
  function rng(seed) {
    return () => { seed |= 0; seed = (seed + 0x6d2b79f5) | 0; let x = Math.imul(seed ^ (seed >>> 15), 1 | seed); x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x; return ((x ^ (x >>> 14)) >>> 0) / 4294967296; };
  }
  const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const mix = (a, b, p) => { const A = hex(a), B = hex(b); return `rgb(${A.map((v, i) => Math.round(v + (B[i] - v) * clamp(p))).join(',')})`; };

  // ---------- words and formatting: Turkish (the original) or English ----------
  // The language: the renderer's config (__ORBITED.lang), else the recap's own (data.lang: an admin's promo override, or the
  // file a local render was given); Turkish otherwise, and for anything unknown. setLang() picks it when the story is built.
  const langOf = (d) => ((window.__ORBITED?.lang ?? d?.lang ?? 'tr') === 'en' ? 'en' : 'tr');
  let X; // the words of the language in use (STR below)
  let nf = new Intl.NumberFormat('tr-TR');
  const fmt1 = (x) => x.toLocaleString(X.locale, { maximumFractionDigits: 1 });
  const MON = ['Ocak', 'Şubat', 'Mart', 'Nisan', 'Mayıs', 'Haziran', 'Temmuz', 'Ağustos', 'Eylül', 'Ekim', 'Kasım', 'Aralık'];
  const MON_LOC = ["'ta", "'ta", "'ta", "'da", "'ta", "'da", "'da", "'ta", "'de", "'de", "'da", "'ta"];
  const MON_FROM = ["'TAN", "'TAN", "'TAN", "'DAN", "'TAN", "'DAN", "'DAN", "'TAN", "'DEN", "'DEN", "'DAN", "'TAN"];
  const MON_S = ['Oca', 'Şub', 'Mar', 'Nis', 'May', 'Haz', 'Tem', 'Ağu', 'Eyl', 'Eki', 'Kas', 'Ara'];
  const MON_EN = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
  const HOUR_LOC = ["'da", "'de", "'de", "'te", "'te", "'te", "'da", "'de", "'de", "'da", "'da", "'de", "'de", "'te", "'te", "'te", "'da", "'de", "'de", "'da", "'de", "'de", "'de", "'te"];
  const dOf = (iso) => new Date(iso.slice(0, 10) + 'T00:00:00Z');
  const dateStr = (iso) => (X.id === 'en' ? `${MON_EN[dOf(iso).getUTCMonth()]} ${dOf(iso).getUTCDate()}` : `${dOf(iso).getUTCDate()} ${MON[dOf(iso).getUTCMonth()]}`);
  const dateLoc = (iso) => dateStr(iso) + MON_LOC[dOf(iso).getUTCMonth()];
  const dateShort = (iso) => (X.id === 'en' ? `${MON_EN[dOf(iso).getUTCMonth()].slice(0, 3)} ${dOf(iso).getUTCDate()}` : `${dOf(iso).getUTCDate()} ${MON_S[dOf(iso).getUTCMonth()]}`);
  const big = (n) => (n >= 1e9 ? { div: 1e9, unit: X.units[0] } : n >= 1e6 ? { div: 1e6, unit: X.units[1] } : n >= 1e4 ? { div: 1e3, unit: X.units[2] } : { div: 1, unit: '' });
  const bigStr = (n) => { const b = big(n); return `${fmt1(n / b.div)}${b.unit ? ' ' + b.unit : ''}`; };
  const plural = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
  const pctEn = (x) => `${Math.round(x * 100)}%`;
  // English for what the API bakes in Turkish: the persona by its id (persona.value: the number its line is about), the
  // traits by persona.traitIds, the badges by id (unknown ones keep the name they came with).
  const PERSONA_EN = {
    marathon: ['Marathoner', "Once you sit down, you don't get up.", (v) => `${v.toFixed(1)} hours on average, every active day.`],
    night: ['Night Owl', 'You commit while everyone sleeps.', (v) => `22:00 to 04:00: ${pctEn(v)} of your hours.`],
    morning: ['Early Bird', 'Coffee, terminal, flow.', (v) => `05:00 to 11:00: ${pctEn(v)} of your hours.`],
    sunset: ['Sunset Coder', 'The real shift starts at sundown.', (v) => `After 18:00: ${pctEn(v)} of your hours.`],
    steady: ['Daytime Ninja', 'Steady, quiet, unstoppable.', (v) => `Your busiest hour: ${String(v).padStart(2, '0')}:00.`],
  };
  const TRAIT_EN = { opus_loyal: 'Opus Loyalist', fire_master: 'Fire Master', social_butterfly: 'Social Butterfly', polyglot: 'Polyglot', night_shift: 'Night Shift', weekend_warrior: 'Weekend Warrior' };
  const BADGE_EN = {
    mac: 'macOS', windows: 'Windows', both: 'Two Worlds', week: 'Week of Work', streak: 'Steady', fire: 'On Fire', hours: 'Hundreds',
    claude: 'Claude', codex: 'Codex', gemini: 'Gemini', antigravity: 'Antigravity', cursor: 'Cursor', polyglot: 'Polyglot', squad: 'Squad',
    voice: 'Your Say', shark: 'Merge Shark', reaper: 'Glitch Reaper', idea: 'Idea Maker', tenure: 'Veteran', founder: 'Founder',
    night: 'Night Owl', comeback: 'Comeback',
  };
  const STR = {
    tr: {
      id: 'tr', locale: 'tr-TR', units: ['milyar', 'milyon', 'bin'], week: ['Pzt', 'Sal', 'Çar', 'Per', 'Cum', 'Cmt', 'Paz'],
      season: 'ORBITED 2026 · SEZON 1', first: 'Senin ilk sezonun.', joined: (iso) => `${dateLoc(iso)} geldin.`,
      everyDay: 'Sezonun her gününde buradaydın.', days: (n) => `Sezonda ${n} gün buradaydın.`,
      hoursOn: "Bu sezon Orbiterm'de", hours: 'saat',
      hoursComment: (h) => (h < 5 ? 'Isınıyorsun.' : h < 20 ? 'Güzel başlangıç.' : h < 50 ? 'Bravo.' : h < 100 ? 'Ciddi iş bu.' : h < 200 ? 'Vay vay vay.' : 'Ehh… bu nasıl?'),
      nonstop: (x) => `Kesintisiz ${x} gün eder.`, movies: (n) => `${n} film izleyebilirdin.`,
      place: (people, rank) => (rank === 1 ? `${people} KİŞİ ARASINDA 1. ZİRVE SENİN.` : `${people} KİŞİ ARASINDA ${rank}.`),
      share: (x) => `Topluluk saatlerinden payın: %${x}`,
      fireTitle: 'Alevli günlerin', fireSub: '5 SAATİ GEÇTİĞİN GÜNLER', dayUnit: () => 'gün',
      longestDay: (date, h) => `En uzun günün: ${date} · ${h} saat`, streak: (n) => `En uzun serin: ${n} gün üst üste`,
      quiz: 'Sence bu sezon en çok hangi modelle çalıştın?', quizPick: 'BİRİNE TIKLA · 1–4', answer: 'Cevap:',
      rightAll: 'Doğru. Başka modele neredeyse hiç şans tanımadın.', rightRunner: (m) => `Doğru. Ama ${m} de boş durmadı.`, rightClose: 'Doğru. Ama yarış kıl payıydı.',
      wrong: (m) => `Hayır, ${m} değil.`, gotIt: 'Bildin!', pct: (x) => `%${x}`,
      effort: (e) => `En sevdiğin ayar: ${e} effort.`, byTokens: 'TOKEN PAYINA GÖRE',
      modelsFor: 'Modeller senin için', thought: 'token düşündü.',
      burned: (x) => `Toplamda ${x} token yaktın.`, novels: (n) => `Bu kadar metin ${n} roman eder.`,
      tokPlace: (people, rank) => `TOKENDE ${people} KİŞİ ARASINDA ${rank}.`,
      rankTitle: 'Sıralama yolculuğun', rankSub: 'HAFTALIK XP SIRALAMASI',
      weeksFirst: (n) => `${n} hafta zirvedeydin.`, weeksTop10: (n) => `${n} hafta ilk 10'daydın.`, best: (p) => `En iyi sıran: #${p}.`,
      worst: (p) => `En kötü haftan bile #${p}.`, toTop10: (n) => `İlk 10'a ${n} basamak kaldı.`,
      warTitle: 'Uzay savaşların', since: (iso) => `${dateStr(iso).toLocaleUpperCase('tr-TR')}${MON_FROM[dOf(iso).getUTCMonth()]} BERİ`,
      fired: () => 'saldırı yaptın', hit: () => 'kez vuruldun', topTarget: 'EN ÇOK VURDUĞUN', nemesis: 'BAŞ DÜŞMANIN',
      orbSpent: (n) => `Savaşa ${n} ORB harcadın.`,
      peak: (hh, h) => `En çok saat ${hh}:00${HOUR_LOC[h]} çalışıyorsun.`, peakSub: 'SON HAFTALARINA GÖRE', personaTitle: 'Senin çalışma kişiliğin',
      persona: (D) => D.persona, traits: (D) => D.persona.traits,
      started: 'Academy Student olarak başladın.', levelCaps: (l) => `SEVİYE ${l}`, now: (r) => `Şimdi ${r}.`, level: (l) => `Seviye ${l}.`,
      badges: (n) => `${n} rozet topladın.`, noBadge: 'İlk rozetin seni bekliyor.', badge: (b) => b.name, rankLevel: (r, l) => `${r} · Seviye ${l}`,
      statHours: 'AKTİF SAAT', statModel: 'FAVORİ MODEL', statDays: 'AKTİF GÜN', statPlace: 'EN İYİ SIRA', statStreak: 'EN UZUN SERİ', statFire: 'ALEVLİ GÜN',
      streakDays: (n) => `${n} gün`, tokens: (x) => `${x} token`, badgeCount: (n) => `${n} rozet`, friends: (n) => `${n} arkadaş`,
      pHead: 'İLK SEZON', pFirst: 'İLK SEZONUM', pFirstUnit: (all) => (all ? 'gün, hiç ara vermeden' : "gün Orbiterm'de çalıştım"), pFirstSub: (iso) => `${dateLoc(iso)} başladım.`,
      pSeason: 'BU SEZON', pHoursUnit: 'saat AI ile çalıştım', pPlace: (people, rank) => `${people} kişi arasında ${rank}. oldum.`,
      pFire: 'ALEVLİ GÜNLERİM', pFireUnit: () => '5 saati geçtiğim gün', pLongest: (h) => `En uzun günüm: ${h} saat`,
      pModel: 'EN ÇOK ÇALIŞTIĞIM MODEL', pModelUnit: (x) => `token payı %${x}`, pEffort: (e) => `${e} effort`,
      pThought: 'MODELLER BENİM İÇİN', pThoughtUnit: (u) => `${u} token düşündü`, pTotal: (x) => `Toplamda ${x} token`,
      pRank: 'SIRALAMA', pWeeksFirst: (n) => `${n} hafta zirvedeydim`, pWeeksTop10: (n) => `${n} hafta ilk 10'daydım`, pBestWeek: 'en iyi haftalık sıram',
      pWar: 'UZAY SAVAŞLARIM', pFired: () => 'saldırı yaptım', pWarSub: (hit, orb) => `${hit} kez vuruldum · ${orb} ORB yaktım`, pTopTarget: 'EN ÇOK VURDUĞUM', pNemesis: 'BAŞ DÜŞMANIM',
      pPersona: 'ÇALIŞMA KİŞİLİĞİM', pMyRank: 'RÜTBEM', pLevelBadges: (l, n) => `Seviye ${l} · ${n} rozet`, pStartedAs: 'Academy Student olarak başladım.', pJustStarted: 'Yolun daha başındayım.',
      uiClose: 'Kapat', uiCloseEsc: 'Kapat · Esc', uiPause: 'Durdur (Space)', uiSound: 'Ses (M)', uiShare: 'Paylaş', uiSaveImage: 'Görseli kaydet', uiAgain: 'Baştan izle',
      uiSheet: 'Story olarak paylaş · 1080×1920', uiSave: 'Kaydet', uiCopy: 'Kopyala', uiGo: "Orbited'ını aç",
      uiKeys: 'Tıkla: ileri · sol kenar: geri · basılı tut: durdur · ← → · Space · M · Esc: kapat',
      uiSaved: 'İndirilenler klasörüne kaydedildi', uiSaveFailed: 'Kaydedilemedi, tekrar dene', uiCopied: 'Panoya kopyalandı', uiCopyFailed: 'Kopyalanamadı, Kaydet’i kullan',
      uiSub: (a, b, y) => `İlk sezon · ${a} – ${b} ${y}`, uiSeason: (s) => `Sezon ${s}`,
    },
    en: {
      id: 'en', locale: 'en-US', units: ['billion', 'million', 'thousand'], week: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'],
      season: 'ORBITED 2026 · SEASON 1', first: 'Your first season.', joined: (iso) => `You joined on ${dateStr(iso)}.`,
      everyDay: 'You were here every day of the season.', days: (n) => `You were here on ${plural(n, 'day')} this season.`,
      hoursOn: 'This season on Orbiterm', hours: 'hours',
      hoursComment: (h) => (h < 5 ? 'Warming up.' : h < 20 ? 'Nice start.' : h < 50 ? 'Bravo.' : h < 100 ? 'Serious work.' : h < 200 ? 'Whoa, whoa, whoa.' : 'Wait… how?'),
      nonstop: (x) => `That's ${x} days nonstop.`, movies: (n) => `You could have watched ${n} movies.`,
      place: (people, rank) => (rank === 1 ? `#1 OF ${people}. THE TOP IS YOURS.` : `#${rank} OF ${people} PEOPLE.`),
      share: (x) => `Your share of the community's hours: ${x}%`,
      fireTitle: 'Your fire days', fireSub: 'DAYS OVER 5 HOURS', dayUnit: (n) => (n === 1 ? 'day' : 'days'),
      longestDay: (date, h) => `Longest day: ${date} · ${h} hours`, streak: (n) => `Longest streak: ${plural(n, 'day')} in a row`,
      quiz: 'Which model do you think you used most this season?', quizPick: 'PICK ONE · 1–4', answer: 'Answer:',
      rightAll: 'Right. Other models barely got a chance.', rightRunner: (m) => `Right. But ${m} kept busy too.`, rightClose: 'Right. But it was a close race.',
      wrong: (m) => `No, not ${m}.`, gotIt: 'You got it!', pct: (x) => `${x}%`,
      effort: (e) => `Your favorite setting: ${e} effort.`, byTokens: 'BY SHARE OF TOKENS',
      modelsFor: 'The models thought', thought: 'tokens for you.',
      burned: (x) => `You burned ${x} tokens in total.`, novels: (n) => `That much text makes ${n} novels.`,
      tokPlace: (people, rank) => `TOKENS: #${rank} OF ${people} PEOPLE.`,
      rankTitle: 'Your leaderboard journey', rankSub: 'WEEKLY XP LEADERBOARD',
      weeksFirst: (n) => `${plural(n, 'week')} at the top.`, weeksTop10: (n) => `${plural(n, 'week')} in the top 10.`, best: (p) => `Your best place: #${p}.`,
      worst: (p) => `Even your worst week was #${p}.`, toTop10: (n) => `${plural(n, 'place')} from the top 10.`,
      warTitle: 'Your space battles', since: (iso) => `SINCE ${dateStr(iso).toLocaleUpperCase('en-US')}`,
      fired: (n) => (n === 1 ? 'attack fired' : 'attacks fired'), hit: (n) => (n === 1 ? 'time hit' : 'times hit'), topTarget: 'YOUR TOP TARGET', nemesis: 'YOUR NEMESIS',
      orbSpent: (n) => `You spent ${n} ORB on the war.`,
      peak: (hh) => `You work most at ${hh}:00.`, peakSub: 'FROM YOUR RECENT WEEKS', personaTitle: 'Your work persona',
      // persona.value missing (a recap from before it was added): no number line; traitIds missing: no traits
      persona: (D) => { const p = D.persona, e = PERSONA_EN[p.id], v = p.value; return e ? { name: e[0], line: e[1], detail: typeof v === 'number' && Number.isFinite(v) ? e[2](v) : '' } : p; },
      traits: (D) => (Array.isArray(D.persona.traitIds) ? D.persona.traitIds : []).map((id) => (id === 'friends' ? plural(D.friends, 'friend') : TRAIT_EN[id])).filter(Boolean),
      started: 'You started as an Academy Student.', levelCaps: (l) => `LEVEL ${l}`, now: (r) => `Now ${r}.`, level: (l) => `Level ${l}.`,
      badges: (n) => `You collected ${plural(n, 'badge')}.`, noBadge: 'Your first badge is waiting.',
      badge: (b) => BADGE_EN[b.id] ?? (String(b.id).startsWith('season-') ? 'Season Medal' : b.name), rankLevel: (r, l) => `${r} · Level ${l}`,
      statHours: 'ACTIVE HOURS', statModel: 'FAVORITE MODEL', statDays: 'ACTIVE DAYS', statPlace: 'BEST PLACE', statStreak: 'LONGEST STREAK', statFire: 'FIRE DAYS',
      streakDays: (n) => plural(n, 'day'), tokens: (x) => `${x} tokens`, badgeCount: (n) => plural(n, 'badge'), friends: (n) => plural(n, 'friend'),
      pHead: 'FIRST SEASON', pFirst: 'MY FIRST SEASON', pFirstUnit: (all, n) => (all ? 'days without a break' : `${n === 1 ? 'day' : 'days'} working on Orbiterm`), pFirstSub: (iso) => `Started on ${dateStr(iso)}.`,
      pSeason: 'THIS SEASON', pHoursUnit: 'hours working with AI', pPlace: (people, rank) => `#${rank} of ${people} people.`,
      pFire: 'MY FIRE DAYS', pFireUnit: (n) => `${n === 1 ? 'day' : 'days'} over 5 hours`, pLongest: (h) => `Longest day: ${h} hours`,
      pModel: 'MY MOST-USED MODEL', pModelUnit: (x) => `${x}% of my tokens`, pEffort: (e) => `${e} effort`,
      pThought: 'THE MODELS THOUGHT', pThoughtUnit: (u) => `${u ? `${u} ` : ''}tokens for me`, pTotal: (x) => `${x} tokens in total`,
      pRank: 'LEADERBOARD', pWeeksFirst: (n) => `${plural(n, 'week')} at the top`, pWeeksTop10: (n) => `${plural(n, 'week')} in the top 10`, pBestWeek: 'my best weekly place',
      pWar: 'MY SPACE BATTLES', pFired: (n) => (n === 1 ? 'attack fired' : 'attacks fired'), pWarSub: (hit, orb) => `Hit ${plural(hit, 'time')} · ${orb} ORB burned`, pTopTarget: 'MY TOP TARGET', pNemesis: 'MY NEMESIS',
      pPersona: 'MY WORK PERSONA', pMyRank: 'MY RANK', pLevelBadges: (l, n) => `Level ${l} · ${plural(n, 'badge')}`, pStartedAs: 'Started as an Academy Student.', pJustStarted: 'Just getting started.',
      uiClose: 'Close', uiCloseEsc: 'Close · Esc', uiPause: 'Pause (Space)', uiSound: 'Sound (M)', uiShare: 'Share', uiSaveImage: 'Save image', uiAgain: 'Watch again',
      uiSheet: 'Share as a story · 1080×1920', uiSave: 'Save', uiCopy: 'Copy', uiGo: 'Open your Orbited',
      uiKeys: 'Click: next · left edge: back · hold: pause · ← → · Space · M · Esc: close',
      uiSaved: 'Saved to Downloads', uiSaveFailed: 'Could not save, try again', uiCopied: 'Copied to the clipboard', uiCopyFailed: 'Could not copy, use Save',
      uiSub: (a, b, y) => `First season · ${a} – ${b}, ${y}`, uiSeason: (s) => `Season ${s}`,
    },
  };
  X = STR.tr;
  function setLang(d) { X = STR[langOf(d)]; nf = new Intl.NumberFormat(X.locale); }

  // ---------- drawing ----------
  function setFont(ctx, size, weight = 700, mono = false, spacing) {
    ctx.font = `${mono ? 600 : weight} ${size}px ${mono ? '"Orbiterm Card Mono"' : '"Orbiterm Card"'}`;
    ctx.letterSpacing = `${spacing ?? (mono ? size * 0.08 : -size * 0.028)}px`;
  }
  function txt(ctx, s, x, y, o = {}) {
    const { size = 60, weight = 700, mono = false, color = C.cream, align = 'left', alpha = 1, spacing, base = 'alphabetic' } = o;
    if (alpha <= 0) return;
    ctx.save();
    setFont(ctx, size, weight, mono, spacing);
    ctx.fillStyle = color; ctx.globalAlpha *= alpha; ctx.textAlign = align; ctx.textBaseline = base;
    ctx.fillText(s, x, y);
    ctx.restore();
  }
  function measure(ctx, s, size, weight = 700, mono = false) { ctx.save(); setFont(ctx, size, weight, mono); const w = ctx.measureText(s).width; ctx.restore(); return w; }
  function fit(ctx, s, maxW, size, weight = 700) { const w = measure(ctx, s, size, weight); return w > maxW ? size * (maxW / w) : size; }
  function wrapLines(ctx, s, maxW, size, weight, mono) {
    ctx.save(); setFont(ctx, size, weight, mono);
    const lines = []; let cur = '';
    for (const w of s.split(' ')) { const test = cur ? cur + ' ' + w : w; if (ctx.measureText(test).width > maxW && cur) { lines.push(cur); cur = w; } else cur = test; }
    if (cur) lines.push(cur);
    ctx.restore(); return lines;
  }
  // Words rise out of a mask one after another: the Wrapped headline move. Returns the block's height.
  function kin(ctx, s, x, y, t, t0, o = {}) {
    const { size = 100, weight = 800, mono = false, color = C.cream, maxW = 920, lh = 1.08, stagger = 0.07, dur = 0.7, align = 'left', alpha = 1 } = o;
    const lines = wrapLines(ctx, s, maxW, size, weight, mono);
    let wi = 0;
    lines.forEach((line, li) => {
      const ly = y + li * size * lh;
      ctx.save();
      setFont(ctx, size, weight, mono, o.spacing);
      const space = ctx.measureText(' ').width;
      const words = line.split(' ');
      const widths = words.map((w) => ctx.measureText(w).width);
      const total = widths.reduce((a, b) => a + b, 0) + space * (words.length - 1);
      let cx = align === 'center' ? x - total / 2 : align === 'right' ? x - total : x;
      ctx.beginPath(); ctx.rect(0, ly - size * 1.02, W, size * 1.32); ctx.clip();
      ctx.fillStyle = color; ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic';
      words.forEach((w, i) => {
        const a = t0 + wi * stagger; wi++;
        const p = seg(t, a, a + dur, ease.out3);
        if (p > 0) { ctx.globalAlpha = alpha * Math.min(1, p * 1.6); ctx.fillText(w, cx, ly + (1 - p) * size * 1.05); }
        cx += widths[i] + space;
      });
      ctx.restore();
    });
    return lines.length * size * lh;
  }
  function rrect(ctx, x, y, w, h, r) { ctx.beginPath(); ctx.roundRect(x, y, w, h, r); }
  function pill(ctx, s, cx, cy, o = {}) {
    const { size = 44, weight = 750, mono = false, bg = C.ink, color = C.cream, padX = size * 0.8, h = size * 2, alpha = 1, scale = 1 } = o;
    if (alpha <= 0 || scale <= 0) return 0;
    const w = measure(ctx, s, size, weight, mono) + padX * 2;
    ctx.save(); ctx.globalAlpha *= alpha; ctx.translate(cx, cy); ctx.scale(scale, scale);
    ctx.fillStyle = bg; rrect(ctx, -w / 2, -h / 2, w, h, h / 2); ctx.fill();
    txt(ctx, s, 0, size * 0.36, { size, weight, mono, color, align: 'center' });
    ctx.restore();
    return w;
  }
  function footer(ctx, color, alpha = 0.5) {
    txt(ctx, 'ORBITERM · ORBITED', 80, 1868, { size: 22, mono: true, color, alpha });
    txt(ctx, 'orbiterm.dev', 1000, 1868, { size: 22, mono: true, color, alpha, align: 'right' });
  }
  function flame(ctx, x, y, s, ph) {
    const f = 1 + Math.sin(ph) * 0.07 + Math.sin(ph * 1.7) * 0.05;
    ctx.save(); ctx.translate(x, y); ctx.scale(s / 40, (s / 40) * f);
    const g = ctx.createLinearGradient(0, 40, 0, -62);
    g.addColorStop(0, '#e8380d'); g.addColorStop(0.5, '#ff7a1a'); g.addColorStop(1, '#ffb23f');
    ctx.fillStyle = g; ctx.beginPath();
    ctx.moveTo(0, -62); ctx.bezierCurveTo(22, -30, 38, -10, 34, 12); ctx.bezierCurveTo(30, 34, 12, 42, 0, 42);
    ctx.bezierCurveTo(-12, 42, -30, 34, -34, 12); ctx.bezierCurveTo(-38, -8, -18, -20, -10, -40); ctx.bezierCurveTo(-6, -24, 4, -24, 0, -62);
    ctx.closePath(); ctx.fill();
    ctx.fillStyle = '#fff1a8'; ctx.beginPath();
    ctx.moveTo(0, -12); ctx.bezierCurveTo(12, 4, 16, 14, 12, 24); ctx.bezierCurveTo(8, 34, -8, 34, -12, 24); ctx.bezierCurveTo(-16, 12, -8, 4, 0, -12);
    ctx.fill(); ctx.restore();
  }

  // ---------- music: synthesized, one loop for everyone, so it costs nothing per user ----------
  // The loop is now the fallback: a recorded track (orbited-music.js) plays under the synthesized cues when it loads.
  const Music = (() => {
    let ac = null, bus, master, an, delay, noiseBuf, timer = null, nextT = 0, step = 0, muted = false, lvl = 0, data;
    let L = { pad: 1 };
    // The track: a promise of its decoded buffer (null when there is none), and its source while the story plays.
    let bedP = null, bedSrc = null, useBed = false;
    const BED_VOL = 0.5;
    const BPM = 100, STEP = 60 / BPM / 4;
    const CH = [[57, 60, 64, 67, 71], [53, 57, 60, 64, 69], [48, 55, 60, 64, 67], [55, 59, 62, 67, 71]];
    const hz = (n) => 440 * Math.pow(2, (n - 69) / 12);
    function init() {
      if (ac) return;
      ac = new (window.AudioContext || window.webkitAudioContext)();
      master = ac.createGain(); master.gain.value = 0.9;
      const comp = ac.createDynamicsCompressor(); comp.threshold.value = -16; comp.ratio.value = 4;
      an = ac.createAnalyser(); an.fftSize = 512; data = new Uint8Array(an.frequencyBinCount);
      bus = ac.createGain(); bus.gain.value = 0.8;
      delay = ac.createDelay(1); delay.delayTime.value = STEP * 3;
      const fb = ac.createGain(); fb.gain.value = 0.32; const wet = ac.createGain(); wet.gain.value = 0.35;
      delay.connect(fb); fb.connect(delay); delay.connect(wet); wet.connect(bus);
      bus.connect(comp); comp.connect(master); master.connect(an); an.connect(ac.destination);
      noiseBuf = ac.createBuffer(1, ac.sampleRate, ac.sampleRate);
      const ch = noiseBuf.getChannelData(0); for (let i = 0; i < ch.length; i++) ch[i] = Math.random() * 2 - 1;
    }
    function env(g, t, a, peak, d) { g.gain.setValueAtTime(0.0001, t); g.gain.exponentialRampToValueAtTime(peak, t + a); g.gain.exponentialRampToValueAtTime(0.0001, t + a + d); }
    function osc(type, f, t, dur, peak, a = 0.005, dest = bus) {
      const o = ac.createOscillator(); o.type = type; o.frequency.value = f;
      const g = ac.createGain(); env(g, t, a, peak, dur); o.connect(g); g.connect(dest); o.start(t); o.stop(t + a + dur + 0.05); return g;
    }
    function noise(t, dur, peak, type, freq, q = 1) {
      const s = ac.createBufferSource(); s.buffer = noiseBuf; const f = ac.createBiquadFilter(); f.type = type; f.frequency.value = freq; f.Q.value = q;
      const g = ac.createGain(); env(g, t, 0.002, peak, dur); s.connect(f); f.connect(g); g.connect(bus); s.start(t); s.stop(t + dur + 0.05); return f;
    }
    function pad(ch, t, dur) {
      const f = ac.createBiquadFilter(); f.type = 'lowpass'; f.Q.value = 0.7;
      f.frequency.setValueAtTime(700, t); f.frequency.linearRampToValueAtTime(1500, t + dur * 0.5); f.frequency.linearRampToValueAtTime(800, t + dur); f.connect(bus);
      for (const n of ch.slice(0, 4)) for (const dt of [-8, 8]) {
        const o = ac.createOscillator(); o.type = 'sawtooth'; o.frequency.value = hz(n); o.detune.value = dt;
        const g = ac.createGain(); g.gain.setValueAtTime(0.0001, t); g.gain.linearRampToValueAtTime(0.02, t + 0.5); g.gain.setValueAtTime(0.02, t + dur - 0.3); g.gain.linearRampToValueAtTime(0.0001, t + dur + 0.3);
        o.connect(g); g.connect(f); o.start(t); o.stop(t + dur + 0.4);
      }
    }
    function kick(t) {
      const o = ac.createOscillator(); o.type = 'sine'; o.frequency.setValueAtTime(140, t); o.frequency.exponentialRampToValueAtTime(42, t + 0.14);
      const g = ac.createGain(); g.gain.setValueAtTime(0.0001, t); g.gain.exponentialRampToValueAtTime(0.85, t + 0.004); g.gain.exponentialRampToValueAtTime(0.0001, t + 0.38);
      o.connect(g); g.connect(bus); o.start(t); o.stop(t + 0.4);
    }
    function play(s, t) {
      if (useBed) return; // the track plays instead of the loop
      const ch = CH[Math.floor(s / 16) % 4], pos = s % 16;
      if (pos === 0 && L.pad) pad(ch, t, STEP * 16);
      if (L.kick && pos % 4 === 0) kick(t);
      if (L.bass && [0, 3, 6, 8, 11, 14].includes(pos)) { osc('triangle', hz(ch[0] - 24), t, STEP * 1.6, 0.2); osc('sine', hz(ch[0] - 24), t, STEP * 1.6, 0.16); }
      if (L.hat && pos % 2 === 1) noise(t, 0.04, pos % 4 === 3 ? 0.07 : 0.035, 'highpass', 8000);
      if (L.arp && pos % 2 === 0) { const g = osc('triangle', hz(ch[(s / 2) % ch.length | 0] + 12), t, 0.22, 0.055, 0.003); g.connect(delay); }
    }
    function sched() { while (nextT < ac.currentTime + 0.15) { play(step, nextT); nextT += STEP; step++; } }
    // The track's bytes come in a script (orbited-music.js, loaded on first use: a page from the app's folder can't fetch a
    // file) and are decoded by a context of their own (a buffer plays in any context; the renderer's is offline and made
    // later). Decoded once, kept.
    function loadBed() {
      return (bedP = bedP || new Promise((ok) => {
        if (window.__ORBITED_MUSIC) return ok();
        const s = document.createElement('script');
        s.src = 'orbited-music.js';
        s.onload = s.onerror = () => ok();
        document.head.append(s);
      }).then(() => {
        const b64 = window.__ORBITED_MUSIC;
        if (!b64) return null;
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        return new OfflineAudioContext(2, 1, 44100).decodeAudioData(bytes.buffer);
      }).catch((err) => { console.error('Orbited: no music track', err); return null; }));
    }
    function startBed(buf) {
      stopBed();
      const src = ac.createBufferSource(), g = ac.createGain(), t = ac.currentTime + 0.05;
      src.buffer = buf;
      g.gain.setValueAtTime(0.0001, t); g.gain.exponentialRampToValueAtTime(BED_VOL, t + 1.2);
      src.connect(g); g.connect(master); src.start(t);
      bedSrc = src;
    }
    function stopBed() { if (bedSrc) { try { bedSrc.stop(); } catch {} bedSrc = null; } }
    return {
      start() {
        init(); ac.resume(); nextT = ac.currentTime + 0.08; step = 0; clearInterval(timer); timer = setInterval(sched, 25);
        // The track from its start once it's decoded (usually while the start screen waited); the loop until then, or for good.
        useBed = false; stopBed();
        loadBed().then((buf) => { if (!buf || !timer) return; useBed = true; startBed(buf); });
      },
      // The story closed: the loop stops and the audio sleeps until the next start.
      stop() { clearInterval(timer); timer = null; stopBed(); if (ac) ac.suspend(); },
      /** Loads and decodes the track ahead (a promise; the renderer waits for it). */
      preload: () => loadBed(),
      muted: () => muted,
      layers(o) { L = o; },
      /** One effect outside the story (the video's quiz): wakes the audio without starting the loop or the track. */
      fxNow(name) { init(); if (ac.state !== 'running') ac.resume(); this.fx(name); },
      fx(name) {
        if (!ac) return;
        const t = ac.currentTime + 0.01;
        if (name === 'whoosh') { const f = noise(t, 0.45, 0.16, 'bandpass', 400, 1.2); f.frequency.setValueAtTime(400, t); f.frequency.exponentialRampToValueAtTime(5000, t + 0.4); }
        if (name === 'tick') osc('sine', 1600 + Math.random() * 300, t, 0.03, 0.045, 0.001);
        if (name === 'blip') osc('sine', 1046, t, 0.12, 0.07, 0.003);
        if (name === 'hit') { for (const n of [60, 64, 67, 72]) osc('sawtooth', hz(n), t, 0.5, 0.035, 0.005); noise(t, 0.6, 0.1, 'highpass', 5000); kick(t); }
        if (name === 'big') { for (const n of [48, 55, 60, 64, 67, 72]) osc('sawtooth', hz(n), t, 1.2, 0.03, 0.01); noise(t, 1.2, 0.12, 'highpass', 4000); kick(t); }
        if (name === 'good') [72, 76, 79, 84].forEach((n, i) => osc('triangle', hz(n), t + i * 0.07, 0.3, 0.09, 0.003));
        if (name === 'bad') { osc('sawtooth', 110, t, 0.35, 0.07); osc('sawtooth', 104, t, 0.35, 0.07); }
      },
      level() { if (!an) return 0; an.getByteFrequencyData(data); let s = 0; for (let i = 1; i < 10; i++) s += data[i]; lvl = lvl * 0.8 + (s / 9 / 255) * 0.2; return lvl; },
      mute() { muted = !muted; if (master) master.gain.setTargetAtTime(muted ? 0 : 0.9, ac.currentTime, 0.05); return muted; },
    };
  })();

  // ---------- state ----------
  let D, CARDS = [];
  const S = { level: 0, quiz: null, quizRects: [], waitIdle: 0, ox: W / 2, oy: H / 2 };
  const STARS = (() => { const r = rng(7); return Array.from({ length: 260 }, () => ({ a: r() * Math.PI * 2, r: r() * 1150, z: r(), v: 0.3 + r() })); })();
  const DROPS = (() => { const r = rng(11); const g = '{}<>/=;:()[]01λ→*#$'; return Array.from({ length: 150 }, () => ({ x: r(), y: r(), v: 0.4 + r() * 0.9, z: r(), g: g[(r() * g.length) | 0], c: r() })); })();
  const RANKS = ['Academy Student', 'Genin', 'Chunin', 'Jonin', 'ANBU', 'Sannin', 'Kage'];
  const ROMAN = ['', 'I', 'II', 'III', 'IV', 'V'];

  function buildCards(D) {
    setLang(D);
    // Real accounts can lack parts of the recap (no token usage, no weekly place, no attacks): the server sends null or 0
    // there. Those cards are left out (see the end); the defaults only keep the shared code below from tripping on them.
    const has = { model: !!D.topModel, tokens: D.tokens > 0, place: D.weeks.length > 0 && D.bestPlace != null, attacks: D.attacks.fired + D.attacks.received > 0 };
    D = { ...D, topModel: D.topModel ?? { id: '', name: '', share: 0 }, topEffort: D.topEffort ?? '', bestPlace: D.bestPlace ?? 0 };
    const hoursComment = X.hoursComment(D.hours);
    const P = X.persona(D), traits = X.traits(D);
    const ticks = (from, to, n) => Array.from({ length: n }, (_, i) => [from + (to - from) * Math.pow(i / n, 1.8), 'tick']);
    // quiz options: the four models you used most, in an order that does not give the answer away
    const r = rng(D.tag);
    const opts = D.models.slice(0, 4).map((m) => m.name);
    for (const fill of ['Sonnet 5.5', 'Haiku 5.5', 'GPT-6 Astra', 'Gemini 4 Argon']) if (opts.length < 4 && !opts.includes(fill)) opts.push(fill);
    for (let i = opts.length - 1; i > 0; i--) { const j = (r() * (i + 1)) | 0; [opts[i], opts[j]] = [opts[j], opts[i]]; }
    if (opts[0] === D.topModel.name) [opts[0], opts[2]] = [opts[2], opts[0]];
    const correctIdx = opts.indexOf(D.topModel.name);
    const QW = 3.4;

    const personaBg = { marathon: '#ff5a3c', sunset: '#ff7a59', night: '#3b35c9', morning: '#ffd23f', steady: '#2ee6c5' }[D.persona.id] ?? C.amber;
    const places = D.weeks.map((w) => w.place);
    const worst = Math.max(...places);

    const cards = [
      // 1. Intro
      {
        dur: 7, layers: { pad: 1 }, cues: [[2.6, 'blip']],
        render(ctx, t) {
          ctx.fillStyle = C.ink; ctx.fillRect(0, 0, W, H);
          const warp = 1 - seg(t, 0, 1.6, ease.out3);
          ctx.lineCap = 'round';
          for (const s of STARS) {
            const rr = (s.r + t * s.v * 60) % 1150;
            const len = 8 + warp * s.z * 200;
            const x1 = 540 + Math.cos(s.a) * rr, y1 = 760 + Math.sin(s.a) * rr;
            const x0 = 540 + Math.cos(s.a) * Math.max(0, rr - len), y0 = 760 + Math.sin(s.a) * Math.max(0, rr - len);
            ctx.strokeStyle = `rgba(255,244,230,${(0.25 + 0.6 * s.z + S.level * 0.4) * clamp(rr / 200)})`;
            ctx.lineWidth = 1 + s.z * 3; ctx.beginPath(); ctx.moveTo(x0, y0); ctx.lineTo(x1, y1); ctx.stroke();
          }
          // a planet rises: the season's sun
          const rise = seg(t, 0.4, 2.8, ease.out5), py = lerp(2600, 1780, rise), pr = 560;
          const glow = ctx.createRadialGradient(540, py, pr * 0.7, 540, py, pr * 1.6 + S.level * 120);
          glow.addColorStop(0, 'rgba(255,154,31,0.35)'); glow.addColorStop(1, 'rgba(255,154,31,0)');
          ctx.fillStyle = glow; ctx.fillRect(0, 0, W, H);
          const ring = (a0, a1) => {
            ctx.save(); ctx.lineWidth = 22; ctx.strokeStyle = 'rgba(255,214,160,0.8)';
            ctx.beginPath(); ctx.ellipse(540, py, pr * 1.6, pr * 0.3, -0.16, a0, a1); ctx.stroke();
            ctx.lineWidth = 6; ctx.strokeStyle = 'rgba(255,214,160,0.45)';
            ctx.beginPath(); ctx.ellipse(540, py, pr * 1.78, pr * 0.36, -0.16, a0, a1); ctx.stroke(); ctx.restore();
          };
          ring(Math.PI, Math.PI * 2);
          const pg = ctx.createRadialGradient(540 - pr * 0.35, py - pr * 0.45, pr * 0.1, 540, py, pr);
          pg.addColorStop(0, '#ffd27a'); pg.addColorStop(0.45, '#ff9a1f'); pg.addColorStop(0.8, '#d9480f'); pg.addColorStop(1, '#5a1a08');
          ctx.fillStyle = pg; ctx.beginPath(); ctx.arc(540, py, pr, 0, Math.PI * 2); ctx.fill();
          ctx.save(); ctx.beginPath(); ctx.arc(540, py, pr, 0, Math.PI * 2); ctx.clip();
          for (let i = 0; i < 5; i++) { ctx.fillStyle = `rgba(90,26,8,${0.1 + (i % 2) * 0.06})`; ctx.fillRect(0, py - pr + 120 + i * 150 + Math.sin(t + i) * 10, W, 40 + i * 6); }
          ctx.restore();
          ring(0, Math.PI);
          txt(ctx, X.season, 84, 300, { size: 28, mono: true, color: C.amber, alpha: seg(t, 0.3, 1) });
          kin(ctx, X.first, 80, 520, t, 1.0, { size: 200, weight: 850, maxW: 920, lh: 0.98 });
          const pp = seg(t, 2.6, 3.2, ease.outBack);
          if (pp > 0) {
            const nm = D.name, tg = ` #${D.tag}`;
            const w1 = measure(ctx, nm, 52, 800), w2 = measure(ctx, tg, 52, 500), w = w1 + w2 + 80;
            ctx.save(); ctx.translate(80 + w / 2, 960); ctx.scale(pp, pp);
            ctx.fillStyle = C.cream; rrect(ctx, -w / 2, -50, w, 100, 50); ctx.fill();
            txt(ctx, nm, -w / 2 + 40, 18, { size: 52, weight: 800, color: C.ink });
            txt(ctx, tg, -w / 2 + 40 + w1, 18, { size: 52, weight: 500, color: '#6b5f55' });
            ctx.restore();
          }
          kin(ctx, X.joined(D.joined), 80, 1110, t, 3.4, { size: 56, weight: 600 });
          const all = D.activeDays === D.days.length;
          kin(ctx, all ? X.everyDay : X.days(D.activeDays), 80, 1180, t, 3.8, { size: 56, weight: 600, color: all ? C.amber : C.cream });
        },
      },
      // 2. Active hours
      {
        dur: 8.5, layers: { pad: 1, kick: 1, bass: 1 }, cues: [...ticks(0.8, 3.0, 26), [3.5, 'hit'], [5.8, 'blip']],
        render(ctx, t) {
          ctx.fillStyle = C.amber; ctx.fillRect(0, 0, W, H);
          ctx.lineWidth = 3;
          for (let i = 0; i < 8; i++) {
            const rr = 140 + i * 120 + ((t * 40) % 120) + S.level * 30;
            ctx.strokeStyle = `rgba(12,10,18,${0.11 * (1 - i / 8)})`; ctx.beginPath(); ctx.arc(540, 1000, rr, 0, Math.PI * 2); ctx.stroke();
          }
          ctx.save(); ctx.translate(540, 1000); ctx.rotate(t * 0.6); ctx.strokeStyle = 'rgba(12,10,18,0.16)'; ctx.lineWidth = 14; ctx.lineCap = 'round';
          ctx.beginPath(); ctx.arc(0, 0, 470, 0, Math.PI * 0.35); ctx.stroke(); ctx.restore();
          kin(ctx, X.hoursOn, 540, 380, t, 0.2, { size: 70, weight: 650, color: C.ink, align: 'center' });
          const p = seg(t, 0.8, 3.2, ease.outExpo);
          const sc = 0.85 + 0.15 * seg(t, 0.8, 1.3, ease.outBack);
          ctx.save(); ctx.translate(540, 1040); ctx.scale(sc, sc);
          txt(ctx, nf.format(Math.round(D.hours * p)), 0, 0, { size: 430, weight: 900, color: C.ink, align: 'center', alpha: seg(t, 0.8, 1) });
          ctx.restore();
          txt(ctx, X.hours, 540, 1170, { size: 110, weight: 800, color: C.ink, align: 'center', alpha: seg(t, 1.2, 1.8) });
          const cp = seg(t, 3.5, 4.1, ease.outBack);
          if (cp > 0) { ctx.save(); ctx.translate(540, 1335); ctx.rotate(-0.05); pill(ctx, hoursComment, 0, 0, { size: 76, weight: 900, bg: C.ink, color: C.cream, scale: cp }); ctx.restore(); }
          kin(ctx, X.nonstop(fmt1(D.hours / 24)), 540, 1540, t, 4.6, { size: 54, weight: 650, color: C.ink, align: 'center' });
          kin(ctx, X.movies(nf.format(Math.round(D.hours / 2))), 540, 1610, t, 4.9, { size: 54, weight: 650, color: C.ink, align: 'center' });
          const c = D.community, ra = seg(t, 5.8, 6.4);
          txt(ctx, X.place(c.people, c.rank), 540, 1730, { size: 32, mono: true, color: C.ink, align: 'center', alpha: ra });
          txt(ctx, X.share(fmt1(c.share * 100)), 540, 1782, { size: 36, weight: 600, color: C.ink, align: 'center', alpha: seg(t, 6.1, 6.7) * 0.8 });
          footer(ctx, C.ink);
        },
      },
      // 3. Fire days calendar
      {
        dur: 9, layers: { pad: 1, kick: 1, bass: 1, hat: 1 }, cues: [[0.9, 'blip'], ...ticks(1.2, 2.6, 12), [4.6, 'hit']],
        render(ctx, t) {
          ctx.fillStyle = C.coal; ctx.fillRect(0, 0, W, H);
          const g = ctx.createRadialGradient(540, 1950, 100, 540, 1950, 1100 + S.level * 200);
          g.addColorStop(0, 'rgba(255,90,31,0.35)'); g.addColorStop(1, 'rgba(255,90,31,0)'); ctx.fillStyle = g; ctx.fillRect(0, 0, W, H);
          kin(ctx, X.fireTitle, 80, 290, t, 0.2, { size: 120, weight: 850 });
          txt(ctx, X.fireSub, 84, 360, { size: 28, mono: true, color: C.amber, alpha: seg(t, 0.6, 1.2) });
          const fs = nf.format(Math.round(D.fireDays * seg(t, 0.9, 2.4, ease.outExpo)));
          txt(ctx, fs, 72, 640, { size: 250, weight: 900, color: C.amber, alpha: seg(t, 0.9, 1.1) });
          txt(ctx, X.dayUnit(D.fireDays), 72 + measure(ctx, nf.format(D.fireDays), 250, 900) + 30, 640, { size: 90, weight: 800, alpha: seg(t, 1.4, 2) });
          const cell = 112, gap = 14, gx = (W - (7 * cell + 6 * gap)) / 2, gy = 800;
          X.week.forEach((d, i) => txt(ctx, d, gx + i * (cell + gap) + cell / 2, gy - 22, { size: 24, mono: true, align: 'center', alpha: 0.45 * seg(t, 1, 1.5) }));
          D.days.forEach((day, i) => {
            const a = 1.2 + i * 0.035, ap = seg(t, a, a + 0.4, ease.outBack);
            if (ap <= 0) return;
            const x = gx + (i % 7) * (cell + gap), y = gy + Math.floor(i / 7) * (cell + gap), h = D.daySeries[i];
            ctx.save(); ctx.translate(x + cell / 2, y + cell / 2); ctx.scale(ap, ap);
            ctx.fillStyle = h === 0 ? 'rgba(255,244,230,0.07)' : h >= 5 ? '#ffefd6' : mix('#3b1a0c', '#a8441a', h / 5);
            rrect(ctx, -cell / 2, -cell / 2, cell, cell, 22); ctx.fill();
            if (day === D.bestDay.day) { ctx.lineWidth = 8 * seg(t, 4.6, 5); ctx.strokeStyle = C.amber; rrect(ctx, -cell / 2 - 6, -cell / 2 - 6, cell + 12, cell + 12, 26); ctx.stroke(); }
            ctx.restore();
            if (h >= 5) flame(ctx, x + cell / 2, y + cell / 2 + 14, 30 * ap, t * 9 + i);
            txt(ctx, String(+day.slice(8)), x + 12, y + 30, { size: 20, mono: true, color: h >= 5 ? C.coal : C.cream, alpha: 0.5 * ap, spacing: 0 });
          });
          kin(ctx, X.longestDay(dateStr(D.bestDay.day), fmt1(D.bestDay.hours)), 80, 1660, t, 4.6, { size: 50, weight: 700 });
          kin(ctx, X.streak(D.streak), 80, 1735, t, 5.0, { size: 50, weight: 700, color: C.amber });
          footer(ctx, C.cream);
        },
      },
      // 4. Quiz: guess your model, then the reveal
      {
        dur: QW + 7.6, waitAt: QW, quiz: { opts, correct: correctIdx }, layers: { pad: 1, arp: 1 }, cues: [[QW + 2.2, 'hit'], [QW + 3.0, 'blip']],
        onKey(k) { const i = '1234'.indexOf(k); if (i >= 0 && i < opts.length) return answer(i, correctIdx); return false; },
        onClick(x, y) { if (S.quiz) return false; const hit = S.quizRects.findIndex((r) => x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]); return hit >= 0 ? answer(hit, correctIdx) : false; },
        render(ctx, t) {
          const amb = t + S.waitIdle, q = S.quiz;
          ctx.fillStyle = C.violet; ctx.fillRect(0, 0, W, H);
          ctx.save(); ctx.globalAlpha = 1 - 0.85 * seg(t, QW + 1.7, QW + 2.3); ctx.translate(540, 1150); ctx.strokeStyle = 'rgba(255,244,230,0.12)'; ctx.lineWidth = 3;
          for (let i = 0; i < 3; i++) {
            ctx.beginPath(); ctx.ellipse(0, 0, 300 + i * 170, 110 + i * 60, -0.3, 0, Math.PI * 2); ctx.stroke();
            const a = amb * (0.5 + i * 0.25) + i * 2;
            ctx.fillStyle = [C.cream, C.gold, C.rose][i];
            const ex = Math.cos(a) * (300 + i * 170), ey = Math.sin(a) * (110 + i * 60);
            ctx.beginPath(); ctx.arc(ex * Math.cos(-0.3) - ey * Math.sin(-0.3), ex * Math.sin(-0.3) + ey * Math.cos(-0.3), 14 + S.level * 14, 0, Math.PI * 2); ctx.fill();
          }
          ctx.restore();
          const out = seg(t, QW + 1.7, QW + 2.3, ease.inOut3);
          if (out < 1) {
            ctx.save(); ctx.globalAlpha = 1 - out;
            kin(ctx, X.quiz, 80, 320, t, 0.2, { size: 90, weight: 850 });
            const y0 = 820, rh = 150, gp = 26;
            S.quizRects = [];
            opts.forEach((name, i) => {
              const a = 1.4 + i * 0.12, ap = seg(t, a, a + 0.5, ease.out3);
              if (ap <= 0) return;
              let x = 80 - out * 200;
              const y = y0 + i * (rh + gp) + (1 - ap) * 60;
              const fb = q ? seg(t, QW, QW + 0.5) : 0;
              const isRight = i === correctIdx, isPick = q && q.choice === i;
              if (q && isPick && !q.correct) x += Math.sin(t * 60) * 16 * (1 - seg(t, QW, QW + 0.7));
              ctx.save(); ctx.globalAlpha *= ap;
              rrect(ctx, x, y, 920, rh, 30);
              const lit = !q && t >= QW - 0.4 && Math.floor(amb * 2.4) % opts.length === i;
              ctx.fillStyle = q && isRight ? `rgba(255,244,230,${fb})` : q && isPick ? `rgba(255,107,139,${fb})` : lit ? 'rgba(255,244,230,0.16)' : 'rgba(255,244,230,0.04)';
              ctx.fill(); ctx.lineWidth = 4; ctx.strokeStyle = 'rgba(255,244,230,0.55)'; ctx.stroke();
              const ink = q && isRight && fb > 0.5;
              ctx.fillStyle = ink ? C.violet : 'rgba(255,244,230,0.9)'; ctx.beginPath(); ctx.arc(x + 70, y + rh / 2, 34, 0, Math.PI * 2); ctx.fill();
              txt(ctx, 'ABCD'[i], x + 70, y + rh / 2 + 12, { size: 34, mono: true, color: ink ? C.cream : C.violet, align: 'center', spacing: 0 });
              txt(ctx, name, x + 130, y + rh / 2 + 21, { size: 58, weight: 750, color: ink ? C.violet : C.cream });
              ctx.restore();
              S.quizRects[i] = [x, y, 920, rh];
            });
            if (!q) txt(ctx, X.quizPick, 540, 1700, { size: 28, mono: true, align: 'center', alpha: (0.45 + 0.3 * Math.sin(amb * 4)) * seg(t, 2.4, 3) });
            ctx.restore();
          }
          if (t >= QW + 2.2) {
            // the answer line says something about your own numbers, not just "right" or "wrong"
            const sh = D.topModel.share, runner = D.models[1];
            const line = !q || q.timeout ? X.answer
              : q.correct ? (sh >= 0.9 ? X.rightAll : sh >= 0.6 && runner ? X.rightRunner(runner.name) : X.rightClose)
              : X.wrong(opts[q.choice]);
            const lh = kin(ctx, line, 80, 560, t, QW + 2.2, { size: 58, weight: 700 });
            const rv = seg(t, QW + 2.4, QW + 3.1, ease.out3);
            txt(ctx, D.topModel.name, 80, 560 + lh + 170 + (1 - rv) * 50, { size: fit(ctx, D.topModel.name, 920, 180, 900), weight: 900, alpha: rv });
            D.models.slice(0, 3).forEach((m, i) => {
              const y = 1040 + i * 150, a = QW + 3.0 + i * 0.25, bp = seg(t, a, a + 1.2, ease.out3);
              txt(ctx, m.name, 80, y, { size: 46, weight: 750, alpha: seg(t, a, a + 0.4) });
              txt(ctx, X.pct(Math.round(m.share * 100)), 1000, y, { size: 40, mono: true, align: 'right', alpha: seg(t, a + 0.6, a + 1) });
              ctx.fillStyle = 'rgba(255,244,230,0.18)'; rrect(ctx, 80, y + 26, 920, 26, 13); ctx.fill();
              if (bp > 0) { ctx.fillStyle = i === 0 ? C.cream : 'rgba(255,244,230,0.6)'; rrect(ctx, 80, y + 26, Math.max(26, 920 * m.share * bp), 26, 13); ctx.fill(); }
            });
            kin(ctx, X.effort(D.topEffort), 80, 1560, t, QW + 4.2, { size: 50, weight: 650 });
            txt(ctx, X.byTokens, 84, 1630, { size: 26, mono: true, alpha: 0.5 * seg(t, QW + 4.5, QW + 5) });
          }
          footer(ctx, C.cream);
        },
      },
      // 5. Tokens
      {
        dur: 9, layers: { pad: 1, kick: 1, bass: 1, hat: 1, arp: 1 }, cues: [...ticks(0.8, 3.0, 24), [4.0, 'blip'], [5.6, 'blip']],
        render(ctx, t) {
          ctx.fillStyle = C.cream; ctx.fillRect(0, 0, W, H);
          for (const d of DROPS) {
            const y = ((d.y * (H + 200) + t * d.v * 420) % (H + 200)) - 100;
            txt(ctx, d.g, d.x * W, y, { size: 30 + d.z * 30, mono: true, color: d.c < 0.4 ? C.amber : d.c < 0.7 ? C.violet : C.ember, alpha: 0.1 + 0.16 * d.z + S.level * 0.2, spacing: 0 });
          }
          const pile = 220 * seg(t, 0.5, 7, ease.out3);
          const pg = ctx.createLinearGradient(0, H - pile - 60, 0, H); pg.addColorStop(0, 'rgba(255,154,31,0)'); pg.addColorStop(1, 'rgba(255,154,31,0.35)');
          ctx.fillStyle = pg; ctx.fillRect(0, H - pile - 60, W, pile + 60);
          kin(ctx, X.modelsFor, 80, 350, t, 0.2, { size: 84, weight: 750, color: C.ink });
          const b = big(D.reasoning), p = seg(t, 0.8, 3.0, ease.outExpo);
          txt(ctx, fmt1((D.reasoning * p) / b.div), 72, 680, { size: 300, weight: 900, color: C.violet, alpha: seg(t, 0.8, 1) });
          txt(ctx, b.unit, 80, 820, { size: 120, weight: 850, color: C.ink, alpha: seg(t, 1.2, 1.8) });
          kin(ctx, X.thought, 80, 950, t, 2.2, { size: 110, weight: 850, color: C.ink });
          const th = kin(ctx, X.burned(bigStr(D.tokens)), 80, 1200, t, 4.0, { size: 58, weight: 700, color: C.ink });
          kin(ctx, X.novels(nf.format(Math.round(D.tokens / 120000))), 80, 1200 + th + 14, t, 4.5, { size: 58, weight: 700, color: C.ink });
          const c = D.community;
          pill(ctx, X.tokPlace(c.tokPeople, c.tokRank), 540, 1460, { size: 32, mono: true, bg: C.ink, color: C.cream, h: 92, scale: seg(t, 5.6, 6.1, ease.outBack) });
          footer(ctx, C.ink);
        },
      },
      // 6. Leaderboard race
      {
        dur: 9, layers: { pad: 1, kick: 1, bass: 1, hat: 1, arp: 1 }, cues: [...places.map((_, i) => [1.2 + (3.2 * i) / Math.max(1, places.length - 1), 'blip']), [5.0, 'hit']],
        render(ctx, t) {
          ctx.fillStyle = C.night; ctx.fillRect(0, 0, W, H);
          kin(ctx, X.rankTitle, 80, 290, t, 0.2, { size: 104, weight: 850, maxW: 920 });
          txt(ctx, X.rankSub, 84, 500, { size: 28, mono: true, color: C.ice, alpha: seg(t, 0.8, 1.3) });
          const x0 = 170, x1 = 930, y0 = 720, y1 = 1300, n = places.length;
          const maxP = Math.max(5, Math.max(...places) + 2);
          const yOf = (p) => y0 + ((p - 1) / (maxP - 1)) * (y1 - y0);
          const xOf = (i) => (n === 1 ? (x0 + x1) / 2 : x0 + (i * (x1 - x0)) / (n - 1));
          const ga = seg(t, 0.6, 1.2);
          ctx.strokeStyle = `rgba(159,208,255,${0.12 * ga})`; ctx.lineWidth = 2;
          for (let k = 0; k <= 4; k++) { const y = y0 + (k * (y1 - y0)) / 4; ctx.beginPath(); ctx.moveTo(x0 - 30, y); ctx.lineTo(x1 + 30, y); ctx.stroke(); }
          txt(ctx, '#1', x0 - 60, y0 + 10, { size: 28, mono: true, color: C.ice, align: 'right', alpha: ga * 0.7 });
          txt(ctx, `#${maxP}`, x0 - 60, y1 + 10, { size: 28, mono: true, color: C.ice, align: 'right', alpha: ga * 0.5 });
          D.weeks.forEach((w, i) => txt(ctx, dateShort(w.week), xOf(i), y1 + 90, { size: 26, mono: true, color: C.ice, align: 'center', alpha: ga * 0.6 }));
          const lp = seg(t, 1.2, 4.4, ease.inOut3) * Math.max(0, n - 1);
          const k = Math.min(n - 1, Math.floor(lp)), f = lp - k;
          const hx = n === 1 ? xOf(0) : lerp(xOf(k), xOf(Math.min(n - 1, k + 1)), f), hy = n === 1 ? yOf(places[0]) : lerp(yOf(places[k]), yOf(places[Math.min(n - 1, k + 1)]), f);
          if (t > 1.2) {
            ctx.save(); ctx.strokeStyle = C.ice; ctx.lineWidth = 10; ctx.lineCap = 'round'; ctx.lineJoin = 'round'; ctx.shadowColor = C.ice; ctx.shadowBlur = 30;
            ctx.beginPath(); ctx.moveTo(xOf(0), yOf(places[0])); for (let i = 1; i <= k; i++) ctx.lineTo(xOf(i), yOf(places[i])); ctx.lineTo(hx, hy); ctx.stroke(); ctx.restore();
          }
          places.forEach((p, i) => {
            const at = 1.2 + (3.2 * i) / Math.max(1, n - 1), pp = seg(t, at, at + 0.45, ease.outBack);
            if (pp <= 0) return;
            ctx.fillStyle = C.cream; ctx.beginPath(); ctx.arc(xOf(i), yOf(p), 14 * pp, 0, Math.PI * 2); ctx.fill();
            pill(ctx, `#${p}`, xOf(i), yOf(p) - 70, { size: 36, weight: 850, bg: p === 1 ? C.gold : C.cream, color: C.night, h: 70, padX: 22, scale: pp });
          });
          if (t > 1.2) { ctx.fillStyle = `rgba(255,244,230,${0.25 + S.level * 0.5})`; ctx.beginPath(); ctx.arc(hx, hy, 34 + S.level * 20, 0, Math.PI * 2); ctx.fill(); ctx.fillStyle = C.cream; ctx.beginPath(); ctx.arc(hx, hy, 20, 0, Math.PI * 2); ctx.fill(); }
          const best = D.bestPlace;
          const head = D.weeksFirst > 0 ? X.weeksFirst(D.weeksFirst) : D.weeksTop10 > 0 ? X.weeksTop10(D.weeksTop10) : X.best(best);
          const sub = D.weeksFirst > 0 ? X.worst(worst) : D.weeksTop10 > 0 ? X.best(best) : X.toTop10(best - 10);
          const hh = kin(ctx, head, 80, 1560, t, 5.0, { size: 96, weight: 850, color: D.weeksFirst > 0 ? C.gold : C.cream });
          kin(ctx, sub, 80, 1560 + hh + 4, t, 5.5, { size: 54, weight: 650, color: C.ice });
          footer(ctx, C.ice);
        },
      },
      // 7. Spaceship battles (orb_attacks, fired ones, since the attacks launched)
      {
        dur: 9.5, layers: { pad: 1, kick: 1, bass: 1, hat: 1 }, cues: [...ticks(0.9, 2.8, 20), [3.2, 'hit'], [5.0, 'blip'], [5.6, 'blip']],
        render(ctx, t) {
          const A = D.attacks;
          ctx.fillStyle = C.space; ctx.fillRect(0, 0, W, H);
          for (const s of STARS) {
            let x = ((s.r / 1150) * (W + 40) - t * (40 + s.z * 220)) % (W + 40); if (x < 0) x += W + 40;
            ctx.fillStyle = `rgba(255,244,230,${0.2 + 0.6 * s.z})`; ctx.fillRect(x - 20, (s.a / (Math.PI * 2)) * H, 2 + s.z * 10 * (1 + S.level), 2 + s.z * 2);
          }
          kin(ctx, X.warTitle, 80, 290, t, 0.2, { size: 100, weight: 850 });
          txt(ctx, X.since(A.since), 84, 360, { size: 28, mono: true, color: C.rose, alpha: seg(t, 0.6, 1.2) });
          const p = seg(t, 0.9, 2.8, ease.outExpo);
          txt(ctx, nf.format(Math.round(A.fired * p)), 80, 640, { size: 230, weight: 900, color: C.rose, alpha: seg(t, 0.9, 1.1) });
          txt(ctx, X.fired(A.fired), 86, 710, { size: 44, weight: 700, alpha: seg(t, 1.3, 1.8) });
          txt(ctx, nf.format(Math.round(A.received * p)), 1000, 640, { size: 230, weight: 900, color: C.ice, align: 'right', alpha: seg(t, 0.9, 1.1) });
          txt(ctx, X.hit(A.received), 994, 710, { size: 44, weight: 700, align: 'right', alpha: seg(t, 1.3, 1.8) });
          // the scene: your ship fires at a friend's planet
          const sy = 1010 + Math.sin(t * 2) * 16, la = seg(t, 1.2, 1.8);
          ctx.save(); ctx.strokeStyle = C.ice; ctx.lineWidth = 5; ctx.globalAlpha = la;
          ctx.fillStyle = '#1b2a6b'; ctx.beginPath(); ctx.arc(930, 1010, 70, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
          ctx.beginPath(); ctx.ellipse(930, 1010, 120, 26, -0.3, 0, Math.PI * 2); ctx.stroke(); ctx.restore();
          for (let k = 0; k < 5; k++) {
            const ph = (t * 1.3 + k * 0.21) % 1, lx = 330 + ph * 560, ly = lerp(sy + (k % 2 ? 26 : -26), 1010, ph);
            ctx.save(); ctx.globalAlpha = la; ctx.strokeStyle = C.rose; ctx.lineWidth = 8; ctx.lineCap = 'round'; ctx.shadowColor = C.rose; ctx.shadowBlur = 20;
            ctx.beginPath(); ctx.moveTo(lx - 90, ly); ctx.lineTo(lx, ly); ctx.stroke();
            if (ph > 0.88) { ctx.fillStyle = `rgba(255,210,63,${1 - (ph - 0.88) / 0.12})`; ctx.beginPath(); ctx.arc(880, 1010, 20 + ((ph - 0.88) / 0.12) * 70, 0, Math.PI * 2); ctx.fill(); }
            ctx.restore();
          }
          ship(ctx, 220, sy, 1.5 * seg(t, 0.8, 1.4, ease.outBack), t);
          const row = (label, who, y, a0, color) => {
            if (!who) return;
            txt(ctx, label, 84, y, { size: 30, mono: true, color, alpha: seg(t, a0, a0 + 0.4) });
            pill(ctx, `${who.name} ×${who.n}`, 80 + (measure(ctx, `${who.name} ×${who.n}`, 56, 850) + 72) / 2, y + 80, { size: 56, weight: 850, bg: color, color: C.space, h: 112, padX: 36, scale: seg(t, a0 + 0.2, a0 + 0.7, ease.outBack) });
          };
          row(X.topTarget, A.topTarget, 1260, 4.6, C.rose);
          row(X.nemesis, A.nemesis, 1480, 5.2, C.ice);
          kin(ctx, X.orbSpent(nf.format(Math.round(A.orbSpent))), 80, 1740, t, 6.0, { size: 50, weight: 700 });
          footer(ctx, C.cream);
        },
      },
      // 8. Clock of the day, then the persona card flip
      {
        dur: 12.5, layers: { pad: 1, arp: 1, bass: 1 }, cues: [[2.6, 'blip'], [5.6, 'whoosh'], [6.9, 'big']],
        render(ctx, t) {
          const A = 1 - seg(t, 5.0, 5.6, ease.inOut3);
          if (A > 0) {
            ctx.save(); ctx.globalAlpha = 1;
            ctx.fillStyle = C.ink; ctx.fillRect(0, 0, W, H);
            ctx.globalAlpha = A;
            const pk = D.peakHour, hh = String(pk).padStart(2, '0');
            kin(ctx, X.peak(hh, pk), 80, 320, t, 0.2, { size: 90, weight: 850 });
            txt(ctx, X.peakSub, 84, 520, { size: 26, mono: true, color: C.amber, alpha: A * seg(t, 1, 1.5) });
            const cx = 540, cy = 1100, r0 = 200, rmax = 430, mx = Math.max(...D.hod) || 1;
            const col = (h) => (h < 6 ? '#6f7dff' : h < 12 ? C.gold : h < 18 ? C.amber : C.rose);
            ctx.lineCap = 'round';
            for (let h = 0; h < 24; h++) {
              const ang = -Math.PI / 2 + (h / 24) * Math.PI * 2;
              const len = Math.max(6, (D.hod[h] / mx) * (rmax - r0)) * seg(t, 0.8 + h * 0.05, 1.4 + h * 0.05, ease.out3);
              ctx.save(); if (h === pk) { ctx.shadowColor = col(h); ctx.shadowBlur = 40; }
              ctx.strokeStyle = h === pk ? C.cream : col(h); ctx.lineWidth = h === pk ? 38 : 30;
              ctx.beginPath(); ctx.moveTo(cx + Math.cos(ang) * r0, cy + Math.sin(ang) * r0); ctx.lineTo(cx + Math.cos(ang) * (r0 + len), cy + Math.sin(ang) * (r0 + len)); ctx.stroke(); ctx.restore();
            }
            [[0, '00'], [6, '06'], [12, '12'], [18, '18']].forEach(([h, s]) => { const ang = -Math.PI / 2 + (h / 24) * Math.PI * 2; txt(ctx, s, cx + Math.cos(ang) * (rmax + 50), cy + Math.sin(ang) * (rmax + 50) + 10, { size: 28, mono: true, align: 'center', alpha: 0.5 }); });
            txt(ctx, `${hh}:00`, cx, cy + 36, { size: 100, weight: 900, align: 'center', alpha: seg(t, 2.6, 3.2) });
            ctx.restore();
          }
          if (t >= 5.0) {
            ctx.save(); ctx.globalAlpha = seg(t, 5.0, 5.6);
            ctx.fillStyle = personaBg; ctx.fillRect(0, 0, W, H);
            ctx.strokeStyle = 'rgba(12,10,18,0.08)'; ctx.lineWidth = 3;
            for (let i = 0; i < 10; i++) { ctx.beginPath(); ctx.arc(540, 1040, 200 + i * 110 + ((t * 30) % 110) + S.level * 25, 0, Math.PI * 2); ctx.stroke(); }
            ctx.restore();
            kin(ctx, X.personaTitle, 540, 300, t, 5.3, { size: 80, weight: 850, color: C.ink, align: 'center' });
            const ap = seg(t, 5.2, 5.9, ease.outBack), fp = seg(t, 6.0, 6.9, ease.inOut3), sx = Math.cos(fp * Math.PI);
            const cw = 660, ch = 920, ccy = 1030 + Math.sin(t * 1.4) * 8;
            if (ap > 0) {
              ctx.save(); ctx.translate(540, ccy); ctx.scale(Math.abs(sx) * ap, ap); ctx.rotate(-0.025 * (1 - fp));
              ctx.shadowColor = 'rgba(12,10,18,0.35)'; ctx.shadowBlur = 60; ctx.shadowOffsetY = 30;
              if (sx >= 0) {
                ctx.fillStyle = C.ink; rrect(ctx, -cw / 2, -ch / 2, cw, ch, 44); ctx.fill(); ctx.shadowColor = 'transparent';
                ctx.strokeStyle = 'rgba(255,154,31,0.5)'; ctx.lineWidth = 4;
                for (let i = 0; i < 4; i++) { ctx.beginPath(); ctx.ellipse(0, -40, 120 + i * 50, 40 + i * 18, -0.35, 0, Math.PI * 2); ctx.stroke(); }
                txt(ctx, '?', 0, 60, { size: 300, weight: 900, color: C.cream, align: 'center' });
                txt(ctx, 'ORBITERM', 0, ch / 2 - 60, { size: 28, mono: true, color: C.amber, align: 'center' });
              } else {
                ctx.fillStyle = C.cream; rrect(ctx, -cw / 2, -ch / 2, cw, ch, 44); ctx.fill(); ctx.shadowColor = 'transparent';
                personaIcon(ctx, D.persona.id, 0, -230, t, personaBg);
                const nl = wrapLines(ctx, P.name, 560, 92, 900);
                nl.forEach((l, i) => txt(ctx, l, 0, 40 + i * 92, { size: 92, weight: 900, color: C.ink, align: 'center' }));
                const ly = 40 + nl.length * 92 + 20;
                wrapLines(ctx, P.line, 540, 42, 650).forEach((l, i) => txt(ctx, l, 0, ly + i * 52, { size: 42, weight: 650, color: C.ink, align: 'center', alpha: 0.85 }));
                wrapLines(ctx, P.detail, 540, 26, 600, true).forEach((l, i) => txt(ctx, l, 0, ch / 2 - 110 + i * 38, { size: 24, mono: true, color: C.ink, align: 'center', alpha: 0.6 }));
              }
              ctx.restore();
            }
            let row = [], rows = [[]], rw = 0;
            for (const tr of traits) { const w = measure(ctx, tr, 40, 750) + 72 + 20; if (rw + w > 960 && rows[rows.length - 1].length) { rows.push([]); rw = 0; } rows[rows.length - 1].push([tr, w]); rw += w; }
            let ti = 0;
            rows.forEach((r, ri) => {
              const total = r.reduce((a, [, w]) => a + w, 0) - 20; let x = 540 - total / 2;
              r.forEach(([tr, w]) => { pill(ctx, tr, x + (w - 20) / 2, 1620 + ri * 104, { size: 40, weight: 750, bg: C.ink, color: C.cream, h: 84, padX: 36, scale: seg(t, 7.6 + ti * 0.15, 8.1 + ti * 0.15, ease.outBack) }); x += w; ti++; });
            });
            footer(ctx, C.ink);
          } else footer(ctx, C.cream);
        },
      },
      // 8. Rank climb and badges
      {
        dur: 9.5, layers: { pad: 1, kick: 1, bass: 1, hat: 1, arp: 1 }, cues: [[3.4, 'hit'], ...ticks(5.0, 5.0 + D.badges.length * 0.06, Math.min(12, D.badges.length))],
        render(ctx, t) {
          ctx.fillStyle = C.lime; ctx.fillRect(0, 0, W, H);
          kin(ctx, X.started, 80, 250, t, 0.2, { size: 76, weight: 850, color: C.ink });
          const cur = Math.max(0, RANKS.indexOf(D.rank)), climb = seg(t, 1.0, 3.4, ease.inOut3) * cur;
          const yOf = (i) => 1120 - i * 96, lx = 150;
          ctx.lineCap = 'round';
          ctx.strokeStyle = 'rgba(12,10,18,0.2)'; ctx.lineWidth = 6; ctx.beginPath(); ctx.moveTo(lx, yOf(0)); ctx.lineTo(lx, yOf(6)); ctx.stroke();
          ctx.strokeStyle = C.ink; ctx.lineWidth = 10; ctx.beginPath(); ctx.moveTo(lx, yOf(0)); ctx.lineTo(lx, yOf(climb)); ctx.stroke();
          RANKS.forEach((name, i) => {
            const reached = climb >= i - 0.001, here = i === cur && t >= 3.4;
            ctx.fillStyle = C.ink; ctx.strokeStyle = C.ink; ctx.lineWidth = 5;
            ctx.beginPath(); ctx.arc(lx, yOf(i), 16, 0, Math.PI * 2); reached ? ctx.fill() : ctx.stroke();
            if (here) {
              const sp = seg(t, 3.4, 3.9, ease.outBack), w = measure(ctx, name, 64, 900) + 80;
              ctx.save(); ctx.translate(210 + w / 2, yOf(i) - 20); ctx.scale(sp, sp); ctx.fillStyle = C.ink; rrect(ctx, -w / 2, -50, w, 100, 50); ctx.fill(); ctx.restore();
              txt(ctx, name, 250, yOf(i) + 2, { size: 64, weight: 900, color: C.lime, alpha: sp });
              txt(ctx, X.levelCaps(D.level), 210 + w + 30, yOf(i) - 8, { size: 30, mono: true, color: C.ink, alpha: seg(t, 3.7, 4.1) });
            } else txt(ctx, name, 210, yOf(i) + 14, { size: 46, weight: 750, color: C.ink, alpha: reached ? 1 : 0.3 });
          });
          ctx.fillStyle = C.ink; ctx.beginPath(); ctx.arc(lx, yOf(climb), 26 + S.level * 10, 0, Math.PI * 2); ctx.fill();
          kin(ctx, D.rank !== 'Academy Student' ? X.now(D.rank) : X.level(D.level), 80, 1290, t, 3.6, { size: 120, weight: 900, color: C.ink });
          kin(ctx, D.badges.length ? X.badges(D.badges.length) : X.noBadge, 80, 1400, t, 4.6, { size: 54, weight: 750, color: C.ink });
          let x = 80, y = 1470;
          D.badges.forEach((b, i) => {
            const label = X.badge(b) + (b.tier > 1 ? ' ' + ROMAN[b.tier] : ''), w = measure(ctx, label, 28, 700) + 48;
            if (x + w > 1000) { x = 80; y += 72; }
            const sp = seg(t, 5.0 + i * 0.06, 5.4 + i * 0.06, ease.outBack);
            pill(ctx, label, x + w / 2, y, { size: 28, weight: 700, bg: C.ink, color: C.lime, h: 58, padX: 24, scale: sp });
            x += w + 12;
          });
          footer(ctx, C.ink);
        },
      },
      // 9. Summary: the share card
      {
        dur: 4.5, layers: { pad: 1, bass: 1, arp: 1 }, cues: [[0.1, 'big']],
        render(ctx, t) {
          ctx.fillStyle = C.ink; ctx.fillRect(0, 0, W, H);
          const bh = 800 * seg(t, 0, 0.6, ease.out3);
          ctx.fillStyle = C.amber; ctx.fillRect(0, 0, W, bh);
          ctx.save(); ctx.beginPath(); ctx.rect(0, 0, W, bh); ctx.clip();
          ctx.fillStyle = 'rgba(217,72,15,0.35)'; ctx.beginPath(); ctx.arc(980, 640, 330 + S.level * 30, 0, Math.PI * 2); ctx.fill();
          ctx.strokeStyle = 'rgba(12,10,18,0.25)'; ctx.lineWidth = 8; ctx.beginPath(); ctx.ellipse(980, 640, 520, 110, -0.2, 0, Math.PI * 2); ctx.stroke();
          ctx.restore();
          const a0 = seg(t, 0.3, 0.8);
          txt(ctx, X.season, 84, 170, { size: 28, mono: true, color: C.ink, alpha: a0 });
          txt(ctx, D.name, 80, 320, { size: fit(ctx, D.name, 920, 124, 900), weight: 900, color: C.ink, alpha: a0 });
          txt(ctx, `#${D.tag}`, 84, 385, { size: 38, mono: true, color: C.ink, alpha: a0 * 0.6 });
          pill(ctx, P.name, 80 + (measure(ctx, P.name, 46, 850) + 72) / 2, 500, { size: 46, weight: 850, bg: C.ink, color: C.amber, h: 96, padX: 36, scale: seg(t, 0.5, 1, ease.outBack) });
          txt(ctx, X.rankLevel(D.rank, D.level), 80, 690, { size: 54, weight: 800, color: C.ink, alpha: seg(t, 0.6, 1.1) });
          const stats = [[X.statHours, nf.format(Math.round(D.hours))], has.model ? [X.statModel, D.topModel.name] : [X.statDays, nf.format(D.activeDays)], has.place ? [X.statPlace, `#${D.bestPlace}`] : [X.statStreak, X.streakDays(D.streak)], [X.statFire, nf.format(D.fireDays)]];
          stats.forEach(([label, value], i) => {
            const x = 80 + (i % 2) * 480, y = 960 + Math.floor(i / 2) * 300, a = seg(t, 0.7 + i * 0.15, 1.2 + i * 0.15);
            txt(ctx, label, x + 4, y, { size: 28, mono: true, color: C.amber, alpha: a });
            txt(ctx, value, x, y + 120 + (1 - a) * 30, { size: fit(ctx, value, 430, 112, 900), weight: 900, alpha: a });
          });
          const a2 = seg(t, 1.5, 2);
          ctx.fillStyle = `rgba(255,244,230,${0.15 * a2})`; ctx.fillRect(80, 1560, 920, 3);
          txt(ctx, [has.tokens && X.tokens(bigStr(D.tokens)), X.badgeCount(D.badges.length), X.friends(D.friends)].filter(Boolean).join(' · '), 80, 1650, { size: 44, weight: 650, alpha: a2 * 0.85 });
          txt(ctx, 'orbiterm.dev', 80, 1730, { size: 32, mono: true, color: C.amber, alpha: a2 });
        },
      },
    ];

    // Share posters: one story-shaped picture per card, in the first person, with the key number in the middle and
    // nothing inside Instagram's top 250 px and bottom 340 px. Friends' names stay out of them.
    const A = D.attacks, all = D.activeDays === D.days.length, b = big(D.reasoning);
    const posters = [
      { bg: C.ink, fg: C.cream, accent: C.amber, deco: 'planet', kicker: X.pFirst, big: String(D.activeDays), unit: X.pFirstUnit(all, D.activeDays), sub: X.pFirstSub(D.joined) },
      { bg: C.amber, fg: C.ink, accent: C.ink, deco: 'rings', kicker: X.pSeason, big: nf.format(Math.round(D.hours)), unit: X.pHoursUnit, sub: X.pPlace(D.community.people, D.community.rank) },
      { bg: C.coal, fg: C.cream, accent: C.amber, deco: 'flames', kicker: X.pFire, big: nf.format(D.fireDays), unit: X.pFireUnit(D.fireDays), sub: X.pLongest(fmt1(D.bestDay.hours)) },
      { bg: C.violet, fg: C.cream, accent: C.gold, deco: 'bars', kicker: X.pModel, big: D.topModel.name, bigSize: 230, unit: X.pModelUnit(Math.round(D.topModel.share * 100)), sub: D.topEffort ? X.pEffort(D.topEffort) : '' },
      { bg: C.cream, fg: C.ink, accent: C.violet, deco: 'glyphs', kicker: X.pThought, big: fmt1(D.reasoning / b.div), unit: X.pThoughtUnit(b.unit), sub: X.pTotal(bigStr(D.tokens)) },
      { bg: C.night, fg: C.cream, accent: C.gold, deco: 'line', kicker: X.pRank, big: `#${D.bestPlace}`, unit: D.weeksFirst > 0 ? X.pWeeksFirst(D.weeksFirst) : D.weeksTop10 > 0 ? X.pWeeksTop10(D.weeksTop10) : X.pBestWeek, sub: '' },
      {
        bg: C.space, fg: C.cream, accent: C.rose, deco: 'ship', kickerY: 670, bigSize: 250, kicker: X.pWar, big: nf.format(A.fired), unit: X.pFired(A.fired),
        sub: X.pWarSub(A.received, nf.format(Math.round(A.orbSpent))),
        rows: [[X.pTopTarget, A.topTarget, C.rose], [X.pNemesis, A.nemesis, C.ice]].filter((r) => r[1]),
      },
      { bg: personaBg, fg: C.ink, accent: C.ink, deco: 'icon', kicker: X.pPersona, big: P.name, bigSize: 170, unit: P.line, sub: P.detail },
      { bg: C.lime, fg: C.ink, accent: C.ink, deco: 'ladder', kicker: X.pMyRank, big: D.rank, bigSize: 260, unit: X.pLevelBadges(D.level, D.badges.length), sub: D.rank !== 'Academy Student' ? X.pStartedAs : X.pJustStarted },
      null, // the summary card is already a share card
    ];
    cards.forEach((c, i) => (c.poster = posters[i]));
    const keep = [true, true, true, has.model, has.tokens, has.place, has.attacks, true, true, true];
    return cards.filter((_, i) => keep[i]);
  }

  function renderPoster(ctx, p) {
    ctx.save();
    ctx.fillStyle = p.bg; ctx.fillRect(0, 0, W, H);
    posterDeco(ctx, p);
    txt(ctx, 'ORBITERM · ORBITED 2026', 540, 300, { size: 30, mono: true, color: p.accent, align: 'center' });
    txt(ctx, X.pHead, 540, 350, { size: 24, mono: true, color: p.fg, align: 'center', alpha: 0.55 });
    const ky = p.kickerY ?? 730;
    txt(ctx, p.kicker, 540, ky, { size: 34, mono: true, color: p.accent, align: 'center' });
    // one line if it still reads big when shrunk to fit, else up to two lines
    let size = p.bigSize ?? 320, lines;
    const one = fit(ctx, p.big, 940, size, 900);
    if (one >= size * 0.6) { lines = [p.big]; size = one; }
    else { lines = wrapLines(ctx, p.big, 940, size, 900); while (lines.length > 2 && size > 80) { size *= 0.9; lines = wrapLines(ctx, p.big, 940, size, 900); } }
    let y = ky + 30;
    for (const l of lines) { const s = fit(ctx, l, 940, size, 900); y += s * 0.86; txt(ctx, l, 540, y, { size: s, weight: 900, color: p.fg, align: 'center' }); y += s * 0.14; }
    y += 90;
    for (const l of wrapLines(ctx, p.unit, 900, 66, 800)) { txt(ctx, l, 540, y, { size: 66, weight: 800, color: p.fg, align: 'center' }); y += 76; }
    if (p.sub) { y += 20; for (const l of wrapLines(ctx, p.sub, 860, 42, 600)) { txt(ctx, l, 540, y, { size: 42, weight: 600, color: p.fg, align: 'center', alpha: 0.8 }); y += 52; } }
    // people rows (the attack poster): a label over a pill, side by side
    if (p.rows && p.rows.length) {
      y += 50;
      p.rows.forEach(([label, who, color], i) => {
        const cx = p.rows.length === 1 ? 540 : i === 0 ? 290 : 790, s = `${who.name} ×${who.n}`;
        txt(ctx, label, cx, y, { size: 30, mono: true, color, align: 'center' });
        pill(ctx, s, cx, y + 72, { size: fit(ctx, s, 420, 54, 850), weight: 850, bg: color, color: p.bg, h: 104, padX: 30 });
      });
    }
    const nm = D.name, tg = ` #${D.tag}`, w1 = measure(ctx, nm, 46, 850), w2 = measure(ctx, tg, 46, 500), w = w1 + w2 + 76;
    ctx.fillStyle = p.fg; rrect(ctx, 540 - w / 2, 1430, w, 92, 46); ctx.fill();
    txt(ctx, nm, 540 - w / 2 + 38, 1492, { size: 46, weight: 850, color: p.bg });
    txt(ctx, tg, 540 - w / 2 + 38 + w1, 1492, { size: 46, weight: 500, color: p.bg, alpha: 0.65 });
    txt(ctx, 'orbiterm.dev', 540, 1572, { size: 28, mono: true, color: p.fg, align: 'center', alpha: 0.6 });
    ctx.restore();
  }

  function posterDeco(ctx, p) {
    ctx.save();
    const t = 2.2;
    if (p.deco === 'planet') {
      for (const s of STARS) { ctx.fillStyle = `rgba(255,244,230,${0.15 + 0.5 * s.z})`; ctx.fillRect(540 + Math.cos(s.a) * s.r, 760 + Math.sin(s.a) * s.r, 2 + s.z * 3, 2 + s.z * 3); }
      const pg = ctx.createRadialGradient(400, 1700, 60, 540, 1950, 620);
      pg.addColorStop(0, '#ffd27a'); pg.addColorStop(0.45, '#ff9a1f'); pg.addColorStop(0.85, '#d9480f'); pg.addColorStop(1, '#5a1a08');
      ctx.fillStyle = pg; ctx.beginPath(); ctx.arc(540, 2050, 600, 0, Math.PI * 2); ctx.fill();
      ctx.strokeStyle = 'rgba(255,214,160,0.7)'; ctx.lineWidth = 18; ctx.beginPath(); ctx.ellipse(540, 2000, 980, 170, -0.12, Math.PI * 1.05, Math.PI * 1.95); ctx.stroke();
    } else if (p.deco === 'rings') {
      ctx.strokeStyle = 'rgba(12,10,18,0.1)'; ctx.lineWidth = 4;
      for (let i = 0; i < 9; i++) { ctx.beginPath(); ctx.arc(540, 960, 160 + i * 130, 0, Math.PI * 2); ctx.stroke(); }
    } else if (p.deco === 'flames') {
      const g = ctx.createRadialGradient(540, 1950, 100, 540, 1950, 1100); g.addColorStop(0, 'rgba(255,90,31,0.4)'); g.addColorStop(1, 'rgba(255,90,31,0)'); ctx.fillStyle = g; ctx.fillRect(0, 0, W, H);
      for (let i = 0; i < 7; i++) {
        const x = 540 + (i - 3) * 126, lit = i < Math.min(7, D.fireDays);
        ctx.fillStyle = lit ? '#ffefd6' : 'rgba(255,244,230,0.08)'; rrect(ctx, x - 54, 460, 108, 108, 22); ctx.fill();
        if (lit) flame(ctx, x, 528, 30, i * 2);
      }
    } else if (p.deco === 'bars') {
      D.models.slice(0, 3).forEach((m, i) => {
        ctx.fillStyle = 'rgba(255,244,230,0.16)'; rrect(ctx, 180, 450 + i * 64, 720, 30, 15); ctx.fill();
        ctx.fillStyle = i === 0 ? C.gold : 'rgba(255,244,230,0.6)'; rrect(ctx, 180, 450 + i * 64, Math.max(30, 720 * m.share), 30, 15); ctx.fill();
      });
    } else if (p.deco === 'glyphs') {
      for (const d of DROPS) txt(ctx, d.g, d.x * W, d.y * H, { size: 30 + d.z * 30, mono: true, color: d.c < 0.4 ? C.amber : d.c < 0.7 ? C.violet : C.ember, alpha: 0.12 + 0.14 * d.z, spacing: 0 });
    } else if (p.deco === 'line') {
      const pl = D.weeks.map((w) => w.place), n = pl.length, mx = Math.max(5, Math.max(...pl) + 2);
      const xy = (i) => [n === 1 ? 540 : 200 + (i * 680) / (n - 1), 440 + ((pl[i] - 1) / (mx - 1)) * 180];
      ctx.strokeStyle = C.ice; ctx.lineWidth = 8; ctx.lineJoin = 'round'; ctx.shadowColor = C.ice; ctx.shadowBlur = 24;
      ctx.beginPath(); pl.forEach((_, i) => { const [x, y] = xy(i); i ? ctx.lineTo(x, y) : ctx.moveTo(x, y); }); ctx.stroke();
      ctx.shadowBlur = 0; pl.forEach((pp, i) => { const [x, y] = xy(i); ctx.fillStyle = pp === 1 ? C.gold : C.cream; ctx.beginPath(); ctx.arc(x, y, 13, 0, Math.PI * 2); ctx.fill(); });
    } else if (p.deco === 'ship') {
      for (const s of STARS) { ctx.fillStyle = `rgba(255,244,230,${0.15 + 0.5 * s.z})`; ctx.fillRect((s.r / 1150) * W, (s.a / (Math.PI * 2)) * H, 2 + s.z * 8, 2 + s.z * 2); }
      ctx.strokeStyle = C.rose; ctx.lineWidth = 8; ctx.lineCap = 'round'; ctx.shadowColor = C.rose; ctx.shadowBlur = 20;
      [[520, 500], [700, 520], [860, 540]].forEach(([x, y]) => { ctx.beginPath(); ctx.moveTo(x - 90, y); ctx.lineTo(x, y); ctx.stroke(); });
      ctx.shadowBlur = 0; ship(ctx, 300, 520, 1.3, t);
    } else if (p.deco === 'icon') {
      ctx.strokeStyle = 'rgba(12,10,18,0.08)'; ctx.lineWidth = 4;
      for (let i = 0; i < 9; i++) { ctx.beginPath(); ctx.arc(540, 520, 180 + i * 130, 0, Math.PI * 2); ctx.stroke(); }
      ctx.translate(540, 520); ctx.scale(0.95, 0.95); personaIcon(ctx, D.persona.id, 0, 0, t, C.cream);
    } else if (p.deco === 'ladder') {
      const cur = RANKS.indexOf(D.rank);
      ctx.strokeStyle = 'rgba(12,10,18,0.25)'; ctx.lineWidth = 6; ctx.beginPath(); ctx.moveTo(240, 520); ctx.lineTo(840, 520); ctx.stroke();
      ctx.strokeStyle = C.ink; ctx.lineWidth = 10; ctx.beginPath(); ctx.moveTo(240, 520); ctx.lineTo(240 + cur * 100, 520); ctx.stroke();
      for (let i = 0; i < 7; i++) { ctx.fillStyle = C.ink; ctx.strokeStyle = C.ink; ctx.lineWidth = 5; ctx.beginPath(); ctx.arc(240 + i * 100, 520, i === cur ? 30 : 16, 0, Math.PI * 2); i <= cur ? ctx.fill() : ctx.stroke(); }
    }
    ctx.restore();
  }

  function ship(ctx, x, y, s, t) {
    if (s <= 0) return;
    ctx.save(); ctx.translate(x, y); ctx.scale(s, s);
    const fl = 46 + Math.sin(t * 30) * 10;
    const g = ctx.createLinearGradient(-60 - fl, 0, -50, 0); g.addColorStop(0, 'rgba(255,90,31,0)'); g.addColorStop(1, C.gold);
    ctx.fillStyle = g; ctx.beginPath(); ctx.moveTo(-46, -16); ctx.lineTo(-60 - fl, 0); ctx.lineTo(-46, 16); ctx.fill();
    ctx.fillStyle = C.rose;
    ctx.beginPath(); ctx.moveTo(10, -10); ctx.lineTo(-58, -66); ctx.lineTo(-36, -14); ctx.closePath(); ctx.fill();
    ctx.beginPath(); ctx.moveTo(10, 10); ctx.lineTo(-58, 66); ctx.lineTo(-36, 14); ctx.closePath(); ctx.fill();
    ctx.fillStyle = C.cream; ctx.beginPath(); ctx.moveTo(92, 0); ctx.lineTo(-50, -34); ctx.lineTo(-34, 0); ctx.lineTo(-50, 34); ctx.closePath(); ctx.fill();
    ctx.fillStyle = C.ice; ctx.beginPath(); ctx.ellipse(28, 0, 18, 9, 0, 0, Math.PI * 2); ctx.fill();
    ctx.restore();
  }

  function personaIcon(ctx, id, x, y, t, color) {
    ctx.save(); ctx.translate(x, y);
    ctx.fillStyle = color; ctx.beginPath(); ctx.arc(0, 0, 150, 0, Math.PI * 2); ctx.fill();
    ctx.strokeStyle = C.ink; ctx.fillStyle = C.ink; ctx.lineWidth = 12; ctx.lineCap = 'round';
    if (id === 'marathon') {
      ctx.beginPath(); ctx.arc(0, 12, 86, 0, Math.PI * 2); ctx.stroke();
      ctx.fillRect(-18, -100, 36, 22); ctx.beginPath(); ctx.moveTo(0, 12); const a = t * 3; ctx.lineTo(Math.cos(a) * 62, 12 + Math.sin(a) * 62); ctx.stroke();
      for (let i = 0; i < 12; i++) { const b = (i / 12) * Math.PI * 2; ctx.lineWidth = i % 3 ? 4 : 8; ctx.beginPath(); ctx.moveTo(Math.cos(b) * 70, 12 + Math.sin(b) * 70); ctx.lineTo(Math.cos(b) * 80, 12 + Math.sin(b) * 80); ctx.stroke(); }
    } else if (id === 'sunset') {
      ctx.save(); ctx.beginPath(); ctx.rect(-150, -150, 300, 165); ctx.clip(); ctx.fillStyle = C.cream; ctx.beginPath(); ctx.arc(0, 15, 80, 0, Math.PI * 2); ctx.fill(); ctx.restore();
      for (let i = 0; i < 3; i++) { ctx.lineWidth = 10 - i * 2; ctx.beginPath(); ctx.moveTo(-110 + i * 20, 40 + i * 28); ctx.lineTo(110 - i * 20, 40 + i * 28); ctx.stroke(); }
      for (let i = 0; i < 5; i++) { const b = Math.PI + 0.35 + i * 0.6; ctx.lineWidth = 8; ctx.beginPath(); ctx.moveTo(Math.cos(b) * 100, 15 + Math.sin(b) * 100); ctx.lineTo(Math.cos(b) * 125, 15 + Math.sin(b) * 125); ctx.stroke(); }
    } else if (id === 'night') {
      ctx.fillStyle = C.cream; ctx.beginPath(); ctx.arc(-10, 0, 80, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = color; ctx.beginPath(); ctx.arc(28, -24, 70, 0, Math.PI * 2); ctx.fill();
    } else if (id === 'morning') {
      ctx.fillStyle = C.cream; ctx.beginPath(); ctx.arc(0, 0, 64, 0, Math.PI * 2); ctx.fill();
      for (let i = 0; i < 8; i++) { const b = (i / 8) * Math.PI * 2 + t * 0.5; ctx.beginPath(); ctx.moveTo(Math.cos(b) * 90, Math.sin(b) * 90); ctx.lineTo(Math.cos(b) * 120, Math.sin(b) * 120); ctx.stroke(); }
    } else {
      ctx.rotate(t * 1.5); ctx.beginPath();
      for (let i = 0; i < 4; i++) { const b = (i / 4) * Math.PI * 2; ctx.lineTo(Math.cos(b) * 110, Math.sin(b) * 110); ctx.lineTo(Math.cos(b + Math.PI / 4) * 30, Math.sin(b + Math.PI / 4) * 30); }
      ctx.closePath(); ctx.fill(); ctx.fillStyle = color; ctx.beginPath(); ctx.arc(0, 0, 18, 0, Math.PI * 2); ctx.fill();
    }
    ctx.restore();
  }

  function answer(i, correctIdx) {
    if (S.quiz) return true;
    S.quiz = { choice: i, correct: i === correctIdx, timeout: i == null };
    Music.fx(S.quiz.timeout ? 'blip' : S.quiz.correct ? 'good' : 'bad');
    return true;
  }

  // ---------- player ----------
  let root = null, cv, ctx, barsEl, sheetEl, shImg, shNote, startEl, E = {};
  let idx = 0, t = 0, prev = null, playing = false, isOpen = false, raf = 0, opener = null, drawFailed = false;
  let live = null; // { season, data } while the API says Wrapped is live and has your numbers
  // Three separate reasons to stop the clock, so one can never leave another stuck: Space / the pause button, a held
  // press, the share sheet. (One shared flag froze the story when a press was released off the canvas.)
  const hold = { user: false, press: false, sheet: false };
  const running = () => playing && !hold.user && !hold.press && !hold.sheet;

  function renderCard(c, i, tt) { c.save(); c.globalAlpha = 1; c.setLineDash([]); c.shadowColor = 'transparent'; CARDS[i].render(c, tt); c.restore(); }
  function draw() {
    ctx.save();
    if (prev && t < TRANS) {
      renderCard(ctx, prev.i, prev.t);
      ctx.beginPath(); ctx.arc(S.ox, S.oy, ease.inOut3(clamp(t / TRANS)) * 2300, 0, Math.PI * 2); ctx.clip();
    }
    renderCard(ctx, idx, t);
    ctx.restore();
  }
  function go(i, ox = W / 2, oy = H / 2) {
    if (i < 0 || i >= CARDS.length) return;
    prev = { i: idx, t }; idx = i; t = 0; S.ox = ox; S.oy = oy;
    if (CARDS[i].waitAt != null) { S.quiz = null; S.waitIdle = 0; }
    Music.layers(CARDS[i].layers); Music.fx('whoosh');
    E.share.style.display = i === CARDS.length - 1 ? 'none' : '';
    E.endbtns.style.display = i === CARDS.length - 1 ? 'flex' : 'none';
  }
  function updateBars() {
    barsEl.querySelectorAll('i').forEach((el, i) => { el.style.width = (i < idx ? 100 : i > idx ? 0 : clamp(t / CARDS[idx].dur) * 100) + '%'; });
  }
  let last = performance.now();
  function frame(now) {
    if (!isOpen) return;
    raf = requestAnimationFrame(frame); // first, so one bad frame can never stop the loop
    const dt = Math.min(0.05, (now - last) / 1000); last = now;
    S.level = Music.level();
    if (running()) {
      const c = CARDS[idx], t0 = t;
      t += dt;
      if (c.waitAt != null && !S.quiz && t >= c.waitAt) {
        t = c.waitAt; S.waitIdle += dt;
        if (S.waitIdle > 12) answer(null, -1);
      }
      for (const [at, name] of c.cues || []) if (t0 < at && at <= t) Music.fx(name);
      if (t >= c.dur) { if (idx < CARDS.length - 1) go(idx + 1); else t = c.dur; }
    }
    try { draw(); } catch (err) { if (!drawFailed) { drawFailed = true; console.error('Orbited: a frame failed', err); } }
    updateBars();
  }

  // input: click right side = next, left edge = back, hold = pause
  const toLogical = (e) => { const r = cv.getBoundingClientRect(); return [((e.clientX - r.left) / r.width) * W, ((e.clientY - r.top) / r.height) * H]; };
  let holdTimer = null, pressId = null;
  // A press is captured, so its release always comes back here, wherever the pointer ends up.
  function endPress(e, click) {
    if (pressId == null || (e && e.pointerId !== pressId)) return;
    pressId = null; clearTimeout(holdTimer);
    if (hold.press) { hold.press = false; return; } // a hold only pauses; letting go resumes
    if (!click) return;
    const [x, y] = toLogical(e);
    const c = CARDS[idx];
    if (c.onClick && c.onClick(x, y)) return;
    if (x < W * 0.28) go(idx - 1, x, y); else go(idx + 1, x, y);
  }
  // Tab goes round the story's own buttons, the ones on top (the share sheet's, the start screen's, and the close button),
  // never to the app behind it.
  function tabRound(e) {
    e.preventDefault();
    const top = sheetEl.classList.contains('on') ? sheetEl : startEl.style.display !== 'none' ? startEl : null;
    const els = [...root.querySelectorAll('button')]
      .filter((b) => b.getClientRects().length && (b === E.close || (top ? top.contains(b) : !b.closest('.wr-sheet, .wr-start'))));
    if (!els.length) return;
    const i = els.indexOf(document.activeElement), n = els.length;
    els[i < 0 ? (e.shiftKey ? n - 1 : 0) : (i + (e.shiftKey ? -1 : 1) + n) % n].focus({ preventScroll: true });
  }
  function togglePause() { hold.user = !hold.user; E.pause.style.opacity = hold.user ? 0.45 : 1; }
  // The story is modal: while it is open the app behind it gets no keys. Esc closes the share sheet, then the story.
  function onKey(e) {
    if (!isOpen) return;
    e.stopImmediatePropagation();
    if (e.key === 'Escape') { e.preventDefault(); if (sheetEl.classList.contains('on')) closeShare(); else close(); return; }
    if (e.key === 'Tab') return tabRound(e);
    if (!playing) return;
    if (sheetEl.classList.contains('on')) return;
    const c = CARDS[idx];
    if (c.onKey && c.onKey(e.key)) return;
    if (e.key === 'ArrowRight') go(idx + 1); else if (e.key === 'ArrowLeft') go(idx - 1);
    else if (e.key === ' ') { togglePause(); e.preventDefault(); } else if (e.key === 'm' || e.key === 'M') E.mute.click();
  }

  // Share: a story-shaped poster of the card (not a screenshot of it), previewed in a sheet, saved or copied as PNG. In
  // the app the picture goes through the same bridge as the share card (Cloud.swift on the Mac, src/sharecard.js on
  // Windows: `shareImage`, to Downloads or the clipboard); in a plain browser, a download link and the Clipboard API.
  function drawShare(c, i) { const p = CARDS[i].poster; if (p) renderPoster(c, p); else renderCard(c, i, CARDS[i].dur); }
  const bridge = () => window.webkit?.messageHandlers?.cloud || null;
  const png64 = (url) => url.slice(url.indexOf(',') + 1);
  let shUrl = '', shIdx = 0;
  const shName = () => `orbiterm-orbited-${String((live && live.season) || 'season').replace(/[^A-Za-z0-9]/g, '') || 'season'}-${shIdx + 1}.png`;
  function openShare(i) {
    hold.sheet = true; shIdx = i; shNote.textContent = '';
    const c = document.createElement('canvas'); c.width = W; c.height = H;
    drawShare(c.getContext('2d'), i);
    shUrl = c.toDataURL('image/png');
    shImg.src = shUrl; sheetEl.classList.remove('on'); void sheetEl.offsetWidth; sheetEl.classList.add('on');
  }
  function closeShare() { if (sheetEl) sheetEl.classList.remove('on'); hold.sheet = false; }
  async function shSave() {
    if (!shUrl) return;
    const h = bridge();
    if (h) {
      const r = await h.postMessage({ type: 'shareImage', action: 'save', png: png64(shUrl), name: shName() }).catch(() => null);
      shNote.textContent = r && r.ok ? X.uiSaved : X.uiSaveFailed;
      return;
    }
    const a = document.createElement('a'); a.href = shUrl; a.download = shName(); a.click(); shNote.textContent = X.uiSaved;
  }
  async function shCopy() {
    if (!shUrl) return;
    const h = bridge();
    if (h) {
      const r = await h.postMessage({ type: 'shareImage', action: 'copy', png: png64(shUrl), name: shName() }).catch(() => null);
      if (r && r.ok) { shNote.textContent = X.uiCopied; return; }
      if (r) { shNote.textContent = X.uiCopyFailed; return; }
    }
    try {
      const blob = await (await fetch(shUrl)).blob();
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]); shNote.textContent = X.uiCopied;
    } catch { shNote.textContent = X.uiCopyFailed; }
  }

  // ---------- the overlay ----------
  const SVG = {
    pause: '<svg viewBox="0 0 24 24"><path d="M8 5v14M16 5v14"/></svg>',
    mute: '<svg viewBox="0 0 24 24"><path d="M4 9v6h4l5 4V5L8 9H4z"/><path d="M16.5 8.5a5 5 0 0 1 0 7"/></svg>',
    share: '<svg viewBox="0 0 24 24"><path d="M12 15V3M7 8l5-5 5 5"/><path d="M5 13v6a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-6"/></svg>',
    close: '<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18"/></svg>',
  };
  function build() {
    if (root && root.dataset.lang === X.id) return;
    root?.remove(); // built in the other language: once more in this one
    root = document.createElement('div');
    root.className = 'wr-root';
    root.dataset.lang = X.id;
    root.hidden = true;
    root.setAttribute('role', 'dialog');
    root.setAttribute('aria-modal', 'true');
    root.setAttribute('aria-label', 'Orbited');
    root.innerHTML =
      `<button type="button" class="wr-x" data-wr="close" title="${X.uiCloseEsc}" aria-label="${X.uiClose}">${SVG.close}</button>` +
      '<div class="wr-stage">' +
      '<canvas class="wr-cv" width="1080" height="1920"></canvas>' +
      '<div class="wr-bars"></div>' +
      `<div class="wr-tools"><button type="button" class="wr-ib" data-wr="pause" title="${X.uiPause}">${SVG.pause}</button><button type="button" class="wr-ib" data-wr="mute" title="${X.uiSound}">${SVG.mute}</button></div>` +
      `<button type="button" class="wr-share" data-wr="share">${SVG.share}${X.uiShare}</button>` +
      `<div class="wr-endbtns" data-wr="endbtns"><button type="button" class="wr-save" data-wr="save">${X.uiSaveImage}</button><button type="button" class="wr-again" data-wr="again">${X.uiAgain}</button></div>` +
      `<div class="wr-sheet"><div class="wr-ttl">${X.uiSheet}</div><img class="wr-shimg" alt="">` +
      `<div class="wr-btns"><button type="button" class="wr-shsave" data-wr="shSave">${X.uiSave}</button><button type="button" data-wr="shCopy">${X.uiCopy}</button><button type="button" data-wr="shClose">${X.uiClose}</button></div>` +
      '<div class="wr-shnote" aria-live="polite"></div></div>' +
      `<div class="wr-start"><h1>Orbited<br><span data-wr="year"></span></h1><p data-wr="sub"></p><button type="button" class="wr-go" data-wr="go">${X.uiGo}</button>` +
      `<div class="wr-keys">${X.uiKeys}</div></div>` +
      '</div>';
    document.body.appendChild(root);
    root.querySelectorAll('[data-wr]').forEach((el) => (E[el.dataset.wr] = el));
    cv = root.querySelector('.wr-cv'); ctx = cv.getContext('2d', { alpha: false });
    barsEl = root.querySelector('.wr-bars'); sheetEl = root.querySelector('.wr-sheet');
    shImg = root.querySelector('.wr-shimg'); shNote = root.querySelector('.wr-shnote'); startEl = root.querySelector('.wr-start');

    cv.addEventListener('pointerdown', (e) => {
      if (!playing || e.button !== 0) return;
      clearTimeout(holdTimer); hold.press = false;
      pressId = e.pointerId; cv.setPointerCapture(e.pointerId);
      holdTimer = setTimeout(() => { if (pressId != null) hold.press = true; }, 220);
    });
    cv.addEventListener('pointerup', (e) => endPress(e, true));
    cv.addEventListener('pointercancel', (e) => endPress(e, false));
    cv.addEventListener('lostpointercapture', (e) => endPress(e, false));
    addEventListener('blur', () => { pressId = null; clearTimeout(holdTimer); hold.press = false; });
    addEventListener('keydown', onKey, true);
    E.close.onclick = close;
    E.pause.onclick = togglePause;
    E.mute.onclick = (e) => { const m = Music.mute(); e.currentTarget.style.opacity = m ? 0.45 : 1; };
    E.shSave.onclick = shSave;
    E.shCopy.onclick = shCopy;
    E.shClose.onclick = closeShare;
    sheetEl.addEventListener('pointerup', (e) => { if (e.target === sheetEl) closeShare(); });
    E.share.onclick = () => openShare(idx);
    E.save.onclick = () => openShare(CARDS.length - 1);
    E.again.onclick = () => { prev = null; idx = 0; t = 0; S.quiz = null; go(0); prev = null; };
    E.go.onclick = () => {
      markWatched();
      startEl.style.display = 'none';
      try { Music.start(); } catch (err) { console.error('Orbited: no audio', err); }
      Music.layers(CARDS[0].layers);
      idx = 0; t = 0; prev = null; S.quiz = null; playing = true;
      E.share.style.display = '';
    };
  }

  let fontsReady = null;
  const fonts = () => (fontsReady = fontsReady || Promise.all([document.fonts.load('800 100px "Orbiterm Card"'), document.fonts.load('600 30px "Orbiterm Card Mono"')]).catch(() => {}));

  /** Opens the in-app story (start screen first: the music needs a click). The fallback when the API sends no video. */
  function openStory() {
    if (!live || !live.data || isOpen || vOpen) return;
    setLang(live.data);
    build();
    D = live.data; CARDS = buildCards(D);
    Music.preload(); // decoded while the start screen waits for the click
    barsEl.innerHTML = CARDS.map(() => '<div class="wr-bar"><i></i></div>').join('');
    const s = D.season;
    E.year.textContent = live.season || (s && s.end ? s.end.slice(0, 4) : '');
    E.sub.textContent = s && s.start && s.end ? X.uiSub(dateStr(s.start), dateStr(s.end), s.end.slice(0, 4)) : X.uiSeason(live.season || '').trim();
    idx = 0; t = 6; prev = null; S.quiz = null; S.waitIdle = 0; playing = false; drawFailed = false;
    hold.user = false; hold.press = false; closeShare();
    E.pause.style.opacity = 1; E.mute.style.opacity = Music.muted() ? 0.45 : 1;
    E.share.style.display = 'none'; E.endbtns.style.display = 'none'; startEl.style.display = '';
    opener = document.activeElement;
    root.hidden = false; isOpen = true;
    last = performance.now();
    cancelAnimationFrame(raf); raf = requestAnimationFrame(frame);
    fonts();
    E.go.focus({ preventScroll: true });
  }
  function close() {
    if (!isOpen) return;
    isOpen = false; playing = false; cancelAnimationFrame(raf);
    closeShare(); Music.stop();
    pressId = null; clearTimeout(holdTimer); hold.press = false;
    root.hidden = true;
    // Just watched: the hand-over; unless Orbited went away meanwhile (signed out, an error): then neither card nor icon.
    if (justWatched) { justWatched = false; if (live) handOver(); else show(); return; }
    if (opener && opener.isConnected && opener !== document.body) opener.focus({ preventScroll: true });
    else (icon || card?.querySelector('.orb-in'))?.focus({ preventScroll: true });
  }


  // ---------- the video player (the pre-rendered Orbited: VIDEO-CONTRACT.md) ----------
  // The API sends `video`; the app downloads it in the background (native `orbited` bridge: sync / save / savePoster) and
  // plays it from `src`. Same frame as the story (9:16, centred), tap right / → next chapter, tap left / ← previous,
  // Space pause, M mute, Esc close. "Watched" = playback started.
  let vroot = null, VE = {}, vOpen = false, vRaf = 0, vOpener = null, vCh = [0], vBars = [], vMuted = false, vStarted = false, vNoteT = 0, vSrc = '';
  let vQuiz = null, vQuizT = 0;
  const VPLAY = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5.2v13.6a.6.6 0 0 0 .9.5l11-6.8a.6.6 0 0 0 0-1l-11-6.8a.6.6 0 0 0-.9.5z" fill="currentColor" stroke="none"/></svg>';
  const VAGAIN = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 12a8 8 0 1 0 2.6-5.9M4 4v4.5h4.5"/></svg>';
  function vBuild() {
    if (vroot) return;
    vroot = document.createElement('div');
    vroot.className = 'wr-root wv-root';
    vroot.hidden = true;
    vroot.setAttribute('role', 'dialog');
    vroot.setAttribute('aria-modal', 'true');
    vroot.setAttribute('aria-label', 'Orbited');
    vroot.tabIndex = -1; // it takes the focus when it opens: Space is pause there, not a press of the close button
    vroot.innerHTML =
      `<button type="button" class="wr-x" data-wv="close" title="Close · Esc" aria-label="Close">${SVG.close}</button>` +
      '<div class="wr-stage wv-stage">' +
      '<video class="wv-video" data-wv="video" playsinline preload="auto"></video>' +
      '<div class="wv-hit" data-wv="hit"></div>' +
      '<div class="wv-quiz" data-wv="quiz" hidden><div class="wv-opts" data-wv="opts"></div><div class="wv-qline" data-wv="qline" role="status" aria-live="polite"></div></div>' +
      '<div class="wr-bars" data-wv="bars"></div>' +
      `<div class="wr-tools"><button type="button" class="wr-ib" data-wv="pause" title="Pause (Space)" aria-label="Pause">${SVG.pause}</button><button type="button" class="wr-ib" data-wv="mute" title="Sound (M)" aria-label="Sound">${SVG.mute}</button></div>` +
      `<button type="button" class="wv-big" data-wv="big" aria-label="Play">${VPLAY}</button>` +
      '<div class="wv-bottom"><div class="wv-note" data-wv="note" role="status" aria-live="polite"></div>' +
      '<div class="wv-btns"><button type="button" class="wr-save" data-wv="saveV">Save video</button><button type="button" class="wr-again" data-wv="saveI">Save image</button></div></div>' +
      '</div>';
    document.body.appendChild(vroot);
    vroot.querySelectorAll('[data-wv]').forEach((el) => (VE[el.dataset.wv] = el));
    const v = VE.video;
    v.addEventListener('playing', () => { if (!vStarted) { vStarted = true; markWatched(); } vSync(); });
    v.addEventListener('pause', vSync);
    v.addEventListener('play', vSync);
    v.addEventListener('ended', vSync);
    v.addEventListener('error', vFailed);
    VE.hit.addEventListener('pointerup', (e) => {
      if (e.button !== 0) return;
      const r = VE.hit.getBoundingClientRect();
      vGo(e.clientX - r.left < r.width * 0.28 ? -1 : 1);
    });
    VE.close.onclick = closeVideo;
    VE.pause.onclick = vToggle;
    VE.big.onclick = vToggle;
    VE.mute.onclick = vMute;
    VE.saveV.onclick = () => vSave('save', 'Saved to Downloads');
    VE.saveI.onclick = () => vSave('savePoster', 'Image saved to Downloads');
    addEventListener('keydown', vKey, true);
  }
  function vNote(t) { VE.note.textContent = t; clearTimeout(vNoteT); if (t) vNoteT = setTimeout(() => { VE.note.textContent = ''; }, 4000); }
  async function vSave(op, ok) {
    const h = bridge();
    if (!h) return vNote('Saving needs the app');
    const r = await h.postMessage({ type: 'orbited', op }).catch(() => null);
    vNote(r && r.ok ? ok : 'Could not save, try again');
  }
  function vSync() {
    const v = VE.video;
    vroot.classList.toggle('paused', v.paused || v.ended);
    VE.big.innerHTML = v.ended ? VAGAIN : VPLAY;
    VE.big.setAttribute('aria-label', v.ended ? 'Watch again' : 'Play');
    VE.pause.style.opacity = v.paused && !v.ended ? 0.45 : 1;
    VE.pause.setAttribute('aria-pressed', v.paused && !v.ended ? 'true' : 'false');
  }
  function vToggle() {
    const v = VE.video;
    if (vQuiz && (vQuiz.state === 'ask' || vQuiz.state === 'picked')) return; // the question waits for a pick (or a tap to the next card)
    if (v.ended) { v.currentTime = 0; v.play().catch(() => {}); } else if (v.paused) v.play().catch(() => {}); else v.pause();
  }
  function vMute() { vMuted = !vMuted; VE.video.muted = vMuted; VE.mute.style.opacity = vMuted ? 0.45 : 1; VE.mute.setAttribute('aria-pressed', vMuted ? 'true' : 'false'); }
  function vGo(dir) {
    const v = VE.video, ms = v.currentTime * 1000;
    let cur = 0;
    vCh.forEach((c, i) => { if (ms >= c - 50) cur = i; });
    if (dir > 0) {
      if (cur + 1 < vCh.length) v.currentTime = vCh[cur + 1] / 1000;
      else { v.currentTime = v.duration || v.currentTime; return; } // past the last chapter: the end
    } else v.currentTime = (ms - vCh[cur] > 1500 || cur === 0 ? vCh[cur] : vCh[cur - 1]) / 1000;
    if (v.paused && !v.ended) v.play().catch(() => {});
    else if (v.ended) v.play().catch(() => {});
  }
  function vTick() {
    const v = VE.video, ms = v.currentTime * 1000, dur = (v.duration || (live && live.video && live.video.durationMs / 1000) || 0) * 1000;
    vBars.forEach((b, i) => {
      const a = vCh[i], z = i + 1 < vCh.length ? vCh[i + 1] : dur;
      b.style.width = `${ms >= z ? 100 : ms <= a || z <= a ? 0 : ((ms - a) / (z - a)) * 100}%`;
    });
    const q = vQuiz;
    if (q) {
      if (ms < q.from - 250 && q.state !== 'idle') vQuizHide('idle'); // went back before the question: it asks again
      else if (q.state === 'idle' && ms >= q.from && ms < q.reveal && !v.paused) vAsk();
      else if (q.state === 'picked' && ms >= q.until) vQuizHide('done');
      else if (q.state === 'ask' && ms >= q.reveal + 100) vQuizHide('skipped'); // tapped on past it
    }
    vRaf = requestAnimationFrame(vTick);
  }

  // ---------- the quiz in the video: it stops on the question and waits for the viewer's pick ----------
  // (araştırma/orbited-quiz/PLAN.md) The video never answers for anyone: after the question it lights the right option
  // under "Cevap:". The app stops it on the question (before the options start to blink), lays a tap target over each
  // option the video draws, and on a pick says right or wrong (✓ / ✗, a line, a sound), then plays the video's reveal.
  // Where and when come from the story's own quiz card (the numbers the render drew with) and the video's chapters.
  // Only a video rendered this way takes part: its quiz card has a 2 s gap (QUIZ_WAIT_S in the API's orbitedrender.ts);
  // an older one, which answered the question by itself after 3 s, plays straight through as before.
  const QZ = { x: 80 / 1080, w: 920 / 1080, y0: 820 / 1920, step: 176 / 1920, h: 150 / 1920 };
  function vQuizSetup() {
    vQuiz = null; clearTimeout(vQuizT);
    VE.quiz.hidden = true; VE.opts.textContent = ''; VE.qline.textContent = '';
    vroot.classList.remove('asking');
    try {
      if (!live || !live.data) return;
      const cards = buildCards(live.data);
      const k = cards.findIndex((c) => c.waitAt != null && c.quiz);
      if (k < 0 || cards.length !== vCh.length || k + 1 >= vCh.length) return;
      const c = cards[k], gap = (vCh[k + 1] - vCh[k]) / 1000 - c.dur;
      if (!(gap > 1.5 && gap < 2.6)) return;
      const { opts, correct } = c.quiz;
      if (!Array.isArray(opts) || correct < 0 || correct >= opts.length) return;
      const at = vCh[k] + (c.waitAt - 0.55) * 1000, reveal = vCh[k] + (c.waitAt + gap) * 1000;
      vQuiz = { opts, correct, from: at, reveal, until: reveal + 1600, state: 'idle', pick: -1 };
      opts.forEach((name, i) => {
        const b = document.createElement('button');
        b.type = 'button'; b.className = 'wv-opt'; b.dataset.i = String(i);
        b.style.cssText = `left:${QZ.x * 100}%;top:${(QZ.y0 + i * QZ.step) * 100}%;width:${QZ.w * 100}%;height:${QZ.h * 100}%`;
        b.setAttribute('aria-label', `${'ABCD'[i]}: ${name}`);
        b.appendChild(document.createElement('b')).setAttribute('aria-hidden', 'true');
        b.addEventListener('pointerup', (e) => e.stopPropagation());
        b.onclick = (e) => { e.stopPropagation(); vPick(i); };
        VE.opts.appendChild(b);
      });
    } catch { vQuiz = null; }
  }
  function vAsk() {
    const q = vQuiz, v = VE.video;
    q.state = 'ask'; q.pick = -1;
    v.pause();
    try { v.currentTime = q.from / 1000; } catch {}
    VE.opts.querySelectorAll('.wv-opt').forEach((b) => { b.className = 'wv-opt'; b.disabled = false; });
    VE.qline.textContent = '';
    VE.quiz.hidden = false;
    vroot.classList.add('asking');
  }
  function vPick(i) {
    const q = vQuiz;
    if (!q || q.state !== 'ask') return;
    q.state = 'picked'; q.pick = i;
    const right = i === q.correct;
    VE.opts.querySelectorAll('.wv-opt').forEach((b, j) => { b.disabled = true; if (j === i) b.classList.add(right ? 'right' : 'wrong'); });
    VE.qline.textContent = right ? X.gotIt : X.wrong(q.opts[i]);
    if (!vMuted) { try { Music.fxNow(right ? 'good' : 'bad'); } catch {} }
    clearTimeout(vQuizT);
    vQuizT = setTimeout(() => {
      if (!vOpen || vQuiz !== q || q.state !== 'picked') return;
      const v = VE.video;
      try { v.currentTime = q.reveal / 1000; } catch {}
      v.play().catch(() => {});
    }, 1100);
  }
  function vQuizHide(state) {
    if (!vQuiz) return;
    clearTimeout(vQuizT);
    vQuiz.state = state;
    VE.quiz.hidden = true;
    vroot.classList.remove('asking');
  }
  function vKey(e) {
    if (!vOpen) return;
    e.stopImmediatePropagation();
    if (e.key === 'Escape') { e.preventDefault(); return closeVideo(); }
    if (e.key === 'Tab') {
      e.preventDefault();
      const els = [...vroot.querySelectorAll('button')].filter((b) => b.getClientRects().length);
      if (!els.length) return;
      const i = els.indexOf(document.activeElement), n = els.length;
      return els[i < 0 ? (e.shiftKey ? n - 1 : 0) : (i + (e.shiftKey ? -1 : 1) + n) % n].focus({ preventScroll: true });
    }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (vQuiz && vQuiz.state === 'ask') {
      const k = e.key.toLowerCase(), i = '1234'.includes(k) ? '1234'.indexOf(k) : 'abcd'.includes(k) && k.length === 1 ? 'abcd'.indexOf(k) : -1;
      if (i >= 0 && i < vQuiz.opts.length) { e.preventDefault(); return vPick(i); }
      if (e.key === ' ') { e.preventDefault(); return; }
    }
    if (e.key === 'ArrowRight') { e.preventDefault(); vGo(1); }
    else if (e.key === 'ArrowLeft') { e.preventDefault(); vGo(-1); }
    else if (e.key === ' ' && document.activeElement?.tagName !== 'BUTTON') { e.preventDefault(); vToggle(); }
    else if (e.key === 'm' || e.key === 'M') vMute();
  }
  /** The file can't be played: a newer render that replaced it while it played goes on from the same moment; else back to
   *  the in-app story if the API sent the numbers, else the entry goes away. */
  function vFailed() {
    if (!vOpen) return;
    const v = VE.video;
    if (live && live.video && live.src && live.src !== vSrc) {
      const at = v.currentTime || 0;
      vSrc = live.src;
      v.src = vSrc;
      try { v.currentTime = at; } catch {}
      v.play().catch(() => {});
      return;
    }
    const data = !!(live && live.data);
    if (live) { live.video = null; live.src = ''; }
    closeVideo();
    if (data) openStory(); else show(); // nothing left to play: the card or icon goes (no dead button)
  }
  function openVideo() {
    if (!live || !live.video || !live.src || vOpen || isOpen) return;
    vBuild();
    const v = VE.video, info = live.video;
    vCh = [...new Set((Array.isArray(info.chapters) ? info.chapters : []).map(Number).filter((n) => Number.isFinite(n) && n >= 0).map(Math.round))].sort((a, b) => a - b);
    if (!vCh.length || vCh[0] > 0) vCh.unshift(0);
    VE.bars.innerHTML = vCh.map(() => '<div class="wr-bar"><i></i></div>').join('');
    vBars = [...VE.bars.querySelectorAll('i')];
    vQuizSetup();
    VE.saveI.hidden = !info.posterUrl;
    vNote('');
    vStarted = false;
    v.muted = vMuted;
    vSrc = live.src;
    v.src = vSrc;
    vOpener = document.activeElement;
    vroot.hidden = false; vOpen = true;
    vSync();
    v.play().catch(() => {}); // the click that opened it is the gesture; if it is refused, the big Play button is there
    cancelAnimationFrame(vRaf); vRaf = requestAnimationFrame(vTick);
    vroot.focus({ preventScroll: true });
  }
  function closeVideo() {
    if (!vOpen) return;
    vOpen = false; cancelAnimationFrame(vRaf); clearTimeout(vNoteT);
    vQuizHide('idle'); vQuiz = null;
    try { VE.video.pause(); VE.video.removeAttribute('src'); VE.video.load(); } catch {}
    vroot.hidden = true;
    if (justWatched) { justWatched = false; if (live) handOver(); else show(); return; }
    if (vOpener && vOpener.isConnected && vOpener !== document.body) vOpener.focus({ preventScroll: true });
    else (icon || card?.querySelector('.orb-in'))?.focus({ preventScroll: true });
  }
  /** Card or icon pressed: the live story from the API when it sent one (Spotify Wrapped's way), else the video, else the
   *  story this app shipped with. */
  function open() { if (live && live.story && live.data) openRemote(); else if (live && live.video) openVideo(); else openStory(); }
  const closeAny = () => (vOpen ? closeVideo() : rOpen ? closeRemote() : close());

  // ---------- the live story from the API (the API's orbitedstory.ts) ----------
  // The story plays in a sandboxed frame from our API, like Spotify Wrapped: it reacts to the user (the quiz waits for a
  // pick) while its look, sounds and questions change with an API deploy, no app release. The frame reaches nothing of
  // this page (no same-origin; the native handlers answer only the app's own page); it gets the numbers by message and
  // says loaded / ready / watched / close. If it isn't up in time (offline, an older API), the video or the bundled story
  // plays instead.
  const STORY_ORIGINS = new Set(['https://api.orbiterm.dev', 'https://api-staging.orbiterm.dev', 'http://127.0.0.1:4800', 'http://localhost:4800']);
  function storyUrl(s) {
    try { const u = new URL(s && s.url); return STORY_ORIGINS.has(u.origin) && u.pathname === '/orbited/story/play.html' ? u.href : ''; } catch { return ''; }
  }
  let rroot = null, rFrame = null, rOpen = false, rReady = false, rT = 0, rOpener = null, rSend = null;
  function openRemote() {
    if (rOpen || isOpen || vOpen || !live || !live.story || !live.data) return;
    const season = live.season, data = live.data;
    rOpener = document.activeElement;
    rroot = document.createElement('div');
    rroot.className = 'wr-remote';
    rroot.setAttribute('role', 'dialog');
    rroot.setAttribute('aria-modal', 'true');
    rroot.setAttribute('aria-label', 'Orbited');
    const f = rFrame = document.createElement('iframe');
    f.setAttribute('sandbox', 'allow-scripts');
    f.setAttribute('allow', 'autoplay');
    f.setAttribute('referrerpolicy', 'no-referrer');
    f.title = 'Orbited';
    rSend = () => { try { f.contentWindow.postMessage({ orbited: 1, type: 'data', season, data }, '*'); } catch {} };
    f.addEventListener('load', rSend);
    f.src = live.story;
    rroot.appendChild(f);
    document.body.appendChild(rroot);
    rOpen = true; rReady = false;
    clearTimeout(rT);
    rT = setTimeout(() => { if (rOpen && !rReady) remoteFailed(); }, 10000);
  }
  addEventListener('message', (e) => {
    if (!rOpen || !rFrame || e.source !== rFrame.contentWindow) return;
    const m = e.data;
    if (!m || m.orbited !== 1) return;
    if (m.type === 'loaded') rSend?.();
    else if (m.type === 'ready') { rReady = true; clearTimeout(rT); try { rFrame.focus(); } catch {} }
    else if (m.type === 'watched') { if (live && live.video && !live.srcVersion) live.srcVersion = Number(live.video.version) || 0; markWatched(); }
    else if (m.type === 'close') closeRemote();
    else if (m.type === 'failed') remoteFailed();
  });
  addEventListener('keydown', (e) => { if (rOpen && e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); closeRemote(); } }, true);
  function dropRemote() { rOpen = false; rReady = false; clearTimeout(rT); rroot?.remove(); rroot = null; rFrame = null; rSend = null; }
  function closeRemote() {
    if (!rOpen) return;
    dropRemote();
    if (justWatched) { justWatched = false; if (live) handOver(); else show(); return; }
    if (rOpener && rOpener.isConnected && rOpener !== document.body) rOpener.focus({ preventScroll: true });
    else (icon || card?.querySelector('.orb-in'))?.focus({ preventScroll: true });
  }
  function remoteFailed() {
    if (!rOpen) return;
    dropRemote();
    if (live) live.story = '';
    if (live && (live.video ? live.src : live.data)) open(); else show();
  }

  // ---------- the entry: a card on the dashboard until the story was watched once, then an icon on the activity bar ----------
  // Nothing opens by itself. "Watched" = the start screen's button was pressed (markWatched); it is kept on this device
  // (localStorage, per season) and on the account (POST v1/wrapped/watched; `watched` in GET v1/wrapped).
  // A send (the admin's "Gönder" / "Tekrar gönder") has its own time (sentAt): watching belongs to that send, so a resend shows the card again.
  const seenKey = (season, sent) => `orbited.opened.${season || ''}${sent ? `.s${sent}` : ''}`;
  let seq = 0, card = null, icon = null, justWatched = false, announced = '', liveEl = null;
  const local = (k) => { try { return localStorage.getItem(k) === '1'; } catch { return false; } };
  const keep = (k) => { try { localStorage.setItem(k, '1'); } catch {} };
  // Before the rename the key was wrapped.opened.<season> (a tester whose story opened by itself): that counts too.
  // The entry shows once there is something to play: a downloaded video (it always wins when the API sent one) or, with no
  // video, the numbers for the in-app story.
  const entry = () => !!live && ((!!live.story && !!live.data) || (live.video ? !!live.src : !!live.data));
  // With a video, "watched" belongs to the version of the file that is ready (live.srcVersion): a re-rendered video (higher
  // version) is unwatched again once it is ready. Only the interactive-story fallback (no video) uses the season keys.
  const verKey = (season, v, sent) => `orbited.opened.${season || ''}.v${v}${sent ? `.s${sent}` : ''}`;
  const watched = () => {
    if (!live) return false;
    if (live.video) {
      const v = live.srcVersion || 0;
      return live.watchedVersion >= v || local(verKey(live.season, v, live.sentAt));
    }
    return live.watched === true || local(seenKey(live.season, live.sentAt)) || (!live.sentAt && local(`wrapped.opened.${live.season || ''}`));
  };

  const PLAY = '<svg viewBox="0 0 9 10" aria-hidden="true"><path d="M1.2.5 8.3 4.6a.46.46 0 0 1 0 .8L1.2 9.5A.47.47 0 0 1 .5 9.1V.9a.47.47 0 0 1 .7-.4z"/></svg>';
  let uid = 0;

  // The sun low in the corner, the orbit round it, you on the orbit. 328 x 114 units = the card at its usual size
  // (20.5rem x 7.125rem); it keeps its right edge and its height, so a narrower card only loses sky on the left.
  function art() {
    const n = ++uid;
    const stars = [[18, 14, 0.5, 0.2], [64, 9, 0.6, 0.28], [112, 20, 0.5, 0.18], [150, 10, 0.7, 0.4], [176, 30, 0.5, 0.28], [208, 12, 0.8, 0.55], [232, 34, 0.5, 0.35], [258, 8, 0.6, 0.5], [284, 22, 0.5, 0.3], [312, 10, 0.7, 0.45], [196, 52, 0.5, 0.3], [222, 104, 0.5, 0.25], [170, 100, 0.5, 0.2], [44, 104, 0.5, 0.14]]
      .map(([x, y, r, o]) => `<circle class="star" cx="${x}" cy="${y}" r="${r}" opacity="${o}"/>`).join('');
    const you = (side) => `<g class="orb-you ${side}"><path d="M0 1.7-24 0 0-1.7z" fill="url(#orb-tail-${n})" opacity="0.9"/><circle class="glow" r="4.6"/><circle class="head" r="2.1"/></g>`;
    return `<span class="orb-art" aria-hidden="true"><svg viewBox="0 0 328 114" focusable="false">
      <defs>
        <radialGradient id="orb-sun-${n}" cx="0.34" cy="0.26" r="0.86"><stop class="s0" offset="0"/><stop class="s1" offset="0.26"/><stop class="s2" offset="0.6"/><stop class="s3" offset="1"/></radialGradient>
        <radialGradient id="orb-bloom-${n}"><stop class="b0" offset="0.5"/><stop class="b1" offset="1"/></radialGradient>
        <linearGradient id="orb-tail-${n}" x1="1" x2="0"><stop class="t0" offset="0"/><stop class="t1" offset="1"/></linearGradient>
        <clipPath id="orb-clip-${n}"><circle cx="306" cy="84" r="64"/></clipPath>
      </defs>
      ${stars}
      <circle class="rise" cx="306" cy="84" r="112" fill="url(#orb-bloom-${n})"/>
      <g transform="rotate(14 306 84)"><ellipse class="ring" cx="306" cy="84" rx="104" ry="27"/>${you('back')}</g>
      <g class="rise">
        <circle class="sun" cx="306" cy="84" r="64" fill="url(#orb-sun-${n})"/>
        <g clip-path="url(#orb-clip-${n})"><path class="band" d="M236 62q40-9 100-2v9q-60-7-100 2z"/><path class="band" d="M236 86q44-8 100-1v6q-56-7-100 1z"/><path class="band" d="M240 104q40-6 96 0v5q-56-6-96 0z"/></g>
        <path class="rim" d="M246.5 60.5A64 64 0 0 1 300 20.3"/>
      </g>
      <g transform="rotate(14 306 84)"><path class="ring front" d="M202 84a104 27 0 1 0 208 0"/><path class="ring over" d="M202 84a104 27 0 1 0 208 0" clip-path="url(#orb-clip-${n})"/>${you('front')}</g>
    </svg></span>`;
  }
  // The same picture in 2rem, for the one-line card.
  function mini() {
    const n = ++uid;
    return `<svg class="orb-mini orb-art-s" viewBox="0 0 32 32" aria-hidden="true" focusable="false"><defs><radialGradient id="orb-sun-${n}" cx="0.34" cy="0.26" r="0.86"><stop class="s0" offset="0"/><stop class="s1" offset="0.26"/><stop class="s2" offset="0.6"/><stop class="s3" offset="1"/></radialGradient></defs>
      <g transform="rotate(-20 16 16)"><ellipse class="ring" cx="16" cy="16" rx="14.5" ry="5"/></g><circle cx="16" cy="16" r="8.2" fill="url(#orb-sun-${n})"/>
      <g transform="rotate(-20 16 16)"><path class="ring front" d="M1.5 16a14.5 5 0 1 0 29 0"/><circle class="head" cx="6.4" cy="19.6" r="1.9"/></g></svg>`;
  }

  const words = (season) => I18N.html('orbited.card.ready', { season });
  /** "10 cards · 2 min", worked out from the cards this account really has. */
  function subline() {
    if (live.video) {
      const n = Array.isArray(live.video.chapters) ? live.video.chapters.length : 0, ms = Number(live.video.durationMs) || 0;
      return n && ms ? I18N.t('orbited.card.sub', { count: n, min: Math.max(1, Math.ceil(ms / 60000)) }) : '';
    }
    let n = 0, sec = 0;
    try { const cs = buildCards(live.data); n = cs.length; sec = cs.reduce((s, c) => s + (c.dur || 0), 0); } catch {}
    return n ? I18N.t('orbited.card.sub', { count: n, min: Math.max(1, Math.ceil(sec / 60)) }) : '';
  }
  const cardHtml = (season) =>
    `<section class="orb-card orb-a orb-run" aria-label="Orbited ${season}"><button type="button" class="orb-in" data-orb="watch">${art()}${mini()}` +
    `<span class="orb-eyebrow">Orbited · ${season}</span><span class="orb-title">${words(season)}</span>` +
    `<span class="orb-row"><span class="orb-cta">${PLAY}${I18N.html('orbited.card.watch')}</span><span class="orb-sub">${subline()}</span></span></button></section>`;
  const ICON_LAP = '<svg class="orb-icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12.2" r="5.5"/><path d="M5.2 12.34A10.4 4-30 0 0 2.99 17.4 10.4 4-30 0 0 21.01 7 10.4 4-30 0 0 15.52 6.38"/><circle class="you" r="2" transform="translate(21.01 7)"/></svg>';
  const iconHtml = (season) =>
    `<button type="button" id="orbited-open" class="vs-ab orb-ab" title="${I18N.html('orbited.icon.title', { season })}" aria-label="${I18N.html('orbited.icon.label', { season })}">${ICON_LAP}</button>`;

  const stillMotion = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
  /** The card's place: right under research.feed. Not there: above note; neither in the column: first in it; the whole
   *  column hidden: on the map's corner. Also the icon's place: right under the bell. */
  function place() {
    if (card && card.isConnected !== undefined) {
      const right = document.getElementById('right'), app = document.getElementById('app');
      const shown = (id) => { const p = document.getElementById(id); return p && p.parentElement === right && !p.classList.contains('pl-hidden') ? p : null; };
      if (right && app) {
        if (app.classList.contains('no-right')) { const mw = document.getElementById('mapwrap'); if (mw && card.parentElement !== mw) mw.appendChild(card); }
        else {
          const research = shown('p-research'), notes = shown('p-notes');
          if (research) { if (research.nextElementSibling !== card) research.after(card); }
          else if (notes) { const at = notes.previousElementSibling?.classList.contains('pl-sash') ? notes.previousElementSibling : notes; if (at.previousElementSibling !== card) at.before(card); }
          else if (right.firstElementChild !== card) right.prepend(card);
        }
      }
    }
    if (icon) {
      const bell = document.querySelector('#activity [data-view=notifications]');
      if (bell) { if (bell.nextElementSibling !== icon) bell.after(icon); }
      else if (!icon.isConnected) document.querySelector('#activity .vs-ab-foot')?.before(icon);
    }
  }
  function announce(season) {
    if (announced === season) return;
    announced = season;
    if (!liveEl) {
      liveEl = document.createElement('div');
      liveEl.setAttribute('aria-live', 'polite');
      liveEl.style.cssText = 'position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap';
      document.body.appendChild(liveEl);
    }
    liveEl.textContent = '';
    setTimeout(() => { liveEl.textContent = `Your ${season} Orbited is ready`; }, 50);
  }
  function mountCard(arrive) {
    if (card) { card.querySelector('.orb-sub').textContent = subline(); return; }
    const tpl = document.createElement('div');
    tpl.innerHTML = cardHtml(live.season);
    card = tpl.firstElementChild;
    card.querySelector('[data-orb=watch]').addEventListener('click', open);
    if (arrive && !stillMotion()) { card.classList.add('arrive'); card.addEventListener('animationend', (e) => { if (e.target === card) card.classList.remove('arrive'); }); }
    document.body.appendChild(card);
    place();
  }
  function mountIcon() {
    if (icon) return icon;
    const tpl = document.createElement('div');
    tpl.innerHTML = iconHtml(live.season);
    icon = tpl.firstElementChild;
    icon.addEventListener('click', open);
    document.body.appendChild(icon);
    place();
    return icon;
  }
  function unmount() { card?.remove(); icon?.remove(); document.querySelector('.orb-coach')?.remove(); card = icon = null; }

  // The first time the story closes: the card's light flies to the bar, the icon lights up, one line says where it went.
  function coach(btn) {
    document.querySelector('.orb-coach')?.remove();
    const c = document.createElement('div');
    c.className = 'orb-coach';
    c.setAttribute('role', 'status');
    c.innerHTML = '<b>Your Orbited</b> is here now. Watch it again any time.';
    document.body.appendChild(c);
    const r = btn.getBoundingClientRect();
    c.style.left = `${Math.round(r.right + 12)}px`;
    c.style.top = `${Math.round(r.top + r.height / 2 - c.offsetHeight / 2)}px`;
    const bye = () => { if (!c.isConnected) return; c.classList.add('bye'); setTimeout(() => c.remove(), 220); };
    setTimeout(bye, 6000);
    return bye;
  }
  function fresh(btn) {
    btn.classList.add('fresh');
    const bye = coach(btn);
    const calm = () => { btn.classList.remove('fresh', 'land'); bye(); ['pointerenter', 'focus', 'click'].forEach((e) => btn.removeEventListener(e, calm)); };
    ['pointerenter', 'focus', 'click'].forEach((e) => btn.addEventListener(e, calm));
    setTimeout(calm, 20000);
  }
  function handOver() {
    const c = card, btn = mountIcon();
    btn.hidden = false;
    const focusIt = () => btn.focus({ preventScroll: true });
    const onScreen = c && c.isConnected && c.offsetParent !== null;
    if (!c || !onScreen) { c?.remove(); card = null; focusIt(); return fresh(btn); }
    const head = c.querySelector('.orb-you.front .head') || c.querySelector('.orb-mini') || c;
    const a = (c.querySelector('.orb-art')?.offsetParent ? head : c).getBoundingClientRect();
    card = null;
    c.classList.remove('arrive');
    if (stillMotion()) { c.remove(); focusIt(); return fresh(btn); }
    c.classList.add('leave');
    c.addEventListener('animationend', (e) => e.target === c && c.remove());
    setTimeout(() => c.remove(), 900);
    btn.style.visibility = 'hidden';
    const b = btn.getBoundingClientRect();
    const from = [a.left + a.width / 2, a.top + a.height / 2], to = [b.left + b.width / 2, b.top + b.height / 2];
    // an arc: it leaves upward, then falls to the bar; four fainter lights follow it, a comet's tail
    const mid = [from[0] + (to[0] - from[0]) * 0.45, Math.min(from[1], to[1]) - 70];
    const at = ([x, y], k) => `translate(${x}px, ${y}px) scale(${k})`;
    const fly = (i) => {
      const dot = document.createElement('i');
      dot.className = 'orb-fly';
      document.body.appendChild(dot);
      const k = 1 - i * 0.17, o = 1 - i * 0.2;
      return dot.animate([{ transform: at(from, 0.6 * k), opacity: 0 }, { transform: at(from, 1.3 * k), opacity: o, offset: 0.12 }, { transform: at(mid, 1.15 * k), opacity: o, offset: 0.55 }, { transform: at(to, 0.7 * k), opacity: o }],
        { duration: 760, delay: i * 34, easing: 'cubic-bezier(0.45, 0, 0.2, 1)', fill: 'backwards' }).finished.then(() => dot.remove(), () => dot.remove());
    };
    const lead = fly(0);
    for (let i = 1; i < 5; i++) fly(i);
    lead.then(() => { btn.style.visibility = ''; btn.classList.add('land'); focusIt(); fresh(btn); });
  }

  /** No Orbited: neither. Not watched: the card. Watched: the icon. */
  function show(announceIt, arrive) {
    if (!live || !entry()) return unmount();
    if (watched()) { card?.remove(); card = null; mountIcon(); place(); return; }
    icon?.remove(); icon = null;
    mountCard(arrive);
    if (announceIt) announce(live.season);
  }
  /** The story's start button was pressed: from now on it is watched (here at once, on the account if the API knows how). */
  function markWatched() {
    if (!live || watched()) return;
    if (live.video) {
      const v = live.srcVersion || 0;
      keep(verKey(live.season, v, live.sentAt)); live.watchedVersion = Math.max(live.watchedVersion || 0, v); justWatched = true;
      tell(live.season, v);
    } else {
      keep(seenKey(live.season, live.sentAt)); live.watched = true; justWatched = true;
      tell(live.season);
    }
  }
  // The account is told; a call that didn't go through (offline, an error) is sent again at this page's next check, while
  // the API still says not watched and the account is the same one (an `account` event forgets it).
  let unsent = null; // { season, version? }
  function tell(season, version) {
    const body = version ? { season, version } : { season };
    const mine = unsent = { ...body, sentAt: live?.sentAt || 0 };
    try {
      Promise.resolve(window.Social?.call?.('POST', 'v1/wrapped/watched', body))
        .then((r) => { if (r && !r.error && unsent === mine) unsent = null; }, () => {});
    } catch {}
  }

  /** Asks the API whether Orbited is live and has your numbers; shows the card or the icon (never opens the story). Any error,
   *  a 404 from an older API included, means "not live", silently. */
  let shownOnce = false;
  async function check(announceIt) {
    const my = ++seq;
    let r = null;
    try { r = window.Social && Social.call ? await Social.call('GET', 'v1/wrapped') : null; } catch { r = null; }
    if (my !== seq) return;
    const obj = (x) => !!x && typeof x === 'object';
    const ok = !!r && !r.error && r.live === true && (obj(r.data) || obj(r.video));
    const was = live;
    let video = ok && obj(r.video) ? r.video : null;
    let vid = null;
    // A video: the app downloads it (or already has it); the answer says where it stands. An app that can't (an older one, a
    // plain browser) leaves the in-app story as it was.
    if (video) {
      vid = await nativeSync(String(r.season || ''), video);
      if (my !== seq) return;
      if (!vid || vid.state === 'none' || (vid.state === 'failed' && vid.error === 'bad_video')) { video = null; vid = null; }
    }
    live = ok ? { season: String(r.season || ''), data: obj(r.data) ? r.data : null, watched: r.watched === true, sentAt: ok ? Date.parse(r.sentAt) || 0 : 0, video, src: '', srcVersion: 0, watchedVersion: 0, story: storyUrl(r.story) } : null;
    const same = !!live && !!was && was.season === live.season;
    // A new send (another sentAt) starts unwatched: nothing carries over from before it.
    const sameSend = same && was.sentAt === live.sentAt;
    if (live && unsent && unsent.season === live.season && unsent.sentAt !== live.sentAt) unsent = null;
    if (live && video) {
      const vn = (x) => Number(x) || 0;
      if (vid && vid.state === 'ready' && vid.src) { live.src = vid.src; live.srcVersion = vn(vid.version != null ? vid.version : video.version); }
      // the file from before stays playable while a newer render downloads
      else if (same && was.video) { live.src = was.src; live.srcVersion = was.srcVersion; }
      live.watchedVersion = Math.max(sameSend ? vn(was.watchedVersion) : 0, vn(r.watchedVersion), r.watched === true ? vn(video.version) : 0);
    }
    if (live && !video && sameSend && was.watched) live.watched = true;
    if (live && unsent && unsent.season === live.season) {
      const srv = Math.max(Number(r.watchedVersion) || 0, r.watched === true && video ? Number(video.version) || 0 : 0);
      const done = unsent.version ? srv >= unsent.version : r.watched === true;
      if (done) unsent = null; else tell(unsent.season, unsent.version);
    }
    // The story or video is open and was just watched: the hand-over at its close shows what is right then.
    if ((isOpen || vOpen || rOpen) && justWatched) return;
    if (live && was && was.season !== live.season) unmount();
    show(announceIt, !shownOnce);
    if (live && entry()) shownOnce = true;
  }
  /** The native side's `orbited` sync: download in the background, answer { state, src?, version?, got?, total? }; null if the app can't. */
  async function nativeSync(season, video) {
    const h = bridge();
    if (!h || !season) return null;
    try { const a = await h.postMessage({ type: 'orbited', op: 'sync', season, video }); return a && typeof a === 'object' ? a : null; } catch { return null; }
  }
  // The native side tells every change (the download finishing is what makes the card appear), `{ season, state, … }` on
  // both platforms; another season's news is not this one's.
  addEventListener('orbited', (e) => {
    const d = (e && e.detail) || {};
    if (!live || !live.video || (d.season != null && String(d.season) !== live.season)) return;
    if (d.state === 'ready' && d.src) { const first = !live.src; live.src = d.src; live.srcVersion = Number(d.version != null ? d.version : live.video.version) || 0; if (!(vOpen && justWatched)) show(first, first); }
    else if (d.state === 'none') { live.src = ''; if (!vOpen) show(); }
  });
  function boot() {
    window.Social?.on?.((ev) => {
      if (ev.type === 'wrapped_live') check(true);
      else if (ev.type === 'hello') check(false);
      else if (ev.type === 'account') { unsent = null; check(false); }
    });
    setTimeout(() => check(false), 2500);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', boot); else boot();

  return { open, close: closeAny, check, place, isOpen: () => isOpen || vOpen || rOpen, musicReady: () => Music.preload() };
})();
