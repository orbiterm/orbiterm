//! The env panel's line to the server: the app's signed client, answered as `EnvClient` wants it.

use orbiterm_cloud::client::{ApiError, Client};
use orbiterm_env::{ApiReply, EnvClient};
use parking_lot::Mutex;
use serde_json::Value;
use std::sync::Arc;

/// What `orbiterm-env` calls the server with. `own` tells the folders the app has terminals in and the profile's name.
pub struct CloudEnv {
    pub client: Client,
    pub own: Arc<Mutex<Own>>,
    /// The last folders worked in, the newest first, `n` at most (asks the engine: never on the window's thread).
    pub recent: Box<dyn Fn(usize) -> Vec<String> + Send + Sync>,
}

/// What the app keeps up to date for it: the folders its terminals are in, and the profile's name.
#[derive(Default)]
pub struct Own {
    pub open_folders: Vec<String>,
    pub name: Option<String>,
    pub tag: Option<i64>,
}

/// A failure as the pages see it: its status, and its body when the server sent an error word, else `{error}`.
fn failed(e: ApiError) -> ApiReply {
    if e.is_offline() {
        return ApiReply::offline();
    }
    let json = if e.body.get("error").is_some() { e.body.clone() } else { e.to_value() };
    ApiReply { status: if e.status == 0 { 401 } else { e.status }, json }
}

impl EnvClient for CloudEnv {
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> ApiReply {
        // The page-call guard refuses writes on this path, so this goes straight to the signed request.
        let Some(token) = self.client.token() else { return failed(ApiError::new("signed_out")) };
        match self.client.request(method, path, body, Some(&token)) {
            Ok(r) => ApiReply { status: r.status, json: r.json },
            Err(e) => failed(e),
        }
    }

    fn host_key(&self) -> String {
        self.client.api_name()
    }

    fn open_folders(&self) -> Vec<String> {
        self.own.lock().open_folders.clone()
    }

    fn recent_folders(&self, max: usize) -> Vec<String> {
        (self.recent)(max)
    }

    fn own_name(&self) -> (Option<String>, Option<i64>) {
        let o = self.own.lock();
        (o.name.clone(), o.tag)
    }
}
