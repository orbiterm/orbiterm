//! The words of the hover tips, as lines the view draws: a heading in a colour, a main line, a dim line.
use crate::sim::base::clip;
use crate::sim::world::CATS;
use orbiterm_base::i18n::{t, tp};
use orbiterm_engine::model::Pending;
use orbiterm_engine::view::{AgentView, SessionView};
use orbiterm_ui::fmt::{bytes, clock, duration, percent, tokens, usd};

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
fn pending_line(p: &Pending, now_ms: f64, with_age: bool) -> (Kind, String) {
    let mut text = format!("▸ {} {}", p.n, p.l);
    if with_age {
        text += &format!(" · {}", duration(now_ms - p.t));
    }
    (Kind::Main(cat_color(&p.c)), text)
}

pub fn session(s: &SessionView, now_ms: f64) -> Tip {
    let mut out: Tip = Vec::new();
    let mut head = format!("{} · {}", s.name, t(&format!("app.status.{}", s.status)));
    if let Some(w) = s.waiting_for.as_deref().filter(|w| !w.is_empty()) {
        head += &format!(" · {}", orbiterm_ui::party::wait_shown(w));
    }
    out.push((Kind::Head(status_color(&s.status)), head));
    if !s.title.is_empty() {
        out.push((Kind::Main(None), s.title.clone()));
    }
    if !s.last_prompt.is_empty() {
        out.push((Kind::Dim, format!("› {}", clip(&s.last_prompt, 170))));
    }
    if let Some(wt) = &s.wt {
        let name = format!("{}{} ", wt.main, if wt.sub.is_empty() { String::new() } else { format!("/{}", wt.sub) });
        out.push((Kind::Branch(name.len()), name + &tp("app.tip.worktree", &[("branch", &wt.branch)])));
    } else {
        out.push((Kind::Dim, format!("{}{}", s.cwd, if s.branch.is_empty() { String::new() } else { format!(" ⎇ {}", s.branch) })));
    }
    let mut sys: Vec<String> = vec![s.model.clone(), s.effort.clone(), s.tty.as_deref().unwrap_or_default().replace("/dev/", "")];
    if s.cpu > 0.0 {
        sys.push(tp("app.tip.cpu", &[("n", &format!("{:.0}", s.cpu))]));
    }
    let mem = s.mem_tree.unwrap_or(s.mem.max(0) as u64 * 1_048_576);
    if mem > 0 {
        sys.push(bytes(mem));
    }
    sys.retain(|x| !x.is_empty());
    if !sys.is_empty() {
        out.push((Kind::Dim, sys.join(" · ")));
    }
    let ctx = s.ctx as f64;
    let pct = if s.ctx_max > 0.0 { format!(" ({})", percent(ctx / s.ctx_max, 0)) } else { String::new() };
    let cost = if !s.tool.is_empty() && s.tool != "Claude Code" { String::new() } else { format!(" · {}", usd(s.cost)) };
    out.push((
        Kind::Main(None),
        tp(
            "app.tip.stats",
            &[
                ("ctx", &tokens(ctx)),
                ("pct", &pct),
                ("cost", &cost),
                ("tools", &s.tools.to_string()),
                ("web", &s.web.to_string()),
                ("errors", &s.errors.to_string()),
                ("prompts", &s.prompts.to_string()),
            ],
        ),
    ));
    if let Some(p) = s.pending.first() {
        out.push(pending_line(p, now_ms, true));
    }
    out.push((Kind::Dim, t("app.tip.open")));
    out
}

/// `owner`: the name of the session it works for.
pub fn agent(a: &AgentView, owner: &str, now_ms: f64) -> Tip {
    let mut bits: Vec<String> = vec![a.kind.clone(), a.model.clone()];
    if a.bg {
        bits.push(t("app.tip.background"));
    }
    bits.push(tp("app.tip.from", &[("name", owner)]));
    bits.retain(|x| !x.is_empty());
    let state = if a.running {
        tp("app.tip.running", &[("dur", &clock(now_ms - a.first_ts))])
    } else if a.parked.unwrap_or(false) {
        tp("app.tip.parked", &[("dur", &duration(now_ms - a.last_ts))])
    } else {
        tp("app.tip.finished", &[("ago", &ago(a.last_ts, now_ms))])
    };
    let mut out: Tip = vec![
        (Kind::Head(0x9d6bff), format!("◆ {}", a.desc)),
        (Kind::Dim, bits.join(" · ")),
        (
            Kind::Main(None),
            tp("app.tip.agentStats", &[("state", &state), ("tools", &a.tools.to_string()), ("cost", &usd(a.cost)), ("errors", &a.errors.to_string())]),
        ),
    ];
    if let Some(p) = a.pending.first().or(a.last.as_ref()) {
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
