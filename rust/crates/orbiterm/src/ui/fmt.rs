//! Numbers and times as the app writes them.

use orbiterm_base::{i18n, now_ms, t, tp};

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
        format!("{n:.0}")
    }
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

/// One decimal, as the user's language writes a percentage ("93.4%", "%93,4").
pub fn percent(ratio: f64, digits: usize) -> String {
    let n = format!("{:.*}", digits, ratio * 100.0);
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
