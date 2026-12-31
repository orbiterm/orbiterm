//! A chat window's Claude account: the chip in the title row, the notes (limit reached, 5% left, went on, switching), the menu's
//! rows, and the switch that waits for a reply to end. The decisions only; the drawing and the restart of the shell are the window's.
//!
//! Hard rules, as in the app: a switch happens only on the user's click (After This Reply is one); nothing counts down, rotates or
//! runs by itself; no usage endpoint is asked (the limits come from the status line files and the transcript's 429); no token is read.

use crate::accounts::{ClaudeAccount, ClaudeAccounts, DEFAULT_ID};
use crate::input::SessionBrief;
use chrono::{DateTime, Datelike, Local, TimeZone};
use orbiterm_base::{dates, now_ms, prefs, t, tp};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// The account as a small colour disc: its initial on its hue.
#[derive(Clone, Debug, PartialEq)]
pub struct AcctMark {
    pub id: String,
    pub label: String,
    pub initial: String,
    /// "r, g, b".
    pub hue: String,
}

impl AcctMark {
    pub fn new(a: &ClaudeAccount) -> Self {
        Self { id: a.id.clone(), label: a.label.clone(), initial: a.initial.clone(), hue: a.hue.clone() }
    }

    /// Its colour as 0-255 numbers; the warm default when the hue can't be read.
    pub fn rgb(&self) -> (u8, u8, u8) {
        let p: Vec<f64> = self.hue.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if p.len() == 3 { (p[0].clamp(0.0, 255.0) as u8, p[1].clamp(0.0, 255.0) as u8, p[2].clamp(0.0, 255.0) as u8) } else { (255, 176, 87) }
    }
}

/// What the title button shows.
#[derive(Clone, Debug, PartialEq)]
pub struct AcctChipState {
    pub mark: AcctMark,
    /// The smaller of the two windows' % left, when known.
    pub left: Option<i64>,
    /// A window is used up (0%), or the transcript's last reply was a rate-limit error.
    pub out: bool,
    /// The switch waiting for the reply to end.
    pub pending: Option<AcctMark>,
}

impl AcctChipState {
    /// The small number on the chip: under 20% and not out.
    pub fn low_number(&self) -> Option<i64> {
        self.left.filter(|n| *n < 20 && !self.out)
    }

    /// What the chip says to a screen reader.
    pub fn spoken(&self) -> String {
        let mut s = tp("claudeAccounts.chip.a11y", &[("label", &self.mark.label)]);
        if self.out {
            s += &t("claudeAccounts.chip.a11y.out");
        } else if let Some(n) = self.low_number() {
            s += &tp("claudeAccounts.chip.a11y.left", &[("n", &n.to_string())]);
        }
        if let Some(p) = &self.pending {
            s += &tp("claudeAccounts.chip.a11y.pending", &[("label", &p.label)]);
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AcctNoteKind {
    /// A rate limit was hit. `what`: "5h" or "week". `fills`: when it fills again, as a part of a sentence, `when` the time alone, if it is
    /// known. `to`: the account that has room; else `other_out` says why none.
    Limit { from: AcctMark, what: String, fills: String, when: String, to: Option<AcctMark>, other_out: Option<String> },
    /// 5% or less in a window, and another account has more than 20% in it. `key`: once per account, window and reset.
    Low { from: AcctMark, what: String, to: AcctMark, idle: bool, key: String },
    /// A switch was made: the quiet note until the next prompt.
    Went { to: AcctMark, from_label: String, fills: Option<String> },
    Switching { to: AcctMark },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AcctNote {
    pub kind: AcctNoteKind,
    pub sid: String,
}

/// What a note's buttons do.
#[derive(Clone, Debug, PartialEq)]
pub enum AcctAction {
    ContinueWith { id: String, now: bool },
    NotNow,
    Dismiss,
}

impl AcctNote {
    /// The bold part (what happened).
    pub fn main_text(&self) -> String {
        match &self.kind {
            // Windows says until when in one sentence where no other account has room.
            AcctNoteKind::Limit { from, what, fills, when, to: None, .. } if cfg!(windows) => {
                tp(&format!("claudeAccounts.limit.outUntil.{what}"), &[("label", &from.label), ("when", if when.is_empty() { fills } else { when })])
            }
            AcctNoteKind::Limit { from, what, .. } => tp(&format!("claudeAccounts.limit.out.{what}"), &[("label", &from.label)]),
            AcctNoteKind::Low { from, what, .. } => tp(&format!("claudeAccounts.low.{what}"), &[("label", &from.label)]),
            AcctNoteKind::Went { to, .. } => tp("claudeAccounts.went.main", &[("label", &to.label)]),
            AcctNoteKind::Switching { to } => tp("claudeAccounts.switching", &[("label", &to.label)]),
        }
    }

    /// The dim part after it (a narrow window leaves it out).
    pub fn tail_text(&self) -> String {
        match &self.kind {
            AcctNoteKind::Limit { to: None, other_out, .. } if cfg!(windows) => other_out.clone().unwrap_or_default(),
            AcctNoteKind::Limit { fills, to, other_out, .. } => {
                // With an account to go on with, its button says so.
                let f = tp("claudeAccounts.limit.fills", &[("when", fills)]);
                if let (None, Some(o)) = (to, other_out) { format!("{f} {o}") } else { f }
            }
            AcctNoteKind::Low { to, idle, .. } => tp(if *idle { "claudeAccounts.limit.continue" } else { "claudeAccounts.low.switchEnd" }, &[("label", &to.label)]),
            AcctNoteKind::Went { from_label, fills: None, .. } if cfg!(windows) && !from_label.is_empty() => tp("claudeAccounts.went.fills", &[("from", from_label), ("when", &t("claudeAccounts.fills.later"))]),
            AcctNoteKind::Went { from_label, fills, .. } => fills.as_ref().map(|f| tp("claudeAccounts.went.fills", &[("from", from_label), ("when", f)])).unwrap_or_default(),
            AcctNoteKind::Switching { .. } => String::new(),
        }
    }

    /// The whole note for a screen reader (the fixed-text parts the spoken label has: a went note without a time says "later").
    pub fn spoken(&self) -> String {
        match &self.kind {
            AcctNoteKind::Went { from_label, fills, .. } => self.main_text() + &tp("claudeAccounts.went.fills", &[("from", from_label), ("when", &fills.clone().unwrap_or_else(|| t("claudeAccounts.fills.later")))]),
            AcctNoteKind::Limit { to: Some(to), .. } => self.main_text() + &self.tail_text() + &tp("claudeAccounts.limit.continue", &[("label", &to.label)]),
            _ => self.main_text() + &self.tail_text(),
        }
    }

    /// The announcement for a screen reader when the note appears (medium priority); empty for the quiet notes.
    pub fn announcement(&self) -> String {
        match &self.kind {
            AcctNoteKind::Limit { to, .. } => self.main_text() + &to.as_ref().map(|t2| tp("claudeAccounts.announce.limit", &[("label", &t2.label)])).unwrap_or_default(),
            AcctNoteKind::Low { from, to, .. } => tp("claudeAccounts.announce.low", &[("label", &from.label), ("to", &to.label)]),
            _ => String::new(),
        }
    }

    /// The buttons: (title, action), left to right.
    pub fn buttons(&self) -> Vec<(String, AcctAction)> {
        let not_now = || (t("claudeAccounts.notNow"), AcctAction::NotNow);
        match &self.kind {
            AcctNoteKind::Limit { to, .. } => {
                let mut v = Vec::new();
                if let Some(to) = to {
                    v.push((tp("claudeAccounts.go.continue", &[("label", &to.label)]), AcctAction::ContinueWith { id: to.id.clone(), now: true }));
                }
                v.push(not_now());
                v
            }
            AcctNoteKind::Low { to, idle, .. } => {
                let title = if *idle { tp("claudeAccounts.go.continue", &[("label", &to.label)]) } else { t("claudeAccounts.go.after") };
                vec![(title, AcctAction::ContinueWith { id: to.id.clone(), now: *idle }), not_now()]
            }
            AcctNoteKind::Went { .. } => vec![(t("claudeAccounts.dismiss"), AcctAction::Dismiss)],
            AcctNoteKind::Switching { .. } => Vec::new(),
        }
    }

    /// The tooltip of the second button.
    pub fn not_now_help(&self) -> Option<String> {
        match &self.kind {
            AcctNoteKind::Limit { .. } => Some(t("claudeAccounts.help.limit")),
            AcctNoteKind::Low { .. } => Some(t("claudeAccounts.help.low")),
            AcctNoteKind::Went { .. } => Some(t("claudeAccounts.help.dismiss")),
            AcctNoteKind::Switching { .. } => None,
        }
    }
}

// ---------- the windows ----------

/// The windows (percent left, when it fills again in ms) of an account, from its status line file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AcctWindows {
    pub five: Option<(f64, f64)>,
    pub week: Option<(f64, f64)>,
}

impl AcctWindows {
    pub fn new(a: &ClaudeAccount) -> Self {
        Self::from_limits(ClaudeAccounts::limits(a).as_ref(), now_ms())
    }

    /// From `ClaudeAccounts::limits`' JSON. A window already over (its reset in the past) isn't known any more.
    pub fn from_limits(j: Option<&Value>, now: f64) -> Self {
        let one = |key: &str| -> Option<(f64, f64)> {
            let w = j?.get(key)?;
            let pct = w.get("pct")?.as_f64()?;
            let resets = w.get("resetsAt").and_then(Value::as_f64).unwrap_or(0.0);
            if resets > 0.0 && resets <= now {
                return None;
            }
            Some((100.0 - pct.clamp(0.0, 100.0), resets))
        };
        Self { five: one("fiveHour"), week: one("week") }
    }

    pub fn min_left(&self) -> Option<f64> {
        [self.five.map(|w| w.0), self.week.map(|w| w.0)].into_iter().flatten().reduce(f64::min)
    }
}

/// When a window fills again: a clock time inside 20 hours, else the weekday (and its time when `full`).
pub fn clock_text(ms: f64, full: bool) -> String {
    let Some(d) = Local.timestamp_millis_opt(ms as i64).single() else { return String::new() };
    clock_text_from(d, now_ms(), full)
}

pub fn clock_text_from(d: DateTime<Local>, now: f64, full: bool) -> String {
    if (d.timestamp_millis() as f64 - now) / 1000.0 < 20.0 * 3600.0 {
        return d.format("%H:%M").to_string();
    }
    let day = dates::weekday(d.weekday().num_days_from_monday() as usize);
    if full { format!("{day} {}", d.format("%H:%M")) } else { day.to_owned() }
}

// ---------- what the window holds and decides ----------

/// What a chat window keeps about accounts (the HUD): waiting switches, notes the user sent away, the note shown.
#[derive(Clone, Debug, Default)]
pub struct AcctHud {
    pub chip: Option<AcctChipState>,
    pub note: Option<AcctNote>,
    /// A note is held while the user is choosing (the menu is open).
    pub hold: bool,
    /// Switch waiting for a reply to end: session id to the account to go to.
    pub pending_switch: HashMap<String, String>,
    /// "Not now" on a limit note: until the next limit hit.
    pub limit_quiet: HashSet<String>,
    pub low_quiet: HashSet<String>,
    /// When the last switch went through (ms): its note stays until the next prompt.
    pub went_at: f64,
    /// Sessions whose new Claude is on its way, with the pid they had.
    pub switching: HashMap<String, i32>,
}

impl AcctHud {
    /// Before `decide_note`, at every change of the pane's brief: what is over goes. A "went on" note stays until the next prompt (and
    /// 30 s while the new Claude hasn't registered yet); "Not now" on a limit note lasts until a normal reply came. True: the note
    /// stays as it is now, nothing to decide.
    pub fn settle(&mut self, brief: Option<&SessionBrief>, now: f64) -> bool {
        let went = self.note.as_ref().is_some_and(|n| matches!(n.kind, AcctNoteKind::Went { .. }));
        let Some(b) = brief.filter(|b| b.live) else {
            if !(self.hold || went && now - self.went_at < 30_000.0) {
                self.note = None;
            }
            return true;
        };
        if went && b.status == "busy" && b.status_since > self.went_at {
            self.note = None;
        }
        if went || self.hold {
            return true;
        }
        if !b.limit_hit {
            self.limit_quiet.remove(&b.id);
        }
        false
    }
}

/// The chip: the account a pane runs with, what it has left, whether it is out, and a waiting switch.
pub fn chip_state(cur: &ClaudeAccount, w: &AcctWindows, brief: Option<&SessionBrief>, pending: Option<&ClaudeAccount>) -> AcctChipState {
    let out = w.five.map_or(100.0, |f| f.0) <= 0.0 || w.week.map_or(100.0, |f| f.0) <= 0.0 || brief.is_some_and(|b| b.limit_hit);
    AcctChipState { mark: AcctMark::new(cur), left: w.min_left().map(|n| n.round() as i64), out, pending: pending.map(AcctMark::new) }
}

/// The accounts a note may offer: signed in, and outside this account's quota (another organization).
pub fn others_of(cur: &ClaudeAccount, all: &[ClaudeAccount]) -> Vec<ClaudeAccount> {
    all.iter().filter(|a| a.id != cur.id && (cur.org_id.is_empty() || a.org_id != cur.org_id) && (a.is_default() || !a.email.is_empty())).cloned().collect()
}

/// The note for a live session, or None. The limit note wins over the 5% note. `showing_low_key`: the key of a 5% note that is on
/// screen now (it keeps showing). `seen`: keys already shown once (`LowSeen`).
#[allow(clippy::too_many_arguments)]
pub fn decide_note(
    cur: &ClaudeAccount,
    w: &AcctWindows,
    b: &SessionBrief,
    all: &[ClaudeAccount],
    windows_of: &dyn Fn(&ClaudeAccount) -> AcctWindows,
    showing_low_key: Option<&str>,
    limit_quiet: &HashSet<String>,
    low_quiet: &HashSet<String>,
    seen: &dyn Fn(&str) -> bool,
) -> Option<AcctNote> {
    let me = AcctMark::new(cur);
    let others = others_of(cur, all);
    // What another account has left; one with nothing seen yet (no reply under it so far) counts as having room.
    let room = |a: &ClaudeAccount| windows_of(a).min_left().unwrap_or(100.0);
    if b.limit_hit {
        if limit_quiet.contains(&b.id) {
            return None;
        }
        let best = others.iter().map(|a| (a, room(a))).filter(|x| x.1 > 0.0).fold(None::<(&ClaudeAccount, f64)>, |acc, x| match acc {
            Some(m) if m.1 >= x.1 => Some(m),
            _ => Some(x),
        });
        let week_out = w.week.map_or(100.0, |x| x.0) <= 0.0 && w.five.map_or(0.0, |x| x.0) > 0.0;
        let reset = if week_out { w.week.map(|x| x.1) } else { w.five.map(|x| x.1) }.unwrap_or(0.0);
        let when = if reset > 0.0 { clock_text(reset, false) } else { String::new() };
        let fills = if reset > 0.0 { tp(if week_out { "claudeAccounts.fills.on" } else { "claudeAccounts.fills.at" }, &[("when", &when)]) } else { t("claudeAccounts.fills.later") };
        let what = if week_out { "week" } else { "5h" }.to_owned();
        if let Some((best, _)) = best {
            return Some(AcctNote { kind: AcctNoteKind::Limit { from: me, what, fills, when, to: Some(AcctMark::new(best)), other_out: None }, sid: b.id.clone() });
        }
        if let Some(first) = others.first() {
            let r = windows_of(first).five.map_or(0.0, |x| x.1);
            let other_out = if others.len() == 1 {
                let until = if r > 0.0 { tp("claudeAccounts.others.until", &[("time", &clock_text(r, false))]) } else { String::new() };
                tp("claudeAccounts.others.one", &[("label", &first.label), ("until", &until)])
            } else {
                t("claudeAccounts.others.many")
            };
            return Some(AcctNote { kind: AcctNoteKind::Limit { from: me, what, fills, when, to: None, other_out: Some(other_out) }, sid: b.id.clone() });
        }
        return None;
    }
    // 5% or less in a window, and another account has more than 20% in that window, once per window per reset.
    for (name, win) in [("5h", w.five), ("week", w.week)] {
        let Some(win) = win.filter(|x| x.0 <= 5.0) else { continue };
        // The one with the most left in that window (nothing seen yet counts as room), usable in both.
        let alt = others
            .iter()
            .map(|a| {
                let ow = windows_of(a);
                let left = if ow.min_left().unwrap_or(100.0) > 0.0 { (if name == "5h" { ow.five } else { ow.week }).map_or(100.0, |x| x.0) } else { 0.0 };
                (a, left)
            })
            .filter(|x| x.1 > 20.0)
            .fold(None::<(&ClaudeAccount, f64)>, |acc, x| match acc {
                Some(m) if m.1 >= x.1 => Some(m),
                _ => Some(x),
            });
        let Some((alt, _)) = alt else { continue };
        let key = format!("{}|{}|{}", cur.id, name, win.1 as i64);
        let showing = showing_low_key == Some(key.as_str());
        if (seen(&key) && !showing) || low_quiet.contains(&key) {
            continue;
        }
        // Idle only at YOUR TURN: a permission question is still inside the reply.
        return Some(AcctNote { kind: AcctNoteKind::Low { from: me, what: name.to_owned(), to: AcctMark::new(alt), idle: b.status == "idle", key }, sid: b.id.clone() });
    }
    None
}

/// What a note's button does with the window's state: a 5% note waiting for the reply to end records the switch and goes away
/// (None: nothing to do now); the others switch at once (Some(id) to `perform` with `now`).
pub fn note_action(hud: &mut AcctHud, action: &AcctAction) -> Option<String> {
    let note = hud.note.clone()?;
    match action {
        AcctAction::ContinueWith { id, now } => match &note.kind {
            AcctNoteKind::Low { idle, .. } if !*idle || !*now => {
                hud.pending_switch.insert(note.sid.clone(), id.clone());
                hud.note = None;
                None
            }
            _ => {
                hud.note = None;
                Some(id.clone())
            }
        },
        AcctAction::NotNow => {
            match &note.kind {
                AcctNoteKind::Limit { .. } => {
                    hud.limit_quiet.insert(note.sid.clone());
                }
                AcctNoteKind::Low { key, .. } => {
                    hud.low_quiet.insert(key.clone());
                }
                _ => {}
            }
            hud.note = None;
            None
        }
        AcctAction::Dismiss => {
            hud.note = None;
            None
        }
    }
}

/// A pane with a live Claude, for the waiting switches.
pub struct PaneBrief {
    pub sid: String,
    pub status: String,
}

/// The switches waiting for a reply to end. One runs when its session is at YOUR TURN (idle: a permission question is not the end
/// of a reply, it waits); one whose session has ended or left the window, or whose account is gone or used up, is dropped without
/// switching. Returns (to run: session id and account id, to drop).
pub fn run_pending(pending: &HashMap<String, String>, panes: &[PaneBrief], account_left: &dyn Fn(&str) -> Option<Option<f64>>) -> (Vec<(String, String)>, Vec<String>) {
    let (mut run, mut drop) = (Vec::new(), Vec::new());
    for (sid, to) in pending {
        let pane = panes.iter().find(|p| &p.sid == sid);
        // None: the account is gone. Some(None): nothing seen yet, counts as room.
        let room = account_left(to).map(|l| l.unwrap_or(100.0) > 0.0).unwrap_or(false);
        match pane {
            Some(p) if room => {
                if p.status == "idle" {
                    run.push((sid.clone(), to.clone()));
                }
            }
            _ => drop.push(sid.clone()),
        }
    }
    (run, drop)
}

/// The account of a pane: the brief's while it is live and not mid-switch (it may still be the leaving Claude's), else the
/// session's own, else the default.
pub fn account_id(brief: Option<&SessionBrief>, switching: &HashMap<String, i32>, session_account: Option<&str>) -> String {
    if let Some(b) = brief.filter(|b| b.live && !b.account.is_empty() && !switching.contains_key(&b.id)) {
        return b.account.clone();
    }
    session_account.unwrap_or(DEFAULT_ID).to_owned()
}

// ---------- the menu ----------

/// One account's row in the menu: its label and email, a subtitle (what it has left), and whether it is the current one.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub current: bool,
    pub mark: AcctMark,
}

pub fn menu_rows(all: &[ClaudeAccount], cur_id: &str, pending: Option<&str>, windows_of: &dyn Fn(&ClaudeAccount) -> AcctWindows) -> Vec<MenuRow> {
    let cur = all.iter().find(|a| a.id == cur_id);
    all.iter()
        .map(|a| {
            let w = windows_of(a);
            let n = |x: f64| (x.round() as i64).to_string();
            let sub = if let Some(c) = cur.filter(|c| a.id != cur_id && !a.org_id.is_empty() && c.org_id == a.org_id) {
                tp("claudeAccounts.menu.shares", &[("label", &c.label)])
            } else if pending == Some(a.id.as_str()) {
                t("claudeAccounts.menu.next") + &w.five.map(|f| tp("claudeAccounts.menu.next5h", &[("n", &n(f.0))])).unwrap_or_default()
            } else if w.five.is_none() && w.week.is_none() {
                t("claudeAccounts.menu.none")
            } else {
                let wk = w.week.map(|k| tp("claudeAccounts.menu.wk", &[("n", &n(k.0))])).unwrap_or_default();
                match w.five {
                    None => tp("claudeAccounts.menu.weekLeft", &[("n", &n(w.week.map_or(0.0, |k| k.0))), ]),
                    Some(f) if f.0 <= 0.0 => tp("claudeAccounts.menu.usedUp", &[("when", &clock_text(f.1, false))]) + &wk,
                    Some(f) if f.0 < 50.0 => tp("claudeAccounts.menu.fiveLow", &[("n", &n(f.0)), ("when", &clock_text(f.1, false))]) + &wk,
                    Some(f) => tp("claudeAccounts.menu.five", &[("n", &n(f.0))]) + &wk,
                }
            };
            MenuRow { id: a.id.clone(), title: if a.email.is_empty() { a.label.clone() } else { format!("{}   {}", a.label, a.email) }, subtitle: sub, current: a.id == cur_id, mark: AcctMark::new(a) }
        })
        .collect()
}

/// The entries under the account rows: the switch-after-this-reply ones (while a reply runs and there are two accounts or more).
#[derive(Clone, Debug, PartialEq)]
pub enum SwitchEntry {
    /// Cancel the waiting switch, or continue with it now.
    CancelSwitch { title: String },
    ContinueNow { title: String, to: String },
    /// One other account: "switch when the reply ends".
    SwitchEnd { title: String, to: String },
    /// Several: a submenu "switch when", one entry per account.
    SwitchWhen { title: String, options: Vec<(String, String)> },
}

pub fn switch_entries(all: &[ClaudeAccount], cur_id: &str, working_live: bool, pending: Option<&str>) -> Vec<SwitchEntry> {
    let target = pending.and_then(|p| all.iter().find(|a| a.id == p));
    if working_live && all.len() >= 2 {
        let others: Vec<&ClaudeAccount> = all.iter().filter(|a| a.id != cur_id).collect();
        if let Some(tg) = target {
            return vec![
                SwitchEntry::CancelSwitch { title: tp("claudeAccounts.menu.cancelSwitch", &[("label", &tg.label)]) },
                SwitchEntry::ContinueNow { title: tp("claudeAccounts.menu.continueNow", &[("label", &tg.label)]), to: tg.id.clone() },
            ];
        }
        if others.len() == 1 {
            return vec![SwitchEntry::SwitchEnd { title: tp("claudeAccounts.menu.switchEnd", &[("label", &others[0].label)]), to: others[0].id.clone() }];
        }
        if others.len() > 1 {
            return vec![SwitchEntry::SwitchWhen { title: t("claudeAccounts.menu.switchWhen"), options: others.iter().map(|o| (o.label.clone(), o.id.clone())).collect() }];
        }
    } else if let Some(tg) = target {
        return vec![SwitchEntry::CancelSwitch { title: tp("claudeAccounts.menu.cancelSwitch", &[("label", &tg.label)]) }];
    }
    Vec::new()
}

/// The sheet shown when a switch is picked while Claude is answering: its title, text and three buttons (after this reply, now,
/// cancel).
pub fn pick_sheet(to_label: &str) -> (String, String, [String; 3]) {
    (
        tp("claudeAccounts.pick.title", &[("label", to_label)]),
        tp("claudeAccounts.pick.text", &[("label", to_label)]),
        [t("claudeAccounts.pick.after"), t("claudeAccounts.pick.now"), t("common.cancel")],
    )
}

/// The question before a plain terminal is restarted with another account while something runs in it.
pub fn restart_sheet(to_label: &str) -> (String, String, [String; 2]) {
    (tp("claudeAccounts.restart.title", &[("label", to_label)]), t("claudeAccounts.restart.text"), [t("claudeAccounts.restart.ok"), t("common.cancel")])
}

/// The quiet note after a switch: from the leaving account's label and when it fills again.
pub fn went_note(to: &ClaudeAccount, from: Option<&ClaudeAccount>, from_five: Option<(f64, f64)>, sid: &str) -> AcctNote {
    let from_label = from.map_or_else(|| t("claudeAccounts.otherAccount"), |f| f.label.clone());
    let fills = from_five.filter(|w| w.1 > 0.0).map(|w| tp("claudeAccounts.fills.at", &[("when", &clock_text(w.1, false))]));
    AcctNote { kind: AcctNoteKind::Went { to: AcctMark::new(to), from_label, fills }, sid: sid.to_owned() }
}

pub fn went_announcement(to_label: &str) -> String {
    tp("claudeAccounts.announce.went", &[("label", to_label)])
}

// ---------- the 5% note shows once ----------

/// The 5% note shows once per account, window and reset: the keys already shown are kept (the last 60).
pub struct LowSeen;

const LOW_KEY: &str = "claudeAccountsLowSeen";

fn low_list() -> Vec<String> {
    match prefs::get(LOW_KEY) {
        Some(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    }
}

impl LowSeen {
    pub fn seen(k: &str) -> bool {
        low_list().iter().any(|x| x == k)
    }

    pub fn shown(k: &str) {
        let mut list = low_list();
        if list.iter().any(|x| x == k) {
            return;
        }
        list.push(k.to_owned());
        let from = list.len().saturating_sub(60);
        prefs::set(LOW_KEY, serde_json::json!(&list[from..]));
    }
}
