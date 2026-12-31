//! Who works for whom among the AIs, as the engine tells it and the map shows it.

use std::collections::{HashMap, HashSet};

/// A command an AI ran that opens others in a terminal of their own: who ran it, which AIs it names, from when to when (ms; None: it
/// still runs).
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub by: String,
    pub tools: HashSet<&'static str>,
    pub at: f64,
    pub end: Option<f64>,
}

/// By session id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Links {
    /// Helper → who gave it its work.
    pub giver: HashMap<String, String>,
    /// Helpers that have their prompt but haven't been seen at work on it yet.
    pub starting: HashSet<String>,
    /// Givers of such a helper, on the list or not yet: the giver's own turn often ends in between, and the work it gave goes on.
    pub helping: HashSet<String>,
    /// Helpers another program opened: whether they have begun, only the engine sees.
    pub foreign: HashSet<String>,
}

/// A helper that hasn't begun after this many seconds (a trust question in its pane) no longer counts as starting on the map.
pub const START_WINDOW: f64 = 90.0;
