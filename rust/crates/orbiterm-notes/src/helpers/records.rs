//! Who works for whom, and what became of it: each helper's state as the looks at it find it.

use super::news::{Kind, Note};
use super::words::News;
use super::work::{State as Doing, Work};
use super::{Helpers, State, agent, now, on};
use crate::mcp::{Target, send};
use orbiterm_base::links::{Links, START_WINDOW};
use orbiterm_base::proc;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// A giver whose AI has quit (its shell still there) this many seconds ago has ended, and its helpers end with it.
const GIVER_AWAY: f64 = 4.0;
/// A turn that ended is told this many seconds later: by then the AI has written its last reply down.
const SETTLED: f64 = 1.0;
/// A helper that hasn't begun its work after this many seconds may need the user (a question in its pane nobody else sees).
const STUCK_AFTER: f64 = 60.0;
/// An AI missing from the engine's list this long (its shell still there) has quit.
pub(super) const AWAY: f64 = 15.0;

/// One helper started through the tools. The giver and the helper are known by their terminals' session names; the AI session ids
/// behind them change (/clear, an account switch) and are looked up each time. Times are `now`'s seconds.
#[derive(Clone, Debug)]
pub(super) struct Record {
    pub id: String,
    pub kind: String,
    pub giver: String,
    pub helper: String,
    pub name: String,
    pub folder: String,
    pub started: f64,
    /// The helper's AI was seen running (it can't be "not started" any more).
    pub seen: bool,
    /// It worked on the last prompt; what its last reply was when that prompt went in, and when that was.
    pub worked: bool,
    pub baseline: Option<String>,
    pub sent_at: f64,
    /// How many turns it had ended by its own count at the last look, and when that prompt went in.
    pub ends: u32,
    pub ends_at: u32,
    pub idle_since: Option<f64>,
    /// The dashboard showed it at work on that prompt (its planet comes to life with that).
    pub shown: bool,
    /// The prompt it is on (task = 1), the last one whose end was reported to the giver, and the other news already reported.
    pub turn: u32,
    pub finished_turn: u32,
    pub needs_noted: bool,
    pub gone_noted: bool,
    /// The giver was told that it hasn't begun.
    pub stuck_noted: bool,
    /// Stays open when its giver ends (start_helper's keep_open).
    pub outlive: bool,
    /// What it last told its giver itself (message_giver), in which turn, and whether the giver has it.
    pub said: Option<String>,
    pub said_turn: u32,
    pub said_seen: bool,
    /// Since when its AI hasn't shown on the engine's list although it was seen (an account switch, one look that missed it).
    pub missing_since: Option<f64>,
}

impl Record {
    pub fn new(id: String, kind: &str, giver: String, helper: String) -> Self {
        let t = now();
        Self {
            id, kind: kind.to_owned(), giver, helper, name: String::new(), folder: String::new(), started: t, seen: false, worked: false, baseline: None,
            sent_at: t, ends: 0, ends_at: 0, idle_since: None, shown: false, turn: 1, finished_turn: 0, needs_noted: false, gone_noted: false,
            stuck_noted: false, outlive: false, said: None, said_turn: 0, said_seen: true, missing_since: None,
        }
    }

    pub fn title(&self) -> &str {
        agent::named(&self.kind).map_or(&self.kind, |a| a.title)
    }

    /// Whether its turn is over: by its own count, or it has stood idle long enough after work.
    pub fn over(&self, w: &Work) -> bool {
        if !matches!(w.state, Doing::Idle | Doing::Failed) {
            return false;
        }
        let idle = self.idle_since.map_or(0.0, |since| now() - since);
        if w.ends.unwrap_or(0) > self.ends_at { idle >= SETTLED } else { self.worked && idle >= w.settle }
    }

    /// It should have begun its work long ago: something in its pane may wait for the user. Not one that worked before (a restart).
    pub fn stuck(&self) -> bool {
        !self.worked && now() - self.sent_at >= STUCK_AFTER
    }

    /// Its last end isn't news any more: it goes on.
    fn goes_on(&mut self) {
        self.finished_turn = self.finished_turn.min(self.turn - 1);
    }
}

/// Whether an AI ran in a giver's shell (by its pid: an account switch starts a new one) and since when it hasn't.
#[derive(Clone, Copy)]
pub(super) struct GiverAi {
    shell: i32,
    seen: bool,
    gone: Option<f64>,
}

/// What a helper is at.
pub(super) enum Phase {
    Starting,
    /// Missing for a moment only.
    Away,
    Working(Target),
    NeedsYou(Target),
    Idle(Target),
    Ended,
}

impl State {
    pub fn of(&self, giver: &str) -> Vec<Record> {
        self.records.iter().filter(|r| r.giver == giver).cloned().collect()
    }

    pub fn change(&mut self, id: &str, f: impl FnOnce(&mut Record)) {
        if let Some(r) = self.records.iter_mut().find(|r| r.id == id) {
            f(r);
        }
    }
}

impl Helpers {
    pub(super) fn alive(&self, r: &Record) -> bool {
        // One not seen yet counts for as long as its shell lives (stuck on a trust question, it still holds its place).
        self.host.shell_pid(&r.helper).is_some() && (!r.seen || !matches!(self.phase(r), Phase::Ended))
    }

    pub(super) fn phase(&self, r: &Record) -> Phase {
        if self.host.shell_pid(&r.helper).is_none() {
            return Phase::Ended;
        }
        let Some(t) = self.target(r) else {
            // Seen before and gone now: the AI quit (its pane's shell stays). Not seen yet: it is still starting, or waits in its pane
            // for an answer the engine can't see (a folder's trust question, a sign-in).
            return if !r.seen {
                Phase::Starting
            } else if r.missing_since.is_some_and(|since| now() - since >= AWAY) {
                Phase::Ended
            } else {
                Phase::Away
            };
        };
        match t.work.state {
            Doing::Blocked => Phase::NeedsYou(t),
            Doing::Working => Phase::Working(t),
            _ if r.finished_turn >= r.turn || r.over(&t.work) => Phase::Idle(t),
            // Idle before it began, or between two steps of its work: not finished.
            _ if r.worked => Phase::Working(t),
            _ => Phase::Starting,
        }
    }

    // ---------- ending together, as the giver's own programs would ----------

    /// The chats still running that end with these sessions: their helpers, and those ones' helpers.
    pub fn dependents(&self, names: &[String]) -> HashSet<String> {
        let s = self.state.lock();
        let (mut out, mut next) = (HashSet::new(), names.to_vec());
        while let Some(n) = next.pop() {
            for r in s.records.iter().filter(|r| r.giver == n && !r.outlive && !names.contains(&r.helper)) {
                if self.host.shell_pid(&r.helper).is_some() && out.insert(r.helper.clone()) {
                    next.push(r.helper.clone());
                }
            }
        }
        out
    }

    /// The session `name` ended: its pane was `closed` by the user, or its shell exited by itself with `code`. The helpers it started
    /// end with it, except the ones started to stay. Not when the app quits: they come back together with it (`restore`).
    pub fn ended(&self, name: &str, closed: bool, code: Option<u32>) {
        if self.host.stopping() {
            return;
        }
        let mut s = self.state.lock();
        if let Some(at) = s.records.iter().position(|r| r.helper == name && !r.gone_noted) {
            let r = s.records[at].clone();
            // During a wait for it the wait returns "ended": not marked told here, a cancelled wait leaves it for the next look.
            if on() && s.waiting.get(&r.id).is_none_or(|n| *n == 0) {
                s.records[at].gone_noted = true;
                s.queue(&r, Kind::Gone, if closed { News::Closed } else { News::Ended(code) });
                self.look_in(0.0);
            }
        }
        drop(s);
        self.giver_ended(name);
    }

    fn giver_ended(&self, name: &str) {
        let mut s = self.state.lock();
        let (mine, rest): (Vec<Record>, Vec<Record>) = std::mem::take(&mut s.records).into_iter().partition(|r| r.giver == name);
        s.records = rest;
        if mine.is_empty() {
            return;
        }
        s.notes.remove(name);
        s.giver_ai.remove(name);
        s.unsaved = true;
        drop(s);
        self.look_in(0.0);
        for r in mine.iter().filter(|r| !r.outlive) {
            self.host.end_helper(&r.helper);
        }
    }

    /// The givers whose AI has quit while their shell stays (/exit, Ctrl-C).
    fn quit_givers(&self) -> Vec<String> {
        let t0 = now();
        let givers: HashSet<String> = self.state.lock().records.iter().filter(|r| !r.outlive).map(|r| r.giver.clone()).collect();
        let mut out = Vec::new();
        for g in givers {
            let Some(shell) = self.host.shell_pid(&g) else { continue };
            let runs = proc::descendants(shell, 3).into_iter().any(|p| agent::running(p).is_some() || orbiterm_base::ais::other_ai(p).is_some());
            let mut s = self.state.lock();
            let ai = s.giver_ai.entry(g.clone()).or_insert(GiverAi { shell, seen: false, gone: None });
            if ai.shell != shell {
                *ai = GiverAi { shell, seen: false, gone: None };
            }
            if runs {
                (ai.seen, ai.gone) = (true, None);
            } else if ai.seen {
                let since = *ai.gone.get_or_insert(t0);
                if t0 - since >= GIVER_AWAY {
                    out.push(g);
                } else {
                    self.look_in(since + GIVER_AWAY - t0);
                }
            }
        }
        out
    }

    // ---------- the look ----------

    /// Keeps each record's state (seen, worked, quiet since, missing since) and turns what happened into notes for the giver.
    /// Nothing when the app is quitting or the switch is off. Then tries the notes that wait.
    pub(super) fn refresh(&self) {
        if !on() {
            return self.state.lock().notes.clear();
        }
        let _look = self.look.lock();
        if self.state.lock().records.is_empty() {
            return;
        }
        let stopping = self.host.stopping();
        if !stopping {
            for g in self.quit_givers() {
                self.giver_ended(&g);
            }
        }
        let targets = send::targets(&*self.host, true);
        self.look_for_quick(&targets);
        let mut state = self.state.lock();
        let s = &mut *state;
        for i in 0..s.records.len() {
            let mut r = s.records[i].clone();
            // What it said itself: a note, or the answer of a wait for it that runs.
            if !r.said_seen && s.tell(&r, Kind::Said, News::Said, stopping) {
                r.said_seen = true;
            }
            match targets.iter().find(|t| t.screen == r.helper) {
                Some(t) => self.met(s, &mut r, t, stopping),
                None => self.missed(s, &mut r, stopping),
            }
            s.records[i] = r;
        }
        drop(state);
        self.deliver(&targets);
    }

    /// Its AI is on the engine's list.
    fn met(&self, s: &mut State, r: &mut Record, t: &Target, stopping: bool) {
        r.seen = true;
        // Back after being missed: it hadn't ended.
        r.missing_since = None;
        if std::mem::take(&mut r.gone_noted) {
            s.drop_notes(&r.id, &[Kind::Gone]);
        }
        let w = &t.work;
        r.ends = w.ends.unwrap_or(r.ends);
        r.shown |= t.brief.status == "busy";
        match w.state {
            Doing::Working => {
                (r.worked, r.idle_since, r.needs_noted) = (true, None, false);
                // Worked again: its next finish is news again, whether the last one was told or its note was dropped. Not for a guess
                // from the CPU once its note was typed: a blip of an idle program is no work.
                if !w.guessed || s.has_note(&r.id, Kind::Finished) {
                    r.goes_on();
                }
                s.drop_notes(&r.id, &[Kind::Finished, Kind::Needs, Kind::Stuck]);
            }
            Doing::Blocked => {
                r.idle_since = None;
                s.drop_notes(&r.id, &[Kind::Finished, Kind::Stuck]);
                r.goes_on();
                r.needs_noted = r.needs_noted || s.tell(r, Kind::Needs, News::NeedsYou, stopping);
            }
            Doing::Idle | Doing::Failed => {
                r.needs_noted = false;
                s.drop_notes(&r.id, &[Kind::Needs]);
                r.idle_since.get_or_insert_with(now);
                self.rests(s, r, w, stopping);
            }
        }
    }

    /// It stands idle: done, between two steps, or not begun yet.
    fn rests(&self, s: &mut State, r: &mut Record, w: &Work, stopping: bool) {
        if r.over(w) {
            r.worked = true;
            let news = if w.state == Doing::Failed { News::Failed } else { News::Finished { seems: w.guessed } };
            // Told by itself already (message_giver), or now.
            if r.finished_turn < r.turn && (r.said_turn == r.turn || s.tell(r, Kind::Finished, news, stopping)) {
                (r.finished_turn, r.ends_at) = (r.turn, r.ends);
            }
        } else if r.finished_turn < r.turn {
            if r.stuck() && !r.stuck_noted {
                r.stuck_noted = s.tell(r, Kind::Stuck, News::NeedsYou, stopping);
            }
            // Nothing says when the time is up.
            if r.worked || r.ends > r.ends_at {
                self.look_in(1.0);
            } else if !r.stuck_noted {
                self.look_in((r.sent_at + STUCK_AFTER - now()).max(1.0));
            }
        }
    }

    /// Its pane is gone, or its AI has stayed away for `AWAY` seconds (its pane's shell stays): ended. A look that missed it for a
    /// moment (an account switch) isn't.
    fn missed(&self, s: &mut State, r: &mut Record, stopping: bool) {
        let live = self.host.shell_pid(&r.helper).is_some();
        if r.gone_noted {
            return;
        }
        if live && !r.seen {
            // No session on the list yet: a sign-in or a trust question may hold it.
            if r.stuck() && !r.stuck_noted {
                r.stuck_noted = s.tell(r, Kind::Stuck, News::NeedsYou, stopping);
            } else if !r.stuck_noted {
                self.look_in((r.sent_at + STUCK_AFTER - now()).max(1.0));
            }
            return;
        }
        let since = *r.missing_since.get_or_insert_with(now);
        if live && now() - since < AWAY {
            self.look_in(since + AWAY - now());
        } else {
            r.gone_noted = s.tell(r, Kind::Gone, News::Ended(None), stopping);
        }
    }

    /// For an AI that doesn't say itself what it does. A short job can be over before a look finds it at work: idle, with a reply
    /// that wasn't there when it got its prompt, it is done.
    fn look_for_quick(&self, targets: &[Target]) {
        let quick = |r: &&Record| !r.worked && !r.gone_noted && r.finished_turn < r.turn && now() - r.sent_at > 3.0;
        let list: Vec<Record> = self.state.lock().records.iter().filter(quick).cloned().collect();
        for r in list {
            let Some(t) = targets.iter().find(|t| t.screen == r.helper && t.work.ends.is_none() && t.work.state == Doing::Idle && !t.work.guessed) else { continue };
            if send::last_reply(&*self.host, t).is_some_and(|reply| Some(reply) != r.baseline) {
                self.state.lock().change(&r.id, |now| now.worked |= now.turn == r.turn);
            }
        }
    }

    pub(super) fn own_links(&self, live: &[(String, i32)]) -> Links {
        let records = self.state.lock().records.clone();
        let mut out = Links::default();
        if records.is_empty() {
            return out;
        }
        let mut by_screen: HashMap<String, &String> = HashMap::new();
        for (id, pid) in live {
            if let Some(name) = self.host.session_hosting(*pid).filter(|n| self.host.is_own_session(n)) {
                by_screen.entry(name).or_insert(id);
            }
        }
        for r in &records {
            let Some(g) = by_screen.get(&r.giver).copied() else { continue };
            let h = by_screen.get(&r.helper).copied().filter(|h| *h != g);
            if let Some(h) = h {
                out.giver.insert(h.clone(), g.clone());
            }
            if r.shown || r.finished_turn >= r.turn || r.gone_noted || now() - r.sent_at >= START_WINDOW {
                continue;
            }
            out.helping.insert(g.clone());
            out.starting.extend(h.cloned());
        }
        out
    }

    // ---------- kept over a restart ----------

    /// Records whose pane's shell is gone are dropped, once their end was told.
    pub(super) fn prune(&self) {
        let mut s = self.state.lock();
        s.records.retain(|r| !r.gone_noted || self.host.shell_pid(&r.helper).is_some());
        drop(s);
        self.save();
    }

    pub(super) fn save(&self) {
        let list: Vec<Value> = self.state.lock().records.iter().filter(|r| !r.gone_noted).map(|r| {
            json!({ "id": r.id, "kind": r.kind, "giver": r.giver, "helper": r.helper, "name": r.name, "folder": r.folder, "outlive": r.outlive, "turn": r.turn })
        }).collect();
        if list.is_empty() {
            let _ = std::fs::remove_file(&self.file);
        } else if let Err(e) = orbiterm_base::paths::write_private(&self.file, Value::from(list).to_string().as_bytes()) {
            tracing::warn!("who works for whom isn't kept: {e}");
        }
    }

    /// At launch, once the sessions of the last run are back (`names`); none: the file is an old one and goes. Their turns were cut
    /// by the restart, so there is no news of them until they get a new prompt.
    pub fn restore(&self, names: &HashSet<String>) {
        let list = std::fs::read(&self.file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let mut s = self.state.lock();
        for v in list.iter().filter_map(Value::as_array).flatten() {
            let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
            let (id, kind, giver, helper) = (text("id"), text("kind"), text("giver"), text("helper"));
            if !names.contains(&helper) || !names.contains(&giver) || agent::named(&kind).is_none() || s.records.iter().any(|r| r.id == id) {
                continue;
            }
            let mut r = Record::new(id, &kind, giver, helper);
            (r.name, r.folder) = (text("name"), text("folder"));
            r.outlive = v.get("outlive").and_then(Value::as_bool).unwrap_or(false);
            r.turn = v.get("turn").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(1).max(1);
            r.finished_turn = r.turn;
            (r.worked, r.shown) = (true, true);
            r.sent_at -= START_WINDOW;
            s.records.push(r);
        }
        s.unsaved = true;
        drop(s);
        self.look_in(0.0);
    }
}

impl State {
    /// True when the note was queued. Not while a wait for this helper runs (the wait returns the news) or the app quits: then the
    /// news isn't marked as told, and comes again when the wait is over.
    fn tell(&mut self, r: &Record, kind: Kind, news: News, stopping: bool) -> bool {
        if stopping || self.waiting.get(&r.id).is_some_and(|n| *n > 0) {
            return false;
        }
        self.queue(r, kind, news);
        true
    }

    /// The helper's note, replacing any other about its state.
    pub(super) fn queue(&mut self, r: &Record, kind: Kind, news: News) {
        for list in self.notes.values_mut() {
            list.retain(|n| n.helper != r.id || (n.kind == Kind::Said && kind != Kind::Said));
        }
        self.notes.entry(r.giver.clone()).or_default().push(Note { helper: r.id.clone(), kind, text: super::words::note(&r.kind, &r.name, &r.id, news) });
    }

    fn has_note(&self, id: &str, kind: Kind) -> bool {
        self.notes.values().flatten().any(|n| n.helper == id && n.kind == kind)
    }

    /// The helper's waiting notes of these kinds are dropped: that state has passed, or a follow-up went in.
    pub(super) fn drop_notes(&mut self, id: &str, kinds: &[Kind]) {
        for list in self.notes.values_mut() {
            list.retain(|n| n.helper != id || !kinds.contains(&n.kind));
        }
    }
}
