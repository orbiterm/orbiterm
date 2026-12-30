//! The console's words: "profile.admin.*" in the catalogs, durations and times the way the page says them.

use super::parts::{Dur, Kind};
use chrono::{Local, TimeZone};
use orbiterm_base::{t, tp as tp_};
use orbiterm_ui::fmt;
use serde_json::Value;

/// `profile.<key>` with values.
pub fn tp(key: &str, params: &[(&str, &str)]) -> String {
    tp_(&format!("profile.{key}"), params)
}

pub fn text(key: &str) -> String {
    t(&format!("profile.{key}"))
}

pub fn kind_name(k: Kind) -> String {
    text(&format!("admin.curb.{}", k.id()))
}

/// The name inside a sentence.
pub fn kind_lower(k: Kind) -> String {
    let name = kind_name(k);
    if crate::common::lang() == "tr" { name.replace('I', "ı").replace('İ', "i").to_lowercase() } else { name.to_lowercase() }
}

pub fn dur_name(d: Dur) -> String {
    text(&format!("admin.dur.{}", d.id()))
}

fn count(key: &str, n: i64) -> String {
    tp(key, &[("count", &n.to_string())])
}

/// The record: 60 is "1 hour", 1440 "24 hours", 10080 "7 days".
pub fn dur_long(min: i64) -> String {
    if min % 1440 == 0 && min >= 2880 {
        count("admin.dur.days", min / 1440)
    } else if min % 60 == 0 {
        count("admin.dur.hours", min / 60)
    } else {
        tp("admin.t.m", &[("m", &min.to_string())])
    }
}

/// The notification's preview, worded as the API words it: minutes under an hour, hours under two days, else days.
pub fn dur_short(min: i64) -> String {
    if min < 60 {
        tp("admin.t.m", &[("m", &min.to_string())])
    } else if min < 2880 {
        count("admin.dur.short.h", (min as f64 / 60.0).round() as i64)
    } else {
        count("admin.dur.short.d", (min as f64 / 1440.0).round() as i64)
    }
}

/// What is left of a curb: "1 d 3 h", "2 h 5 min", "40 min".
pub fn left_text(ms: f64) -> String {
    let m = (ms / 60000.0).ceil().max(1.0) as i64;
    let (d, h, mm) = (m / 1440, (m % 1440) / 60, m % 60);
    let s = |n: i64| n.to_string();
    if d > 0 {
        if h > 0 { tp("admin.t.dh", &[("d", &s(d)), ("h", &s(h))]) } else { tp("admin.t.d", &[("d", &s(d))]) }
    } else if h > 0 {
        if mm > 0 { tp("admin.t.hm", &[("h", &s(h)), ("m", &s(mm))]) } else { tp("admin.t.h", &[("h", &s(h))]) }
    } else {
        tp("admin.t.m", &[("m", &s(mm))])
    }
}

/// A moment the API sends as milliseconds (curbs) or as an ISO time (the record).
pub fn ms_of(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(crate::common::iso_ms))
}

fn days_ago(ms: f64) -> i64 {
    let day = |m: f64| Local.timestamp_millis_opt(m as i64).single().map(|d| d.date_naive());
    match (day(orbiterm_base::now_ms()), day(ms)) {
        (Some(a), Some(b)) => (a - b).num_days(),
        _ => 0,
    }
}

/// "today 16:40", "yesterday 16:40", else the day.
pub fn when_text(ms: f64) -> String {
    let diff = days_ago(ms);
    if diff <= 0 {
        tp("admin.when.today", &[("time", &fmt::hour(ms))])
    } else if diff == 1 {
        tp("admin.when.yesterday", &[("time", &fmt::hour(ms))])
    } else {
        fmt::day_at(ms)
    }
}

/// The record's time column: today the clock, else the day.
pub fn log_time(ms: f64) -> String {
    if days_ago(ms) <= 0 { fmt::hour(ms) } else { when_text(ms) }
}

/// A moment in full, for a tip.
pub fn full(ms: f64) -> String {
    let between = if crate::common::lang() == "tr" { " " } else { " at " };
    format!("{}{between}{}", fmt::day_year(fmt::local(ms).date_naive()), fmt::time_of_day(ms))
}

/// One line of the record: the words, and where the person's name stands in them (it is drawn bold).
pub fn log_line(l: &Value) -> (String, Option<std::ops::Range<usize>>) {
    let by = l.pointer("/by/name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned).unwrap_or_else(|| text("admin.log.system"));
    let detail = l.get("detail").cloned().unwrap_or(Value::Null);
    let minutes = detail.get("minutes").and_then(Value::as_i64).filter(|m| *m > 0);
    let dur = minutes.map(dur_long).unwrap_or_default();
    let cool = detail.get("cooldownMin").and_then(Value::as_i64).map(|n| n.to_string()).unwrap_or_default();
    const MARK: &str = "\u{1}";
    let action = l.get("action").and_then(Value::as_str).unwrap_or("");
    let line = match action {
        "attack_ban" => tp("admin.log.ban", &[("by", MARK), ("dur", &dur)]),
        "attack_slow" => tp("admin.log.slow", &[("by", MARK), ("dur", &dur), ("n", &cool)]),
        "attack_shield" => tp("admin.log.shield", &[("by", MARK), ("dur", &dur)]),
        "attack_lift" => {
            let k = detail.get("kind").and_then(Value::as_str).and_then(Kind::parse).unwrap_or(Kind::Ban);
            tp(&format!("admin.log.lift.{}", k.id()), &[("by", MARK)])
        }
        "admin_shield" => tp(if detail.get("on").and_then(Value::as_bool) == Some(true) { "admin.log.adminShieldOn" } else { "admin.log.adminShieldOff" }, &[("by", MARK)]),
        _ => tp("admin.log.other", &[("by", MARK)]),
    };
    match line.find(MARK) {
        Some(at) => {
            let out = line.replacen(MARK, &by, 1);
            (out, Some(at..at + by.len()))
        }
        None => (line, None),
    }
}
