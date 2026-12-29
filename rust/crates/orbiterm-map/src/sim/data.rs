//! What the app tells the map, read out of the engine's JSON once.
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}
fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}
fn b(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

#[derive(Clone, Debug, Default)]
pub struct AgentIn {
    pub id: String,
    pub desc: String,
    pub kind: String,
    pub running: bool,
    pub parked: bool,
    pub ended: bool,
    pub last_ts: f64,
    /// All the engine says of it, for its tip.
    pub raw: Rc<Value>,
}

#[derive(Clone, Debug, Default)]
pub struct SessIn {
    pub id: String,
    pub name: String,
    pub status: String,
    pub title: String,
    pub last_prompt: String,
    pub cwd: String,
    pub worktree: bool,
    pub status_since: f64,
    pub ctx: f32,
    pub ctx_max: f32,
    pub agents: Vec<AgentIn>,
    /// All the engine says of it, for its tip.
    pub raw: Rc<Value>,
}

impl SessIn {
    pub fn from_json(v: &Value) -> SessIn {
        SessIn {
            id: s(v, "id"),
            name: s(v, "name"),
            status: s(v, "status"),
            title: s(v, "title"),
            last_prompt: s(v, "lastPrompt"),
            cwd: s(v, "cwd"),
            worktree: v.get("wt").is_some_and(|w| !w.is_null()),
            status_since: f(v, "statusSince"),
            ctx: f(v, "ctx") as f32,
            ctx_max: f(v, "ctxMax") as f32,
            agents: v
                .get("agents")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|a| AgentIn {
                            id: s(a, "id"),
                            desc: s(a, "desc"),
                            kind: s(a, "type"),
                            running: b(a, "running"),
                            parked: b(a, "parked"),
                            ended: b(a, "ended"),
                            last_ts: f(a, "lastTs"),
                            raw: Rc::new(a.clone()),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            raw: Rc::new(v.clone()),
        }
    }
}

/// A station's last call: what, whose and when.
#[derive(Clone, Debug, Default)]
pub struct LastIn {
    pub what: String,
    pub sid: String,
    pub at: f64,
}

/// The engine's day, as far as the map reads it.
#[derive(Clone, Debug, Default)]
pub struct StateIn {
    pub sessions: Vec<SessIn>,
    pub tools_per_min: f32,
    pub tools: i64,
    pub ok_rate: f32,
    pub cache_hit: f32,
    pub by_cat: HashMap<String, i64>,
    pub pending_by_cat: HashMap<String, i64>,
    pub last_by_cat: HashMap<String, LastIn>,
}

impl StateIn {
    pub fn from_json(v: &Value) -> StateIn {
        let ints = |k: &str| -> HashMap<String, i64> {
            v.get(k).and_then(Value::as_object).map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_i64()?))).collect()).unwrap_or_default()
        };
        let totals = v.get("totals").unwrap_or(&Value::Null);
        StateIn {
            sessions: v.get("sessions").and_then(Value::as_array).map(|a| a.iter().map(SessIn::from_json).collect()).unwrap_or_default(),
            tools_per_min: f(totals, "toolsPerMin") as f32,
            tools: f(totals, "tools") as i64,
            ok_rate: f(totals, "okRate") as f32,
            cache_hit: f(totals, "cacheHit") as f32,
            by_cat: ints("byCat"),
            pending_by_cat: ints("pendingByCat"),
            last_by_cat: v
                .get("lastByCat")
                .and_then(Value::as_object)
                .map(|o| o.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), LastIn { what: s(v, "l"), sid: s(v, "s"), at: f(v, "t") })).collect())
                .unwrap_or_default(),
        }
    }
}

/// One tool event of the engine's feed.
#[derive(Clone, Debug, Default)]
pub struct EventIn {
    pub k: String,
    pub t: f64,
    pub s: String,
    pub a: Option<String>,
    pub c: String,
    pub n: String,
    pub l: String,
    pub ok: bool,
    pub err: bool,
    pub out: i64,
    pub usd: f64,
}

impl EventIn {
    pub fn from_json(v: &Value) -> EventIn {
        EventIn {
            k: s(v, "k"),
            t: f(v, "t"),
            s: s(v, "s"),
            a: v.get("a").and_then(Value::as_str).map(str::to_owned),
            // `c` is a category name on a tool call and a price on usage.
            c: v.get("c").and_then(Value::as_str).unwrap_or_default().to_string(),
            n: s(v, "n"),
            l: s(v, "l"),
            ok: v.get("ok").and_then(Value::as_bool).unwrap_or(true),
            err: b(v, "err"),
            out: v.get("out").and_then(Value::as_i64).unwrap_or(0),
            usd: v.get("c").and_then(Value::as_f64).unwrap_or(0.0),
        }
    }
}

/// A terminal car: a plain shell, or what a closed terminal left running (`left`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TermIn {
    pub id: String,
    pub cwd: String,
    pub dir: String,
    pub cmd: String,
    pub running: bool,
    pub cpu: f32,
    pub left: bool,
    pub pid: Option<i64>,
}

impl TermIn {
    pub fn list(v: &Value) -> Vec<TermIn> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .map(|t| TermIn {
                        id: s(t, "id"),
                        cwd: s(t, "cwd"),
                        dir: s(t, "dir"),
                        cmd: s(t, "cmd"),
                        running: b(t, "running"),
                        cpu: f(t, "cpu") as f32,
                        left: b(t, "left"),
                        pid: t.get("pid").and_then(Value::as_i64),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A process burning a core with nobody to see it: a blue box.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunawayIn {
    pub pid: i64,
    pub started: String,
    pub name: String,
    pub cmd: String,
    pub cpu: f32,
}

impl RunawayIn {
    pub fn list(v: &Value) -> Vec<RunawayIn> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .map(|r| RunawayIn {
                        pid: r.get("pid").and_then(Value::as_i64).unwrap_or(0),
                        started: r.get("started").map(|x| x.to_string()).unwrap_or_default(),
                        name: s(r, "name"),
                        cmd: s(r, "cmd"),
                        cpu: f(r, "cpu") as f32,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}
