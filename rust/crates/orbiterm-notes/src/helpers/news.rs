//! News for a giver: one line typed into its input, with the helper's own words in it where they fit.

use super::work::State as Doing;
use super::{Helpers, now, on, words};
use super::records::AWAY;
use crate::mcp::{Target, send};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Finished,
    Needs,
    Stuck,
    Gone,
    /// What it said itself: kept beside a note about its state.
    Said,
}

/// One note about its state waits at most per helper, the newest, and one with what it said itself.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Note {
    pub helper: String,
    pub kind: Kind,
    pub text: String,
}

impl Helpers {
    /// The notes that wait go into their giver's input as one line, when it can take them: its AI in front, not on a question for
    /// the user, the input box proved empty by the cursor. Otherwise they stay until its state changes again. A giver that is gone
    /// drops them: its shell is gone, or its AI has stayed away for `AWAY` seconds.
    pub(super) fn deliver(&self, targets: &[Target]) {
        let t0 = now();
        let mut jobs: Vec<(Target, Vec<Note>)> = Vec::new();
        let mut state = self.state.lock();
        let s = &mut *state;
        s.notes.retain(|giver, list| {
            if list.is_empty() {
                return false;
            }
            let Some(g) = targets.iter().find(|t| t.screen == *giver) else {
                let since = *s.giver_missing.entry(giver.clone()).or_insert(t0);
                let gone = self.host.shell_pid(giver).is_none() || t0 - since >= AWAY;
                if gone {
                    s.giver_missing.remove(giver);
                } else {
                    self.look_in(since + AWAY - t0);
                }
                return !gone;
            };
            s.giver_missing.remove(giver);
            // At work too, as a message of the user's would (the AI takes it in at its next step); not on a question for the user.
            let ready = g.work.state != Doing::Blocked && !s.delivering.contains(giver);
            if ready && s.last_try.get(giver).is_some_and(|at| t0 - at < 2.0) {
                self.look_in(2.0);
            } else if ready {
                s.delivering.insert(giver.clone());
                s.last_try.insert(giver.clone(), t0);
                jobs.push((g.clone(), list.clone()));
            }
            true
        });
        drop(state);
        for (g, list) in jobs {
            let Some(me) = self.me.upgrade() else { return };
            std::thread::spawn(move || me.hand_over(&g, &list));
        }
    }

    fn hand_over(&self, g: &Target, list: &[Note]) {
        // What is still wanted when it is time to type: one read or passed meanwhile is left out.
        let still = self.state.lock().notes.get(&g.screen).cloned().unwrap_or_default();
        let mine: Vec<&Note> = list.iter().filter(|n| still.contains(n)).collect();
        // As many as the box can show whole; the rest waits for the next try. With the helper's own words, or where those don't fit
        // the line that says to read them.
        let room = self.typist.room(g);
        let mut batch: Vec<&Note> = Vec::new();
        let mut line = String::new();
        for n in &mine {
            if self.unwritten(n) {
                continue;
            }
            let used = line.chars().count();
            let Some(text) = [self.words(n), Some(n.text.clone())].into_iter().flatten().find(|t| used + t.chars().count() < room) else { continue };
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&text);
            batch.push(n);
        }
        let sent = batch.is_empty() || (on() && self.typist.send(g, &line).is_ok());
        // Nothing may change until then: tried again.
        if !sent || batch.len() < mine.len() {
            self.look_in(if sent { 2.0 } else { 5.0 });
        }
        let mut s = self.state.lock();
        s.delivering.remove(&g.screen);
        if sent && let Some(notes) = s.notes.get_mut(&g.screen) {
            notes.retain(|n| !batch.contains(&n));
        }
    }

    /// Its turn ended a moment ago and the reply it wrote doesn't show yet: its note waits for it a little.
    fn unwritten(&self, n: &Note) -> bool {
        let Some(r) = self.record_of(&n.helper).filter(|r| n.kind == Kind::Finished && r.idle_since.is_some_and(|since| now() - since < 6.0)) else { return false };
        self.target(&r).filter(|t| t.agent.reply.is_some()).is_some_and(|t| send::last_reply(&*self.host, &t) == r.baseline)
    }

    /// A note with what the helper wrote in it: its last reply when it finished, or what it said itself.
    fn words(&self, n: &Note) -> Option<String> {
        let r = self.record_of(&n.helper)?;
        let text = match n.kind {
            Kind::Said => r.said.clone(),
            Kind::Finished => {
                let t = self.target(&r).filter(|t| t.work.state != Doing::Failed)?;
                send::last_reply(&*self.host, &t).filter(|reply| Some(reply) != r.baseline.as_ref())
            }
            _ => None,
        };
        words::quote(&r.kind, &r.name, &r.id, &text?)
    }
}
