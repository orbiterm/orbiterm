//! The spaceship attack's rules and clock (attack.js), without any drawing: who can be fired at and why not, the lock-on, the
//! flight and the hit on the one who fires, the warning, the show and DANGER on the one fired at. `show.rs` draws the show,
//! `fire.rs` the buttons.

mod answers;
mod flight;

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
        orbiterm_ui::sound::play("locktick");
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

    // ---------- being fired at ----------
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
