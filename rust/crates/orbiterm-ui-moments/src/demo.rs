//! A moment put on screen by name, for the staging previews and for looking at each one without waiting for it. Nothing is sent.

use crate::attack::{Danger, Flight, Plate, Run, Stage};
use crate::levelup::{Badge, Flames};
use crate::model::{Card, Clash, Moments, Runaway};
use crate::world::{Hit, Person};
use gpui::*;
use std::time::{Duration, Instant};

impl Moments {
    /// `what`: xp, fire, fire-hot, rare, note, comment, noteinvite, envinvite, clash, fired, fired-many, alarm, alarm-many, levelup,
    /// rankup, reveal, reveal-grand, flames, flames-hot, lock, lost, show, danger, seek, lock-seek, plate, strike-<friend's id>. `ms`: how
    /// far into it.
    pub fn demo(&mut self, what: &str, ms: u64, cx: &mut Context<Self>) {
        let ago = |ms: u64| Instant::now().checked_sub(Duration::from_millis(ms)).unwrap_or_else(Instant::now);
        let person = |id: &str, name: &str, tag: i64, admin: bool| Person { id: id.into(), name: name.into(), tag, avatar: None, level: 30 + tag % 40, admin };
        let (kerem, emir) = (person("f1", "kerem", 427, true), person("f2", "emir", 1, false));
        let now = crate::now_ms();
        let hit = |id: &str, from: &Person, back: i64| Hit { id: id.into(), fid: from.id.clone(), from: from.clone(), nick: None, at: now - back, shield_until: 0 };
        match what {
            "xp" => self.show(Card::Xp { gained: 120, level: 34 }, cx),
            "fire" | "fire-hot" => self.show(Card::Fire { hot: what == "fire-hot" }, cx),
            "rare" => self.show(Card::Rare { who: emir, badge: "founder".into(), name: "Founder".into(), tier: 1, tiers: 1, rare: 2.4 }, cx),
            "note" => self.show(Card::Note { title: "A new version is coming".into(), body: "Thanks for testing. The next release brings shared notes.".into() }, cx),
            "comment" => self.show(Card::Comment { id: "9".into(), by: emir, text: "nice streak, keep going \u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588} you earned it".into(), at: now - 120_000, more: 2 }, cx),
            "noteinvite" => self.show(Card::NoteInvite { id: "n1".into(), owner: kerem, title: "Release plan".into(), at: now - 60_000 }, cx),
            "envinvite" => self.show(Card::EnvInvite { id: "e1".into(), from: kerem, title: "orbiterm-api".into(), files: 3, vars: 14, at: now - 60_000 }, cx),
            "clash" => {
                self.add_clash(Clash { key: "a".into(), file: "main.rs".into(), path: "~/projects/orbiterm/src/main.rs".into(), chats: vec!["agy".into(), "Codex".into()] }, cx);
                self.add_clash(Clash { key: "k".into(), file: "lib.rs".into(), path: "~/projects/orbiterm/src/lib.rs".into(), chats: vec!["Fix the login".into(), "Codex".into()] }, cx);
            }
            "fired" | "fired-many" => {
                self.hits = vec![hit("h1", &kerem, 90_000)];
                if what == "fired-many" {
                    self.hits.extend([hit("h2", &emir, 400_000), hit("h3", &person("x9", "melih", 77, false), 900_000)]);
                }
                self.show(Card::Fired, cx);
            }
            "alarm" | "alarm-many" => {
                let mut list = vec![Runaway { pid: 4242, started: 1.0, cpu: 187.0 }];
                if what == "alarm-many" {
                    list.push(Runaway { pid: 4243, started: 2.0, cpu: 99.0 });
                }
                self.set_runaways(list, cx);
                self.alarm_rang = Some(ago(ms));
            }
            "levelup" => self.begin_level(33, 34, false, cx),
            "rankup" => self.begin_level(24, 25, true, cx),
            // `badge-<id>.<tier>`: that one's reveal.
            _ if what.starts_with("reveal") || what.starts_with("badge-") => {
                let (id, tier) = match what.strip_prefix("badge-").and_then(|b| b.split_once('.')) {
                    Some((id, tier)) => (id, tier.parse().unwrap_or(1)),
                    None => (if what == "reveal" { "streak" } else { "service-2026" }, 2),
                };
                self.begin_reveal(Badge { id: id.into(), tier, no: None }, what == "reveal", 1, false, cx);
                let impact = crate::levelup::impact_ms();
                if let Some(t) = self.progress.takeover.as_mut().filter(|_| ms >= impact) {
                    t.landed = Some(ago(ms - impact));
                    t.free = true;
                }
            }
            "flames" | "flames-hot" => {
                self.progress.flames = Some(Flames { t0: ago(ms), hot: what == "flames-hot" });
                cx.emit(crate::MomentEvent::Flames { on: true });
            }
            "lock" | "lost" | "show" | "danger" => {
                let stage = match what {
                    "lock" => Stage::Lock,
                    "lost" => Stage::Lost,
                    _ => Stage::Show,
                };
                // `danger`: this far into the banner, which comes with the blast.
                let ms = if what == "danger" { 6670 + ms } else { ms };
                self.attacks.run = Some(Run { stage, began: ago(ms + if stage == Stage::Show { 1600 } else { 0 }), t0: ago(ms), id: "f1".into(), name: "kerem".into(), admin: true, seq: 0, held: false });
                if what == "danger" {
                    self.attacks.danger = Some(Danger { name: "kerem".into(), admin: true, t0: ago(ms - 6670) });
                }
                self.attack_window(cx);
            }
            // The attack that is on, with its live show, moved to this moment (`lock-seek`: of its lock-on).
            "seek" | "lock-seek" => {
                let blast = ms.checked_sub(6670).filter(|ms| what == "seek" && *ms < crate::attack::BANNER_MS);
                if let Some(run) = self.attacks.run.as_mut().filter(|r| !r.held) {
                    run.stage = if what == "seek" { Stage::Show } else { Stage::Lock };
                    (run.began, run.t0) = (ago(ms + if what == "seek" { 1600 } else { 0 }), ago(ms));
                    self.attacks.danger = blast.map(|ms| Danger { name: run.name.clone(), admin: run.admin, t0: ago(ms) });
                }
            }
            "plate" => {
                self.attacks.plate = Some(Plate { name: "emir".into(), avatar: None, t0: ago(ms) });
                self.attack_window(cx);
            }
            _ => {
                if let Some(id) = what.strip_prefix("strike-") {
                    self.attacks.flights.insert(id.into(), Flight { t0: ago(ms), name: "emir".into(), blasted: false });
                }
            }
        }
        if let Some(up) = self.now.as_mut() {
            (up.since, up.again) = (ago(ms), false);
        }
        if let Some(t) = self.progress.takeover.as_mut() {
            t.t0 = ago(ms);
            t.free |= ms > 3500 && matches!(t.kind, crate::levelup::Kind::Level { .. });
        }
        cx.notify();
    }
}
