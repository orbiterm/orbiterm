//! The app's settings: one JSON object in `settings.json`, under the same names the Swift app has in its UserDefaults.

use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::OnceLock;

struct Store {
    path: PathBuf,
    /// The file is there and can't be read now: nothing is written over it.
    unreadable: bool,
    values: Map<String, Value>,
}

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| {
        let path = crate::paths::data().join("settings.json");
        let mut unreadable = false;
        let values = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(Value::Object(map)) => map,
                _ => {
                    // Kept aside instead of written over: it may be one bad edit away from the user's settings.
                    let _ = std::fs::rename(&path, path.with_extension("json.broken"));
                    Map::new()
                }
            },
            Err(e) => {
                unreadable = e.kind() != std::io::ErrorKind::NotFound;
                if unreadable {
                    tracing::error!("the settings can't be read, changes are not kept: {e}");
                }
                Map::new()
            }
        };
        Mutex::new(Store { path, unreadable, values })
    })
}

pub fn get(key: &str) -> Option<Value> {
    store().lock().values.get(key).cloned()
}

pub fn set(key: &str, value: impl Into<Value>) {
    let value = value.into();
    let mut s = store().lock();
    if s.values.get(key) == Some(&value) {
        return;
    }
    s.values.insert(key.to_owned(), value);
    save(&s);
}

pub fn remove(key: &str) {
    let mut s = store().lock();
    if s.values.shift_remove(key).is_some() {
        save(&s);
    }
}

fn save(s: &Store) {
    if s.unreadable {
        return;
    }
    let bytes = serde_json::to_vec_pretty(&s.values).unwrap_or_default();
    if let Err(e) = crate::paths::write_private(&s.path, &bytes) {
        tracing::warn!("cannot save settings: {e}");
    }
}

pub fn string(key: &str) -> Option<String> {
    get(key).and_then(|v| v.as_str().map(str::to_owned))
}

pub fn bool(key: &str, default: bool) -> bool {
    get(key).and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|n| n != 0))).unwrap_or(default)
}

pub fn number(key: &str) -> Option<f64> {
    get(key).and_then(|v| v.as_f64())
}
