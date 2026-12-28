//! The one place a chat's shown name is decided: the name given to it (Rename) if any, else the engine's own title. Names stay
//! on this computer: nothing here goes to the cloud. Kept under the same names the Swift app has in its UserDefaults.

use orbiterm_base::{now_ms, prefs};
use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

struct State {
    map: HashMap<String, String>,
    /// When each name was given (ms), to weigh it against the AI's own rename. Names given before this was kept have none.
    given_at: HashMap<String, f64>,
    /// The last /rename value the engine saw in each chat's transcript (kept across launches), so a new one can be told from
    /// one already there: the newest rename wins, whether it was typed here or in the AI.
    seen: HashMap<String, String>,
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
    Mutex::new(State { map: read_strings("chatTitles"), given_at, seen: read_strings("chatCustomSeen"), version: 1 })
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
        let (mut named, mut seen) = (false, false);
        for id in ids {
            named |= s.map.remove(id).is_some() | s.given_at.remove(id).is_some();
            seen |= s.seen.remove(id).is_some();
        }
        if named {
            s.version += 1;
            write_strings("chatTitles", &s.map);
            write_times(&s.given_at);
        }
        if seen {
            write_strings("chatCustomSeen", &s.seen);
        }
    }

    /// Changes whenever a typed name does: `typed()` is only worth asking again then.
    pub fn version() -> u64 {
        STATE.lock().version
    }

    pub fn resolve(id: &str, raw: &str) -> String {
        Self::resolve_alt(id, None, raw)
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
    /// way, the caller tells the windows.
    pub fn note_custom(id: &str, title: &str, live: bool, renamed_at: impl FnOnce(f64) -> Option<f64>) -> Option<Superseded> {
        let (typed, at) = {
            let mut s = STATE.lock();
            if s.seen.get(id).map(String::as_str) == Some(title) {
                return None;
            }
            s.seen.insert(id.to_owned(), title.to_owned());
            write_strings("chatCustomSeen", &s.seen);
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
        Some(Superseded { id: id.to_owned(), name: typed })
    }

    /// The renames remembered of chats no longer on disk are forgotten (`ids`: every Claude chat's id).
    pub fn prune(keeping: &HashSet<String>) {
        let mut s = STATE.lock();
        let before = s.seen.len();
        s.seen.retain(|k, _| keeping.contains(k));
        if s.seen.len() != before {
            write_strings("chatCustomSeen", &s.seen);
        }
    }

    /// The names typed in the list now.
    pub fn typed() -> HashMap<String, String> {
        STATE.lock().map.clone()
    }
}
