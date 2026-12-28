//! What the corner shows and when (messages.js `showPeek` and what feeds it): the queue, what may interrupt what, what do not
//! disturb holds back, who fired at you, two chats writing one file, the runaway alarm.

use crate::attack::Attacks;
use crate::levelup::Progress;
use crate::world::{Hit, Person, World, flag, int, text};
use crate::{MomentEvent, What};
use gpui::*;
use orbiterm_cloud::feed;
use orbiterm_cloud::social;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

/// A strip (the daily bonus, a rare badge) goes sooner than a card.
const STRIP_SECS: u64 = 6;
const PEEK_SECS: u64 = 12;
/// A notification from the developer stays longer: it's rare, and it's for reading.
const NOTE_SECS: u64 = 30;
/// The flames burn this long, and their card stays three seconds past them.
pub const FIRE_MS: u64 = 7000;
/// No DANGER by then: the card for who fired comes anyway.
const HIT_WAIT: Duration = Duration::from_secs(20);
/// A DANGER that ended this recently was this attack's.
const HIT_AFTER_MS: i64 = 30_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    /// "+120 XP · Daily bonus".
    Xp { gained: i64, level: i64 },
    /// Your card caught fire: the orange flame, or the hottest (`hot`).
    Fire { hot: bool },
    /// A friend's rare badge; `name` is the API's, for one this app doesn't know.
    Rare { who: Person, badge: String, name: String, tier: i64, tiers: i64, rare: f64 },
    /// A notification from the developer.
    Note { title: String, body: String },
    /// Somebody wrote on your profile; `more` others are unread.
    Comment { id: String, by: Person, text: String, at: i64, more: i64 },
    NoteInvite { id: String, owner: Person, title: String, at: i64 },
    EnvInvite { id: String, from: Person, title: String, files: i64, vars: i64, at: i64 },
    /// Two chats writing one file: drawn from `Moments::clashes`.
    Clash,
    /// Who fired at you: drawn from `Moments::hits`.
    Fired,
}

impl Card {
    /// How long it stays; None: until it is closed or over.
    fn secs(&self) -> Option<u64> {
        match self {
            Card::Clash | Card::Fired => None,
            Card::Xp { .. } | Card::Rare { .. } => Some(STRIP_SECS),
            Card::Fire { .. } => Some(FIRE_MS / 1000 + 3),
            Card::Note { .. } => Some(NOTE_SECS),
            _ => Some(PEEK_SECS),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    pub key: String,
    pub file: String,
    pub path: String,
    pub chats: Vec<String>,
}

/// A card slides out this long.
pub(crate) const OUT_MS: u64 = 190;

/// A process left burning a CPU core where nobody sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Runaway {
    pub pid: i64,
    pub started: f64,
    pub cpu: f64,
}

impl Runaway {
    fn key(&self) -> String {
        format!("{}:{}", self.pid, self.started)
    }
}

/// A card on the screen, or on its way out of it.
#[derive(Clone, Debug)]
pub struct Up {
    n: u64,
    pub card: Card,
    pub since: Instant,
    /// It took another's place: it doesn't slide in.
    pub again: bool,
}

#[derive(Default)]
pub struct Moments {
    pub world: World,
    n: u64,
    now: Option<Up>,
    /// The card that slides out.
    gone: Option<Up>,
    /// What the clash and the hit cards draw: kept while they slide out, when their lists are already empty.
    pub(crate) clash_face: Option<(Clash, usize)>,
    pub(crate) hits_face: Vec<Hit>,
    /// The button of a note's invite that was pressed, until the API answers.
    pub(crate) answering: Option<bool>,
    queue: VecDeque<Card>,
    timer: Option<Task<()>>,
    /// Another card of the corner (a chat that needs you, a required restart, a reply being written) is up: nothing of ours goes over it.
    hold: bool,
    pub clashes: Vec<Clash>,
    clash_shut: HashSet<String>,
    /// The runaway alarm, while it is up.
    pub(crate) runaways: Vec<Runaway>,
    alarmed: HashSet<String>,
    quiet: HashSet<String>,
    pub(crate) alarm_on: bool,
    /// When it last sounded: it shakes then.
    pub(crate) alarm_rang: Option<Instant>,
    pub hits: Vec<Hit>,
    waiting_hits: Vec<Hit>,
    hit_gone: HashSet<String>,
    hit_timer: Option<Task<()>>,
    /// The friends whose chats are open on screen: their rockets show in the chat.
    pub(crate) showing: HashSet<String>,
    corner_shown: bool,
    pub(crate) progress: Progress,
    pub(crate) attacks: Attacks,
    pub(crate) orb_tick: Option<(i64, Instant)>,
    ticker: Option<(u64, Task<()>)>,
    watchers: usize,
    _live: Option<Subscription>,
}

impl EventEmitter<MomentEvent> for Moments {}

struct Current(Entity<Moments>);
impl Global for Current {}

/// Makes the one `Moments` of the app, listening to the live line (`Online`), and keeps it as `Moments::global`.
pub fn init(cx: &mut App) -> Entity<Moments> {
    let moments = cx.new(|cx| {
        let mut m = Moments::default();
        m.progress.load();
        m._live = Online::global(cx).map(|o| {
            cx.subscribe(&o, |this: &mut Moments, _, ev: &OnlineEvent, cx| {
                if let OnlineEvent::Live(v) = ev {
                    this.take(v, cx);
                }
            })
        });
        m
    });
    cx.set_global(Current(moments.clone()));
    moments
}

impl Moments {
    pub fn global(cx: &App) -> Option<Entity<Moments>> {
        Some(cx.try_global::<Current>()?.0.clone())
    }

    /// The friends snapshot (`Friends::get`), after every change of it: who the people are, your status, the rules of the ship.
    pub fn set_snapshot(&mut self, snap: &Value, cx: &mut Context<Self>) {
        let was_dnd = self.world.dnd();
        self.world.set_snapshot(snap);
        self.restore_hits(cx);
        if !self.world.me.hit_card {
            self.waiting_hits.clear();
            if !self.hits.is_empty() {
                self.hits.clear();
                self.show_fired(cx);
            }
        }
        // Do not disturb ended: a level-up or the flames it held play now.
        if was_dnd && !self.world.dnd() {
            self.play(cx);
            self.ignite(cx);
        }
        self.ticking(cx);
        cx.notify();
    }

    /// Another card of the corner (a chat that needs you, a required restart, a reply being written) is up or gone: ours wait.
    pub fn set_hold(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.hold == on {
            return;
        }
        self.hold = on;
        if !on {
            self.next(cx);
        }
    }

    /// The friends whose chats are open on screen (and really seen): a rocket from one of them shows in the chat, and the card
    /// for it goes.
    pub fn set_showing(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        self.showing = ids.into_iter().collect();
        let here: Vec<String> = self.hits.iter().filter(|h| self.showing.contains(&h.fid)).map(|h| h.fid.clone()).collect();
        for fid in here {
            self.seen_from(&fid, cx);
        }
    }

    // ---------- the live line ----------

    /// What the live line says (`OnlineEvent::Live`). `init` subscribes to it; call this only when the app routes it itself.
    pub fn take(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let dnd = self.world.dnd();
        match text(ev, "type") {
            "notification" => {
                crate::play("request");
                if dnd {
                    return;
                }
                let n = &ev["notification"];
                if text(n, "kind") == "profile_comment" {
                    return self.comment_card(n.clone(), cx);
                }
                self.show(Card::Note { title: text(n, "title").into(), body: text(n, "body").into() }, cx);
            }
            "notification_gone" => {
                let id = ev.get("id").map(|v| v.to_string().trim_matches('"').to_owned()).unwrap_or_default();
                self.queue.retain(|c| !matches!(c, Card::Comment { id: i, .. } if *i == id));
                if matches!(self.up(), Some(Card::Comment { id: i, .. }) if *i == id) {
                    self.hide(cx);
                }
            }
            "note.invite" => {
                let n = &ev["note"];
                if !flag(n, "pending") {
                    return;
                }
                crate::play("request");
                if !dnd {
                    let card = Card::NoteInvite { id: text(n, "id").into(), owner: Person::from(&n["owner"]), title: text(n, "title").into(), at: crate::now_ms() };
                    self.show(card, cx);
                }
            }
            "note.invite_gone" => self.taken_back(|c| matches!(c, Card::NoteInvite { id, .. } if id == text(ev, "id")), cx),
            "env.invite" => {
                let n = &ev["share"];
                if !flag(n, "pending") {
                    return;
                }
                crate::play("request");
                if !dnd {
                    let from = if n["invitedBy"].is_object() { &n["invitedBy"] } else { &n["owner"] };
                    let card = Card::EnvInvite {
                        id: text(n, "id").into(),
                        from: Person::from(from),
                        title: text(n, "title").into(),
                        files: n["files"].as_array().map_or(0, |a| a.len() as i64),
                        vars: int(n, "vars"),
                        at: crate::now_ms(),
                    };
                    self.show(card, cx);
                }
            }
            "env.invite_gone" => self.taken_back(|c| matches!(c, Card::EnvInvite { id, .. } if id == text(ev, "id")), cx),
            "xp" => self.progress_event(ev, cx),
            "attack_landed" => self.attack_landed(&ev["attack"], cx),
            "attack_seen" => {
                let ids: Vec<String> = ev["ids"].as_array().into_iter().flatten().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).collect();
                self.attack_seen(&ids, cx);
            }
            "feed" => self.rare_in(&ev["line"], cx),
            "fire_test" => self.fire_test(int(ev, "fire"), cx),
            "badge" => self.badge_event(&ev["badges"], flag(ev, "quiet"), cx),
            "attack" => self.arrive(ev, false, cx),
            "attack_cancel" => self.cancelled(&ev["from"]["id"], cx),
            "orb" => {
                self.world.take_orb(&ev["orb"]);
                self.orb_moved(ev, cx);
            }
            "orb_settings" => {
                self.world.take_orb(&ev["settings"]);
                cx.notify();
            }
            _ => {}
        }
    }

    fn taken_back(&mut self, is: impl Fn(&Card) -> bool, cx: &mut Context<Self>) {
        self.queue.retain(|c| !is(c));
        if self.up().is_some_and(is) {
            self.hide(cx);
        }
    }

    pub(crate) fn enqueue(&mut self, card: Card) {
        if !self.queue.contains(&card) {
            self.queue.push_back(card);
        }
    }

    pub(crate) fn enqueue_front(&mut self, card: Card) {
        if !self.queue.contains(&card) {
            self.queue.push_front(card);
        }
    }

    // ---------- the corner ----------

    /// The card that is up, not one on its way out.
    pub fn up(&self) -> Option<&Card> {
        self.now.as_ref().map(|u| &u.card)
    }

    /// What the corner draws, and whether it is on its way out. Nothing while the alarm is up.
    pub(crate) fn drawn(&self) -> Option<(&Up, bool)> {
        if self.alarm_on {
            return None;
        }
        self.now.as_ref().map(|u| (u, false)).or_else(|| self.gone.as_ref().map(|u| (u, true)))
    }

    /// Puts a card up (messages.js `showPeek`): behind the alarm or another card of the corner it waits; who fired at you comes back
    /// after whatever goes over it, any other card is over when a new one takes its place.
    pub fn show(&mut self, card: Card, cx: &mut Context<Self>) {
        if card == Card::Fired && self.hits.is_empty() {
            return self.next(cx);
        }
        if self.alarm_on || self.hold {
            return self.enqueue(card);
        }
        let old = self.now.take();
        if card != Card::Fired && matches!(&old, Some(u) if u.card == Card::Fired) {
            self.enqueue_front(Card::Fired);
        }
        if matches!(card, Card::Xp { .. }) {
            crate::play("xp");
        }
        self.n += 1;
        let n = self.n;
        self.timer = card.secs().map(|s| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(s)).await;
                let _ = this.update(cx, |m, cx| {
                    if m.now.as_ref().is_some_and(|u| u.n == n) {
                        m.hide(cx);
                    }
                });
            })
        });
        self.gone = None;
        self.answering = None;
        self.now = Some(Up { n, card, since: Instant::now(), again: old.is_some() });
        self.sync(cx);
    }

    /// The card slides out; what waits comes after it.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        let Some(up) = self.now.take() else { return };
        let n = up.n;
        self.gone = Some(Up { since: Instant::now(), ..up });
        self.sync(cx);
        self.later(OUT_MS, cx, move |m, cx| {
            if m.gone.take_if(|u| u.n == n).is_some() {
                m.next(cx);
                m.sync(cx);
            }
        });
    }

    /// What comes after a card: the files two chats write, then the queue.
    fn next(&mut self, cx: &mut Context<Self>) {
        if self.now.is_some() || self.gone.is_some() || self.alarm_on || self.hold || self.progress.takeover.is_some() {
            return;
        }
        if !self.clashes.is_empty() {
            self.show(Card::Clash, cx);
        } else if let Some(card) = self.queue.pop_front() {
            self.show(card, cx);
        }
    }

    /// A takeover or the alarm ended: the corner may go on.
    pub(crate) fn resume(&mut self, cx: &mut Context<Self>) {
        self.next(cx);
    }

    /// Tells the app that the corner has a card (or another one), or none.
    fn sync(&mut self, cx: &mut Context<Self>) {
        if !self.hits.is_empty() {
            self.hits_face = self.hits.clone();
        }
        if let Some(c) = self.clashes.last() {
            self.clash_face = Some((c.clone(), self.clashes.len() - 1));
        }
        match self.drawn().map(|(u, _)| self.size_of(&u.card)) {
            Some(size) => {
                self.corner_shown = true;
                cx.emit(MomentEvent::Show { size });
            }
            None if std::mem::take(&mut self.corner_shown) => cx.emit(MomentEvent::Hide),
            None => {}
        }
        self.ticking(cx);
        cx.notify();
    }

    /// About how large a card is, in em. The corner takes what it needs; this is for a window made before it is drawn.
    fn size_of(&self, card: &Card) -> (f32, f32) {
        let (w, h) = match card {
            Card::Xp { .. } | Card::Fire { .. } => (372.0, 31.0),
            Card::Note { .. } => (372.0, 90.0),
            Card::Rare { .. } => (520.0, 31.0),
            Card::Comment { .. } => (372.0, 125.0),
            Card::NoteInvite { .. } => (372.0, 135.0),
            Card::EnvInvite { .. } => (376.0, 170.0),
            Card::Clash => (372.0, 70.0),
            Card::Fired if self.hits_face.len() > 1 => (372.0, 80.0 + 40.0 * self.hits_face.len() as f32),
            Card::Fired => (372.0, 150.0),
        };
        (w / orbiterm_ui::TEXT, h / orbiterm_ui::TEXT)
    }

    /// The card's × or Esc: what going away means for it.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        match self.up() {
            Some(Card::Fired) => self.seen_all(cx),
            Some(Card::Clash) => {
                self.shut_clashes();
                self.hide(cx);
            }
            _ => self.hide(cx),
        }
    }

    /// A click on a card that only opens something.
    pub fn open(&mut self, what: What, cx: &mut Context<Self>) {
        if what == What::Clash {
            self.shut_clashes();
        }
        self.hide(cx);
        cx.emit(MomentEvent::Open(what));
    }

    /// Accept or Decline on a shared note's invite: the API first, then the note opens. An error leaves the card as it was.
    pub(crate) fn answer_note(&mut self, id: String, yes: bool, cx: &mut Context<Self>) {
        if self.answering.is_some() {
            return;
        }
        self.answering = Some(yes);
        cx.notify();
        let me = self.world.me.id.clone();
        let ask = online::ask(cx, {
            let id = id.clone();
            move |c| if yes { social::accept_note(c, &id) } else { social::leave_note(c, &id, &me) }
        });
        cx.spawn(async move |this, cx| {
            let done = ask.await.is_ok();
            let _ = this.update(cx, |m, cx| {
                let up = matches!(m.up(), Some(Card::NoteInvite { id: i, .. }) if *i == id);
                if up {
                    m.answering = None;
                    cx.notify();
                }
                if !done {
                    return;
                }
                crate::play(if yes { "accept" } else { "decline" });
                if up {
                    m.hide(cx);
                }
                cx.emit(MomentEvent::Open(if yes { What::Note(id) } else { What::NoteDeclined(id) }));
            });
        })
        .detach();
    }

    /// Open or Decline on a shared env's invite: the app answers it.
    pub(crate) fn answer_env(&mut self, id: String, open: bool, cx: &mut Context<Self>) {
        crate::play(if open { "accept" } else { "decline" });
        self.open(What::Env { id, open }, cx);
    }

    // ---------- a comment on your profile ----------

    /// One card for all the unread ones, as Steam rolls them up: the newest, and "+N" for the others still unread (asked from
    /// the API now: the dashboard may have read some since).
    fn comment_card(&mut self, n: Value, cx: &mut Context<Self>) {
        let p = &n["params"];
        let by = if p["by"].is_object() { Person::from(&p["by"]) } else { Person { name: text(p, "name").into(), ..Default::default() } };
        let said = if p["text"].is_string() { text(p, "text").to_owned() } else { text(&n, "body").to_owned() };
        let id = n.get("id").map(|v| v.to_string().trim_matches('"').to_owned()).unwrap_or_default();
        let at = match n.get("at") {
            Some(v) => crate::world::millis(Some(v)),
            None => crate::now_ms(),
        };
        let ask = online::ask(cx, feed::list);
        cx.spawn(async move |this, cx| {
            let list = ask.await.ok();
            let _ = this.update(cx, |m, cx| {
                // Taken back meanwhile (the comment was deleted), or do-not-disturb went on.
                if m.world.dnd() || list.as_ref().is_some_and(|l| !l.notifications.iter().any(|x| x.id.to_string() == id)) {
                    return;
                }
                let more = list.map_or(0, |l| l.notifications.iter().filter(|x| x.kind.as_deref() == Some("profile_comment") && !x.read && x.id.to_string() != id).count() as i64);
                m.queue.retain(|c| !matches!(c, Card::Comment { .. }));
                m.show(Card::Comment { id: id.clone(), by: by.clone(), text: said.clone(), at, more }, cx);
            });
        })
        .detach();
    }

    // ---------- a friend's rare badge ----------

    /// A friend's rare badge, with the community feed on: a strip like "is now online", never over a message.
    fn rare_in(&mut self, line: &Value, cx: &mut Context<Self>) {
        if text(line, "kind") != "badge" || !line["who"].is_object() || !self.world.me.feed || self.world.dnd() {
            return;
        }
        let who = Person::from(&line["who"]);
        if !flag(line, "dev") && self.world.friend(&who.id).is_none() {
            return;
        }
        // Over a strip only.
        if !matches!(self.up(), None | Some(Card::Xp { .. } | Card::Rare { .. } | Card::Fired)) {
            return;
        }
        let b = &line["badge"];
        let tiers = int(b, "tiers").max(if flag(b, "tiered") { 2 } else { 1 });
        let rare = b.get("rare").and_then(Value::as_f64).unwrap_or(0.0);
        self.show(Card::Rare { who, badge: text(b, "id").into(), name: text(b, "name").into(), tier: int(b, "tier"), tiers, rare }, cx);
    }

    // ---------- two chats writing the same file ----------

    /// files.heat's collision: it comes as a chat that needs you does, after those, and stays until the collision is over or it's
    /// put away. Not held back on do-not-disturb either.
    pub fn add_clash(&mut self, c: Clash, cx: &mut Context<Self>) {
        if c.key.is_empty() || self.clash_shut.contains(&c.key) {
            return;
        }
        self.clashes.retain(|x| x.key != c.key);
        self.clashes.push(c);
        crate::play("clash");
        self.show_clash(cx);
    }

    pub fn clash_over(&mut self, key: &str, cx: &mut Context<Self>) {
        self.clash_shut.remove(key);
        let before = self.clashes.len();
        self.clashes.retain(|x| x.key != key);
        if self.clashes.len() == before || self.up() != Some(&Card::Clash) {
            return;
        }
        if self.clashes.is_empty() { self.hide(cx) } else { self.sync(cx) }
    }

    fn show_clash(&mut self, cx: &mut Context<Self>) {
        if self.alarm_on || self.progress.takeover.is_some() || self.hold {
            return;
        }
        match self.up().cloned() {
            Some(Card::Clash) => return self.sync(cx),
            Some(old) => self.enqueue_front(old),
            None => {}
        }
        self.show(Card::Clash, cx);
    }

    fn shut_clashes(&mut self) {
        for c in self.clashes.drain(..) {
            self.clash_shut.insert(c.key);
        }
    }

    // ---------- who fired at me ----------

    /// The blast came, 10 s after the fire (a cancelled lock never sends it): the card for it. Their chat open: that is where it
    /// shows. Off in Settings, or do not disturb: only the line in the chat.
    fn attack_landed(&mut self, a: &Value, cx: &mut Context<Self>) {
        if flag(a, "mine") || !a["from"].is_object() {
            return;
        }
        let h = Hit::from(a);
        // Your own shield on the card: this attack's end, if later than the one known.
        if h.shield_until > self.world.me.shield_until {
            self.world.me.shield_until = h.shield_until;
        }
        if !self.world.me.hit_card || self.world.dnd() || self.showing.contains(&h.fid) {
            return;
        }
        if self.hit_known(&h.id) {
            return;
        }
        // The banner, or the ship's show, is up now: the card follows it. Its banner ended a moment ago: now. None showed (DANGER
        // already came, or an old app): after 20 s anyway.
        if !self.danger_up() && crate::now_ms() - self.attacks.danger_end < HIT_AFTER_MS {
            self.add_hit(h, cx);
        } else {
            self.wait_hit(h, cx);
        }
    }

    fn hit_known(&self, id: &str) -> bool {
        self.hit_gone.contains(id) || self.hits.iter().any(|x| x.id == id) || self.waiting_hits.iter().any(|x| x.id == id)
    }

    fn wait_hit(&mut self, h: Hit, cx: &mut Context<Self>) {
        self.waiting_hits.push(h);
        if self.hit_timer.is_none() {
            self.hit_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HIT_WAIT).await;
                let _ = this.update(cx, |m, cx| m.after_danger(cx));
            }));
        }
    }

    /// A DANGER banner just ended (and the show with it): the card that says who fired comes now, never over the banner, never
    /// before the blast.
    pub(crate) fn after_danger(&mut self, cx: &mut Context<Self>) {
        self.hit_timer = None;
        for h in std::mem::take(&mut self.waiting_hits) {
            if self.world.me.hit_card && !self.world.dnd() && !self.showing.contains(&h.fid) {
                self.add_hit(h, cx);
            }
        }
    }

    fn add_hit(&mut self, h: Hit, cx: &mut Context<Self>) {
        if self.hits.iter().any(|x| x.id == h.id) {
            return;
        }
        self.hits.push(h);
        self.hits.sort_by_key(|h| std::cmp::Reverse(h.at));
        self.hits.truncate(8);
        self.show_fired(cx);
    }

    /// The friends list came with the rockets not seen yet: the card after a restart or an update.
    fn restore_hits(&mut self, cx: &mut Context<Self>) {
        let list = self.world.me.unseen.clone();
        if list.is_empty() || !self.world.me.hit_card || self.world.dnd() {
            return;
        }
        for h in list {
            if self.hit_known(&h.id) || self.showing.contains(&h.fid) {
                continue;
            }
            if self.danger_up() { self.wait_hit(h, cx) } else { self.add_hit(h, cx) }
        }
    }

    /// The card as it stands now: put up, drawn again in place, or taken down. Behind something that is on screen it waits.
    fn show_fired(&mut self, cx: &mut Context<Self>) {
        if self.hits.is_empty() {
            self.queue.retain(|c| *c != Card::Fired);
            if self.up() == Some(&Card::Fired) {
                self.hide(cx);
            }
        } else if self.up() == Some(&Card::Fired) {
            self.sync(cx);
        } else if self.now.is_some() || self.progress.takeover.is_some() {
            self.enqueue(Card::Fired);
        } else {
            self.show(Card::Fired, cx);
        }
    }

    /// Seen: those rockets leave the card (and the API, so your other computers follow). Kept in `hit_gone`, so a friends list
    /// loaded before the API took it doesn't bring the card back.
    fn seen_ids(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        self.hit_gone.extend(ids.iter().cloned());
        let send = ids.clone();
        online::ask(cx, move |c| social::attacks_seen(c, &send)).detach();
        self.show_fired(cx);
    }

    /// The card's × (or Esc): the ones on it.
    pub fn seen_all(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.hits.drain(..).map(|h| h.id).collect();
        self.seen_ids(ids, cx);
    }

    /// Their chat opened or Fire back pressed: their rockets are seen.
    pub fn seen_from(&mut self, fid: &str, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.hits.iter().filter(|h| h.fid == fid).map(|h| h.id.clone()).collect();
        self.hits.retain(|h| h.fid != fid);
        self.waiting_hits.retain(|h| h.fid != fid);
        self.seen_ids(ids, cx);
    }

    /// Another of your computers saw them.
    fn attack_seen(&mut self, ids: &[String], cx: &mut Context<Self>) {
        self.hit_gone.extend(ids.iter().cloned());
        let n = self.hits.len();
        self.hits.retain(|h| !ids.contains(&h.id));
        self.waiting_hits.retain(|h| !ids.contains(&h.id));
        if self.hits.len() != n {
            self.show_fired(cx);
        }
    }

    /// A click on a row of the card, or its picture: that chat.
    pub fn open_chat_of_hit(&mut self, fid: &str, cx: &mut Context<Self>) {
        self.seen_from(fid, cx);
        cx.emit(MomentEvent::Open(What::Chat(fid.to_owned())));
    }

    // ---------- the runaway alarm ----------

    /// The processes the app finds burning a core (`Runaways`), now. A new one sounds the alarm in the middle of the screen; it
    /// stays until Ignore (that puts them away until another one starts), Details, or the processes are gone. The corner's cards
    /// wait under it.
    pub fn set_runaways(&mut self, list: Vec<Runaway>, cx: &mut Context<Self>) {
        let now: HashSet<String> = list.iter().map(Runaway::key).collect();
        self.alarmed.retain(|k| now.contains(k));
        self.runaways = list;
        let fresh = self.loud().iter().any(|r| !self.alarmed.contains(&r.key()));
        for r in &self.runaways {
            self.alarmed.insert(r.key());
        }
        if fresh {
            return self.alarm(true, cx);
        }
        if self.alarm_on {
            if self.loud().is_empty() { self.alarm_over(cx) } else { self.alarm(false, cx) }
        }
    }

    pub(crate) fn loud(&self) -> Vec<&Runaway> {
        self.runaways.iter().filter(|r| !self.quiet.contains(&r.key())).collect()
    }

    fn alarm(&mut self, sound: bool, cx: &mut Context<Self>) {
        self.alarm_on = true;
        if sound {
            self.alarm_rang = Some(Instant::now());
        }
        cx.emit(MomentEvent::Alarm { size: Some(crate::alarm::SIZE) });
        if sound {
            // sample: an alarm is not held back by do not disturb
            crate::sample("alarm", 1.0, 0.0);
        }
        self.sync(cx);
    }

    fn alarm_over(&mut self, cx: &mut Context<Self>) {
        self.alarm_on = false;
        cx.emit(MomentEvent::Alarm { size: None });
        self.sync(cx);
        self.resume(cx);
    }

    pub fn alarm_ignore(&mut self, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.runaways.iter().map(Runaway::key).collect();
        self.quiet.extend(keys);
        self.alarm_over(cx);
    }

    pub fn alarm_details(&mut self, cx: &mut Context<Self>) {
        self.alarm_over(cx);
        cx.emit(MomentEvent::Open(What::Danger));
    }

    pub fn alarm_text(&self) -> (usize, i64) {
        let list = self.loud();
        (list.len(), list.iter().map(|r| r.cpu).fold(0.0, f64::max).round() as i64)
    }

    // ---------- your ORB ----------

    /// Your ORB moved: the figure to tick over the top bar's chip (not for slow earning or tiny moves), for 1.1 s.
    fn orb_moved(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let delta = int(ev, "delta");
        if text(ev, "kind") == "earn" || delta.abs() < 100 {
            return;
        }
        self.orb_tick = Some((delta, Instant::now()));
        self.later(1150, cx, |m, cx| {
            if m.orb_tick.is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(1100)) {
                m.orb_tick = None;
                cx.notify();
            }
        });
        cx.notify();
    }

    /// The change to show now over the ORB chip (signed units), while it lasts.
    pub fn orb_delta(&self) -> Option<i64> {
        self.orb_tick.map(|(d, _)| d)
    }

    /// A ship is at you, or its DANGER is up.
    fn danger_up(&self) -> bool {
        self.attacks.run.is_some() || self.attacks.danger.is_some()
    }

    // ---------- a second a time ----------

    /// A view that shows a countdown is up, or gone: the clock runs only for those.
    pub fn watch(&mut self, on: bool, cx: &mut Context<Self>) {
        self.watchers = if on { self.watchers + 1 } else { self.watchers.saturating_sub(1) };
        self.ticking(cx);
    }

    /// Starts, keeps or stops the clock the countdowns are drawn again by.
    pub(crate) fn ticking(&mut self, cx: &mut Context<Self>) {
        let Some(ms) = self.next_tick() else {
            self.ticker = None;
            return;
        };
        if self.ticker.as_ref().is_none_or(|t| t.0 > ms) {
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                let _ = this.update(cx, |m, cx| {
                    m.ticker = None;
                    cx.notify();
                    m.ticking(cx);
                });
            });
            self.ticker = Some((ms, task));
        }
    }

    /// When something a view shows reads differently: in a second while one counts m:ss, later for hours and for "2 min ago".
    fn next_tick(&self) -> Option<u64> {
        let left = (self.watchers > 0).then(|| if self.attacks.counting() { Some(0) } else { self.world.ends().chain(self.attacks.day_ends()).map(|t| t - self.world.api_now()).filter(|t| *t > 0).min() }).flatten();
        match left {
            Some(ms) if ms < 3_600_000 => Some(1000),
            Some(_) => Some(20_000),
            None => (self.up() == Some(&Card::Fired)).then_some(30_000),
        }
    }
}
