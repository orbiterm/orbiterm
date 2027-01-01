//! The one place a chat's shown name is decided: the name given to it (Rename) if any, else the engine's own title. Names stay
//! on this computer: nothing here goes to the cloud. Kept under the same names the Swift app has in its UserDefaults.

mod transcript;

use orbiterm_base::{now_ms, prefs};
use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// How long after a name is written into a transcript another title read from it is not trusted (`note_custom`).
const OWN_WRITE: Duration = Duration::from_secs(5);

struct State {
    map: HashMap<String, String>,
    /// When each name was given (ms), to weigh it against the AI's own rename. Names given before this was kept have none.
    given_at: HashMap<String, f64>,
    /// The last /rename value the engine saw in each chat's transcript (kept across launches), so a new one can be told from
    /// one already there: the newest rename wins, whether it was typed here or in the AI.
    seen: HashMap<String, String>,
    /// For each Claude chat whose name went into its transcript from here (`write_to_claude`): the custom title Claude had
    /// before the first one ("" for none), for clearing. Kept across launches.
    before: HashMap<String, String>,
    /// When a name was last written into each chat's transcript in this run.
    wrote: HashMap<String, Instant>,
    /// Counts the changes to `map`, for a copy of it to know it is old.
    version: u64,
}

fn read_strings(key: &str) -> HashMap<String, String> {
    match prefs::get(key) {
        Some(Value::Object(m)) => m.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).collect(),
        _ => HashMap::new(),
    }
}

fn write_strings(key: &str, m: &HashMap<String, String>) {
    let mut sorted: Vec<_> = m.iter().collect();
    sorted.sort();
    prefs::set(key, Value::Object(sorted.into_iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect::<Map<_, _>>()));
}

fn write_times(m: &HashMap<String, f64>) {
    let mut sorted: Vec<_> = m.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    prefs::set("chatTitlesAt", Value::Object(sorted.into_iter().map(|(k, v)| (k.clone(), Value::from(*v))).collect::<Map<_, _>>()));
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    let given_at = match prefs::get("chatTitlesAt") {
        Some(Value::Object(m)) => m.into_iter().filter_map(|(k, v)| Some((k, v.as_f64()?))).collect(),
        _ => HashMap::new(),
    };
    let (seen, before) = (read_strings("chatCustomSeen"), read_strings("chatClaudeBefore"));
    Mutex::new(State { map: read_strings("chatTitles"), given_at, seen, before, wrote: HashMap::new(), version: 1 })
});

/// A name the AI's own rename took the place of: the chat's id and the name that was typed here.
pub struct Superseded {
    pub id: String,
    pub name: String,
}

pub struct ChatNames;

impl ChatNames {
    /// The names given in the list (all of them). A name that changed gets its time now.
    pub fn set(new: &HashMap<String, String>) {
        let mut s = STATE.lock();
        let now = now_ms();
        let mut at: HashMap<String, f64> = s.given_at.iter().filter(|(k, _)| new.contains_key(*k)).map(|(k, v)| (k.clone(), *v)).collect();
        for (id, name) in new {
            if s.map.get(id) != Some(name) {
                at.insert(id.clone(), now);
            }
        }
        if s.map != *new {
            s.map = new.clone();
            s.version += 1;
            write_strings("chatTitles", &s.map);
        }
        if at != s.given_at {
            s.given_at = at;
            write_times(&s.given_at);
        }
    }

    /// One chat's name; None takes it away.
    pub fn give(id: &str, name: Option<&str>) {
        let mut s = STATE.lock();
        if s.map.get(id).map(String::as_str) == name {
            return;
        }
        match name {
            Some(n) => {
                s.map.insert(id.to_owned(), n.to_owned());
                s.given_at.insert(id.to_owned(), now_ms());
            }
            None => {
                s.map.remove(id);
                s.given_at.remove(id);
            }
        }
        s.version += 1;
        write_strings("chatTitles", &s.map);
        write_times(&s.given_at);
    }

    /// Everything known of chats that were deleted for good.
    pub fn forget<'a>(ids: impl IntoIterator<Item = &'a str>) {
        let mut s = STATE.lock();
        let (mut named, mut seen, mut before) = (false, false, false);
        for id in ids {
            named |= s.map.remove(id).is_some() | s.given_at.remove(id).is_some();
            seen |= s.seen.remove(id).is_some();
            before |= s.before.remove(id).is_some();
        }
        if named {
            s.version += 1;
            write_strings("chatTitles", &s.map);
            write_times(&s.given_at);
        }
        if seen {
            write_strings("chatCustomSeen", &s.seen);
        }
        if before {
            write_strings("chatClaudeBefore", &s.before);
        }
    }

    /// Changes whenever a typed name does: `typed()` is only worth asking again then.
    pub fn version() -> u64 {
        STATE.lock().version
    }

    /// `alt`: the chat's other id (a live session's conversation).
    pub fn resolve_alt(id: &str, alt: Option<&str>, raw: &str) -> String {
        let s = STATE.lock();
        match s.map.get(id).or_else(|| alt.and_then(|a| s.map.get(a))) {
            Some(t) if !t.is_empty() => t.clone(),
            _ => raw.to_owned(),
        }
    }

    /// The engine read a chat's own rename. A value not seen before is weighed once against a name typed here, and the newer
    /// wins: one just written (`live`) is newer; else `renamed_at` dates it (read from the transcript, only when asked, given
    /// the time the name was typed). A name typed before typed names kept their time gives way to it. Some: the typed name gave
    /// way, the caller tells the windows. Reading never leads to a write into the transcript.
    pub fn note_custom(id: &str, title: &str, live: bool, renamed_at: impl FnOnce(f64) -> Option<f64>) -> Option<Superseded> {
        let (typed, at) = {
            let mut s = STATE.lock();
            if s.seen.get(id).map(String::as_str) == Some(title) {
                return None;
            }
            // Right after a name was written here, another title is one of the earlier lines, or was read before ours landed:
            // it is not taken, nor noted as seen. A real rename made in Claude meanwhile is read again by a later scan of the
            // list (the file grows as the chat goes on) and weighed by its date, so nothing is lost.
            if s.wrote.get(id).is_some_and(|at| at.elapsed() < OWN_WRITE) {
                return None;
            }
            s.seen.insert(id.to_owned(), title.to_owned());
            write_strings("chatCustomSeen", &s.seen);
            // No name typed here: what Claude had before one no longer matters.
            if !s.map.contains_key(id) && s.before.remove(id).is_some() {
                write_strings("chatClaudeBefore", &s.before);
            }
            (s.map.get(id).cloned(), s.given_at.get(id).copied())
        };
        let typed = typed?;
        if !live
            && let Some(at) = at
            && let Some(renamed) = renamed_at(at)
            && renamed < at
        {
            return None;
        }
        let mut s = STATE.lock();
        if s.map.get(id) != Some(&typed) {
            return None;
        }
        s.map.remove(id);
        s.given_at.remove(id);
        s.version += 1;
        write_strings("chatTitles", &s.map);
        write_times(&s.given_at);
        if s.before.remove(id).is_some() {
            write_strings("chatClaudeBefore", &s.before);
        }
        Some(Superseded { id: id.to_owned(), name: typed })
    }

    /// A name typed here (None: the name cleared), written into the Claude chat's transcript as the record Claude's own
    /// /rename leaves, so `claude --resume` (and /resume) list it by that name too: they take the newest one. Clearing writes
    /// back the custom title Claude had before ours, or an empty one (Claude's own "no name": its AI title shows again) when
    /// it had none; not the AI's title, which as a custom title would stop following the chat. A name that never went there is
    /// left alone. Noted as seen first, so the engine reading it back doesn't take it for a rename made in Claude
    /// (`note_custom`). `live`: the chat runs now.
    pub(crate) fn write_to_claude(id: &str, path: &str, title: Option<&str>, live: bool) {
        if !path.ends_with(".jsonl") {
            return;
        }
        let mut s = STATE.lock();
        let want = match title {
            Some(title) => {
                if !s.before.contains_key(id) {
                    let had = s.seen.get(id).cloned().unwrap_or_default();
                    s.before.insert(id.to_owned(), had);
                    write_strings("chatClaudeBefore", &s.before);
                }
                title.to_owned()
            }
            None => {
                let Some(had) = s.before.remove(id) else { return };
                write_strings("chatClaudeBefore", &s.before);
                had
            }
        };
        s.seen.insert(id.to_owned(), want.clone());
        write_strings("chatCustomSeen", &s.seen);
        s.wrote.insert(id.to_owned(), Instant::now());
        // Only queued under the lock, so the file gets the names in the order they were decided. A chat that isn't running
        // keeps its file's time: renamed, it is not just used.
        transcript::append_title(path, id, &want, !live);
    }

    /// Waits for the names still on their way into transcripts: called before the app goes.
    pub fn flush() {
        transcript::flush();
    }

    /// The renames remembered of chats no longer on disk are forgotten (`ids`: every Claude chat's id).
    pub fn prune(keeping: &HashSet<String>) {
        let mut s = STATE.lock();
        let before = s.seen.len();
        s.seen.retain(|k, _| keeping.contains(k));
        if s.seen.len() != before {
            write_strings("chatCustomSeen", &s.seen);
        }
        let before = s.before.len();
        s.before.retain(|k, _| keeping.contains(k));
        if s.before.len() != before {
            write_strings("chatClaudeBefore", &s.before);
        }
    }

    /// The names typed in the list now.
    pub fn typed() -> HashMap<String, String> {
        STATE.lock().map.clone()
    }
}
