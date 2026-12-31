//! The one place the engine calls orbiterm-usage (ledger, limits, Codex/Antigravity/Cursor usage).

use orbiterm_usage::ledger::{Day, Ledger};
use orbiterm_usage::{agy_usage, codex_usage, cursor_usage, limits};
use serde_json::{Value, json};

/// The limits and the spend history the engine keeps between looks.
pub struct UsageState {
    /// Fresh account-wide Codex limits, read from Codex app-server rather than inferred from a rollout file. The last one
    /// read is kept on disk, so the top bar shows them while no Codex runs too.
    pub codex: Option<Value>,
    pub codex_pending: bool,
    pub codex_was_running: bool,
    /// Antigravity's limits by group of models, kept the same way, and the model its chats used last: the group that binds.
    pub agy: Option<Value>,
    pub agy_pending: bool,
    pub agy_was_running: bool,
    pub agy_model: String,
    /// Cursor's limit: the last one read, kept like the others; when to ask again (ms).
    pub cursor: Option<Value>,
    pub cursor_pending: bool,
    pub cursor_next: f64,
    /// Spend by day and project past today (the spend panel's history).
    pub ledger: Ledger,
}

impl UsageState {
    pub fn load() -> Self {
        let agy = limits::load("antigravity");
        UsageState {
            codex: limits::load("codex"),
            codex_pending: false,
            codex_was_running: false,
            agy_model: agy.as_ref().and_then(|v| v.get("model")).and_then(Value::as_str).unwrap_or("").to_owned(),
            agy,
            agy_pending: false,
            agy_was_running: false,
            cursor: limits::load("cursor"),
            cursor_pending: false,
            cursor_next: 0.0,
            ledger: Ledger::new(),
        }
    }
}

pub fn hold_provisional(usage: &mut UsageState, day: &Day, at: f64) {
    usage.ledger.hold_provisional(day, at);
}

pub fn read_codex() -> Option<Value> {
    codex_usage::read()
}

pub fn read_agy() -> Option<Value> {
    agy_usage::read()
}

pub fn read_cursor() -> cursor_usage::Outcome {
    cursor_usage::read()
}

/// Antigravity's limits with the model its chats used, as they are kept.
pub fn save_agy(value: &Value, model: &str) {
    let mut v = value.clone();
    if let Some(m) = v.as_object_mut() {
        m.insert("model".into(), json!(model));
    }
    limits::save(&v, "antigravity");
}
