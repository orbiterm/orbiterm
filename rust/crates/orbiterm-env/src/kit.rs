//! Small rules of the env screens that are not drawing (mac `EnvKit`): the stable hash behind colours and tiles, initials, tags,
//! roles, the avatar's rules.

use crate::types::EnvShare;
pub use orbiterm_base::dates::day_text;

/// Orbit Bot, the staging API's test friend: drawn as a robot, never as initials.
pub const BOT_ID: &str = "0b17b07b-0b17-4b07-8b17-0b17b07b0b17";

pub fn is_bot(id: &str) -> bool {
    id == BOT_ID
}

/// FNV-1a over the UTF-8 bytes: the same across launches and computers (a person's colours, a project's tile).
pub fn hash(s: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for b in s.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    h
}

/// "Gojo Satoru" gives "GS", "Kerem" gives "K"; one letter when `max` is 1. Upper case in the interface's language is the
/// screen's to do (Turkish dotted I).
pub fn initials(name: &str, max: usize) -> String {
    let s: String = name.split_whitespace().take(max).filter_map(|w| w.chars().next()).collect();
    if s.is_empty() { "?".into() } else { s.to_uppercase() }
}

/// "#0912".
pub fn tag(n: Option<i64>) -> Option<String> {
    n.map(|n| format!("#{n:04}"))
}

/// Which of the five tile looks a project has.
pub fn tile_variant(id: &str) -> usize {
    (hash(id) % 5) as usize
}

/// The letter of a project's tile, from its name.
pub fn tile_letter(title: &str) -> String {
    title.trim().chars().next().map_or_else(|| "?".into(), |c| c.to_uppercase().collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Owner,
    Admin,
    Member,
    Invited,
}

impl Role {
    /// `env.kit.role.<this>`
    pub fn key(self) -> &'static str {
        match self {
            Role::Owner => "env.kit.role.owner",
            Role::Admin => "env.kit.role.admin",
            Role::Member => "env.kit.role.member",
            Role::Invited => "env.kit.role.invited",
        }
    }
}

pub fn role_of(s: &EnvShare, id: &str) -> Role {
    if s.owner.id == id {
        return Role::Owner;
    }
    match s.members.iter().find(|m| m.id == id) {
        Some(m) if m.invited == Some(true) => Role::Invited,
        Some(m) if m.admin == Some(true) => Role::Admin,
        _ => Role::Member,
    }
}

/// An avatar picture may be fetched only when it is an image of at most 3 MB from a host the app trusts; a failed fetch is not
/// tried again for 5 minutes. These are the limits (the fetch itself is the app's, through its own client).
pub const AVATAR_MAX_BYTES: usize = 3 << 20;

/// The time of day in the app language's style, as the Mac app's formatter: "1:05 PM" in English, "13:05" in Turkish.
pub fn time_text(d: &chrono::DateTime<chrono::Local>, seconds: bool) -> String {
    let tr = orbiterm_base::i18n::lang() == "tr";
    let pattern = match (tr, seconds) {
        (true, false) => "%H:%M",
        (true, true) => "%H:%M:%S",
        (false, false) => "%-I:%M\u{202f}%p",
        (false, true) => "%-I:%M:%S\u{202f}%p",
    };
    d.format(pattern).to_string()
}

/// "Today 13:05", "Yesterday 22:40", "3 days ago" (older: the generic `chats.ago.*` words; the system's own relative formatter
/// of the Mac app is not reproduced). `secs`: seconds since the epoch.
pub fn when_text(secs: i64) -> String {
    use chrono::{Local, TimeZone};
    let Some(d) = Local.timestamp_opt(secs, 0).single() else { return String::new() };
    let today = Local::now().date_naive();
    let time = time_text(&d, false);
    if d.date_naive() == today {
        return orbiterm_base::i18n::tp("env.people.when.today", &[("time", &time)]);
    }
    if today.pred_opt() == Some(d.date_naive()) {
        return orbiterm_base::i18n::tp("env.people.when.yesterday", &[("time", &time)]);
    }
    ago_text((Local::now().timestamp() - secs).max(0))
}

/// The key of a sentence that says "this Mac": its `.w` form ("this PC") on Windows.
pub fn os_key(key: &str) -> String {
    if cfg!(windows) { format!("{key}.w") } else { key.to_owned() }
}

/// "5 minutes ago".
pub fn ago_text(age: i64) -> String {
    use orbiterm_base::i18n::{t, tp};
    let (unit, n) = match age {
        0..=59 => return t("chats.ago.now"),
        60..=3599 => ("minute", age / 60),
        3600..=86399 => ("hour", age / 3600),
        86400..=604_799 => ("day", age / 86400),
        604_800..=2_591_999 => ("week", age / 604_800),
        _ => ("month", age / 2_592_000),
    };
    tp(&format!("chats.ago.{unit}"), &[("count", &n.to_string())])
}
