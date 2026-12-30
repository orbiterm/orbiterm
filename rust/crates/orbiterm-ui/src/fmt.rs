//! Numbers and times as the app writes them.

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};
use orbiterm_base::{dates, i18n, now_ms, t, tp};

pub fn tokens(n: f64) -> String {
    if n >= 1e9 {
        format!("{:.2}B", n / 1e9)
    } else if n >= 1e8 {
        format!("{:.0}M", n / 1e6)
    } else if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1e4 {
        format!("{:.0}k", n / 1e3)
    } else if n >= 1e3 {
        format!("{:.1}k", n / 1e3)
    } else {
        // An empty sum is -0.0, which would keep its sign.
        format!("{:.0}", n + 0.0)
    }
}

/// The same where a page has room for more of the number: "1.24M", "850K" (profile.js and cloud.js `tok`).
pub fn tokens_fine(n: f64) -> String {
    let n = n.max(0.0).floor();
    let (d, unit) = match n {
        1e9.. => (1e9, "B"),
        1e6.. => (1e6, "M"),
        1e3.. => (1e3, "K"),
        _ => return format!("{n:.0}"),
    };
    let v = n / d;
    let text = if v >= 100.0 { format!("{v:.0}") } else { format!("{:.*}", if v >= 10.0 { 1 } else { 2 }, v) };
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    format!("{text}{unit}")
}

pub fn usd(n: f64) -> String {
    if n >= 1000.0 {
        format!("${}", i18n::grouped(n.round() as i64))
    } else if n >= 100.0 {
        format!("${n:.0}")
    } else if n >= 0.01 {
        format!("${n:.2}")
    } else if n > 0.0 {
        format!("${n:.3}")
    } else {
        "$0".into()
    }
}

/// "850ms", "42s", "3m07", "2h15".
pub fn duration(ms: f64) -> String {
    if ms < 1000.0 {
        return format!("{:.0}{}", ms.max(0.0), t("app.unit.ms"));
    }
    let s = (ms / 1000.0).round() as i64;
    if s < 60 {
        return format!("{s}{}", t("app.unit.s"));
    }
    if s < 3600 {
        return format!("{}{}{:02}", s / 60, t("app.unit.m"), s % 60);
    }
    format!("{}{}{:02}", s / 3600, t("app.unit.h"), s / 60 % 60)
}

/// "4:07", "1:12:30".
pub fn clock(ms: f64) -> String {
    let s = (ms / 1000.0).max(0.0) as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn ago(at: f64) -> String {
    tp("app.ago", &[("dur", &duration(now_ms() - at))])
}

/// How long ago a time was, as the pages' `I18N.fmtRelative` says it: "3 min ago", "Yesterday", "Nov 5, 2026" after a month.
pub fn since(ms: f64) -> String {
    let count = |k: &str, n: i64| tp(k, &[("count", &n.to_string())]);
    let min = ((now_ms() - ms).max(0.0) / 1000.0).round() as i64 / 60;
    if min < 60 {
        return if min < 1 { t("common.time.now") } else { count("common.time.min", min) };
    }
    if min < 1440 {
        return count("common.time.hour", min / 60);
    }
    let day = |ms: f64| Local.timestamp_millis_opt(ms as i64).single().map(|d| d.date_naive()).unwrap_or_default();
    match (day(now_ms()) - day(ms)).num_days() {
        1 => t("common.time.yesterday"),
        n if n < 30 => count("common.time.day", n.max(1)),
        _ => day_year(day(ms)),
    }
}

/// One decimal, as the user's language writes a percentage ("93.4%", "%93,4").
pub fn percent(ratio: f64, digits: usize) -> String {
    let n = format!("{:.*}", digits, ratio * 100.0 + 0.0);
    if i18n::lang() == "tr" { format!("%{}", n.replace('.', ",")) } else { format!("{n}%") }
}

pub fn bytes(n: u64) -> String {
    let g = n as f64 / 1_073_741_824.0;
    if g >= 10.0 {
        format!("{g:.0} GB")
    } else if g >= 1.0 {
        format!("{g:.1} GB")
    } else {
        format!("{} MB", (n as f64 / 1_048_576.0).round().max(1.0))
    }
}

pub fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { s.chars().take(n.saturating_sub(1)).chain(['…']).collect() }
}

/// A time on this computer's clock.
pub fn local(ms: f64) -> DateTime<Local> {
    Local.timestamp_millis_opt(ms as i64).single().unwrap_or_else(Local::now)
}

/// "19:42:07"
pub fn time(ms: f64) -> String {
    local(ms).format("%H:%M:%S").to_string()
}

/// "19:42"
pub fn hour(ms: f64) -> String {
    local(ms).format("%H:%M").to_string()
}

/// "3:45 PM", in Turkish "15:45".
pub fn time_of_day(ms: f64) -> String {
    let d = local(ms);
    if i18n::lang() == "tr" {
        return format!("{:02}:{:02}", d.hour(), d.minute());
    }
    let (pm, h) = d.hour12();
    format!("{h}:{:02} {}", d.minute(), if pm { "PM" } else { "AM" })
}

/// A short date with the seconds: "12/29/26, 6:00:00 PM", in Turkish "29.12.2026 18:00:00".
pub fn stamp(ms: f64) -> String {
    let form = if i18n::lang() == "tr" { "%-d.%m.%Y %H:%M:%S" } else { "%-m/%-d/%y, %-I:%M:%S %p" };
    local(ms).format(form).to_string()
}

/// "just now", "3 min ago", "2 h ago", "5 days ago", however long ago it was (the notices of messages and attacks).
pub fn passed(ms: f64) -> String {
    let m = ((now_ms() - ms) / 60_000.0).max(0.0) as i64;
    let count = |k: &str, n: i64| tp(k, &[("count", &n.to_string())]);
    match m {
        0 => t("common.time.now"),
        1..60 => count("common.time.min", m),
        60..1440 => count("common.time.hour", m / 60),
        _ => count("common.time.day", m / 1440),
    }
}

pub fn month(d: NaiveDate) -> &'static str {
    dates::month_short(d.month0())
}

/// "Fri", "Cum".
pub fn weekday(ms: f64) -> &'static str {
    dates::weekday_short(local(ms).weekday().num_days_from_monday() as usize)
}

/// "Nov 5", "5 Kas".
pub fn day(d: NaiveDate) -> String {
    if i18n::lang() == "tr" { format!("{} {}", d.day(), month(d)) } else { format!("{} {}", month(d), d.day()) }
}

/// "Nov 5" whatever the year (a short month and the day, as `Intl` gives them).
pub fn day_at(ms: f64) -> String {
    day(local(ms).date_naive())
}

/// "Nov 5, 2026", "5 Kas 2026".
pub fn day_year(d: NaiveDate) -> String {
    format!("{}{} {}", day(d), if i18n::lang() == "tr" { "" } else { "," }, d.year())
}

/// "Nov 9 – 15", "9 – 15 Kas"; both months when they differ, and both years.
pub fn range(a: NaiveDate, b: NaiveDate) -> String {
    if a.year() != b.year() {
        return format!("{} – {}", day_year(a), day_year(b));
    }
    match (a.month() == b.month(), i18n::lang() == "tr") {
        (true, true) => format!("{} – {}", a.day(), day(b)),
        (true, false) => format!("{} – {}", day(a), b.day()),
        _ => format!("{} – {}", day(a), day(b)),
    }
}

/// "Nov 5", with the year when it isn't this one's.
pub fn date(ms: f64) -> String {
    let d = local(ms).date_naive();
    if d.year() == Local::now().year() { day(d) } else { day_year(d) }
}
