//! Levels and ranks as they look (the API decides them: api/src/xp.ts). Ports xp.js and the `XP` struct of Cloud.swift.

use orbiterm_base::{i18n::grouped, t, tp};
use serde::{Deserialize, Serialize};

/// Your level and active time as the API counts them; the pages show them as they are.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Xp {
    pub level: i64,
    pub rank: String,
    /// Total XP, where this level started and where the next one starts (None at the last level).
    pub xp: i64,
    pub from: i64,
    pub to: Option<i64>,
    /// Active seconds today, and how many more of them count double.
    pub today: i64,
    pub rested: i64,
    /// Days this week with 30+ active minutes, the goal, full weeks in a row before this one, the XP bonus (%).
    pub week: i64,
    pub goal: i64,
    pub streak: i64,
    pub bonus: i64,
    /// Active seconds ever; whether friends see the active time.
    pub total: i64,
    pub show: bool,
    /// Active seconds on each of the last 7 days, today last.
    pub days: Option<Vec<i64>>,
    /// Listed on the leaderboard.
    pub board: Option<bool>,
    /// A ceiling reached: "day" (16 hours today) or "week" (70 in the last 7 days).
    pub full: Option<String>,
    /// The flame on your card today: 0 none, 1 the orange one, 2 the hottest.
    pub fire: Option<i64>,
}

/// One of Naruto's ninja ranks: the levels it spans and its colour ("r, g, b", for CSS's rgb()).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rank {
    pub id: &'static str,
    /// The English name, the same in every language, for code and themes.
    pub en: &'static str,
    pub from: i64,
    pub to: i64,
    pub color: (u8, u8, u8),
}

impl Rank {
    /// The name in the app's language (xp.rank.<id>).
    pub fn name(&self) -> String {
        t(&format!("xp.rank.{}", self.id))
    }
}

pub const RANKS: [Rank; 7] = [
    Rank { id: "academy", en: "Academy Student", from: 1, to: 4, color: (196, 168, 140) },
    Rank { id: "genin", en: "Genin", from: 5, to: 14, color: (255, 176, 87) },
    Rank { id: "chunin", en: "Chunin", from: 15, to: 24, color: (248, 128, 8) },
    Rank { id: "jonin", en: "Jonin", from: 25, to: 34, color: (255, 210, 63) },
    Rank { id: "anbu", en: "ANBU", from: 35, to: 44, color: (255, 99, 56) },
    Rank { id: "sannin", en: "Sannin", from: 45, to: 54, color: (255, 77, 77) },
    Rank { id: "kage", en: "Kage", from: 55, to: 60, color: (255, 236, 179) },
];

/// The rank a level belongs to (the highest one that has started).
pub fn rank(level: i64) -> Rank {
    RANKS.iter().rev().find(|r| level >= r.from).copied().unwrap_or(RANKS[0])
}

/// 2h 40m, 2h, 45m.
pub fn dur(seconds: i64) -> String {
    let m = seconds.max(0) / 60;
    if m < 60 {
        return tp("xp.dur.m", &[("m", &m.to_string())]);
    }
    if m % 60 != 0 {
        tp("xp.dur.hm", &[("h", &(m / 60).to_string()), ("m", &(m % 60).to_string())])
    } else {
        tp("xp.dur.h", &[("h", &(m / 60).to_string())])
    }
}

/// Time ever: whole hours once there are many.
pub fn hours(seconds: i64) -> String {
    if seconds >= 36_000 { tp("xp.dur.h", &[("h", &grouped(seconds / 3600))]) } else { dur(seconds) }
}

pub fn num(n: i64) -> String {
    grouped(n)
}

/// How far into the current level, 0 to 100 (full at the last level).
pub fn pct(x: &Xp) -> f64 {
    match x.to {
        Some(to) if to != x.from => (((x.xp - x.from) as f64 / (to - x.from) as f64) * 100.0).clamp(0.0, 100.0),
        _ => 100.0,
    }
}

/// "#0427": a tag as it is shown.
pub fn tag_text(tag: Option<i64>) -> String {
    match tag {
        Some(t) if t != 0 => format!("#{t:04}"),
        _ => String::new(),
    }
}

/// "name#0427".
pub fn handle(name: &str, tag: i64) -> String {
    format!("{name}#{tag:04}")
}

/// The same level text a card shows: "Lv 23" (xp.level.short).
pub fn level_short(level: i64) -> String {
    tp("xp.level.short", &[("level", &level.to_string())])
}
