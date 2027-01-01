//! The inbox of a layout that keeps every chat and terminal in one list (Orbiterm T3): what each card says, which shelf it is on,
//! and what the user did with it: settled, snoozed, pinned, seen. Saved chats are the settled ones of an earlier day.

use chrono::{DateTime, Datelike, Days, Local, NaiveTime, TimeZone};
use orbiterm_base::prefs;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Where the user's doings are kept, on this computer: the chats are this computer's.
const KEPT: &str = "inbox";
/// A run that just ended stays with the working ones this long, in ms: a card that jumped at once would be lost to the eye.
const GRACE: f64 = 2000.0;
/// What was done to a card that is in no list is forgotten after this long, in ms: the lists fill bit by bit when the app starts.
const FORGOTTEN: f64 = 90.0 * 86_400_000.0;
/// The settled ones shown first, and how many more each "Show more" brings.
pub const FIRST: usize = 10;
pub const MORE: usize = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Working,
    /// It waits for its person.
    Blocked,
    /// Its last reply was an error it can't go on from.
    Failed,
    /// It finished and nobody looked yet.
    Done,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An AI chat that runs.
    Agent,
    /// A plain terminal of the app.
    Shell,
    /// A chat on the disk: it starts again when it is opened.
    Saved,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// The chat's id, a terminal's session name.
    pub id: String,
    pub kind: Kind,
    pub title: String,
    /// The folder it works in (a linked worktree's: its repo), and that folder's name.
    pub space: String,
    pub space_name: String,
    pub branch: String,
    pub worktree: bool,
    /// The AI's tool name as the engine says it ("Claude Code", "Codex"…); empty for a shell.
    pub program: String,
    pub state: State,
    /// What it waits for, when it says so.
    pub attention: Option<String>,
    /// Since when it is in its state, and when its run began, in ms.
    pub since: f64,
    pub begun: f64,
    /// Helpers at work under it.
    pub agents: i64,
}

/// The state a live chat's status is. `seen`: the user looked at it since it got there.
pub fn state(status: &str, seen: bool, fresh: bool, limit_hit: bool) -> State {
    match status {
        "busy" => State::Working,
        "waiting" => State::Blocked,
        _ if limit_hit => State::Failed,
        "idle" if !seen && !fresh => State::Done,
        _ => State::Idle,
    }
}

/// What the user did with the cards.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    /// When each was settled.
    pub settled: BTreeMap<String, f64>,
    /// Until when each sleeps.
    pub naps: BTreeMap<String, f64>,
    /// The pinned ones, in their order.
    pub pins: Vec<String>,
    /// The `since` each had when it was last looked at.
    seen: BTreeMap<String, f64>,
}

impl Kept {
    pub fn read(v: Option<&Value>) -> Kept {
        let Some(v) = v else { return Kept::default() };
        let times = |key: &str| v[key].as_object().into_iter().flatten().filter_map(|(id, at)| Some((id.clone(), at.as_f64()?))).collect();
        let pins = v["pins"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_owned)).collect();
        Kept { settled: times("settled"), naps: times("naps"), pins, seen: times("seen") }
    }

    pub fn json(&self) -> Value {
        json!({"settled": self.settled, "naps": self.naps, "pins": self.pins, "seen": self.seen})
    }

    pub fn kept() -> Kept {
        Kept::read(prefs::get(KEPT).as_ref())
    }

    pub fn keep(&self) {
        prefs::set(KEPT, self.json());
    }

    pub fn is_seen(&self, id: &str, since: f64) -> bool {
        self.seen.get(id).is_some_and(|at| *at >= since)
    }

    /// The card is in view: what it finished is seen, and one that woke is awake.
    pub fn look(&mut self, id: &str, since: f64, now: f64) -> bool {
        let woke = self.naps.get(id).is_some_and(|until| *until <= now);
        if woke {
            self.naps.remove(id);
        }
        let seen = !self.is_seen(id, since);
        if seen {
            self.seen.insert(id.into(), since);
        }
        woke || seen
    }

    pub fn settle(&mut self, id: &str, now: f64) {
        self.naps.remove(id);
        self.settled.insert(id.into(), now);
    }

    pub fn unsettle(&mut self, id: &str) {
        self.settled.remove(id);
    }

    pub fn snooze(&mut self, id: &str, until: f64) {
        self.settled.remove(id);
        self.naps.insert(id.into(), until);
    }

    pub fn wake(&mut self, id: &str) {
        self.naps.remove(id);
    }

    pub fn pinned(&self, id: &str) -> bool {
        self.pins.iter().any(|p| p == id)
    }

    pub fn pin(&mut self, id: &str, on: bool) {
        self.pins.retain(|p| p != id);
        if on {
            self.pins.push(id.into());
        }
    }

    /// Back among the ones to look at, as if it had just finished.
    pub fn mark_unread(&mut self, id: &str) {
        self.seen.remove(id);
        self.settled.remove(id);
        self.naps.remove(id);
    }

    /// New work brings a settled card back, and what is long gone from the computer is forgotten. True: something changed.
    pub fn follow(&mut self, cards: &[Card], now: f64) -> bool {
        let before = (self.settled.len(), self.naps.len(), self.seen.len());
        for c in cards.iter().filter(|c| c.kind != Kind::Saved && c.state != State::Idle) {
            if self.settled.get(&c.id).is_some_and(|at| c.since > *at) {
                self.settled.remove(&c.id);
            }
        }
        let stays = |id: &String, at: &mut f64| now - *at < FORGOTTEN || cards.iter().any(|c| c.id == *id);
        self.settled.retain(stays);
        self.naps.retain(stays);
        self.seen.retain(stays);
        before != (self.settled.len(), self.naps.len(), self.seen.len())
    }
}

/// The cards by where they stand in the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelves {
    pub pinned: Vec<Card>,
    /// The ones to look at: what waits for its person first, then the latest.
    pub out: Vec<Card>,
    pub work: Vec<Card>,
    /// Asleep, with the time each wakes.
    pub nap: Vec<(Card, f64)>,
    /// Settled, with when.
    pub put: Vec<(Card, f64)>,
}

impl Shelves {
    pub fn is_empty(&self) -> bool {
        self.pinned.is_empty() && self.out.is_empty() && self.work.is_empty() && self.nap.is_empty() && self.put.is_empty()
    }

    /// The cards that can be gone to with the keys, top to bottom: the settled ones are out of the way.
    pub fn round(&self) -> Vec<&Card> {
        self.pinned.iter().chain(&self.out).chain(&self.work).collect()
    }
}

fn needs(c: &Card) -> bool {
    matches!(c.state, State::Blocked | State::Failed)
}

/// Each card on its shelf. A saved chat is settled since it was last written; one that needs its person never sleeps.
pub fn shelve(cards: Vec<Card>, kept: &Kept, now: f64) -> Shelves {
    let mut s = Shelves::default();
    for c in cards {
        let nap = kept.naps.get(&c.id).copied().filter(|until| *until > now && !needs(&c));
        if c.kind == Kind::Saved {
            let at = c.since;
            s.put.push((c, at));
        } else if kept.pinned(&c.id) {
            s.pinned.push(c);
        } else if let Some(at) = kept.settled.get(&c.id) {
            s.put.push((c, *at));
        } else if let Some(until) = nap {
            s.nap.push((c, until));
        } else if c.state == State::Working || (c.state == State::Done && now - c.since < GRACE) {
            s.work.push(c);
        } else {
            s.out.push(c);
        }
    }
    let place = |id: &str| kept.pins.iter().position(|p| p == id);
    s.pinned.sort_by_key(|c| place(&c.id));
    s.out.sort_by(|a, b| needs(b).cmp(&needs(a)).then(b.since.total_cmp(&a.since)).then(a.id.cmp(&b.id)));
    s.work.sort_by(|a, b| b.begun.total_cmp(&a.begun));
    s.nap.sort_by(|a, b| a.1.total_cmp(&b.1));
    s.put.sort_by(|a, b| b.1.total_cmp(&a.1));
    s
}

/// The cards a search or a choice of folders leaves.
pub fn sift(cards: Vec<Card>, query: &str, spaces: &[String]) -> Vec<Card> {
    let query = query.trim().to_lowercase();
    let has = |c: &Card| query.is_empty() || [&c.title, &c.space_name, &c.branch].iter().any(|t| t.to_lowercase().contains(&query));
    cards.into_iter().filter(|c| (spaces.is_empty() || spaces.contains(&c.space)) && has(c)).collect()
}

/// What a chat that waits for the user wants of them, from the engine's words for it ("approval: Bash", "question: …").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wants {
    Approval,
    Answer,
    Other,
}

pub fn wants(waiting_for: &str) -> Wants {
    match waiting_for.split(':').next().unwrap_or_default().trim() {
        "approval" | "permission" => Wants::Approval,
        "question" => Wants::Answer,
        _ => Wants::Other,
    }
}

/// The times a card can be put to sleep until, by their text keys (`t3.snooze.<key>`), in ms.
pub fn presets(now: f64) -> Vec<(&'static str, f64)> {
    let here: DateTime<Local> = Local.timestamp_millis_opt(now as i64).single().unwrap_or_else(Local::now);
    let at = |days: u64, hour: u32| {
        let day = here.date_naive().checked_add_days(Days::new(days))?;
        let time = day.and_time(NaiveTime::from_hms_opt(hour, 0, 0)?);
        Some(Local.from_local_datetime(&time).earliest()?.timestamp_millis() as f64)
    };
    let monday = u64::from(7 - here.weekday().num_days_from_monday());
    let mut all = vec![("hour", Some(now + 3_600_000.0)), ("hours", Some(now + 3.0 * 3_600_000.0))];
    all.push(("evening", at(0, 18).filter(|t| *t > now)));
    all.push(("tomorrow", at(1, 9)));
    all.push(("week", at(monday, 9)));
    all.into_iter().filter_map(|(key, at)| Some((key, at?))).collect()
}
