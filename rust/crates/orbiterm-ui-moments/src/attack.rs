//! The spaceship attack's rules and clock (attack.js), without any drawing: who can be fired at and why not, the lock-on, the
//! flight and the hit on the one who fires, the warning, the show and DANGER on the one fired at. `show.rs` draws the show,
//! `fire.rs` the buttons.

use crate::model::Moments;
use crate::MomentEvent;
use crate::world::{Friend, Person, World, flag, int, text};
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::orbs::{Orb, orb_text};
use orbiterm_cloud::social;
use orbiterm_ui::{layer, online};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

/// The lock-on, and how long the warning stays past it for a cancel sent at the last instant.
pub const LOCK_MS: u64 = 1200;
pub const HOLD_MS: u64 = 400;
/// The warning's strip stays this long into the show.
pub const STRIP_MS: u64 = LOCK_MS + HOLD_MS + 300;
pub const BANNER_MS: u64 = 2500;
pub const LOST_MS: u64 = 700;
pub const HIT_PLATE_MS: u64 = 1500;

/// The show's clock in milliseconds from its start (attack-screen3d.js `T`).
pub mod t_ms {
    pub const LOCK_START: f32 = -1600.0;
    pub const SHOTS: [f32; 3] = [5920.0, 6090.0, 6260.0];
    pub const HITS: [f32; 3] = [5980.0, 6150.0, 6320.0];
    pub const FLYBY: f32 = 8000.0;
    pub const SEAL: f32 = 11_400.0;
    pub const END: f32 = 14_500.0;
}

/// The shooter's side, from the API's answer to a fire (attack.js `HIT`).
pub mod hit_ms {
    pub const LAUNCH: u64 = 1200;
    pub const MARKS: [u64; 2] = [7580, 7750];
    pub const BOOM: u64 = 7920;
    pub const TOAST: u64 = 8300;
    pub const BURN: u64 = 2500;
    pub const FLASH: u64 = 80;
    pub const CRACK: u64 = 15_400;
    /// The cracks fade over this long before `CRACK`.
    pub const SEAL: u64 = 700;
    pub const STALE: u64 = 1000;
}

/// The DANGER banner comes this long after the last rocket hits.
const DANGER_AT: f32 = t_ms::HITS[2] + 350.0;
/// A sound this late is left out; a little late, it starts from inside.
const LATE_MS: f32 = 600.0;

// ---------- who can be fired at ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    MineOff,
    MineBusy,
    Banned,
    AdminShield,
    Offline,
    Dnd,
    Away,
    Off,
    Outdated,
    Shield,
    ShieldGiven,
    Cooldown,
    DailyMax,
    Funds,
}

impl Why {
    /// The catalog's name for it (attack.blocked.<name>).
    fn key(self) -> &'static str {
        match self {
            Why::MineOff => "mineOff",
            Why::MineBusy => "mineBusy",
            Why::Banned => "banned",
            Why::AdminShield => "adminShield",
            Why::Offline => "offline",
            Why::Dnd => "dnd",
            Why::Away => "away",
            Why::Off => "off",
            Why::Outdated => "outdated",
            Why::Shield | Why::ShieldGiven => "shield",
            Why::Cooldown => "cooldown",
            Why::DailyMax => "max",
            Why::Funds => "funds",
        }
    }
}

/// The API's word for a refusal.
fn refused(r: &Value) -> Option<Why> {
    if flag(r, "adminShield") {
        return Some(Why::AdminShield);
    }
    Some(match if text(r, "why") == "unavailable" { text(r, "reason") } else { text(r, "why") } {
        "mine_off" => Why::MineOff,
        "mine_busy" => Why::MineBusy,
        "banned" => Why::Banned,
        "offline" => Why::Offline,
        "dnd" => Why::Dnd,
        "away" => Why::Away,
        "off" => Why::Off,
        "outdated" => Why::Outdated,
        "shield" => Why::Shield,
        "cooldown" => Why::Cooldown,
        "target_daily_max" => Why::DailyMax,
        "funds" => Why::Funds,
        _ => return None,
    })
}

/// Why the fire button is dim: the reason, when it ends (the API's clock), and the words for the button and its tip.
#[derive(Clone, Debug)]
pub struct Block {
    pub why: Why,
    pub until: i64,
    pub label: String,
    /// The label for a narrow second line: an hour or more in whole hours.
    pub short: String,
    pub tip: String,
}

/// m:ss.
pub fn mmss(ms: i64) -> String {
    let s = (ms.max(0) + 999) / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Long waits as "3 h 12 min", under an hour as m:ss.
pub fn wait(ms: i64) -> String {
    let m = (ms.max(0) + 59_999) / 60_000;
    if m >= 60 {
        if m % 60 > 0 {
            tp("attack.wait.hm", &[("h", &(m / 60).to_string()), ("m", &(m % 60).to_string())])
        } else {
            tp("attack.wait.h", &[("h", &(m / 60).to_string())])
        }
    } else {
        mmss(ms)
    }
}

fn wait_short(ms: i64) -> String {
    let m = ((ms.max(0) + 59_999) / 60_000).max(1);
    if m >= 60 { tp("attack.wait.h", &[("h", &((m as f64 / 60.0).round() as i64).to_string())]) } else { tp("attack.wait.m", &[("m", &m.to_string())]) }
}

pub(crate) fn price(o: &Orb) -> String {
    o.attack_price.map(|p| orb_text(p, false)).unwrap_or_default()
}

/// Why `f` can't be fired at right now, or None (attack.js `status`). The same words for the buttons, the card and the chat.
pub fn status(w: &World, f: &Friend, daily_max: &HashMap<String, i64>) -> Option<Block> {
    let now = w.api_now();
    let a = &f.rules;
    let p = f.presence.as_str();
    // The right to fire back: their status and switch don't count.
    let revenge = a.revenge_until > now;
    let shield = if a.over { a.shield_given } else { a.shield_until };
    let ban = w.me.ban.as_ref().filter(|(end, _)| *end > now);
    let busy = matches!(w.me.status.as_str(), "idle" | "dnd" | "invisible");
    let max = daily_max.get(&f.who.id).copied().unwrap_or(0);
    let (why, until) = if !w.me.attacks_on {
        (Some(Why::MineOff), 0)
    } else if busy {
        (Some(Why::MineBusy), 0)
    } else if let Some((end, _)) = ban {
        (Some(Why::Banned), *end)
    } else if a.admin_shield {
        (Some(if p == "offline" { Why::Offline } else { Why::AdminShield }), 0)
    } else if a.afk && p != "offline" {
        (Some(if p == "dnd" { Why::Dnd } else { Why::Away }), 0)
    } else if !revenge && p == "offline" {
        (Some(Why::Offline), 0)
    } else if !revenge && p == "dnd" {
        (Some(Why::Dnd), 0)
    } else if !revenge && p == "idle" {
        (Some(Why::Away), 0)
    } else if !revenge && a.off {
        (Some(Why::Off), 0)
    } else if a.outdated {
        (Some(Why::Outdated), 0)
    } else if shield > now {
        (Some(if a.shield_given > now { Why::ShieldGiven } else { Why::Shield }), shield)
    } else if a.cooldown_until > now {
        (Some(Why::Cooldown), a.cooldown_until)
    } else if max > now {
        (Some(Why::DailyMax), max)
    } else if w.orb.attack_price.zip(w.orb.balance).is_some_and(|(p, b)| b < p) {
        (Some(Why::Funds), 0)
    } else {
        (None, 0)
    };
    Some(block(w, f, why?, until))
}

/// The words for a reason: for the button, for a narrow second line, and for its tip.
fn block(w: &World, f: &Friend, why: Why, until: i64) -> Block {
    let left = until - w.api_now();
    let (long, short) = match why {
        _ if until == 0 => (String::new(), String::new()),
        Why::Cooldown => (mmss(left), mmss(left)),
        _ => (wait(left), wait_short(left)),
    };
    let name = f.short();
    let key = format!("attack.blocked.{}", why.key());
    let status_name = t(match w.me.status.as_str() {
        "idle" => "attack.status.idle",
        "invisible" => "attack.status.invisible",
        _ => "attack.status.dnd",
    });
    let label = |time: &str| tp(&key, &[("time", time), ("status", &status_name)]);
    let tip_key = if why == Why::ShieldGiven { "attack.blocked.shieldGiven.tip".to_owned() } else { format!("{key}.tip") };
    let reason = w.me.ban.as_ref().map(|(_, r)| r.clone()).filter(|r| !r.is_empty()).unwrap_or_else(|| "\u{2014}".into());
    let tip = tp(
        &tip_key,
        &[
            ("name", &name),
            ("time", &long),
            ("min", &w.orb.shield_min.filter(|m| *m > 0).unwrap_or(30).to_string()),
            ("price", &price(&w.orb)),
            ("balance", &w.orb.balance.map(|b| orb_text(b, false)).unwrap_or_default()),
            ("n", &w.orb.hits_per_day_max.filter(|n| *n > 0).unwrap_or(3).to_string()),
            ("reason", &reason),
            ("status", &status_name),
        ],
    );
    Block { why, until, label: label(&long), short: label(&short), tip }
}

/// What a friend's fire button shows now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Ready,
    Locking,
    /// On its way: the blast comes in this many ms.
    Flight(i64),
    Dim,
}

// ---------- the clock ----------

#[derive(Clone, Debug)]
struct Incoming {
    from: Person,
    nick: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The warning strip and the cockpit frame closing in; its sender stays unnamed until the blast.
    Lock,
    /// The sender took it back: LOCK LOST.
    Lost,
    /// The ship, and the DANGER at its blast.
    Show,
}

/// A ship at you.
#[derive(Clone, Debug)]
pub struct Run {
    pub stage: Stage,
    /// When its warning came, and when this stage began.
    pub began: Instant,
    pub t0: Instant,
    pub id: String,
    pub name: String,
    pub admin: bool,
    pub(crate) seq: u64,
    /// The lock-on is held back while the live show is made ready (at most `LIVE_WAIT_MS`): nothing of it shows yet.
    pub held: bool,
}

/// The live 3D show of one attack: being made ready, ready to draw, or given up on (the still pictures stand in).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    Pending,
    Ready,
    Skipped,
}

/// The lock-on waits this long at most for the live show.
pub const LIVE_WAIT_MS: u64 = 1500;

#[derive(Clone, Debug)]
pub struct Danger {
    pub name: String,
    pub admin: bool,
    pub t0: Instant,
}

/// The plate on the one who fired when the blast landed and their row isn't in sight.
#[derive(Clone, Debug)]
pub struct Plate {
    pub name: String,
    pub avatar: Option<String>,
    pub t0: Instant,
}

/// Your own press: the lock-on, still cancellable.
#[derive(Clone, Debug)]
struct Lock {
    id: String,
    name: String,
    t0: Instant,
    seq: u64,
    /// The API said yes, and when.
    fired: Option<(Value, Instant)>,
}

/// Your ship at a friend, on its way: the clock of its hit feel runs from the API's answer.
#[derive(Clone, Debug)]
pub struct Flight {
    pub t0: Instant,
    pub name: String,
    pub blasted: bool,
}

#[derive(Default)]
pub struct Attacks {
    queue: VecDeque<Incoming>,
    pub run: Option<Run>,
    /// The live show of the run with this `seq`.
    pub live: Option<(u64, Live)>,
    pub danger: Option<Danger>,
    pub plate: Option<Plate>,
    window_on: bool,
    /// When the last DANGER ended (ms since 1970); `card_waits`: before its show did.
    pub(crate) danger_end: i64,
    card_waits: bool,
    lock: Option<Lock>,
    /// A cancelled lock whose fire the API hasn't answered yet.
    taken_back: Option<Lock>,
    pub flights: HashMap<String, Flight>,
    daily_max: HashMap<String, i64>,
    seq: u64,
    /// When each friend's fire button was last drawn where it can be seen.
    seen: HashMap<String, Instant>,
}

impl Attacks {
    /// Something of yours counts down: a lock, a flight.
    pub fn counting(&self) -> bool {
        self.lock.is_some() || !self.flights.is_empty()
    }

    pub fn day_ends(&self) -> impl Iterator<Item = i64> {
        self.daily_max.values().copied()
    }

    /// Where the show is: milliseconds on its clock, negative while the lock-on runs.
    pub fn clock(&self) -> Option<f32> {
        let r = self.run.as_ref().filter(|r| !r.held)?;
        let ms = r.t0.elapsed().as_secs_f32() * 1000.0;
        Some(match r.stage {
            Stage::Show => ms,
            _ => (r.began.elapsed().as_secs_f32() * 1000.0 + t_ms::LOCK_START).min(-1.0),
        })
    }
}

impl Moments {
    /// A friend's button as it stands: ready, locking on, on its way (with the blast's time), or dim.
    pub fn button(&self, id: &str) -> Button {
        if self.attacks.lock.as_ref().is_some_and(|l| l.id == id) {
            return Button::Locking;
        }
        // (a blast skipped as stale ends it too)
        if let Some(f) = self.attacks.flights.get(id)
            && !f.blasted
            && f.t0.elapsed().as_millis() < (hit_ms::BOOM + hit_ms::STALE) as u128
        {
            return Button::Flight((hit_ms::BOOM as i64 - f.t0.elapsed().as_millis() as i64).max(0));
        }
        if self.block_of(id).is_some() { Button::Dim } else { Button::Ready }
    }

    /// How long ago (ms) your ship at them left, until the cracks it makes have sealed.
    pub fn flown(&self, id: &str) -> Option<u128> {
        self.attacks.flights.get(id).map(|f| f.t0.elapsed().as_millis())
    }

    /// Why a friend can't be fired at, if so.
    pub fn block_of(&self, id: &str) -> Option<Block> {
        status(&self.world, self.world.friend(id)?, &self.attacks.daily_max)
    }

    /// Your own shield's time left (ms), 0 without one.
    pub fn shield_left(&self) -> i64 {
        (self.world.me.shield_until - self.world.api_now()).max(0)
    }

    /// A friend's fire button was drawn where it can be seen: their hit is a toast then, not the plate on the screen.
    pub(crate) fn in_sight(&mut self, id: &str) {
        match self.attacks.seen.get_mut(id) {
            Some(at) => *at = Instant::now(),
            None => _ = self.attacks.seen.insert(id.to_owned(), Instant::now()),
        }
    }

    // ---------- firing ----------

    /// The fire button on a friend's row, their profile or their menu: the lock-on begins; a press during it cancels; a press while
    /// the ship flies does nothing; one that can't says why.
    pub fn press(&mut self, id: &str, cx: &mut Context<Self>) {
        match (&self.attacks.lock, self.button(id)) {
            (_, Button::Locking) => self.cancel_lock(cx),
            (Some(_), _) => self.say(t("attack.oneAtATime"), cx),
            (_, Button::Flight(_)) => {}
            (_, Button::Dim) => {
                if let Some(b) = self.block_of(id) {
                    self.say(b.tip, cx);
                }
            }
            (_, Button::Ready) => self.fire(id, cx),
        }
    }

    /// Fire back, on a card or in a chat: dim it only says why in its tip, and a double click can't fire and cancel at once.
    pub fn fire_back(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.button(id) {
            Button::Locking if self.attacks.lock.as_ref().is_some_and(|l| l.t0.elapsed().as_millis() < 350) => {}
            Button::Dim => {}
            _ => self.press(id, cx),
        }
    }

    fn fire(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(f) = self.world.friend(id) else { return };
        self.attacks.seq += 1;
        let seq = self.attacks.seq;
        self.attacks.lock = Some(Lock { id: id.to_owned(), name: f.short(), t0: Instant::now(), seq, fired: None });
        crate::play("locktick");
        let ask = online::ask(cx, {
            let id = id.to_owned();
            move |c| social::attack(c, &id)
        });
        cx.spawn(async move |this, cx| {
            let r = ask.await.unwrap_or_else(|e| e.to_value());
            let _ = this.update(cx, |m, cx| m.answered(seq, r, cx));
        })
        .detach();
        self.later(LOCK_MS, cx, move |m, cx| {
            if m.attacks.lock.as_ref().is_some_and(|l| l.seq == seq && l.fired.is_some()) {
                m.settle(cx);
            }
        });
        self.ticking(cx);
        cx.notify();
    }

    /// The API's answer to a fire.
    fn answered(&mut self, seq: u64, r: Value, cx: &mut Context<Self>) {
        self.take_orb(&r, cx);
        let fired = flag(&r, "fired");
        if let Some(l) = self.attacks.taken_back.take_if(|l| l.seq == seq) {
            if !text(&r, "error").is_empty() || !fired {
                self.learn(&l.id, &r);
                return self.say(tp("attack.cancelled", &[("name", &l.name)]), cx);
            }
            self.learn(&l.id, &r);
            return self.cancel_fired(l, Instant::now(), cx);
        }
        let Some(l) = self.attacks.lock.as_mut().filter(|l| l.seq == seq) else { return };
        if !fired {
            // Refused at once (their state changed): no waiting for the lock to run out.
            let id = l.id.clone();
            self.attacks.lock = None;
            cx.notify();
            return self.explain(&id, &r, cx);
        }
        // The ship is on its way: its timeline runs from this answer; a cancel still stops it.
        let now = Instant::now();
        l.fired = Some((r, now));
        let (id, name, late) = (l.id.clone(), l.name.clone(), l.t0.elapsed().as_millis() >= LOCK_MS as u128);
        self.start_flight(&id, &name, now, cx);
        if late {
            self.settle(cx);
        }
    }

    /// The lock is over and the ship flew: their cooldown and shield begin, and what they fired at you is seen.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.attacks.lock.take() else { return };
        if let Some((r, _)) = &l.fired {
            self.learn(&l.id, r);
        }
        self.seen_from(&l.id, cx);
        self.ticking(cx);
        cx.notify();
    }

    fn take_orb(&mut self, r: &Value, cx: &mut Context<Self>) {
        if let Some(o) = r.get("orb").and_then(|o| serde_json::from_value::<Orb>(o.clone()).ok()) {
            self.world.orb.merge(&o);
            cx.emit(MomentEvent::Orb(o));
        }
    }

    fn sync_clock(&mut self, r: &Value) {
        if let Some(now) = r.get("now").and_then(Value::as_f64) {
            self.world.skew = now as i64 - crate::now_ms();
        }
    }

    /// What an answer to a fire says about the world: the clock, their shield and cooldown, what a refusal teaches.
    fn learn(&mut self, id: &str, r: &Value) {
        self.sync_clock(r);
        let (why, ready, fired) = (text(r, "why"), int(r, "readyAt"), flag(r, "fired"));
        match why {
            "funds" => {
                self.world.orb.attack_price = r["price"].as_i64().or(self.world.orb.attack_price);
                self.world.orb.balance = r["balance"].as_i64().or(self.world.orb.balance);
            }
            "target_daily_max" => {
                self.world.orb.hits_per_day_max = r["max"].as_i64().or(self.world.orb.hits_per_day_max);
                if ready > 0 {
                    self.attacks.daily_max.insert(id.to_owned(), ready);
                }
            }
            "mine_busy" if matches!(text(r, "status"), "idle" | "dnd" | "invisible") => self.world.me.status = text(r, "status").to_owned(),
            "banned" => self.world.me.ban = Some((int(r, "until"), text(r, "reason").to_owned())),
            _ => {}
        }
        let Some(f) = self.world.friend_mut(id) else { return };
        let a = &mut f.rules;
        if ready > 0 && (why == "cooldown" || fired) {
            a.cooldown_until = ready;
        }
        if ready > 0 && why == "shield" {
            a.shield_until = ready;
        }
        if fired {
            a.shield_until = int(r, "shieldUntil").max(a.shield_until);
            // The right to fire back is used up by a fire.
            a.revenge_until = 0;
        }
        a.off |= why == "off";
        a.outdated |= why == "outdated";
        a.admin_shield |= flag(r, "adminShield");
    }

    /// How a fire that didn't happen is said.
    fn explain(&mut self, id: &str, r: &Value, cx: &mut Context<Self>) {
        let Some(name) = self.world.friend(id).map(Friend::short) else { return };
        let error = text(r, "error");
        if !error.is_empty() {
            let said = match error {
                "offline" => t("common.error.offline"),
                "not_friends" => tp("attack.notFriends", &[("name", &name)]),
                "rate_limited" => t("attack.rateLimited"),
                _ => t("attack.fireFailed"),
            };
            return self.say(said, cx);
        }
        self.learn(id, r);
        let why = refused(r);
        let now = self.block_of(id);
        let of_answer = || self.world.friend(id).map(|f| block(&self.world, f, why.unwrap_or(Why::Offline), if why == Some(Why::DailyMax) { int(r, "readyAt") } else { 0 }).tip);
        let said = match why {
            Some(Why::Funds | Why::DailyMax) => now.filter(|b| Some(b.why) == why).map(|b| b.tip).or_else(of_answer),
            // Their state had changed as you pressed: said as such.
            Some(Why::Away | Why::Dnd | Why::Offline) => why.map(|w| tp(&format!("attack.changed.{}", w.key()), &[("name", &name)])),
            _ => now.map(|b| b.tip).or_else(of_answer),
        };
        self.say(said.unwrap_or_default(), cx);
    }

    pub(crate) fn say(&mut self, text: String, cx: &mut Context<Self>) {
        layer::toast(text, cx);
    }

    /// Cancel within the lock-on: their warning turns to LOCK LOST and the price comes back.
    pub fn cancel_lock(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.attacks.lock.take() else { return };
        self.attacks.flights.remove(&l.id);
        self.ticking(cx);
        cx.notify();
        match l.fired.clone() {
            Some((r, at)) => {
                self.learn(&l.id, &r);
                self.cancel_fired(l, at, cx);
            }
            None => self.attacks.taken_back = Some(l),
        }
    }

    /// Said once the API answers: a cancel that came too late means the ship flew, and its timeline goes on.
    fn cancel_fired(&mut self, l: Lock, at: Instant, cx: &mut Context<Self>) {
        let ask = online::ask(cx, {
            let id = l.id.clone();
            move |c| social::cancel_attack(c, &id)
        });
        cx.spawn(async move |this, cx| {
            let r = ask.await.unwrap_or_else(|e| e.to_value());
            let _ = this.update(cx, |m, cx| {
                m.take_orb(&r, cx);
                if !flag(&r, "cancelled") {
                    return m.start_flight(&l.id, &l.name, at, cx);
                }
                if let Some(f) = m.world.friend_mut(&l.id) {
                    f.rules.shield_until = 0;
                    // The longer cooldown of a cancel.
                    if int(&r, "readyAt") > 0 {
                        f.rules.cooldown_until = int(&r, "readyAt");
                    }
                }
                m.sync_clock(&r);
                let back = int(&r, "refunded");
                m.say(if back > 0 { tp("attack.cancelled.back", &[("name", &l.name), ("back", &orb_text(back, false))]) } else { tp("attack.cancelled", &[("name", &l.name)]) }, cx);
                m.ticking(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The ship is on its way: its sounds, its blast and the toast, each once and on time; one that comes too late is left out.
    fn start_flight(&mut self, id: &str, name: &str, t0: Instant, cx: &mut Context<Self>) {
        self.attacks.flights.insert(id.to_owned(), Flight { t0, name: name.to_owned(), blasted: false });
        let mut at = |ms: u64, stale: bool, f: fn(&mut Moments, &str, &mut Context<Moments>)| {
            let id = id.to_owned();
            self.later(ms.saturating_sub(t0.elapsed().as_millis() as u64), cx, move |m, cx| {
                let late = t0.elapsed().as_millis() as u64 > ms + hit_ms::STALE;
                if (stale || !late) && m.attacks.flights.get(&id).is_some_and(|f| f.t0 == t0) {
                    f(m, &id, cx);
                }
            });
        };
        at(hit_ms::LAUNCH, false, |_, _, cx| {
            crate::sample("attack-launch", 0.5, 0.0);
            cx.notify();
        });
        for ms in hit_ms::MARKS {
            at(ms, false, |_, _, cx| {
                crate::sample("attack-hitmark", 0.4, 0.0);
                cx.notify();
            });
        }
        at(hit_ms::BOOM, false, |m, id, cx| {
            crate::sample("attack-confirm", 0.5, 0.0);
            if let Some(f) = m.attacks.flights.get_mut(id) {
                f.blasted = true;
            }
            cx.notify();
        });
        at(hit_ms::TOAST, false, |m, id, cx| m.hit_said(id, cx));
        // The cards stand still by now: they are drawn again for the cracks to seal (strike.rs).
        at(hit_ms::CRACK - hit_ms::SEAL, false, |_, _, cx| cx.notify());
        at(hit_ms::CRACK + 300, true, |m, id, cx| {
            m.attacks.flights.remove(id);
            cx.notify();
        });
        self.ticking(cx);
        cx.notify();
    }

    /// Their row in sight gets a toast; out of sight the plate says it on the screen, never over a warning about you.
    fn hit_said(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(name) = self.attacks.flights.get(id).map(|f| f.name.clone()) else { return };
        // The buttons are drawn again every second while a ship flies.
        if self.attacks.seen.get(id).is_some_and(|at| at.elapsed().as_millis() < 1600) {
            return self.say(tp("attack.hitToast", &[("name", &name)]), cx);
        }
        if self.attacks.run.is_some() || self.attacks.danger.is_some() {
            return;
        }
        let avatar = self.world.friend(id).and_then(|f| f.who.avatar.clone());
        let t0 = Instant::now();
        self.attacks.plate = Some(Plate { name, avatar, t0 });
        self.attack_window(cx);
        self.later(HIT_PLATE_MS, cx, move |m, cx| {
            if m.attacks.plate.take_if(|p| p.t0 == t0).is_some() {
                m.attack_window(cx);
            }
        });
    }

    // ---------- being fired at ----------

    /// An `attack` event: a ship at you. One already on its way when you went on do not disturb is let go, unless it is a fire back
    /// (`revenge`) or the staging preview (`local`). The newest of each friend, three at most, one at a time.
    pub(crate) fn arrive(&mut self, ev: &Value, local: bool, cx: &mut Context<Self>) {
        if !ev["from"].is_object() || (self.world.dnd() && !local && !flag(ev, "revenge")) {
            return;
        }
        let from = Person::from(&ev["from"]);
        let nick = self.world.friend(&from.id).and_then(|f| f.nick.clone()).or_else(|| Some(text(ev, "nick").to_owned()).filter(|n| !n.is_empty()));
        let queue = &mut self.attacks.queue;
        queue.retain(|q| q.from.id != from.id);
        queue.push_back(Incoming { from, nick });
        if queue.len() > 3 {
            queue.pop_front();
        }
        self.next_attack(cx);
    }

    /// Something later in the attack that is on now.
    fn in_run(&self, ms: u64, cx: &mut Context<Self>, f: impl FnOnce(&mut Moments, &mut Context<Self>) + 'static) {
        let Some(seq) = self.attacks.run.as_ref().map(|r| r.seq) else { return };
        self.later(ms, cx, move |m, cx| {
            if m.attacks.run.as_ref().is_some_and(|r| r.seq == seq) {
                f(m, cx);
            }
        });
    }

    /// The sender took it back during the lock-on: LOCK LOST, no ship.
    pub(crate) fn cancelled(&mut self, id: &Value, cx: &mut Context<Self>) {
        let id = id.as_str().unwrap_or("");
        self.attacks.queue.retain(|q| q.from.id != id);
        if let Some(r) = self.attacks.run.as_mut().filter(|r| r.id == id && r.stage == Stage::Lock) {
            r.stage = Stage::Lost;
            r.held = false;
            r.t0 = Instant::now();
            cx.notify();
            self.later(LOST_MS, cx, |m, cx| m.end_run(cx));
        }
    }

    fn next_attack(&mut self, cx: &mut Context<Self>) {
        if self.attacks.run.is_some() {
            return;
        }
        let Some(inc) = self.attacks.queue.pop_front() else { return };
        self.attacks.seq += 1;
        let now = Instant::now();
        let name = inc.nick.filter(|n| !n.is_empty()).unwrap_or(inc.from.name);
        let name: String = if name.is_empty() { t("attack.aFriend") } else { name.chars().take(40).collect() };
        // The live show is a Mac thing, and not for reduced motion; the lock-on waits for it to be made ready.
        let live = cfg!(not(windows)) && !cx.reduce_motion();
        let seq = self.attacks.seq;
        self.attacks.run = Some(Run { stage: Stage::Lock, began: now, t0: now, id: inc.from.id, name, admin: inc.from.admin, seq, held: live });
        self.attacks.live = live.then_some((seq, Live::Pending));
        self.attacks.plate = None;
        self.attack_window(cx);
        if live {
            self.in_run(LIVE_WAIT_MS, cx, move |m, cx| m.live_done(seq, false, cx));
        } else {
            self.lock_on(cx);
        }
    }

    /// The live show is ready (or could not be made): the held lock-on goes.
    pub fn live_done(&mut self, seq: u64, ok: bool, cx: &mut Context<Self>) {
        let Some(slot) = self.attacks.live.as_mut().filter(|l| l.0 == seq && l.1 == Live::Pending) else { return };
        slot.1 = if ok { Live::Ready } else { Live::Skipped };
        if self.attacks.run.as_ref().is_some_and(|r| r.seq == seq && r.held) {
            self.lock_on(cx);
        }
    }

    /// The lock-on itself: the warning strip, its sound, and after it the show.
    fn lock_on(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let Some(r) = self.attacks.run.as_mut() else { return };
        r.held = false;
        r.began = now;
        r.t0 = now;
        crate::play("lockon");
        cx.notify();
        // Held a moment past the lock for a cancel sent at its last instant.
        self.in_run(LOCK_MS + HOLD_MS, cx, |m, cx| {
            if m.attacks.run.as_ref().is_some_and(|r| r.stage == Stage::Lock) {
                m.start_show(cx);
            }
        });
    }

    /// The ship, and DANGER with its alarm at the blast.
    fn start_show(&mut self, cx: &mut Context<Self>) {
        use t_ms::*;
        let Some(r) = self.attacks.run.as_mut() else { return };
        r.stage = Stage::Show;
        r.t0 = Instant::now();
        // A live show that is not ready by now stays out.
        if let Some(l) = self.attacks.live.as_mut().filter(|l| l.1 == Live::Pending) {
            l.1 = Live::Skipped;
        }
        cx.notify();
        let calm = cx.reduce_motion();
        let mut sounds = vec![(HITS[2], "attack-boom", 1.0), (SEAL, "attack-rebuild", 0.7)];
        if !calm {
            // The silent one wakes the computer's audio, which rests between sounds: the first shot would come late.
            sounds.extend([(0.0, "attack-flyby", 0.8), (SHOTS[0] - 400.0, "attack-crack", 0.0), (FLYBY, "attack-flyby", 0.4)]);
            sounds.extend(SHOTS.into_iter().zip([0.85, 0.85, 0.95]).map(|(at, v)| (at, "attack-shot", v)));
            sounds.extend(HITS.into_iter().zip([1.0, 1.0, 0.9]).map(|(at, v)| (at, "attack-crack", v)));
        }
        for (at, name, volume) in sounds {
            self.in_run(at as u64, cx, move |m, _| {
                let late = m.attacks.clock().unwrap_or(at) - at;
                if late < LATE_MS {
                    crate::sample(name, volume, if late > 100.0 { late / 1000.0 } else { 0.0 });
                }
            });
        }
        self.in_run(DANGER_AT as u64, cx, |m, cx| m.danger_on(cx));
        self.in_run(END as u64, cx, |m, cx| m.end_run(cx));
    }

    /// Nothing of this one is left on the screen; the next one comes after a moment.
    fn end_run(&mut self, cx: &mut Context<Self>) {
        self.attacks.run = None;
        self.attacks.live = None;
        self.attack_window(cx);
        if std::mem::take(&mut self.attacks.card_waits) {
            self.attacks.danger_end = crate::now_ms();
            self.after_danger(cx);
        }
        self.later(300, cx, |m, cx| m.next_attack(cx));
    }

    /// DANGER, with who fired and the taunt, and the alarm.
    fn danger_on(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.attacks.run else { return };
        self.attacks.danger = Some(Danger { name: r.name.clone(), admin: r.admin, t0: Instant::now() });
        crate::sample("attack-alarm", 0.85, 0.0);
        self.attack_window(cx);
        self.later(BANNER_MS, cx, |m, cx| {
            m.attacks.danger = None;
            m.attacks.danger_end = crate::now_ms();
            // The card for who fired follows the show if it is still up.
            if m.attacks.run.is_some() {
                m.attacks.card_waits = true;
            } else {
                m.after_danger(cx);
            }
            m.attack_window(cx);
        });
    }

    /// The window of the screen's size is up while anything of the attack shows, and goes when nothing does.
    pub(crate) fn attack_window(&mut self, cx: &mut Context<Self>) {
        let a = &mut self.attacks;
        let on = a.run.is_some() || a.danger.is_some() || a.plate.is_some();
        if on != a.window_on {
            a.window_on = on;
            cx.emit(MomentEvent::Attack { on });
        }
        cx.notify();
    }

    /// The staging preview: the whole show, over do not disturb too, with no API and no friend.
    pub fn preview_attack(&mut self, cx: &mut Context<Self>) {
        self.arrive(&json!({ "from": { "id": "preview-pilot", "name": "Preview Pilot" } }), true, cx);
    }
}

// ---------- for the app ----------

/// Press a friend's fire button from anywhere (a row, a profile, a menu).
pub fn press(friend: &str, cx: &mut App) {
    if let Some(m) = Moments::global(cx) {
        m.update(cx, |m, cx| m.press(friend, cx));
    }
}

/// What a friend's fire button shows now.
pub fn state_of(friend: &str, cx: &App) -> Button {
    Moments::global(cx).map_or(Button::Ready, |m| m.read(cx).button(friend))
}

pub use crate::fire::{button, fire_back_row, item, shield_chip};
pub use crate::show::Show;
