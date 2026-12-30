//! What your progress brings: the level-up and rank-up takeover, the reveal of new badges, the flames along the edges when your
//! card catches fire, the daily bonus strip (messages.js `progress`, `play`, `ignite`, `showTakeover`, `showReveal`).

use crate::MomentEvent;
use crate::model::{Card, FIRE_MS, Moments};
use crate::world::{int, text};
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_cloud::xp;
use orbiterm_ui::{online, sound};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Keys do nothing this long when a level-up takes the screen, longer at a new rank.
pub fn lock_ms(rank_up: bool) -> u64 {
    if rank_up { 3500 } else { 2500 }
}

/// How long keys wait at a badge's reveal (and after a key brought its burst forward) before they count again.
pub const KEY_GUARD: u64 = 250;
/// The title decrypts from here on, and lands here: the sound, and from then on the reading time.
pub const DECRYPT_MS: u64 = 380;
pub const LAND_MS: u64 = 940;
/// A level-up glitches away in this long, a reveal fades in this long.
pub const OUT_MS: u64 = 500;
pub const FADE_MS: u64 = 450;
/// The flames wait for the app to have opened.
const BORN_MS: u64 = 3000;
/// About -20 LUFS together: at the recordings' own level a badge out of silence startled people.
const REVEAL_SOUNDS: [(&str, f32); 2] = [("badge-impact", 0.4), ("badge-shine", 0.32)];

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub id: String,
    pub tier: i64,
    /// A founder's number in the first thousand.
    pub no: Option<i64>,
}

/// The badges waiting for their reveal.
#[derive(Clone, Debug, Default)]
struct Waiting {
    list: Vec<Badge>,
    /// Every one of them came quietly (a sign-in that counted what was done before): a note says so.
    quiet: bool,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Level { from: i64, to: i64, rank_up: bool, read_ms: u64 },
    /// `left` more come after it. `cont`: straight on from the one before, the screen staying dark.
    Reveal { badge: Badge, quiet: bool, left: usize, cont: bool, grand: bool },
}

#[derive(Clone, Debug)]
pub struct Takeover {
    pub kind: Kind,
    pub t0: Instant,
    /// When the badge showed: at the burst, or as soon as a key brought it forward (`fast`: its words come at once too).
    pub landed: Option<Instant>,
    pub fast: bool,
    /// A key or a click ends it now.
    pub free: bool,
    pub out: Option<Instant>,
    pub seed: u64,
    seq: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Flames {
    pub t0: Instant,
    pub hot: bool,
}

#[derive(Default)]
pub struct Progress {
    seen_level: i64,
    fire_day: String,
    /// The level-up waiting to play: the highest level, the one before, whether the rank changed.
    pending: Option<(i64, i64, bool)>,
    waiting: Option<Waiting>,
    fire_pending: Option<bool>,
    pub takeover: Option<Takeover>,
    /// The reveal before this one, fading away on top of it.
    pub leaving: Option<Takeover>,
    pub flames: Option<Flames>,
    focused: bool,
    seq: u64,
    born: Option<Instant>,
}

impl Progress {
    pub fn load(&mut self) {
        self.seen_level = prefs::get("xpLevel").and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
        self.fire_day = prefs::get("fireDay").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
        self.born = Some(Instant::now());
    }

    pub fn idle(&self) -> bool {
        self.takeover.is_none() && self.pending.is_none() && self.waiting.is_none()
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// The burst of a reveal, in milliseconds from its start.
pub fn impact_ms() -> u64 {
    (sound::moment("badge-impact") * 1000.0) as u64
}

/// How grand a badge is, for the order of several, the grandest last.
fn score(b: &Badge) -> i64 {
    (if b.id.starts_with("service-") { 20 } else { 0 }) + (if crate::badges().grand(&b.id, b.tier) { 10 } else { 0 }) + b.tier
}

/// Each badge once, at its highest tier.
fn merge(into: &mut Vec<Badge>, b: Badge) {
    match into.iter_mut().find(|x| x.id == b.id) {
        Some(x) if x.tier >= b.tier => {}
        Some(x) => *x = b,
        None => into.push(b),
    }
}

impl Moments {
    /// Something `ms` later, unless this was dropped by then.
    pub(crate) fn later(&self, ms: u64, cx: &mut Context<Self>, f: impl FnOnce(&mut Moments, &mut Context<Self>) + 'static) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            let _ = this.update(cx, f);
        })
        .detach();
    }

    /// The same for the takeover on screen: nothing once it is on its way out, or another one is up.
    fn in_takeover(&self, ms: u64, cx: &mut Context<Self>, f: impl FnOnce(&mut Moments, &mut Context<Self>) + 'static) {
        let seq = self.progress.seq;
        self.later(ms, cx, move |m, cx| {
            if m.progress.seq == seq && m.progress.takeover.as_ref().is_some_and(|t| t.out.is_none()) {
                f(m, cx);
            }
        });
    }

    /// An `xp` event: a level you hadn't seen (never for the level you start with), a first fire of the day, a daily bonus.
    pub(crate) fn progress_event(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let x = &ev["xp"];
        let level = int(x, "level");
        if level > 0 {
            if self.progress.seen_level > 0 && level > self.progress.seen_level {
                let from = self.progress.pending.map_or(self.progress.seen_level, |p| p.1);
                self.progress.pending = Some((level, from, xp::rank(level).name() != xp::rank(from).name()));
                self.play(cx);
            }
            if level != self.progress.seen_level {
                self.progress.seen_level = level;
                prefs::set("xpLevel", level.to_string());
            }
        }
        if int(x, "fire") >= 1 && self.progress.fire_day != today() {
            self.progress.fire_day = today();
            prefs::set("fireDay", self.progress.fire_day.clone());
            self.progress.fire_pending = Some(int(x, "fire") == 2);
            self.ignite(cx);
        }
        let gained = int(ev, "gained");
        if text(ev, "reason") == "daily" && gained > 0 && !self.world.dnd() {
            let strip = Card::Xp { gained, level };
            if self.progress.takeover.is_some() || !matches!(self.up(), None | Some(Card::Fired)) {
                self.enqueue(strip);
            } else {
                self.show(strip, cx);
            }
        }
    }

    /// The staging preview of the flames: tier 2 is the hottest, blue.
    pub fn fire_test(&mut self, tier: i64, cx: &mut Context<Self>) {
        self.progress.fire_pending = Some(tier == 2);
        self.ignite(cx);
    }

    /// The app is in front (or not): what waited for it plays.
    pub fn set_focus(&mut self, on: bool, cx: &mut Context<Self>) {
        self.progress.focused = on;
        if on && !self.progress.idle() {
            self.later(350, cx, |m, cx| m.play(cx));
        }
    }

    /// The flames wait for a takeover, do not disturb and the app's first three seconds.
    pub(crate) fn ignite(&mut self, cx: &mut Context<Self>) {
        let Some(hot) = self.progress.fire_pending else { return };
        if self.progress.flames.is_some() || self.progress.takeover.is_some() || self.world.dnd() {
            return;
        }
        let age = self.progress.born.map_or(BORN_MS, |b| b.elapsed().as_millis() as u64);
        if age < BORN_MS {
            return self.later(BORN_MS - age, cx, |m, cx| m.ignite(cx));
        }
        self.progress.fire_pending = None;
        self.progress.flames = Some(Flames { t0: Instant::now(), hot });
        cx.emit(MomentEvent::Flames { on: true });
        // A message or a request on screen keeps its place; the notice comes right after it.
        let card = Card::Fire { hot };
        if matches!(self.up(), None | Some(Card::Xp { .. } | Card::Fired)) {
            self.show(card, cx);
        } else {
            self.enqueue_front(card);
        }
        orbiterm_ui::sound::play("fire");
        cx.notify();
        self.later(FIRE_MS, cx, |m, cx| {
            m.progress.flames = None;
            cx.emit(MomentEvent::Flames { on: false });
            cx.notify();
            m.later(600, cx, |m, cx| m.play(cx));
        });
    }

    /// A level-up first, then the badges it may have brought.
    pub(crate) fn play(&mut self, cx: &mut Context<Self>) {
        let p = &self.progress;
        if (p.pending.is_none() && p.waiting.is_none()) || p.takeover.is_some() || p.flames.is_some() || !p.focused || self.world.dnd() {
            return;
        }
        match self.progress.pending.take() {
            Some((to, from, rank_up)) => self.begin_level(from, to, rank_up, cx),
            None => self.reveal_next(false, cx),
        }
    }

    fn begin(&mut self, kind: Kind, lock_ms: u64, cx: &mut Context<Self>) {
        self.progress.seq += 1;
        let seq = self.progress.seq;
        let seed = crate::now_ms() as u64 ^ (seq << 20);
        self.progress.takeover = Some(Takeover { kind, t0: Instant::now(), landed: None, fast: false, free: false, out: None, seed, seq });
        // Straight on from a badge that is fading away, its window is still there.
        if self.progress.leaving.is_none() {
            cx.emit(MomentEvent::Takeover { on: true });
        }
        cx.emit(MomentEvent::Lock { ms: lock_ms });
        cx.notify();
    }

    fn set_free(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = self.progress.takeover.as_mut() {
            t.free = true;
        }
        cx.emit(MomentEvent::Lock { ms: 0 });
        cx.notify();
    }

    /// The takeover of a level: it stays for the time its words take to read (3 s and 60 ms a letter, at most 10 s).
    pub(crate) fn begin_level(&mut self, from: i64, to: i64, rank_up: bool, cx: &mut Context<Self>) {
        let lines = crate::fanfare::level_lines(from, to, rank_up, &self.world.me.handle);
        let read_ms = (3000 + 60 * lines.chars() as u64).min(10_000);
        self.begin(Kind::Level { from, to, rank_up, read_ms }, lock_ms(rank_up), cx);
        orbiterm_ui::sound::play("glitch");
        self.in_takeover(LAND_MS, cx, move |_, _| orbiterm_ui::sound::play(if rank_up { "rankup" } else { "levelup" }));
        self.in_takeover(lock_ms(rank_up), cx, |m, cx| m.set_free(cx));
        self.in_takeover(LAND_MS + read_ms, cx, |m, cx| m.go_out(cx));
    }

    /// A key or a click once the lock is over: out now instead of waiting. Before a badge's burst it brings the burst forward.
    pub fn skip(&mut self, cx: &mut Context<Self>) {
        let Some(t) = &self.progress.takeover else { return };
        if matches!(t.kind, Kind::Reveal { .. }) && t.landed.is_none() {
            self.land(true, cx);
        } else if t.free {
            self.go_out(cx);
        }
    }

    fn go_out(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.progress.takeover.as_mut().filter(|t| t.out.is_none()) else { return };
        t.out = Some(Instant::now());
        let (seq, reveal) = (t.seq, matches!(t.kind, Kind::Reveal { .. }));
        cx.notify();
        // Another badge waiting: it starts at once under this one, the screen never going back to the app.
        if reveal && self.progress.waiting.is_some() && self.progress.focused && !self.world.dnd() {
            self.progress.leaving = self.progress.takeover.take();
            self.reveal_next(true, cx);
            return self.later(FADE_MS, cx, |m, cx| {
                m.progress.leaving = None;
                cx.notify();
            });
        }
        self.later(if reveal { FADE_MS } else { OUT_MS }, cx, move |m, cx| {
            if m.progress.takeover.as_ref().is_some_and(|t| t.seq == seq) {
                m.end_takeover(cx);
            }
        });
    }

    fn end_takeover(&mut self, cx: &mut Context<Self>) {
        self.progress.takeover = None;
        self.progress.leaving = None;
        cx.emit(MomentEvent::Lock { ms: 0 });
        cx.emit(MomentEvent::Takeover { on: false });
        cx.notify();
        // Another level-up or badge waiting plays first; the cards come after the last.
        if self.progress.idle() {
            self.resume(cx);
        }
        self.later(if self.progress.waiting.is_some() { 250 } else { 600 }, cx, |m, cx| m.play(cx));
        self.later(700, cx, |m, cx| m.ignite(cx));
    }

    // ---------- the badges ----------

    /// A `badge` event: they wait for the app to be in front, each at its highest tier.
    pub(crate) fn badge_event(&mut self, list: &Value, quiet: bool, cx: &mut Context<Self>) {
        let mut new: Vec<Badge> = Vec::new();
        for b in list.as_array().into_iter().flatten() {
            let id = text(b, "id");
            let named = (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
            if named && b["tier"].is_u64() {
                merge(&mut new, Badge { id: id.into(), tier: int(b, "tier"), no: Some(int(b, "no")).filter(|n| *n > 0) });
            }
        }
        if new.is_empty() {
            return;
        }
        let w = self.progress.waiting.get_or_insert(Waiting { quiet: true, ..Default::default() });
        w.quiet &= quiet;
        for b in new {
            merge(&mut w.list, b);
        }
        // Names and pictures it doesn't have yet first, so that the reveal shows the badge itself.
        let came: Vec<(String, i64)> = w.list.iter().map(|b| (b.id.clone(), b.tier)).collect();
        let Some(here) = crate::badges().ask(&came, cx) else { return self.play(cx) };
        cx.spawn(async move |this, cx| {
            here.await;
            let _ = this.update(cx, |m, cx| m.play(cx));
        })
        .detach();
    }

    /// A badge's reveal again (the inbox's "Replay animation"): now, even on do not disturb; nothing is awarded. Not over another
    /// one. Founder asks for its number first, as its first reveal showed it.
    pub fn reveal(&mut self, id: &str, tier: i64, _tiers: i64, cx: &mut Context<Self>) {
        if self.progress.takeover.is_some() || id.is_empty() {
            return;
        }
        let badge = Badge { id: id.into(), tier: tier.max(1), no: None };
        if id != "founder" {
            return self.begin_reveal(badge, false, 0, false, cx);
        }
        let ask = online::ask(cx, orbiterm_cloud::badges::mine);
        cx.spawn(async move |this, cx| {
            let mine = ask.await.unwrap_or_default();
            let no = mine["badges"].as_array().into_iter().flatten().find(|b| b["id"] == "founder").map(|b| int(b, "no")).filter(|n| *n > 0);
            let _ = this.update(cx, |m, cx| {
                if m.progress.takeover.is_none() {
                    m.begin_reveal(Badge { no, ..badge }, false, 0, false, cx);
                }
            });
        })
        .detach();
    }

    /// The next badge waiting, one at a time, the grandest last.
    fn reveal_next(&mut self, cont: bool, cx: &mut Context<Self>) {
        let Some(mut w) = self.progress.waiting.take() else { return };
        w.list.sort_by_key(score);
        let badge = w.list.remove(0);
        let left = w.list.len();
        let quiet = w.quiet;
        if left > 0 {
            self.progress.waiting = Some(w);
        }
        self.begin_reveal(badge, quiet, left, cont, cx);
    }

    pub(crate) fn begin_reveal(&mut self, badge: Badge, quiet: bool, left: usize, cont: bool, cx: &mut Context<Self>) {
        let grand = crate::badges().grand(&badge.id, badge.tier);
        self.begin(Kind::Reveal { badge, quiet, left, cont, grand }, KEY_GUARD, cx);
        let impact = impact_ms();
        // Each sound starts so that its own moment falls on the burst.
        for (name, volume) in REVEAL_SOUNDS {
            let lead = (sound::moment(name) * 1000.0) as u64;
            self.in_takeover_until_landed(impact.saturating_sub(lead), cx, move |_, _| orbiterm_ui::sound::sample(name, volume, 0.0));
        }
        self.in_takeover_until_landed(impact, cx, |m, cx| m.land(false, cx));
    }

    fn in_takeover_until_landed(&self, ms: u64, cx: &mut Context<Self>, f: impl FnOnce(&mut Moments, &mut Context<Self>) + 'static) {
        self.in_takeover(ms, cx, |m, cx| {
            if m.progress.takeover.as_ref().is_some_and(|t| t.landed.is_none()) {
                f(m, cx);
            }
        });
    }

    /// The burst: the badge shows. `fast`: a key brought it forward, so the sounds jump to their moments.
    fn land(&mut self, fast: bool, cx: &mut Context<Self>) {
        let Some(t) = self.progress.takeover.as_mut() else { return };
        t.landed = Some(Instant::now());
        t.fast = fast;
        let grand = matches!(t.kind, Kind::Reveal { grand: true, .. });
        if fast {
            for (name, volume) in REVEAL_SOUNDS {
                orbiterm_ui::sound::sample(name, volume, sound::moment(name));
            }
        }
        cx.notify();
        self.in_takeover(KEY_GUARD, cx, |m, cx| m.set_free(cx));
        self.in_takeover(if grand { 6000 } else { 5000 }, cx, |m, cx| m.go_out(cx));
    }
}
