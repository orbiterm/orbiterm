//! A share's history (mac `HistoryModel`): who changed what, when, newest first, grouped by day. Values arrive decrypted and
//! stay in memory; they are shown one row at a time on request and never while the streamer mode is on.

use crate::api::Msg;
use crate::clock;
use crate::merge::iso_secs;
use crate::streamer;
use crate::sync::EnvSync;
use crate::types::{EnvLogEntry, EnvMember, EnvPerson};
use chrono::{Datelike, Local, TimeZone};
use orbiterm_base::i18n::t;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HistoryFilter {
    #[default]
    All,
    Variables,
    People,
}

impl HistoryFilter {
    pub fn keeps(self, e: &EnvLogEntry) -> bool {
        match self {
            HistoryFilter::All => true,
            HistoryFilter::Variables => e.kind.starts_with("var_"),
            HistoryFilter::People => !e.kind.starts_with("var_"),
        }
    }
}

const KNOWN: [&str; 19] = [
    "created", "invited", "joined", "declined", "invite_cancelled", "invite_expired", "removed", "left", "admin_on", "admin_off", "admin_off_self",
    "file_added", "file_removed", "var_added", "var_changed", "var_on", "var_off", "var_deleted", "var_restored",
];

/// What a row says after the API's kind: a flag turned on or off, an expired invite, an admin who stepped down. The i18n key is
/// `env.history.k.<this>`.
pub fn row_key(e: &EnvLogEntry) -> &'static str {
    let enabled_only = e.old_enabled != e.new_enabled && e.new_enabled.is_some() && (e.old == e.new || e.old.is_none() || e.new.is_none());
    match e.kind.as_str() {
        "invite_cancelled" if e.actor.is_none() => "invite_expired",
        "admin_off" if e.actor.is_some() && e.actor.as_ref().map(|a| &a.id) == e.target.as_ref().map(|t| &t.id) => "admin_off_self",
        "var_changed" if enabled_only => if e.new_enabled == Some(true) { "var_on" } else { "var_off" },
        k => KNOWN.into_iter().find(|x| *x == k).unwrap_or("other"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Today,
    Yesterday,
    /// The screen writes it as the system does ("3 December 2026").
    Date { year: i32, month: u32, day: u32 },
    /// The server's time can't be read.
    Unknown,
}

/// How many lines are asked for at a time.
const PAGE: usize = if cfg!(windows) { 50 } else { 40 };

/// What a row shows of its value.
#[derive(Clone, PartialEq)]
pub enum Value {
    /// No value belongs to this line (people, files, a name turned on or off).
    None,
    /// The server no longer has it, or it is from before this account joined.
    NotKept,
    /// Dots and an eye (`toggle`); `old`: a value before it, drawn struck through.
    Hidden { old: bool, new: bool },
    /// The inner None: that one wasn't kept.
    Shown { old: Option<Option<String>>, new: Option<Option<String>> },
}

/// The value is a secret: Debug never shows it.
impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Value::None => "None",
            Value::NotKept => "NotKept",
            Value::Hidden { .. } => "Hidden",
            Value::Shown { .. } => "Shown",
        })
    }
}

/// One row to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRow {
    pub id: String,
    /// What happened (`row_key`): the row's icon.
    pub key: &'static str,
    /// The sentence, and its parts for a screen that styles them (`streamer`'s made-up names already in them).
    pub text: Msg,
    pub actor: Option<EnvPerson>,
    pub target: Option<EnvPerson>,
    pub name: Option<String>,
    pub path: Option<String>,
    pub day: Day,
    /// Seconds since the epoch.
    pub at: Option<f64>,
    pub value: Value,
    /// "Restore" (`confirm`, then `restore`): only the newest change or deletion of a variable, for 14 days.
    pub restorable: bool,
    pub confirming: bool,
    /// Just brought back: washed in the accent for a moment.
    pub restored: bool,
}

#[derive(Clone, Debug)]
pub struct HistoryState {
    pub rows: Vec<HistoryRow>,
    /// "Show older" (`older`).
    pub more: bool,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<Msg>,
    /// This account is no longer in the share.
    pub gone: bool,
    pub filter: HistoryFilter,
    /// Nothing at all (the empty page), or nothing of the chosen kind.
    pub empty: bool,
    pub empty_for_filter: bool,
    pub streamer: bool,
}

struct Inner {
    entries: Vec<EnvLogEntry>,
    more: bool,
    loading: bool,
    loaded: bool,
    error: Option<Msg>,
    revealed: HashSet<String>,
    gone: bool,
    filter: HistoryFilter,
    confirming: Option<String>,
    restored: Option<String>,
    last_refresh: Option<Instant>,
    want: bool,
    /// Seconds to wait after a failure.
    backoff: f64,
    open: bool,
    /// What the newest lines were asked for at: another one asks again.
    seen: Option<(i64, Vec<EnvMember>)>,
}

pub struct HistoryModel {
    sync: Arc<EnvSync>,
    me: u64,
    pub id: String,
    st: Mutex<Inner>,
}

impl HistoryModel {
    pub fn new(sync: &Arc<EnvSync>, id: &str) -> Arc<HistoryModel> {
        Arc::new(HistoryModel {
            sync: sync.clone(),
            me: clock::owner(),
            id: id.to_owned(),
            st: Mutex::new(Inner {
                entries: Vec::new(),
                more: false,
                loading: false,
                loaded: false,
                error: None,
                revealed: HashSet::new(),
                gone: false,
                filter: HistoryFilter::All,
                confirming: None,
                restored: None,
                last_refresh: None,
                want: false,
                backoff: 0.0,
                open: false,
                seen: None,
            }),
        })
    }

    fn change(&self, f: impl FnOnce(&mut Inner)) {
        f(&mut self.st.lock());
        self.sync.notify();
    }

    /// The history is on the screen, or not: only then the server is asked. Shown values hide when it leaves.
    pub fn set_open(self: &Arc<Self>, open: bool) {
        self.change(|s| {
            s.open = open;
            if !open {
                s.revealed.clear();
                s.confirming = None;
            }
        });
        if open {
            self.refresh();
        }
    }

    /// Its tab was opened, or another one: only in between is the server asked. Its lines and shown values stay.
    pub fn show(self: &Arc<Self>, on: bool) {
        let was = std::mem::replace(&mut self.st.lock().open, on);
        if on && !was {
            self.refresh();
        }
    }

    pub fn set_filter(&self, f: HistoryFilter) {
        self.change(|s| s.filter = f);
    }

    /// The streamer mode was turned on or off: every shown value hides at once and the open confirm closes.
    pub fn streamer_changed(&self, on: bool) {
        self.change(|s| {
            if on {
                s.revealed.clear();
                s.confirming = None;
            }
        });
    }

    /// Shows a row's value, or hides it again.
    pub fn toggle(&self, id: &str) {
        if !streamer::is_on() {
            self.change(|s| {
                if !s.revealed.remove(id) {
                    s.revealed.insert(id.to_owned());
                }
            });
        }
    }

    /// Opens a row's "Bring back?", or closes it.
    pub fn confirm(&self, id: Option<&str>) {
        self.change(|s| s.confirming = if s.confirming.as_deref() == id { None } else { id.map(str::to_owned) });
    }

    /// Asks for the newest lines. Asks that come while one runs or inside 1.5 s are not lost: one more run follows them.
    pub fn refresh(self: &Arc<Self>) {
        self.st.lock().want = true;
        self.pump();
    }

    fn pump(self: &Arc<Self>) {
        let wait = {
            let mut s = self.st.lock();
            if !s.want || s.loading || s.gone || !s.open {
                return;
            }
            let since = s.last_refresh.map_or(f64::MAX, |t| t.elapsed().as_secs_f64());
            let wait = s.backoff.max(1.5) - since;
            if wait <= 0.0 {
                s.want = false;
                s.last_refresh = Some(Instant::now());
                s.loading = true;
            }
            wait
        };
        if wait > 0.0 {
            let me = Arc::downgrade(self);
            return self.sync.after((self.me, "pump"), Duration::from_secs_f64(wait), move |_| {
                if let Some(m) = me.upgrade() {
                    m.pump();
                }
            });
        }
        self.sync.notify();
        self.work(|m| {
            m.load();
            m.change(|s| {
                s.loading = false;
                s.loaded = true;
            });
            m.pump();
        });
    }

    fn work(self: &Arc<Self>, f: impl FnOnce(&Arc<Self>) + Send + 'static) {
        let me = self.clone();
        if !self.sync.work("env-history", move |_| f(&me)) {
            self.change(|s| {
                s.loading = false;
                s.loaded = true;
                s.error = Some(Msg::new("env.share.err.failed"));
            });
        }
    }

    fn id_num(e: &EnvLogEntry) -> i64 {
        e.id.parse().unwrap_or(0)
    }

    /// The first page, then older pages until the line that was on top is reached (one change can add many lines).
    fn load(&self) {
        let mut r = self.sync.log(&self.id, None, PAGE);
        if r.gone {
            return Self::mark_gone(&mut self.st.lock());
        }
        if let Some(e) = r.error {
            return self.fail(e, false);
        }
        let old_top = {
            let mut s = self.st.lock();
            s.error = None;
            s.backoff = 0.0;
            s.entries.first().map(Self::id_num)
        };
        let Some(old_top) = old_top else {
            let mut s = self.st.lock();
            s.entries = r.entries;
            s.more = r.more;
            return;
        };
        let mut fresh: Vec<EnvLogEntry> = Vec::new();
        let mut pages = 1;
        loop {
            let last = r.entries.last().map(|l| (l.id.clone(), Self::id_num(l)));
            fresh.extend(r.entries.into_iter().filter(|e| Self::id_num(e) > old_top));
            let Some((last, _)) = last.filter(|l| r.more && l.1 > old_top) else { break };
            if pages >= 6 {
                // Too much came in between: the list starts again from these, with "Show older" under them.
                let mut s = self.st.lock();
                s.entries = fresh;
                s.more = true;
                return;
            }
            r = self.sync.log(&self.id, Some(&last), PAGE);
            if r.gone {
                return Self::mark_gone(&mut self.st.lock());
            }
            if let Some(e) = r.error {
                return self.fail(e, true);
            }
            pages += 1;
        }
        let mut s = self.st.lock();
        fresh.append(&mut s.entries);
        s.entries = fresh;
    }

    fn fail(&self, e: Msg, retry: bool) {
        let mut s = self.st.lock();
        s.error = Some(e);
        s.backoff = if s.backoff == 0.0 { 1.5 } else { (s.backoff * 2.0).min(30.0) };
        s.want |= retry;
    }

    fn mark_gone(s: &mut Inner) {
        s.gone = true;
        s.entries.clear();
        s.more = false;
        s.revealed.clear();
        s.confirming = None;
    }

    /// "Show older": one more page below.
    pub fn older(self: &Arc<Self>) {
        let last = {
            let mut s = self.st.lock();
            let Some(last) = s.entries.last().map(|e| e.id.clone()).filter(|_| !s.loading && !s.gone) else { return };
            s.loading = true;
            last
        };
        self.sync.notify();
        self.work(move |m| {
            let r = m.sync.log(&m.id, Some(&last), PAGE);
            m.change(|s| {
                s.loading = false;
                if r.gone {
                    return Self::mark_gone(s);
                }
                s.error = r.error;
                if s.error.is_none() {
                    let known: HashSet<String> = s.entries.iter().map(|e| e.id.clone()).collect();
                    s.entries.extend(r.entries.into_iter().filter(|e| !known.contains(&e.id)));
                    s.more = r.more;
                }
            });
            m.pump();
        });
    }

    /// "Restore" on a row after the confirm: the variable comes back through the share, then the history is asked again (the share's
    /// counter moved).
    pub fn restore(self: &Arc<Self>, entry_id: &str) {
        let found = self.st.lock().entries.iter().find(|e| e.id == entry_id).and_then(|e| Some((e.path.clone()?, e.name.clone()?)));
        let Some((path, name)) = found else { return };
        let Some(base) = self.sync.restorable_version(&self.id, &path, &name).filter(|_| !streamer::is_on()) else { return self.confirm(None) };
        self.change(|s| {
            s.confirming = None;
            s.restored = Some(entry_id.to_owned());
        });
        self.sync.restore_in_share(&self.id, &path, &name, base);
        let me = Arc::downgrade(self);
        self.sync.after((self.me, "restored"), Duration::from_millis(1500), move |_| {
            if let Some(m) = me.upgrade() {
                m.change(|s| s.restored = None);
            }
        });
    }

    /// What the screen draws. When the share changed since the last time, its newest lines are asked for.
    pub fn state(self: &Arc<Self>) -> HistoryState {
        let share = self.sync.share(&self.id).filter(|s| !s.is_pending());
        let now = share.map(|s| (s.seq, s.members));
        let ask = {
            let mut s = self.st.lock();
            if now.is_none() && !s.gone {
                Self::mark_gone(&mut s);
            }
            let new = now.is_some() && s.open && s.seen != now;
            if new {
                s.seen = now;
            }
            new
        };
        if ask {
            self.refresh();
        }
        let s = self.st.lock();
        let streamer = streamer::is_on();
        let mut newest: HashSet<(&str, &str)> = HashSet::new();
        let today = Local::now().date_naive();
        let mut rows = Vec::new();
        for e in &s.entries {
            let variable = e.path.as_deref().zip(e.name.as_deref());
            let first = matches!(e.kind.as_str(), "var_changed" | "var_deleted") && variable.is_some_and(|v| newest.insert(v));
            if !s.filter.keeps(e) {
                continue;
            }
            let key = row_key(e);
            let at = iso_secs(&e.at);
            let shown = s.revealed.contains(&e.id) && !streamer;
            let restorable = first && !streamer && variable.is_some_and(|(p, n)| self.sync.restorable_version(&self.id, p, n).is_some());
            let who = |p: &Option<EnvPerson>| p.as_ref().map_or_else(|| t("env.history.deleted"), |p| p.name.clone());
            let name = e.name.as_deref().map(streamer::alias_name);
            let path = e.path.as_deref().map(streamer::alias_path);
            rows.push(HistoryRow {
                id: e.id.clone(),
                text: Msg::with(
                    &format!("env.history.k.{key}"),
                    &[
                        ("actor", who(&e.actor)),
                        ("target", who(&e.target)),
                        ("name", name.clone().unwrap_or_default()),
                        ("path", path.clone().unwrap_or_default()),
                        ("count", e.count.unwrap_or(0).to_string()),
                    ],
                ),
                key,
                actor: e.actor.clone(),
                target: e.target.clone(),
                name,
                path,
                day: at.map_or(Day::Unknown, |at| day_of(at, today)),
                at,
                value: value_of(e, key, shown),
                restorable,
                confirming: restorable && s.confirming.as_deref() == Some(e.id.as_str()),
                restored: s.restored.as_deref() == Some(e.id.as_str()),
            });
        }
        HistoryState {
            empty: s.entries.is_empty(),
            empty_for_filter: !s.entries.is_empty() && rows.is_empty(),
            rows,
            more: s.more,
            loading: s.loading,
            loaded: s.loaded,
            error: s.error.clone(),
            gone: s.gone,
            filter: s.filter,
            streamer,
        }
    }
}

fn day_of(at: f64, today: chrono::NaiveDate) -> Day {
    let Some(d) = Local.timestamp_opt(at as i64, 0).single().map(|d| d.date_naive()) else { return Day::Unknown };
    if d == today {
        Day::Today
    } else if today.pred_opt() == Some(d) {
        Day::Yesterday
    } else {
        Day::Date { year: d.year(), month: d.month(), day: d.day() }
    }
}

fn value_of(e: &EnvLogEntry, key: &str, shown: bool) -> Value {
    if !matches!(e.kind.as_str(), "var_added" | "var_changed" | "var_deleted" | "var_restored") || matches!(key, "var_on" | "var_off") {
        return Value::None;
    }
    if e.old.is_none() && e.new.is_none() {
        return Value::NotKept;
    }
    let (old, new) = match e.kind.as_str() {
        "var_added" => (false, true),
        "var_deleted" => (true, false),
        _ => (e.old.is_some(), true),
    };
    if shown { Value::Shown { old: old.then(|| e.old.clone()), new: new.then(|| e.new.clone()) } } else { Value::Hidden { old, new } }
}
