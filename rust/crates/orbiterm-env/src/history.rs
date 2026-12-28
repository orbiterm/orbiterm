//! A share's history (mac `HistoryModel`): who changed what, when, newest first, grouped by day. Values arrive decrypted and
//! stay in memory; they are shown one row at a time on request and never while the streamer mode is on.

use crate::api::Msg;
use crate::streamer;
use crate::sync::EnvSync;
use crate::types::EnvLogEntry;
use chrono::{Datelike, Local, TimeZone};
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

/// What a row says after the API's kind: a flag turned on or off, an expired invite, an admin who stepped down. The i18n key is
/// `env.history.k.<this>`.
pub fn row_key(e: &EnvLogEntry) -> String {
    let enabled_only = e.old_enabled != e.new_enabled && e.new_enabled.is_some() && (e.old == e.new || e.old.is_none() || e.new.is_none());
    if e.kind == "invite_cancelled" && e.actor.is_none() {
        return "invite_expired".into();
    }
    if e.kind == "admin_off" && e.actor.is_some() && e.actor.as_ref().map(|a| &a.id) == e.target.as_ref().map(|t| &t.id) {
        return "admin_off_self".into();
    }
    if e.kind == "var_changed" && enabled_only {
        return if e.new_enabled == Some(true) { "var_on".into() } else { "var_off".into() };
    }
    const KNOWN: &[&str] = &[
        "created", "invited", "joined", "declined", "invite_cancelled", "removed", "left", "admin_on", "admin_off", "file_added", "file_removed",
        "var_added", "var_changed", "var_on", "var_off", "var_deleted", "var_restored", "invite_expired", "admin_off_self", "other", "other",
    ];
    if KNOWN.contains(&e.kind.as_str()) { e.kind.clone() } else { "other".into() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Today,
    Yesterday,
    Date { year: i32, month: u32, day: u32 },
}

/// One row to draw.
#[derive(Clone, Debug)]
pub struct HistoryRow {
    pub entry: EnvLogEntry,
    /// `env.history.k.<key>`
    pub key: String,
    pub day: Day,
    /// Seconds since the epoch.
    pub at: Option<f64>,
    pub revealed: bool,
    pub confirming: bool,
    pub restored: bool,
    /// The version "Restore" brings back; None when the row can't be restored.
    pub restorable: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct HistoryState {
    pub rows: Vec<HistoryRow>,
    pub more: bool,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<Msg>,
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
    timer_on: bool,
    backoff: f64,
    closed: bool,
}

pub struct HistoryModel {
    sync: Arc<EnvSync>,
    pub id: String,
    st: Mutex<Inner>,
}

impl HistoryModel {
    pub fn new(sync: &Arc<EnvSync>, id: &str) -> Arc<HistoryModel> {
        Arc::new(HistoryModel {
            sync: sync.clone(),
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
                timer_on: false,
                backoff: 0.0,
                closed: false,
            }),
        })
    }

    pub fn close(&self) {
        self.st.lock().closed = true;
    }

    pub fn set_filter(&self, f: HistoryFilter) {
        self.st.lock().filter = f;
        self.sync.notify();
    }

    /// Streamer mode turned on: every shown value hides at once and the open confirm closes.
    pub fn streamer_changed(&self, on: bool) {
        if on {
            let mut s = self.st.lock();
            s.revealed.clear();
            s.confirming = None;
        }
        self.sync.notify();
    }

    pub fn toggle(&self, id: &str) {
        if streamer::is_on() {
            return;
        }
        let mut s = self.st.lock();
        if !s.revealed.remove(id) {
            s.revealed.insert(id.to_owned());
        }
        drop(s);
        self.sync.notify();
    }

    pub fn confirm(&self, id: Option<&str>) {
        let mut s = self.st.lock();
        s.confirming = if s.confirming.as_deref() == id { None } else { id.map(str::to_owned) };
        drop(s);
        self.sync.notify();
    }

    /// Asks for the newest lines. Asks that come while one runs or inside 1.5 s are not lost: one more run follows them.
    pub fn refresh(self: &Arc<Self>) {
        self.st.lock().want = true;
        self.pump();
    }

    fn pump(self: &Arc<Self>) {
        let wait = {
            let mut s = self.st.lock();
            if !s.want || s.loading || s.gone || s.closed {
                return;
            }
            let since = s.last_refresh.map_or(f64::MAX, |t| t.elapsed().as_secs_f64());
            let wait = s.backoff.max(1.5) - since;
            if wait > 0.0 {
                if !s.timer_on {
                    s.timer_on = true;
                    let me = self.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs_f64(wait));
                        me.st.lock().timer_on = false;
                        me.pump();
                    });
                }
                return;
            }
            s.want = false;
            s.last_refresh = Some(Instant::now());
            s.loading = true;
            wait
        };
        let _ = wait;
        let me = self.clone();
        std::thread::spawn(move || {
            me.load();
            {
                let mut s = me.st.lock();
                s.loading = false;
                s.loaded = true;
            }
            me.sync.notify();
            me.pump();
        });
        self.sync.notify();
    }

    fn id_num(e: &EnvLogEntry) -> i64 {
        e.id.parse().unwrap_or(0)
    }

    /// The first page, then older pages until the line that was on top is reached (one change can add many lines).
    fn load(&self) {
        let mut r = self.sync.log(&self.id, None, 50);
        if r.gone {
            return self.mark_gone();
        }
        if let Some(e) = r.error {
            return self.fail(e, false);
        }
        let old_top = {
            let mut s = self.st.lock();
            s.error = None;
            s.backoff = 0.0;
            s.entries.first().and_then(|e| e.id.parse::<i64>().ok())
        };
        let Some(old_top) = old_top else {
            let mut s = self.st.lock();
            s.entries = r.entries;
            s.more = r.more;
            return;
        };
        let mut fresh: Vec<EnvLogEntry> = r.entries.iter().filter(|e| Self::id_num(e) > old_top).cloned().collect();
        let mut pages = 1;
        while r.more && r.entries.last().is_some_and(|l| Self::id_num(l) > old_top) {
            if pages >= 6 {
                let mut s = self.st.lock();
                s.entries = fresh;
                s.more = true;
                return;
            }
            let last = r.entries.last().map(|l| l.id.clone());
            r = self.sync.log(&self.id, last.as_deref(), 50);
            if r.gone {
                return self.mark_gone();
            }
            if let Some(e) = r.error {
                return self.fail(e, true);
            }
            fresh.extend(r.entries.iter().filter(|e| Self::id_num(e) > old_top).cloned());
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
        if retry {
            s.want = true;
        }
    }

    fn mark_gone(&self) {
        let mut s = self.st.lock();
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
            let Some(last) = s.entries.last().map(|e| e.id.clone()) else { return };
            if s.loading {
                return;
            }
            s.loading = true;
            last
        };
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.sync.log(&me.id, Some(&last), 50);
            {
                let mut s = me.st.lock();
                s.loading = false;
                if r.gone {
                    drop(s);
                    me.mark_gone();
                } else if let Some(e) = r.error {
                    s.error = Some(e);
                } else {
                    s.error = None;
                    let known: HashSet<String> = s.entries.iter().map(|e| e.id.clone()).collect();
                    s.entries.extend(r.entries.into_iter().filter(|e| !known.contains(&e.id)));
                    s.more = r.more;
                }
            }
            me.sync.notify();
            me.pump();
        });
    }

    /// "Restore" on a row after the confirm: the variable comes back through the share, then the history is asked again.
    pub fn restore(self: &Arc<Self>, entry_id: &str) {
        let (path, name, base) = {
            let s = self.st.lock();
            let Some(e) = s.entries.iter().find(|e| e.id == entry_id) else { return };
            let (Some(p), Some(n)) = (e.path.clone(), e.name.clone()) else { return };
            let Some(v) = self.sync.restorable_version(&self.id, &p, &n) else { return };
            (p, n, v)
        };
        {
            let mut s = self.st.lock();
            s.confirming = None;
            s.restored = Some(entry_id.to_owned());
        }
        self.sync.restore_in_share(&self.id, &path, &name, base);
        self.sync.notify();
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            me.st.lock().restored = None;
            me.sync.notify();
        });
        self.refresh();
    }

    pub fn state(&self) -> HistoryState {
        let s = self.st.lock();
        let streamer = streamer::is_on();
        // Only the newest change or deletion of a variable can be brought back.
        let mut seen: HashSet<(String, String)> = HashSet::new();
        let today = Local::now().date_naive();
        let mut rows = Vec::new();
        for e in &s.entries {
            let restorable = (|| {
                if e.kind != "var_changed" && e.kind != "var_deleted" {
                    return None;
                }
                let (p, n) = (e.path.clone()?, e.name.clone()?);
                if !seen.insert((p.clone(), n.clone())) {
                    return None;
                }
                self.sync.restorable_version(&self.id, &p, &n)
            })();
            if !s.filter.keeps(e) {
                continue;
            }
            let at = crate::merge::iso_secs(&e.at);
            let day = at
                .and_then(|t| Local.timestamp_opt(t as i64, 0).single())
                .map(|d| {
                    let d = d.date_naive();
                    if d == today {
                        Day::Today
                    } else if today.pred_opt() == Some(d) {
                        Day::Yesterday
                    } else {
                        Day::Date { year: d.year(), month: d.month(), day: d.day() }
                    }
                })
                .unwrap_or(Day::Today);
            rows.push(HistoryRow {
                key: row_key(e),
                day,
                at,
                revealed: s.revealed.contains(&e.id) && !streamer,
                confirming: s.confirming.as_deref() == Some(e.id.as_str()),
                restored: s.restored.as_deref() == Some(e.id.as_str()),
                restorable,
                entry: e.clone(),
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
