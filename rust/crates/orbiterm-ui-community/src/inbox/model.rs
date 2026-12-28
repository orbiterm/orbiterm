//! What the bell knows: the server's notifications, your badges, the friends' moments, the levels and weeks kept here, the
//! shared invites and the releases' notes. One model for the app; the page and the bell read it and are told when it changes.

use chrono::Datelike;
use gpui::*;
use orbiterm_base::{now_ms, prefs};
use orbiterm_cloud::client::{ApiResult, Client};
use orbiterm_cloud::cloud::Link;
use orbiterm_cloud::feed::{self, Notifications, ReleaseNotes};
use orbiterm_cloud::{badges, leaderboard, roadmap, social};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use serde_json::{Value, json};
use std::collections::HashSet;

pub const DAY: f64 = 86_400_000.0;
/// Friends' moments are kept this long, and this many.
pub const KEEP: f64 = 14.0 * DAY;
const KEEP_MAX: usize = 40;
/// Levels and accepted requests kept (newest first).
const KEEP_LIST: usize = 20;
const WEEKS_KEPT: usize = 8;

pub enum ModelEvent {
    /// Something to read again.
    Changed,
    /// Came just now, while the page is open (sent after the `Changed` that lists them): their ids.
    Arrived(Vec<String>),
    /// The notes of the version that came by itself were opened: the app stops keeping them as unread
    /// (`whatsNewRead` in the Swift app).
    WhatsNewRead,
}

#[derive(Default)]
pub struct Model {
    pub notes: Option<Notifications>,
    /// The server could not be reached for the notifications (and there are none yet).
    pub unreachable: bool,
    pub badges: Option<Value>,
    pub friends: Vec<Value>,
    pub me_id: String,
    /// `social.feed`: the community feed is on (Settings → Privacy).
    pub feed_on: bool,
    pub feed: Vec<Value>,
    pub levels: Vec<Value>,
    pub weeks: Vec<Value>,
    pub accepted: Vec<Value>,
    pub note_invites: Vec<Value>,
    pub env_invites: Vec<Value>,
    pub releases: Vec<ReleaseNotes>,
    /// The roadmap's shipped items you voted for: (version, title).
    pub voted: Vec<(String, String)>,
    voted_at: f64,
    pub seen_at: f64,
    /// The notes of the version that came by itself, not opened yet (the app keeps it).
    pub wn_unread: bool,
    pub is_open: bool,
    /// `seen_at` as the page was opened: what is newer than this is unread.
    pub snap: f64,
    pub rel_fresh: bool,
    /// Ids of the notifications that were unread when the page opened.
    pub fresh: HashSet<String>,
    came: Vec<String>,
    loaded: bool,
    last_level: Option<i64>,
    week_asked: f64,
}

impl EventEmitter<ModelEvent> for Model {}

struct Current(Entity<Model>);
impl Global for Current {}

fn read_list(key: &str) -> Vec<Value> {
    prefs::get(key).and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

fn write_list(key: &str, list: &[Value]) {
    prefs::set(key, Value::Array(list.to_vec()));
}

fn at_ms(line: &Value) -> f64 {
    line.get("at").and_then(Value::as_str).and_then(crate::common::iso_ms).unwrap_or(0.0)
}

impl Model {
    /// The app's model, made on first use. Reads what was kept, and starts listening to the server's line.
    pub fn global(cx: &mut App) -> Entity<Model> {
        if let Some(c) = cx.try_global::<Current>() {
            return c.0.clone();
        }
        let model = cx.new(|cx| {
            let mut seen = prefs::number("nf.seenAt").unwrap_or(0.0);
            if seen == 0.0 {
                // The first time: what you earned before this version doesn't light the bell.
                seen = now_ms();
                prefs::set("nf.seenAt", seen);
            }
            let mut m = Model {
                feed_on: true,
                levels: read_list("nf.levels"),
                weeks: read_list("nf.weeks"),
                accepted: read_list("nf.friends"),
                feed: read_list("nf.feed"),
                seen_at: seen,
                ..Default::default()
            };
            if let Some(online) = Online::global(cx) {
                m.last_level = online.read(cx).state.xp.as_ref().map(|x| x.level);
                cx.subscribe(&online, |this: &mut Model, _, ev: &OnlineEvent, cx: &mut Context<Model>| this.on_online(ev, cx)).detach();
                if online.read(cx).state.link == Link::Online {
                    m.load(cx);
                }
            }
            m
        });
        cx.set_global(Current(model.clone()));
        model
    }

    /// The model if something made it already.
    pub fn existing(cx: &App) -> Option<Entity<Model>> {
        cx.try_global::<Current>().map(|c| c.0.clone())
    }

    fn on_online(&mut self, ev: &OnlineEvent, cx: &mut Context<Self>) {
        match ev {
            OnlineEvent::State => {
                let (link, level) = Online::global(cx).map(|o| (o.read(cx).state.link, o.read(cx).state.xp.as_ref().map(|x| x.level))).unzip();
                if self.last_level.is_none() {
                    self.last_level = level.flatten();
                }
                if link == Some(Link::Online) {
                    if self.loaded { self.check_week(cx) } else { self.load(cx) }
                }
            }
            OnlineEvent::Live(v) => self.live_event(v, cx),
            _ => {}
        }
    }

    /// Asks the server for something in the background and hands the answer to `done`.
    fn fetch<T: Send + 'static>(
        &self,
        cx: &mut Context<Self>,
        ask: impl FnOnce(&Client) -> ApiResult<T> + Send + 'static,
        done: impl FnOnce(&mut Model, ApiResult<T>, &mut Context<Model>) + 'static,
    ) {
        let task = online::ask(cx, ask);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                done(m, r, cx);
                m.changed(cx);
            });
        })
        .detach();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(ModelEvent::Changed);
        if !self.came.is_empty() {
            cx.emit(ModelEvent::Arrived(std::mem::take(&mut self.came)));
        }
        cx.notify();
    }

    /// Something came live: the open page brings it in with a movement.
    fn arrived(&mut self, id: String) {
        if self.is_open {
            self.came.push(id);
        }
    }

    /// Everything the bell shows, from the server: when the link comes up and at every reconnect.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.loaded = true;
        self.load_notes(cx);
        self.load_badges(false, cx);
        self.load_snapshot(cx);
        self.load_invites(cx);
        self.load_releases(cx);
    }

    pub fn load_notes(&mut self, cx: &mut Context<Self>) {
        self.fetch(cx, feed::list, |m, r, cx| match r {
            Ok(n) => {
                m.unreachable = false;
                m.notes = Some(n);
                // The page was open before they came.
                if m.is_open && m.fresh.is_empty() {
                    m.read_open(cx);
                }
            }
            Err(e) => m.unreachable = m.notes.is_none() && e.is_offline(),
        });
    }

    /// `live`: one was just earned; the one that wasn't there is it.
    fn load_badges(&mut self, live: bool, cx: &mut Context<Self>) {
        self.fetch(cx, badges::mine, move |m, r, _| {
            let Ok(b) = r else { return };
            let ids = |b: &Value| -> Vec<String> {
                b["badges"].as_array().map(|a| a.iter().map(|b| format!("b:{}:{}", b["id"].as_str().unwrap_or_default(), b["tier"].as_i64().unwrap_or(0))).collect()).unwrap_or_default()
            };
            if let (true, Some(old)) = (live, &m.badges) {
                let old = ids(old);
                ids(&b).into_iter().filter(|id| !old.contains(id)).for_each(|id| m.arrived(id));
            }
            m.badges = Some(b);
        });
    }

    fn load_snapshot(&mut self, cx: &mut Context<Self>) {
        self.fetch(cx, social::snapshot, |m, r, cx| {
            let Ok(s) = r else { return };
            m.friends = s.get("friends").and_then(Value::as_array).cloned().unwrap_or_default();
            m.me_id = s["me"]["id"].as_str().unwrap_or_default().to_owned();
            m.feed_on = s["me"]["prefs"]["feed"].as_bool().unwrap_or(true);
            m.load_feed(cx);
            m.check_week(cx);
        });
    }

    fn load_feed(&mut self, cx: &mut Context<Self>) {
        if !self.feed_on {
            return;
        }
        self.fetch(cx, leaderboard::feed, |m, r, _| {
            if let Ok(v) = r {
                let lines = v.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
                m.keep_lines(&lines);
            }
        });
    }

    fn load_invites(&mut self, cx: &mut Context<Self>) {
        self.fetch(cx, social::notes, |m, r, _| {
            if let Ok(v) = r {
                m.note_invites = v["notes"].as_array().map(|a| a.iter().filter(|n| n["pending"].as_bool() == Some(true)).cloned().collect()).unwrap_or_default();
            }
        });
        self.fetch(cx, social::env_shares, |m, r, _| {
            if let Ok(v) = r {
                m.env_invites = v["shares"].as_array().map(|a| a.iter().filter(|n| n["pending"].as_bool() == Some(true)).cloned().collect()).unwrap_or_default();
            }
        });
    }

    /// The releases' notes (the Mac only: Windows has none), and the one of the build you are on when it is older.
    fn load_releases(&mut self, cx: &mut Context<Self>) {
        if cfg!(windows) {
            return;
        }
        let build = Online::global(cx).map(|o| o.read(cx).cloud.build() as i64).unwrap_or(0);
        self.fetch(
            cx,
            move |c| {
                let mut list = feed::releases(c, 8)?;
                if build > 0
                    && !list.iter().any(|r| r.build == build)
                    && let Ok(Some(r)) = feed::release_of_build(c, build)
                {
                    list.push(r);
                    list.sort_by_key(|r| std::cmp::Reverse(r.build));
                }
                Ok(list)
            },
            |m, r, _| {
                if let Ok(l) = r {
                    m.releases = l;
                }
            },
        );
    }

    /// What you voted for in the newest releases (the roadmap), asked once in five minutes.
    fn load_votes(&mut self, cx: &mut Context<Self>) {
        if cfg!(windows) || now_ms() - self.voted_at < 300_000.0 {
            return;
        }
        self.voted_at = now_ms();
        self.fetch(cx, roadmap::list, |m, r, _| {
            if let Ok(v) = r {
                m.voted = v["moved"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter(|i| i["status"] == "shipped" && i["mine"].as_bool() == Some(true))
                            .map(|i| (i["version"].as_str().unwrap_or_default().to_owned(), i["title"].as_str().unwrap_or_default().to_owned()))
                            .collect()
                    })
                    .unwrap_or_default();
            }
        });
    }

    /// Last week's card is ready once the API has written the week (Monday afternoon): looked for at most once an hour, until
    /// it's found for this week.
    fn check_week(&mut self, cx: &mut Context<Self>) {
        if now_ms() - self.week_asked < 3_600_000.0 {
            return;
        }
        let Some(online) = Online::global(cx) else { return };
        let st = online.read(cx).state.clone();
        if st.registered != Some(true) || st.hacker_name.is_none() {
            return;
        }
        let today = chrono::Local::now().date_naive();
        let mine = (today - chrono::Days::new(u64::from(today.weekday().num_days_from_monday()) + 7)).to_string();
        self.week_asked = now_ms();
        if self.weeks.iter().any(|w| w["week"] == mine) || prefs::string("nf.weeksSkip").as_deref() == Some(&mine) {
            return;
        }
        self.fetch(cx, |c| leaderboard::weeks(c, "xp", false), |m, r, _| {
            let Ok(v) = r else { return };
            let Some(current) = v["current"].as_str().and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()) else { return };
            let last = (current - chrono::Days::new(7)).to_string();
            if m.weeks.iter().any(|w| w["week"] == last) || prefs::string("nf.weeksSkip").as_deref() == Some(&last) {
                return;
            }
            let Some(row) = v["weeks"].as_array().and_then(|a| a.iter().find(|w| w["week"] == last)).cloned() else { return };
            if row["final"].as_bool() != Some(true) {
                return;
            }
            let place = row["place"].as_i64().unwrap_or(0);
            if place == 0 || row["seconds"].as_i64().unwrap_or(0) < 3600 {
                return prefs::set("nf.weeksSkip", last);
            }
            m.weeks.insert(0, json!({ "week": last, "place": place, "total": row["total"], "seconds": row["seconds"], "at": now_ms() }));
            m.weeks.truncate(WEEKS_KEPT);
            write_list("nf.weeks", &m.weeks);
            m.arrived(format!("w:{last}"));
        });
    }

    // ----- live events -----

    fn live_event(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let kind = ev["type"].as_str().unwrap_or_default();
        // The page's tab is behind another one: nobody reads what comes now.
        if self.is_open && !crate::common::in_front(super::KEY, cx) {
            self.closed(cx);
        }
        match kind {
            "hello" => return self.load(cx),
            "notification" | "notification_gone" => {
                let changed = self.notes.get_or_insert_with(Default::default).event(ev);
                if changed && kind == "notification" {
                    let n = &ev["notification"];
                    let id = n["id"].as_i64().unwrap_or(0);
                    self.arrived(if n["kind"] == "profile_comment" { "cm".to_owned() } else { format!("n:{id}") });
                    if self.is_open {
                        self.fresh.insert(id.to_string());
                        self.read_all(cx);
                    }
                }
            }
            "badge" => return self.load_badges(true, cx),
            "feed" => {
                let Some(line) = ev.get("line").filter(|l| self.keep_lines(std::slice::from_ref(l))) else { return };
                self.arrived(format!("f:{}", line["id"].as_str().unwrap_or_default()));
            }
            "friend" => {
                self.load_snapshot(cx);
                let Some(f) = ev.get("friend").filter(|_| ev["accepted"].as_bool() == Some(true)) else { return };
                let (at, id) = (now_ms(), f["id"].as_str().unwrap_or_default().to_owned());
                self.accepted.insert(0, json!({ "id": id, "name": f["name"], "tag": f["tag"], "at": at }));
                self.accepted.truncate(KEEP_LIST);
                write_list("nf.friends", &self.accepted);
                self.arrived(format!("a:{id}:{at}"));
            }
            "unfriended" | "prefs" | "settings" | "snapshot" => return self.load_snapshot(cx),
            "noteInvites" | "note.invite" | "note.invite_gone" | "note.added" => return self.load_invites(cx),
            k if k.starts_with("env.") => return self.load_invites(cx),
            "xp" => {
                let Some(level) = ev["xp"]["level"].as_i64() else { return };
                let before = self.last_level.replace(level);
                if !self.leveled(before, level) {
                    return;
                }
            }
            _ => return,
        }
        self.changed(cx);
    }

    /// A new level: kept with the one before it, so a new rank shows.
    fn leveled(&mut self, from: Option<i64>, level: i64) -> bool {
        let Some(from) = from.filter(|f| *f > 0 && level > *f) else { return false };
        if let Some(l) = self.levels.first()
            && l["level"].as_i64() == Some(level)
            && now_ms() - l["at"].as_f64().unwrap_or(0.0) < 600_000.0
        {
            return false;
        }
        let at = now_ms();
        self.levels.insert(0, json!({ "level": level, "at": at, "from": from }));
        self.levels.truncate(KEEP_LIST);
        write_list("nf.levels", &self.levels);
        self.arrived(format!("l:{level}:{at}"));
        true
    }

    /// The feed's lines worth keeping: friends' badges and flames, a new #1, the goal. True when something was new.
    fn keep_lines(&mut self, lines: &[Value]) -> bool {
        let mut changed = false;
        for l in lines {
            let Some(id) = l["id"].as_str() else { continue };
            if !matches!(l["kind"].as_str(), Some("badge" | "top" | "goal" | "fire")) || self.feed.iter().any(|k| k["id"] == id) {
                continue;
            }
            self.feed.push(l.clone());
            changed = true;
        }
        if changed {
            let now = now_ms();
            self.feed.retain(|l| now - at_ms(l) < KEEP);
            self.feed.sort_by(|a, b| at_ms(b).total_cmp(&at_ms(a)));
            self.feed.truncate(KEEP_MAX);
            write_list("nf.feed", &self.feed);
        }
        changed
    }

    // ----- opening and closing -----

    /// The page opened: everything is read (YouTube's bell), the dots stay while it is open.
    pub fn opened(&mut self, cx: &mut Context<Self>) {
        if self.is_open {
            return;
        }
        self.is_open = true;
        self.snap = self.seen_at;
        self.rel_fresh = self.wn_unread;
        self.seen(now_ms());
        self.came.clear();
        self.fresh.clear();
        if self.notes.is_none() {
            self.load_notes(cx);
        }
        self.read_open(cx);
        self.load_votes(cx);
        if self.feed_on {
            self.load_feed(cx);
        }
        if self.releases.is_empty() {
            self.load_releases(cx);
        }
        self.changed(cx);
    }

    /// The release you have now was opened: it stops counting.
    pub fn read_release(&mut self, cx: &mut Context<Self>) {
        if self.wn_unread {
            self.wn_unread = false;
            cx.emit(ModelEvent::WhatsNewRead);
            self.changed(cx);
        }
    }

    /// A shared note's or env's invite was answered: it goes from the list.
    pub fn drop_invite(&mut self, id: &str, cx: &mut Context<Self>) {
        self.note_invites.retain(|n| n["id"] != id);
        self.env_invites.retain(|n| n["id"] != id);
        self.changed(cx);
    }

    pub fn closed(&mut self, cx: &mut Context<Self>) {
        self.seen(now_ms());
        self.is_open = false;
        self.changed(cx);
    }

    /// The unread ones keep their dots while the page is open, and are read.
    fn read_open(&mut self, cx: &mut Context<Self>) {
        let Some(n) = &self.notes else { return };
        self.fresh = n.notifications.iter().filter(|x| !x.read).map(|x| x.id.to_string()).collect();
        if n.unread > 0 {
            self.read_all(cx);
        }
    }

    /// Marks every notification read here and on the server.
    fn read_all(&mut self, cx: &mut Context<Self>) {
        if let Some(n) = self.notes.as_mut() {
            n.notifications.iter_mut().for_each(|x| x.read = true);
            n.unread = 0;
        }
        online::ask(cx, |c| feed::mark_read(c, None)).detach();
    }

    pub fn seen(&mut self, t: f64) {
        if t > self.seen_at {
            self.seen_at = t;
            prefs::set("nf.seenAt", t);
        }
    }

    /// The version that came by itself was opened: it stops counting.
    pub fn set_whats_new_unread(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.wn_unread != on {
            self.wn_unread = on;
            self.changed(cx);
        }
    }

    /// Your badges and levels not seen yet (the developer's notes and the update count elsewhere). Friends' moments don't.
    pub fn unseen(&self) -> usize {
        if self.is_open {
            return 0;
        }
        let new = |l: &Value| l["at"].as_f64().unwrap_or(0.0) > self.seen_at;
        let mut n = self.levels.iter().filter(|l| new(l)).count() + self.weeks.iter().filter(|l| new(l)).count() + self.note_invites.len() + self.env_invites.len();
        if let Some(b) = self.badges.as_ref().and_then(|b| b["badges"].as_array()) {
            n += b.iter().filter(|b| b["tier"].as_i64().unwrap_or(0) > 0 && (0.0..60.0 * DAY).contains(&(now_ms() - at_ms_key(b, "earnedAt"))) && at_ms_key(b, "earnedAt") > self.seen_at).count();
        }
        n
    }

    /// The bell's number: the unread notifications, the notes of the update, and what you have not seen.
    pub fn bell_count(&self) -> usize {
        self.notes.as_ref().map_or(0, |n| n.unread.max(0) as usize) + usize::from(self.wn_unread) + self.unseen()
    }

    pub fn votes_for(&self, version: &str) -> Vec<String> {
        let v = crate::notes::norm(version);
        self.voted.iter().filter(|(ver, _)| crate::notes::norm(ver) == v).map(|(_, t)| t.clone()).collect()
    }

    /// A badge's id taken as featured beside your name, in the model at once.
    pub fn featured(&self) -> Option<String> {
        self.badges.as_ref().and_then(|b| b["featured"].as_str()).map(str::to_owned)
    }

    pub fn set_featured(&mut self, id: &str) {
        if let Some(b) = self.badges.as_mut() {
            b["featured"] = json!(id);
        }
    }
}

pub fn at_ms_key(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_str).and_then(crate::common::iso_ms).unwrap_or(0.0)
}
