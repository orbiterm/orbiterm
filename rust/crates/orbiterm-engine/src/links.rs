//! AIs that work for one another: the commands that open one from another's chat, and whose helper each session is.

use std::collections::HashMap;

use orbiterm_base::links::{Launch, START_WINDOW};
use orbiterm_base::proc;

use crate::snapshot::Rows;
use crate::state::State;

/// The commands AIs ran that open another one in a terminal of its own, by the call's id.
#[derive(Default)]
pub(crate) struct Launches(HashMap<String, Launch>);

impl Launches {
    pub fn ended(&mut self, call: &str, ts: f64) {
        if let Some(l) = self.0.get_mut(call) {
            l.end = Some(ts);
        }
    }
}

impl State {
    pub(crate) fn launched(&mut self, call: &str, by: &str, command: &str, ts: f64) {
        let tools = self.host.opens(command);
        if tools.is_empty() {
            return;
        }
        let list = &mut self.launches.0;
        list.insert(call.to_owned(), Launch { by: by.to_owned(), tools, at: ts, end: None });
        if list.len() > 300 {
            list.retain(|_, l| l.at > ts - 86_400_000.0);
        }
    }

    /// A session another one gave work to says whose: the giver's id as it is now, so it follows /clear, an account switch or a
    /// resume, and is gone with the giver.
    pub(crate) fn link_helpers(&self, now: f64, rows: &mut Rows) {
        let live: Vec<(String, i32)> = rows.briefs.iter().filter(|b| b.live && b.status != "ended").filter_map(|b| Some((b.id.clone(), b.pid?))).collect();
        let launches: Vec<Launch> = self.launches.0.values().cloned().collect();
        let mut links = self.host.links(&live, &launches);
        for b in &mut rows.briefs {
            b.helper_of = links.giver.get(&b.id).cloned();
            // Just opened, its work not begun yet.
            let opened = || proc::info(b.pid?).map(|i| i.started as f64 / 1000.0);
            if let Some(giver) = b.helper_of.as_ref().filter(|_| links.foreign.contains(&b.id) && b.fresh && b.status == "idle")
                && opened().is_some_and(|at| now - at < START_WINDOW * 1000.0)
            {
                links.starting.insert(b.id.clone());
                links.helping.insert(giver.clone());
            }
        }
        for s in &mut rows.list {
            s.helper_of = links.giver.get(&s.id).cloned();
            s.helper_start = links.starting.contains(&s.id);
            s.helping = links.helping.contains(&s.id);
        }
    }
}
