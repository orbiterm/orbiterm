//! The words of the hover tips, as lines the view draws: a heading in a colour, a main line, a dim line.
use crate::sim::base::clip;
use crate::sim::world::CATS;
use orbiterm_base::i18n::{t, tp};
use orbiterm_ui::fmt::{bytes, clock, duration, percent, tokens, usd};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A heading in a colour (0xrrggbb).
    Head(u32),
    /// A main line, optionally in a colour.
    Main(Option<u32>),
    Dim,
    /// A dim line whose text from this byte on (the worktree's branch) is lit.
    Branch(usize),
}

pub type Tip = Vec<(Kind, String)>;

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}
fn n(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn ago(at: f64, now_ms: f64) -> String {
    tp("app.ago", &[("dur", &duration(now_ms - at))])
}
pub fn status_color(st: &str) -> u32 {
    match st {
        "waiting" => 0xff2e63,
        "idle" => 0x00e5ff,
        "ended" => 0x5c4d40,
        _ => 0xf88008,
    }
}
fn cat_color(c: &str) -> Option<u32> {
    CATS.iter().find(|x| x.0 == c).map(|x| x.1)
}
fn pending_line(p: &Value, now_ms: f64, with_age: bool) -> (Kind, String) {
    let mut text = format!("▸ {} {}", s(p, "n"), s(p, "l"));
    if with_age {
        text += &format!(" · {}", duration(now_ms - n(p, "t")));
    }
    (Kind::Main(cat_color(s(p, "c"))), text)
}

pub fn session(v: &Value, now_ms: f64) -> Tip {
    let st = s(v, "status");
    let mut out: Tip = Vec::new();
    let label = t(&format!("app.status.{st}"));
    let mut head = format!("{} · {}", s(v, "name"), label);
    if let Some(w) = v.get("waitingFor").and_then(Value::as_str).filter(|w| !w.is_empty()) {
        head += &format!(" · {}", orbiterm_ui::party::wait_shown(w));
    }
    out.push((Kind::Head(status_color(st)), head));
    if !s(v, "title").is_empty() {
        out.push((Kind::Main(None), s(v, "title").to_string()));
    }
    if !s(v, "lastPrompt").is_empty() {
        out.push((Kind::Dim, format!("› {}", clip(s(v, "lastPrompt"), 170))));
    }
    if let Some(wt) = v.get("wt").filter(|w| !w.is_null()) {
        let sub = s(wt, "sub");
        let name = format!("{}{} ", s(wt, "main"), if sub.is_empty() { String::new() } else { format!("/{sub}") });
        out.push((Kind::Branch(name.len()), name + &tp("app.tip.worktree", &[("branch", s(wt, "branch"))])));
    } else {
        let b = s(v, "branch");
        out.push((Kind::Dim, format!("{}{}", s(v, "cwd"), if b.is_empty() { String::new() } else { format!(" ⎇ {b}") })));
    }
    let mut sys: Vec<String> = vec![s(v, "model").to_string(), s(v, "effort").to_string(), s(v, "tty").replace("/dev/", "")];
    if n(v, "cpu") > 0.0 {
        sys.push(tp("app.tip.cpu", &[("n", &format!("{:.0}", n(v, "cpu")))]));
    }
    let mem = v.get("memTree").and_then(Value::as_f64).unwrap_or(n(v, "mem") * 1_048_576.0);
    if mem > 0.0 {
        sys.push(bytes(mem as u64));
    }
    sys.retain(|x| !x.is_empty());
    if !sys.is_empty() {
        out.push((Kind::Dim, sys.join(" · ")));
    }
    let ctx_max = n(v, "ctxMax");
    let pct = if ctx_max > 0.0 { format!(" ({})", percent(n(v, "ctx") / ctx_max, 0)) } else { String::new() };
    let tool = s(v, "tool");
    let cost = if !tool.is_empty() && tool != "Claude Code" { String::new() } else { format!(" · {}", usd(n(v, "cost"))) };
    out.push((
        Kind::Main(None),
        tp(
            "app.tip.stats",
            &[
                ("ctx", &tokens(n(v, "ctx"))),
                ("pct", &pct),
                ("cost", &cost),
                ("tools", &n(v, "tools").to_string()),
                ("web", &n(v, "web").to_string()),
                ("errors", &n(v, "errors").to_string()),
                ("prompts", &n(v, "prompts").to_string()),
            ],
        ),
    ));
    if let Some(p) = v.get("pending").and_then(Value::as_array).and_then(|a| a.first()) {
        out.push(pending_line(p, now_ms, true));
    }
    out.push((Kind::Dim, t("app.tip.open")));
    out
}

pub fn agent(a: &Value, parent: Option<&Value>, now_ms: f64) -> Tip {
    let p = a.get("pending").and_then(Value::as_array).and_then(|x| x.first()).or_else(|| a.get("last").filter(|l| !l.is_null()));
    let mut bits: Vec<String> = vec![s(a, "type").to_string(), s(a, "model").to_string()];
    if a.get("bg").and_then(Value::as_bool).unwrap_or(false) {
        bits.push(t("app.tip.background"));
    }
    if let Some(par) = parent {
        bits.push(tp("app.tip.from", &[("name", s(par, "name"))]));
    }
    bits.retain(|x| !x.is_empty());
    let running = a.get("running").and_then(Value::as_bool).unwrap_or(false);
    let parked = a.get("parked").and_then(Value::as_bool).unwrap_or(false);
    let state = if running {
        tp("app.tip.running", &[("dur", &clock(now_ms - n(a, "firstTs")))])
    } else if parked {
        tp("app.tip.parked", &[("dur", &duration(now_ms - n(a, "lastTs")))])
    } else {
        tp("app.tip.finished", &[("ago", &ago(n(a, "lastTs"), now_ms))])
    };
    let mut out: Tip = vec![
        (Kind::Head(0x9d6bff), format!("◆ {}", s(a, "desc"))),
        (Kind::Dim, bits.join(" · ")),
        (
            Kind::Main(None),
            tp("app.tip.agentStats", &[("state", &state), ("tools", &n(a, "tools").to_string()), ("cost", &usd(n(a, "cost"))), ("errors", &n(a, "errors").to_string())]),
        ),
    ];
    if let Some(p) = p {
        out.push(pending_line(p, now_ms, false));
    }
    out
}

pub fn station(i: usize, calls: i64, running: i64, last: Option<(&str, &str, f64)>, now_ms: f64) -> Tip {
    let (c, color) = CATS[i];
    let mut out: Tip = vec![
        (Kind::Head(color), t(&format!("app.station.{c}"))),
        (Kind::Main(None), tp("app.tip.station", &[("calls", &calls.to_string()), ("running", &running.to_string())])),
    ];
    if let Some((what, who, at)) = last {
        out.push((Kind::Dim, tp("app.tip.last", &[("what", what), ("who", who), ("ago", &ago(at, now_ms))])));
    }
    out
}

pub fn terminal(cmd: &str, cwd: &str, running: bool, cpu: f32, left: bool) -> Tip {
    if left {
        return vec![(Kind::Head(0xffa040), format!("▸ {cmd}")), (Kind::Main(None), cwd.to_string()), (Kind::Dim, t("app.tip.term.left"))];
    }
    let mut state = if running { t("app.tip.term.running") } else { t("app.tip.term.idle") };
    if running && cpu >= 1.0 {
        state += &format!(" · {}", tp("app.tip.cpu", &[("n", &format!("{}", cpu.round()))]));
    }
    vec![
        (Kind::Head(0x8fd3ff), format!("▸ {}", if running { cmd.to_string() } else { t("chats.term.label") })),
        (Kind::Main(None), cwd.to_string()),
        (Kind::Dim, tp("app.tip.term.open", &[("state", &state)])),
    ]
}

pub fn runaway(name: &str, cpu: f32, cmd: &str) -> Tip {
    vec![
        (Kind::Head(0xff5a3c), format!("{} · {}", tp("orbit.cpu.warn", &[("name", name)]), tp("orbit.cpu", &[("n", &format!("{}", cpu.round()))]))),
        (Kind::Main(None), clip(cmd, 70)),
        (Kind::Dim, t("orbit.runaway.tip")),
    ]
}
