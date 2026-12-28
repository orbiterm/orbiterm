//! What the moments need to know about the people around you: the friends and your own standing, read off the friends snapshot
//! that `orbiterm_cloud::social::Friends` keeps (the app hands it over with `Moments::set_snapshot`).

use orbiterm_ui_messages::data::preview;
use serde_json::Value;

pub fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

pub fn int(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(|n| n.as_i64().or_else(|| n.as_f64().map(|f| f as i64))).unwrap_or(0)
}

pub fn flag(v: &Value, k: &str) -> bool {
    match v.get(k) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A time the API sends (an ISO string or milliseconds), in milliseconds.
pub fn millis(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::String(s)) => chrono::DateTime::parse_from_rfc3339(s).map_or(0, |d| d.timestamp_millis()),
        Some(v) => v.as_f64().map_or(0, |n| n as i64),
        None => 0,
    }
}

/// Someone on a card: a friend, or whoever wrote or shared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub tag: i64,
    pub avatar: Option<String>,
    pub level: i64,
    pub admin: bool,
}

impl Person {
    pub fn from(v: &Value) -> Person {
        Person {
            id: text(v, "id").into(),
            name: text(v, "name").into(),
            tag: int(v, "tag"),
            avatar: v.get("avatar").and_then(Value::as_str).filter(|a| !a.is_empty()).map(str::to_owned),
            level: int(v, "level").max(int(&v["xp"], "level")),
            admin: v.get("admin") == Some(&Value::Bool(true)),
        }
    }

    /// Name and tag, "kerem#0427".
    pub fn handle(&self) -> String {
        if self.tag > 0 { format!("{}#{:04}", self.name, self.tag) } else { self.name.clone() }
    }

    /// Somebody the event names without an id is nobody's friend.
    pub fn some_name(&self) -> String {
        if self.name.is_empty() { orbiterm_base::t("messages.comment.someone") } else { self.name.clone() }
    }
}

/// A friend's side of the spaceship rules (the snapshot's `attack`, kept live by `attack_state` and `caps`).
#[derive(Clone, Debug, Default)]
pub struct Rules {
    pub off: bool,
    pub afk: bool,
    pub outdated: bool,
    pub admin_shield: bool,
    /// An admin's fire goes through the shield an attack gave, not through one an admin gave.
    pub over: bool,
    pub shield_until: i64,
    pub shield_given: i64,
    pub cooldown_until: i64,
    pub revenge_until: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Friend {
    pub who: Person,
    pub nick: Option<String>,
    pub presence: String,
    pub rules: Rules,
    /// The last line between you as a preview says it, when, whether you said it.
    pub last: Option<(String, i64, bool)>,
    /// The `attack` these rules were read from. Until the snapshot brings another one, what a fire's answer taught stays.
    said: Value,
}

impl Friend {
    /// What you call them: your nickname for them, else their name.
    pub fn short(&self) -> String {
        self.nick.clone().unwrap_or_else(|| self.who.name.clone())
    }
}

/// A friend's rocket that landed on you and that you haven't seen yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hit {
    pub id: String,
    /// The friend it came from.
    pub fid: String,
    pub from: Person,
    pub nick: Option<String>,
    pub at: i64,
    pub shield_until: i64,
}

impl Hit {
    /// `a` is an `attack_landed`'s attack (`with` names the friend) or one of the snapshot's `attacksUnseen` (`from` does).
    pub fn from(a: &Value) -> Hit {
        let from = Person::from(&a["from"]);
        let fid = if text(a, "with").is_empty() { from.id.clone() } else { text(a, "with").to_owned() };
        let at = millis(a.get("at"));
        Hit {
            id: a.get("id").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).unwrap_or_default(),
            fid,
            from,
            nick: a.get("nick").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned),
            at: if at > 0 { at } else { crate::now_ms() },
            shield_until: int(a, "shieldUntil"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Me {
    /// Name and tag, for the level-up's log.
    pub handle: String,
    /// The rockets not seen yet (the last 12 hours, five at most): the card after a restart.
    pub unseen: Vec<Hit>,
    pub id: String,
    /// online, idle, dnd, invisible.
    pub status: String,
    /// "Let friends fire spaceships at me" (Settings > Privacy); on until it says otherwise.
    pub attacks_on: bool,
    pub shield_until: i64,
    /// An admin's ban from firing: when it ends, and why.
    pub ban: Option<(i64, String)>,
    /// The synced switches: the card for who fired at you, the community feed's rare badges.
    pub hit_card: bool,
    pub feed: bool,
}

#[derive(Default)]
pub struct World {
    /// Your ORB, the price and the limits the API sends.
    pub orb: orbiterm_cloud::orbs::Orb,
    pub me: Me,
    pub friends: Vec<Friend>,
    /// How far the API's clock is ahead of this computer's (ms): the shield's and the cooldown's ends are on the API's.
    pub skew: i64,
    /// The `now` that `skew` was measured from: the kept snapshot carries it long after it was fresh.
    said: f64,
}

impl World {
    pub fn set_snapshot(&mut self, snap: &Value) {
        let me = &snap["me"];
        let ban = me["curbs"]["ban"].as_object().map(|b| {
            let v = Value::Object(b.clone());
            (int(&v, "endsAt"), text(&v, "reason").to_owned())
        });
        let prefs = &me["prefs"];
        self.me = Me {
            id: text(me, "id").into(),
            handle: Person::from(me).handle(),
            status: me.get("status").and_then(Value::as_str).unwrap_or("online").into(),
            attacks_on: me.get("attacks") != Some(&Value::Bool(false)),
            shield_until: int(me, "shieldUntil"),
            ban,
            unseen: me["attacksUnseen"].as_array().map(|a| a.iter().filter(|x| x["from"].is_object()).map(Hit::from).collect()).unwrap_or_default(),
            hit_card: prefs.get("hitCard") != Some(&Value::Bool(false)),
            feed: prefs.get("feed") != Some(&Value::Bool(false)),
        };
        if let Some(now) = snap.get("now").and_then(Value::as_f64).filter(|n| *n != self.said) {
            self.said = now;
            self.skew = now as i64 - crate::now_ms();
        }
        self.take_orb(&me["orb"]);
        let known = std::mem::take(&mut self.friends);
        self.friends = snap["friends"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|f| {
                        let a = &f["attack"];
                        let last = f.get("last").filter(|l| l.is_object()).map(|l| {
                            let sealed = flag(l, "sealed") || matches!(text(l, "enc"), "locked" | "bad");
                            (preview(text(l, "body"), sealed), millis(l.get("at")), flag(l, "mine"))
                        });
                        let mut rules = match known.iter().find(|k| k.who.id == text(f, "id") && k.said == *a) {
                            Some(k) => k.rules.clone(),
                            None => Rules {
                                off: flag(a, "off"),
                                afk: false,
                                outdated: flag(a, "outdated"),
                                admin_shield: flag(a, "adminShield"),
                                over: flag(a, "override"),
                                shield_until: int(a, "shieldUntil"),
                                shield_given: int(a, "shieldGiven"),
                                cooldown_until: int(a, "cooldownUntil"),
                                revenge_until: int(a, "revengeUntil"),
                            },
                        };
                        rules.afk = flag(a, "afk") || flag(f, "afk");
                        Friend {
                            who: Person::from(f),
                            nick: f.get("nick").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned),
                            presence: f.get("presence").and_then(Value::as_str).unwrap_or("offline").into(),
                            rules,
                            said: a.clone(),
                            last,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
    }

    /// Your ORB, the price or the limits, as the API sends them.
    pub fn take_orb(&mut self, orb: &Value) {
        if let Ok(o) = serde_json::from_value::<orbiterm_cloud::orbs::Orb>(orb.clone()) {
            self.orb.merge(&o);
        }
    }

    pub fn friend(&self, id: &str) -> Option<&Friend> {
        self.friends.iter().find(|f| f.who.id == id)
    }

    pub fn friend_mut(&mut self, id: &str) -> Option<&mut Friend> {
        self.friends.iter_mut().find(|f| f.who.id == id)
    }

    /// Do not disturb: what comes from others waits or makes no card.
    pub fn dnd(&self) -> bool {
        self.me.status == "dnd"
    }

    /// When the shields, the cooldowns and the bans end (the API's clock).
    pub fn ends(&self) -> impl Iterator<Item = i64> {
        let friends = self.friends.iter().flat_map(|f| [f.rules.shield_until, f.rules.shield_given, f.rules.cooldown_until, f.rules.revenge_until]);
        friends.chain([self.me.shield_until, self.me.ban.as_ref().map_or(0, |b| b.0)])
    }

    /// The API's clock now.
    pub fn api_now(&self) -> i64 {
        crate::now_ms() + self.skew
    }
}
