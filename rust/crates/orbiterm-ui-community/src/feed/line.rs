//! One line of the feed: what the API sent, and the words and the mark it is drawn with (community.js `words`, `mark`).

use crate::common::{b, int, n, opt, s};
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Badge,
    Top,
    Goal,
    Fire,
    Fires,
}

#[derive(Debug, Clone, Default)]
pub struct Who {
    pub id: String,
    pub name: String,
    /// The admin plate after the name.
    pub admin: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BadgeInfo {
    pub id: String,
    pub name: String,
    pub tier: i64,
    pub tiered: bool,
    pub rare: f64,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub id: String,
    pub kind: Kind,
    pub who: Option<Who>,
    pub mine: bool,
    pub badge: Option<BadgeInfo>,
    pub hours: f64,
    /// 2: the hottest flame of the week.
    pub tier: i64,
    pub n: i64,
    pub at: String,
    /// A line the staging app's social test made up: it isn't remembered as played.
    pub dev: bool,
}

/// A piece of the sentence: its text and whether it is bold; `admin` puts the root# plate after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub text: String,
    pub bold: bool,
    pub admin: bool,
}

/// What stands before the words.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Text(&'static str),
    /// The "5🔥" box of the hottest flame.
    Hottest,
}

impl Line {
    pub fn from_json(v: &Value) -> Option<Line> {
        let id = opt(v, "id")?;
        let kind = match v.get("kind")?.as_str()? {
            "badge" => Kind::Badge,
            "top" => Kind::Top,
            "goal" => Kind::Goal,
            "fire" => Kind::Fire,
            "fires" => Kind::Fires,
            _ => return None,
        };
        let who = v.get("who").filter(|w| w.is_object()).map(|w| Who { id: s(w, "id"), name: s(w, "name"), admin: w.get("admin") == Some(&Value::Bool(true)) });
        let badge = v.get("badge").filter(|x| x.is_object()).map(|x| {
            let tiers = int(x, "tiers");
            Badge::of(x, tiers)
        });
        Some(Line { id, kind, who, mine: b(v, "mine"), badge, hours: n(v, "hours"), tier: int(v, "tier"), n: int(v, "n"), at: s(v, "at"), dev: b(v, "dev") })
    }

    pub fn mark(&self) -> Mark {
        match self.kind {
            Kind::Fire if self.tier == 2 => Mark::Hottest,
            Kind::Badge => Mark::Text("◆"),
            Kind::Top => Mark::Text("#1"),
            Kind::Goal => Mark::Text("✓"),
            Kind::Fire | Kind::Fires => Mark::Text("🔥"),
        }
    }

    /// The sentence. `nick`: what you call a friend, by their id (the nickname you gave them, else their name).
    pub fn parts(&self, nick: &dyn Fn(&str) -> Option<String>) -> Vec<Part> {
        let who = self.who.as_ref();
        let name = who.map(|w| nick(&w.id).unwrap_or_else(|| w.name.clone())).unwrap_or_default();
        let mut parts = match self.kind {
            Kind::Badge => {
                let bd = self.badge.clone().unwrap_or_default();
                let bname = badge_name(&bd);
                let tier = tier_name(&bd);
                let label = if tier.is_empty() { bname } else { format!("{bname} · {tier}") };
                let key = if bd.tiered { "community.badge.tier" } else { "community.badge" };
                rich(key, &[("name", name), ("badge", label), ("rare", trim_num(bd.rare))], None)
            }
            Kind::Top if self.mine => rich("community.top.mine", &[], None),
            Kind::Top => rich("community.top", &[("name", name)], None),
            Kind::Goal => rich("community.goal", &[("hours", xp::num(self.hours.round() as i64))], None),
            Kind::Fire if self.tier == 2 => rich("community.fire.hottest", &[("name", name)], None),
            Kind::Fire => rich("community.fire.on", &[("name", name)], None),
            Kind::Fires => rich("community.fires", &[("n", xp::num(self.n))], Some(self.n)),
        };
        // The plate after the first bold name of the line, never after your own "You".
        if !self.mine && who.is_some_and(|w| w.admin) && self.kind != Kind::Goal
            && let Some(first) = parts.iter_mut().find(|p| p.bold)
        {
            first.admin = true;
        }
        parts
    }
}

struct Badge;
impl Badge {
    fn of(x: &Value, tiers: i64) -> BadgeInfo {
        // `tiered` when the API says it, else more than one tier.
        let tiered = x.get("tiered").and_then(Value::as_bool).unwrap_or(tiers > 1);
        BadgeInfo { id: s(x, "id"), name: s(x, "name"), tier: int(x, "tier").max(1), tiered, rare: n(x, "rare") }
    }
}

fn trim_num(x: f64) -> String {
    if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{x}") }
}

/// A catalogue key's text, None when the catalogs don't have it.
fn known(key: &str) -> Option<String> {
    let text = t(key);
    (text != key).then_some(text)
}

/// The seasons' and the Service Medals' ids carry their period and share one key each (badge-art.js `keyOf`).
fn key_of(id: &str) -> &str {
    if id.starts_with("season-") {
        "season"
    } else if id.starts_with("service-") {
        "service"
    } else {
        id
    }
}

fn badge_name(b: &BadgeInfo) -> String {
    known(&format!("badges.{}.name", key_of(&b.id))).or_else(|| Some(b.name.clone()).filter(|n| !n.is_empty())).unwrap_or_else(|| t("community.badge.fallback"))
}

fn metal(tier: i64) -> String {
    known(&format!("badges.tier.{tier}")).unwrap_or_else(|| tp("badges.tier.n", &[("n", &tier.to_string())]))
}

/// "Gold", a medal's level, a named step, or nothing for a one-off (badge-art.js `tierName`).
fn tier_name(b: &BadgeInfo) -> String {
    let tier = b.tier;
    if let Some(year) = b.id.strip_prefix("service-") {
        return tp("badges.level", &[("level", &tier.to_string()), ("year", year)]);
    }
    if let Some(rest) = b.id.strip_prefix("season-") {
        let (year, quarter) = (rest.get(..4).unwrap_or(""), rest.get(5..).unwrap_or(""));
        return format!("{} · {}", metal(tier), tp("badges.season.period", &[("year", year), ("quarter", quarter)]));
    }
    if matches!(b.id.as_str(), "tenure" | "idea") {
        return known(&format!("badges.{}.tier.{tier}", b.id)).unwrap_or_default();
    }
    if b.tiered { metal(tier) } else { String::new() }
}

/// A catalog text with `<b>…</b>` in it, its `{names}` filled with values that are never read as markup. `count` picks the
/// plural.
fn rich(key: &str, values: &[(&str, String)], count: Option<i64>) -> Vec<Part> {
    let marks: Vec<String> = (0..values.len()).map(|i| format!("\u{1}{i}\u{2}")).collect();
    let count_text = count.map(|c| c.to_string());
    let mut params: Vec<(&str, &str)> = values.iter().zip(&marks).map(|((k, _), m)| (*k, m.as_str())).collect();
    if let Some(c) = &count_text {
        params.push(("count", c));
    }
    let text = tp(key, &params);
    let fill = |piece: &str| {
        let mut out = piece.to_owned();
        for ((_, v), m) in values.iter().zip(&marks) {
            out = out.replace(m.as_str(), v);
        }
        out
    };
    let mut parts = Vec::new();
    let mut bold = false;
    let mut rest = text.as_str();
    loop {
        let (cut, tag) = match (rest.find("<b>"), rest.find("</b>")) {
            (Some(a), Some(z)) if a < z => (a, 3),
            (_, Some(z)) => (z, 4),
            (Some(a), None) => (a, 3),
            (None, None) => (rest.len(), 0),
        };
        if cut > 0 {
            parts.push(Part { text: fill(&rest[..cut]), bold, admin: false });
        }
        if tag == 0 {
            break;
        }
        bold = tag == 3;
        rest = &rest[cut + tag..];
    }
    parts
}
