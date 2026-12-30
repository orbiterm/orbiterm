//! The line to the server and to the app, as the app has to give it. This crate calls nothing itself: the app's signed client
//! (orbiterm-cloud) implements `EnvClient`, and feeds the live socket's messages to `EnvSync::handle_live`.

use serde_json::Value;

/// The answer to one request: the HTTP status (0: no answer at all, the network is down) and the JSON body (`Null` when it
/// had none).
#[derive(Clone)]
pub struct ApiReply {
    pub status: u16,
    pub json: Value,
}

impl ApiReply {
    pub fn offline() -> Self {
        ApiReply { status: 0, json: Value::Null }
    }
}

/// The body may hold values: Debug says the status only.
impl std::fmt::Debug for ApiReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiReply").field("status", &self.status).finish_non_exhaustive()
    }
}

/// What the env panel needs from the app. All calls block; the panel calls them from its own threads.
pub trait EnvClient: Send + Sync + 'static {
    /// One request to the API (`method` GET, POST, DELETE; `path` like `v1/env/shares`, no leading slash; `body` sent as
    /// JSON). The app's client adds its signature and key.
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> ApiReply;

    /// The API's host, `host` or `host-port`, as the app's client talks to it: names this API's state file and salt, so
    /// two APIs (production, staging) never share them. Letters, digits, `.` and `-` only; anything else is made `_`.
    fn host_key(&self) -> String;

    /// The folders open in terminals now (for finding where a share's project is on this computer).
    fn open_folders(&self) -> Vec<String> {
        Vec::new()
    }

    /// The folders worked in last, newest first.
    fn recent_folders(&self, _max: usize) -> Vec<String> {
        Vec::new()
    }

    /// This account's own name and tag from the app's profile (shown before it is in any share).
    fn own_name(&self) -> (Option<String>, Option<i64>) {
        (None, None)
    }
}

/// What the panel tells the screens, on `async_channel`. A screen asks its model for the state again on `Changed`. The channel
/// holds one event: many changes in a row are one redraw. It has one reader (the app), which redraws every env screen.
#[derive(Clone, Debug, PartialEq)]
pub enum EnvEvent {
    /// Something a screen draws changed (the counter `EnvSync::rev` went up).
    Changed,
}

/// A text for the screen as a catalog key and its values: the screen says it in the interface's language with `render`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Msg {
    pub key: String,
    pub args: Vec<(String, String)>,
}

impl Msg {
    pub fn new(key: &str) -> Msg {
        Msg { key: key.to_owned(), args: Vec::new() }
    }
    pub fn with(key: &str, args: &[(&str, String)]) -> Msg {
        Msg { key: key.to_owned(), args: args.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect() }
    }
    pub fn render(&self) -> String {
        let args: Vec<(&str, &str)> = self.args.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        orbiterm_base::tp(&self.key, &args)
    }
}
