//! The chats the installed app (the Swift app on the Mac, the Electron app on Windows) had open when this one took its place come
//! back as after an update's restart there: each terminal starts again in its window, tabs and splits with its name, what it showed,
//! its AI conversation resumed and its Claude account. Of the old app's files nothing is changed.
//!
//! What was found is written into this app's own files first, and only then does what still runs of the old app's end: whatever goes
//! wrong in between, the next start finds one or the other. `mac` and `windows` say where it is found.

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod mac;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod windows;

use crate::restore;
use orbiterm_base::paths;
use orbiterm_base::proc::Pid;
use orbiterm_engine::whose::{self, Whose};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::session::{Entry, SessionSnapshot};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

/// A tab's panes: a terminal, or a split of two or more with their shares.
#[derive(Clone, Debug, PartialEq)]
enum Node {
    Leaf(String),
    /// `column`: one above the other.
    Split { column: bool, parts: Vec<(Node, f64)> },
}

impl Node {
    fn json(&self) -> Value {
        match self {
            Node::Leaf(name) => json!(name),
            Node::Split { column, parts } => json!({ "column": column, "parts": parts.iter().map(|(n, s)| json!([n.json(), s])).collect::<Vec<_>>() }),
        }
    }

    fn first(&self) -> &str {
        match self {
            Node::Leaf(n) => n,
            Node::Split { parts, .. } => parts[0].0.first(),
        }
    }
}

struct Win {
    tabs: Vec<Node>,
    active: usize,
}

impl Win {
    fn of(name: String) -> Win {
        Win { tabs: vec![Node::Leaf(name)], active: 0 }
    }

    fn json(&self) -> Value {
        json!({ "tabs": self.tabs.iter().enumerate().map(|(i, t)| json!({ "root": t.json(), "active": t.first(), "front": i == self.active })).collect::<Vec<_>>() })
    }
}

/// What the old app's chats come back as, under the names they will have here.
pub struct Plan {
    /// Why it ended: "update", or "running" (a crash), as in a snapshot.
    reason: String,
    sessions: Vec<Entry>,
    windows: Vec<Win>,
    /// The names the user gave to terminals.
    names: Map<String, Value>,
    /// What each showed, as `session::save_history` keeps it.
    texts: Vec<(String, Vec<u8>)>,
}

/// The AI in a terminal, by its shell.
fn ai_under(shell: Pid) -> Option<Whose> {
    let mut folders = vec![paths::claude().to_path_buf()];
    folders.extend(ClaudeAccounts::all().into_iter().filter_map(|a| a.dir.map(PathBuf::from)));
    whose::under(shell, &folders)
}

/// The names typed for terminals, the ones that come over, under their new names.
fn given(settings: &Map<String, Value>, new_name: impl Fn(&str) -> Option<String>) -> Map<String, Value> {
    let names = settings.get("tabNames").and_then(Value::as_object);
    names.into_iter().flatten().filter(|(_, v)| v.is_string()).filter_map(|(k, v)| Some((new_name(k)?, v.clone()))).collect()
}

/// Adds what the plan says to what this app reads at its start: `own`, its snapshot, with its layout and its terminals' text.
pub fn write(plan: Plan, own: Option<SessionSnapshot>) -> anyhow::Result<SessionSnapshot> {
    let history = paths::data().join("history");
    paths::make_private(&history);
    for (name, text) in &plan.texts {
        // A chat without what it showed is still the chat.
        if let Err(e) = paths::write_private(&history.join(format!("{name}.txt")), text) {
            tracing::warn!("cannot keep what a terminal of the installed app showed: {e}");
        }
    }
    let file = restore::layout_path();
    let mut layout: Map<String, Value> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    match layout.entry("windows").or_insert_with(|| json!([])) {
        Value::Array(windows) => windows.extend(plan.windows.iter().map(Win::json)),
        other => *other = plan.windows.iter().map(Win::json).collect(),
    }
    match layout.entry("names").or_insert_with(|| json!({})) {
        Value::Object(names) => names.extend(plan.names),
        other => *other = Value::Object(plan.names),
    }
    paths::write_private(&file, Value::Object(layout).to_string().as_bytes())?;
    let mut all = own.map(|o| o.sessions).unwrap_or_default();
    // Found once more, after a start that ended half way.
    all.retain(|e| !plan.sessions.iter().any(|new| new.name == e.name));
    all.extend(plan.sessions);
    let snapshot = SessionSnapshot::new(&plan.reason, all);
    snapshot.write()?;
    Ok(snapshot)
}

/// At a start, before the last run's chats are started again: `own`, that run's snapshot, with the installed app's chats when there are
/// some that weren't brought over yet. Not in a trial beside it, whose chats go on there. It may take seconds: never on the window's
/// thread.
pub fn bring_over(own: Option<SessionSnapshot>) -> Option<SessionSnapshot> {
    if crate::TRIAL {
        return own;
    }
    let settings = orbiterm_model::import::legacy_settings;
    let found = if cfg!(target_os = "macos") { mac::find(settings) } else { windows::find(settings) };
    let wrote = found.and_then(|found| {
        let Some((plan, over)) = found else { return Ok(None) };
        let (count, snapshot) = (plan.sessions.len(), write(plan, own.clone())?);
        over();
        tracing::info!("{count} terminals of the installed app come back");
        Ok(Some(snapshot))
    });
    match wrote {
        Ok(snapshot) => snapshot.or(own),
        // The next start tries again.
        Err(e) => {
            tracing::warn!("cannot bring the installed app's chats over: {e:#}");
            own
        }
    }
}
