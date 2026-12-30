//! The app's settings: one JSON object in `settings.json`, under the same names the Swift app has in its UserDefaults.

use parking_lot::{Condvar, Mutex};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::OnceLock;

struct Store {
    path: PathBuf,
    /// The file is there and can't be read now: nothing is written over it.
    unreadable: bool,
    values: Map<String, Value>,
    /// Something was set since the file was last written.
    unsaved: bool,
    /// The file couldn't be written the last time: `flush` writes it, whether or not something was set since.
    failed: bool,
    /// The thread that writes it is there.
    writer: bool,
}

static CHANGED: Condvar = Condvar::new();
static WRITING: Mutex<()> = Mutex::new(());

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
        Mutex::new(Store { path, unreadable, values, unsaved: false, failed: false, writer: false })
    })
}

type Tell = Box<dyn Fn(&str) + Send + Sync>;
static WATCHER: OnceLock<Tell> = OnceLock::new();

/// Tells the key of every setting that is set to something else or removed, on the thread that did it. One watcher only.
pub fn watch(tell: impl Fn(&str) + Send + Sync + 'static) {
    let _ = WATCHER.set(Box::new(tell));
}

fn told(key: &str) {
    if let Some(tell) = WATCHER.get() {
        tell(key);
    }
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
    save(&mut s);
    drop(s);
    told(key);
}

/// Several at once, written together: the file has all of them or none. Those that hold the same already are left out.
pub fn set_all(values: impl IntoIterator<Item = (String, Value)>) {
    let mut s = store().lock();
    let mut new = Vec::new();
    for (key, value) in values {
        if s.values.get(&key) != Some(&value) {
            s.values.insert(key.clone(), value);
            new.push(key);
        }
    }
    if new.is_empty() {
        return;
    }
    save(&mut s);
    drop(s);
    new.iter().for_each(|key| told(key));
}

pub fn remove(key: &str) {
    let mut s = store().lock();
    if s.values.shift_remove(key).is_some() {
        save(&mut s);
        drop(s);
        told(key);
    }
}

/// The file is written on a thread of its own: settings are set on the window's thread, and a write that is safe on the disk takes
/// it some milliseconds. Without that thread the next change tries again, and `flush` writes them at the latest.
fn save(s: &mut Store) {
    s.unsaved = true;
    if !s.writer {
        let wait = || {
            let mut s = store().lock();
            while !s.unsaved {
                CHANGED.wait(&mut s);
            }
        };
        s.writer = std::thread::Builder::new().name("settings".into()).spawn(move || loop { wait(); flush() }).is_ok();
    }
    CHANGED.notify_one();
}

/// What was set so far is on the disk when this returns: called before the app goes.
pub fn flush() {
    let _one = WRITING.lock();
    let (path, bytes) = {
        let mut s = store().lock();
        let (unsaved, failed) = (std::mem::take(&mut s.unsaved), std::mem::take(&mut s.failed));
        if !(unsaved || failed) || s.unreadable {
            return;
        }
        (s.path.clone(), serde_json::to_vec_pretty(&s.values).unwrap_or_default())
    };
    if let Err(e) = crate::paths::write_private(&path, &bytes) {
        tracing::warn!("cannot save settings: {e}");
        store().lock().failed = true;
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
