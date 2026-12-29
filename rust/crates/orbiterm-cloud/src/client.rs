//! The signed client: the API's address, the key every call is signed with, the staging gate's access key, the device
//! token, the errors and the retry. Ports ClientKey.swift, AccessKey.swift and the HTTP part of Cloud.swift (and cloud.js
//! on Windows). Nothing here prints a key, a token or a body.

mod error;
mod sign;

pub use error::{ApiError, ApiResult};
pub use sign::{AccessKey, Signature, Signer};

use anyhow::Result;
use base64::Engine;
use hmac::{Hmac, Mac};
use orbiterm_base::text::hex;
use orbiterm_base::{paths, t};
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use url::Url;

include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

/// The production API (Info.plist's AtalayAPIURL, cloud.js API).
pub const PRODUCTION_API: &str = "https://terminal-api.atalaykarahan.com";
/// The shared staging API, a trial's (packaging/): its own accounts and database. It answers only to its access key.
pub const STAGING_API: &str = "https://api-staging.orbiterm.dev";
/// A build for testers, against that API.
pub const STAGING: bool = cfg!(feature = "staging");
/// The environment variable that points a staging or development build at another API (AccessKey.api).
pub const API_URL_ENV: &str = "ATALAY_API_URL";

/// Every call: 15 s (Cloud.call, Cloud.social).
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

// ---------------------------------------------------------------------------------------------------------------------
// The address

/// The API: the production one, in a staging build the staging one, unless a staging or development build is told another by ATALAY_API_URL. In the
/// released app that would let anyone point the app, and its signed calls, at a server of theirs (AccessKey.api).
pub fn api_url() -> Url {
    let may_redirect = cfg!(debug_assertions) || STAGING;
    let wanted = may_redirect.then(|| std::env::var(API_URL_ENV).ok()).flatten().filter(|v| !v.trim().is_empty());
    let text = wanted.unwrap_or_else(|| if STAGING { STAGING_API } else { PRODUCTION_API }.to_owned());
    // Paths resolve against the base like links in a page, so it ends with a slash.
    Url::parse(&format!("{}/", text.trim().trim_end_matches('/'))).unwrap_or_else(|_| Url::parse(PRODUCTION_API).expect("a fixed address"))
}

/// Which API this is (host and port), for what's kept per API: the token, the old message keys (Cloud.apiName).
pub fn api_name(base: &Url) -> String {
    let host: String = base
        .host_str()
        .unwrap_or("api")
        .trim_matches(['[', ']'])
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    let host = if host.is_empty() { "api".to_owned() } else { host };
    match base.port() {
        Some(p) => format!("{host}-{p}"),
        None => host,
    }
}

fn scheme_secure(u: &Url) -> Option<bool> {
    match u.scheme() {
        "https" | "wss" => Some(true),
        "http" | "ws" => Some(false),
        _ => None,
    }
}

/// Whether `url` is the API's own address: the same host and port, the same security (the live line is the API's address as
/// a websocket: wss for https, ws for http). AccessKey.isAPI.
pub fn is_api(base: &Url, url: &Url) -> bool {
    let (Some(a), Some(b)) = (scheme_secure(url), scheme_secure(base)) else { return false };
    let port = |u: &Url, s: bool| u.port().unwrap_or(if s { 443 } else { 80 });
    a == b && url.host_str().map(str::to_lowercase) == base.host_str().map(str::to_lowercase) && port(url, a) == port(base, b)
}

/// Whether a picture of a person may be read from `url`: the API's own avatars, the public part of the files bucket and
/// GitHub's avatars. Any other address would tell its owner who looks at whom, and from where.
pub(crate) fn is_picture(url: &Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let path = url.path().to_ascii_lowercase();
    if path.contains('\\') || path.contains("%5c") || path.split('/').any(|s| matches!(s.replace("%2e", ".").as_str(), "." | "..")) {
        return false;
    }
    if is_api(&api_url(), url) {
        return path.starts_with("/v1/avatars/");
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    url.scheme() == "https"
        && url.port().is_none()
        && match host.as_str() {
            "orbiterm-files.s3.eu-central-1.amazonaws.com" => path.starts_with("/public/"),
            "avatars.githubusercontent.com" => true,
            _ => host.ends_with(".orbiterm.dev") && path.starts_with("/v1/avatars/"),
        }
}

// ---------------------------------------------------------------------------------------------------------------------
// Errors

// ---------------------------------------------------------------------------------------------------------------------
// Retry

/// Waits that grow, twice as long each time up to `max`: the live line's (Social.later: 2 s up to a minute). `wait` gives the
/// one before the next try; `reset` starts over (an event came through, a call went well).
#[derive(Debug, Clone)]
pub struct Backoff {
    first: Duration,
    max: Duration,
    next: Duration,
}

impl Backoff {
    pub fn doubling(first: Duration, max: Duration) -> Self {
        Self { first, max, next: first }
    }

    pub fn reset(&mut self) {
        self.next = self.first;
    }

    pub fn wait(&mut self) -> Duration {
        let now = self.next;
        self.next = (now * 2).min(self.max);
        now
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Signing

// ---------------------------------------------------------------------------------------------------------------------
// The client

/// What the app reports about itself when it registers and on every heartbeat (Cloud.client).
#[derive(Debug, Clone)]
pub struct About {
    pub app_version: String,
    /// 0 when run unbundled: such a run never asks for updates.
    pub build: u32,
    pub os_version: String,
}

impl About {
    pub fn new(app_version: &str, build: u32) -> Self {
        Self { app_version: clean(app_version, |c| c.is_ascii_alphanumeric() || ".+-".contains(c), 32, "dev"), build, os_version: system_version() }
    }

    /// The User-Agent of every call: what this app is, never the old apps' ones (URLSession's, Electron's). The API's
    /// `clientsignals.ts` and `orbitedgate.ts` have to know it.
    pub fn user_agent(&self) -> String {
        let system = if cfg!(target_os = "macos") { "macOS" } else { "Windows" };
        format!("Orbiterm/{} ({system}; build {})", self.app_version, self.build)
    }
}

/// What the API accepts about the app is plain characters only, so a later admin page can't be fed markup through them: a
/// value it refuses fails the whole call every minute, so anything else is dropped here (cloud.js `clean`).
fn clean(s: &str, allowed: impl Fn(char) -> bool, max: usize, fallback: &str) -> String {
    let kept: String = s.chars().filter(|c| allowed(*c) || c.is_whitespace()).collect();
    let squeezed = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let out: String = squeezed.chars().take(max).collect();
    if out.is_empty() { fallback.to_owned() } else { out }
}

/// The system as the heartbeat reports it (`platform::os_version`), in the characters the API takes.
pub fn system_version() -> String {
    clean(&crate::platform::os_version(), |c| c.is_ascii_alphanumeric() || " ().,+_-".contains(c), 64, "unknown")
}

/// The hooks the client calls when the API says something every part of the app has to hear.
#[derive(Default)]
pub struct Hooks {
    /// A 401: the token isn't valid any more (signed out on another computer); the heartbeat starts over.
    pub on_signed_out: Option<Box<dyn Fn() + Send + Sync>>,
    /// A 426: this build is too old for the API; the update watch looks at once.
    pub on_update_required: Option<Box<dyn Fn() + Send + Sync>>,
}

struct Inner {
    base: Url,
    about: About,
    agent: ureq::Agent,
    signer: Signer,
    access: AccessKey,
    token_file: PathBuf,
    /// The token as the file has it, so a call doesn't read the disk.
    token: Mutex<Option<String>>,
    /// Whether the file holds what `token` does: a disk that was full is written again at the next heartbeat.
    token_kept: AtomicBool,
    hooks: Mutex<Arc<Hooks>>,
    /// The app this one replaces runs beside it and speaks for this computer (`Cloud`): what is said per computer and not per
    /// account (what this app can show, which chats are open) isn't sent then.
    beside: AtomicBool,
}

/// The API as the rest of the crate and the app reach it. Cheap to clone.
#[derive(Clone)]
pub struct Client(Arc<Inner>);

/// A reply that went through (2xx).
#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub json: Value,
    /// Header names in lower case.
    pub headers: std::collections::HashMap<String, String>,
}

impl Client {
    /// The API of this build (api_url), this build's key and gate key, the device token kept in the app's folder.
    pub fn new(about: About) -> Self {
        Self::with(api_url(), about, Signer::new(), AccessKey::new())
    }

    /// With everything given (a check against a local server).
    pub fn with(base: Url, about: About, signer: Signer, access: AccessKey) -> Self {
        // One token per API (production, a local one while developing), so the two never sign each other out; named as the
        // Mac app names it.
        let token_file = paths::data().join(format!("device-token-{}", api_name(&base)));
        Self::with_token_file(base, about, signer, access, token_file)
    }

    pub fn with_token_file(base: Url, about: About, signer: Signer, access: AccessKey, token_file: PathBuf) -> Self {
        // No cache of its own (URLSession.ephemeral with no urlCache), no redirects: a redirect would carry the token and
        // the signature to wherever it leads.
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).redirects(0).try_proxy_from_env(true).user_agent(&about.user_agent()).build();
        let token = std::fs::read_to_string(&token_file).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        Self(Arc::new(Inner { base, about, agent, signer, access, token_file, token: Mutex::new(token), token_kept: AtomicBool::new(true), hooks: Mutex::default(), beside: AtomicBool::new(false) }))
    }

    pub fn base(&self) -> &Url {
        &self.0.base
    }

    pub fn about(&self) -> &About {
        &self.0.about
    }

    pub fn signer(&self) -> &Signer {
        &self.0.signer
    }

    pub fn access(&self) -> &AccessKey {
        &self.0.access
    }

    /// Which API this is, for what's kept per API (the old message keys).
    pub fn api_name(&self) -> String {
        api_name(&self.0.base)
    }

    pub fn set_hooks(&self, hooks: Hooks) {
        *self.0.hooks.lock() = Arc::new(hooks);
    }

    /// The hooks, for a call with the lock already let go: what a hook does may come back here.
    fn hooks(&self) -> Arc<Hooks> {
        self.0.hooks.lock().clone()
    }

    pub fn beside(&self) -> bool {
        self.0.beside.load(Ordering::Relaxed)
    }

    pub(crate) fn set_beside(&self, yes: bool) {
        self.0.beside.store(yes, Ordering::Relaxed);
    }

    // ----- the device token -----

    pub fn token(&self) -> Option<String> {
        self.0.token.lock().clone()
    }

    pub fn has_token(&self) -> bool {
        self.0.token.lock().is_some()
    }

    /// Kept next to the app's other files, readable by this user only; None takes it away.
    pub fn set_token(&self, token: Option<&str>) {
        let mut t = self.0.token.lock();
        *t = token.map(str::to_owned);
        match token {
            Some(v) => self.keep(v),
            None => {
                let _ = std::fs::remove_file(&self.0.token_file);
                self.0.token_kept.store(true, Ordering::Relaxed);
            }
        }
    }

    fn keep(&self, token: &str) {
        paths::make_private(self.0.token_file.parent().unwrap_or(std::path::Path::new(".")));
        let kept = paths::write_private(&self.0.token_file, token.as_bytes());
        if let Err(e) = &kept {
            tracing::warn!("cannot keep the device token: {e}");
        }
        self.0.token_kept.store(kept.is_ok(), Ordering::Relaxed);
    }

    /// Whether the token is on the disk as it is here. Lost there, an account that never signed in is lost at the next launch.
    pub fn token_kept(&self) -> bool {
        self.0.token_kept.load(Ordering::Relaxed)
    }

    /// Written again when the last write failed.
    pub(crate) fn keep_token(&self) {
        let t = self.0.token.lock();
        if let Some(v) = t.as_deref().filter(|_| !self.token_kept()) {
            self.keep(v);
        }
    }

    /// The API no longer takes `used` (401 unauthorized): it goes, unless another one came meanwhile. With `aside` the file is
    /// kept under another name (`….old`): it was the only key to an account that never signed in.
    pub(crate) fn drop_token(&self, used: &str, aside: bool) {
        let mut t = self.0.token.lock();
        if t.as_deref() != Some(used) {
            return;
        }
        *t = None;
        let mut old = self.0.token_file.clone().into_os_string();
        old.push(".old");
        if !aside || std::fs::rename(&self.0.token_file, old).is_err() {
            let _ = std::fs::remove_file(&self.0.token_file);
        }
    }

    // ----- one call -----

    fn headers_for(&self, method: &str, url: &Url, body: &[u8], token: Option<&str>) -> Vec<(&'static str, String)> {
        let mut h: Vec<(&'static str, String)> = Vec::new();
        let authorization = token.map(|t| format!("Bearer {t}")).unwrap_or_default();
        if !authorization.is_empty() {
            h.push(("authorization", authorization.clone()));
        }
        if is_api(&self.0.base, url) {
            // The app's language, for the API's translated content (contract 5); every call to the API passes through here.
            h.push(("x-orbiterm-lang", orbiterm_base::i18n::lang().to_owned()));
            if let Some(a) = self.0.access.header() {
                h.push(("x-orbiterm-access", a.to_owned()));
            }
        }
        if let Some(s) = self.0.signer.sign(method, url, body, &authorization) {
            h.push(("x-at-key", s.key));
            h.push(("x-at-time", s.time));
            h.push(("x-at-nonce", s.nonce));
            h.push(("x-at-sig", s.sig));
        }
        h
    }

    /// One call: signed, with the token when there is one, 15 s at most; the API's clock is learned from the reply. `Err`
    /// is only for a call that got no reply; any status is a `Raw`.
    fn raw(&self, method: &str, url: &Url, body: Option<&Value>, token: Option<&str>, timeout: Duration) -> Result<Raw, ApiError> {
        let method = method.to_uppercase();
        let payload: Vec<u8> = match body {
            Some(b) if method != "GET" && method != "HEAD" => serde_json::to_vec(b).map_err(|_| ApiError::new("bad_body"))?,
            _ => Vec::new(),
        };
        let has_body = !payload.is_empty();
        let mut req = self.0.agent.request(&method, url.as_str()).timeout(timeout);
        if has_body {
            req = req.set("content-type", "application/json");
        }
        for (k, v) in self.headers_for(&method, url, &payload, token) {
            req = req.set(k, &v);
        }
        let result = if has_body { req.send_bytes(&payload) } else { req.call() };
        let response = match result {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => {
                tracing::debug!("api: {} {}: {}", method, url.path(), transport_note(&e));
                return Err(ApiError::offline());
            }
        };
        self.0.signer.learn(response.header("date"));
        let status = response.status();
        if status == 426
            && let Some(f) = &self.hooks().on_update_required {
                f();
            }
        Ok(Raw { status, response })
    }

    /// The reply's JSON (Null for an empty body or one that isn't JSON) and headers. `Err`: the reply broke off, or a good
    /// status came with something else than the API's JSON (a hotel's sign-in page): neither is an answer.
    fn parse(raw: Raw) -> Result<(u16, Value, std::collections::HashMap<String, String>), ApiError> {
        let status = raw.status;
        let headers = raw.response.headers_names().into_iter().filter_map(|n| Some((n.to_lowercase(), raw.response.header(&n)?.to_owned()))).collect();
        let mut bytes = Vec::new();
        let read = raw.response.into_reader().take(16 << 20).read_to_end(&mut bytes);
        let ok = (200..300).contains(&status);
        if ok && read.is_err() {
            return Err(ApiError::offline());
        }
        let blank = bytes.iter().all(u8::is_ascii_whitespace);
        match serde_json::from_slice(&bytes) {
            Ok(v) => Ok((status, v, headers)),
            Err(_) if ok && !blank => Err(ApiError { status, ..ApiError::new("bad_answer") }),
            Err(_) => Ok((status, Value::Null, headers)),
        }
    }

    /// The API's JSON, or its error. `token`: the one to sign in with (None for a call that needs none).
    pub fn request(&self, method: &str, path: &str, body: Option<&Value>, token: Option<&str>) -> ApiResult<Reply> {
        let r = self.request_quiet(method, path, body, token);
        // Signed out: the heartbeat finds out what to do.
        if token.is_some() && matches!(&r, Err(e) if e.status == 401)
            && let Some(f) = &self.hooks().on_signed_out {
                f();
            }
        r
    }

    /// `request` without word of a 401: for the heartbeat itself, which sees to it.
    pub(crate) fn request_quiet(&self, method: &str, path: &str, body: Option<&Value>, token: Option<&str>) -> ApiResult<Reply> {
        let url = self.0.base.join(path).map_err(|_| ApiError::new("bad_path"))?;
        if !is_api(&self.0.base, &url) {
            return Err(ApiError::new("bad_path"));
        }
        let raw = self.raw(method, &url, body, token, TIMEOUT)?;
        let (status, json, headers) = Self::parse(raw)?;
        if (200..300).contains(&status) {
            return Ok(Reply { status, json: if json.is_null() { Value::Object(Map::new()) } else { json }, headers });
        }
        Err(ApiError::from_reply(status, json))
    }

    /// A call with the device token. `signed_out` before there is one.
    pub fn call(&self, method: &str, path: &str, body: Option<&Value>) -> ApiResult<Value> {
        let token = self.token().ok_or_else(|| ApiError::new("signed_out"))?;
        self.request(method, path, body, Some(&token)).map(|r| r.json)
    }

    /// A typed call; the answer read with unknown fields ignored and missing ones defaulted.
    pub fn call_as<T: DeserializeOwned>(&self, method: &str, path: &str, body: Option<&Value>) -> ApiResult<T> {
        let v = self.call(method, path, body)?;
        decode(v)
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> ApiResult<T> {
        self.call_as("GET", path, None)
    }

    pub fn post<T: DeserializeOwned>(&self, path: &str, body: &Value) -> ApiResult<T> {
        self.call_as("POST", path, Some(body))
    }

    pub fn put<T: DeserializeOwned>(&self, path: &str, body: &Value) -> ApiResult<T> {
        self.call_as("PUT", path, Some(body))
    }

    pub fn patch<T: DeserializeOwned>(&self, path: &str, body: &Value) -> ApiResult<T> {
        self.call_as("PATCH", path, Some(body))
    }

    pub fn delete<T: DeserializeOwned>(&self, path: &str) -> ApiResult<T> {
        self.call_as("DELETE", path, None)
    }

    /// A client-signed GET with no Authorization header (works before a device is registered): for the app's own public
    /// reads, such as Viktoria's download address. The JSON object, or None.
    pub fn public_get(&self, path: &str) -> Option<Value> {
        self.request("GET", path, None, None).ok().map(|r| r.json).filter(Value::is_object)
    }

    /// A GET of one of the API's open endpoints: no key, no token, only the headers every call to the API gets (the release
    /// lookups, so an app whose key or heartbeat has broken still finds a new build). 20 s at most.
    pub fn open_get(&self, path: &str) -> ApiResult<Value> {
        let url = self.0.base.join(path).map_err(|_| ApiError::new("bad_path"))?;
        if !is_api(&self.0.base, &url) {
            return Err(ApiError::new("bad_path"));
        }
        let mut req = self.0.agent.get(url.as_str()).timeout(Duration::from_secs(20));
        for (k, v) in self.gate_headers(&url) {
            req = req.set(k, &v);
        }
        let response = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(_) => return Err(ApiError::offline()),
        };
        let raw = Raw { status: response.status(), response };
        let (status, json, _) = Self::parse(raw)?;
        if (200..300).contains(&status) { Ok(json) } else { Err(ApiError::from_reply(status, json)) }
    }

    /// A signed GET of a file's bytes (a shared note's file, streamed by the API): the data and the reply's headers (names in
    /// lower case), or the API's error code ("offline", "signed_out", "http_<status>"). Two minutes at most; `max` bytes at
    /// most (a note's file is 20 MB: a download that says it's bigger isn't read).
    pub fn file_data(&self, path: &str, max: u64) -> Result<(Vec<u8>, std::collections::HashMap<String, String>), ApiError> {
        let token = self.token().ok_or_else(|| ApiError::new("signed_out"))?;
        let url = self.0.base.join(path).map_err(|_| ApiError::new("bad_path"))?;
        if !is_api(&self.0.base, &url) {
            return Err(ApiError::new("bad_path"));
        }
        let raw = self.raw("GET", &url, None, Some(&token), Duration::from_secs(120))?;
        let status = raw.status;
        if (200..300).contains(&status) {
            let headers: std::collections::HashMap<String, String> =
                raw.response.headers_names().into_iter().filter_map(|n| Some((n.to_lowercase(), raw.response.header(&n)?.to_owned()))).collect();
            if headers.get("content-length").and_then(|v| v.parse::<u64>().ok()).is_some_and(|n| n > max + 1024) {
                return Err(ApiError::new("bad_answer"));
            }
            let mut data = Vec::new();
            raw.response.into_reader().take(max + 1025).read_to_end(&mut data).map_err(|_| ApiError::offline())?;
            if data.len() as u64 > max + 1024 {
                return Err(ApiError::new("bad_answer"));
            }
            return Ok((data, headers));
        }
        if status == 401
            && let Some(f) = &self.hooks().on_signed_out {
                f();
            }
        let (_, json, _) = Self::parse(raw)?;
        Err(ApiError::from_reply(status, json))
    }

    /// The live line's address: the API's own as a websocket, with a one-use ticket; `hb=1` says this app tells whether its
    /// user is away at once and again every 25 s, so the API takes it as away until it has and lets the line go when it falls
    /// quiet. `ak` is the staging gate's proof for a socket that can't carry its header.
    pub fn live_url(&self, ticket: &str) -> Url {
        let mut u = self.0.base.join("v1/live").unwrap_or_else(|_| self.0.base.clone());
        let _ = u.set_scheme(if self.0.base.scheme() == "https" { "wss" } else { "ws" });
        u.query_pairs_mut().append_pair("ticket", ticket).append_pair("hb", "1");
        u
    }

    /// A one-use ticket for the live socket (it can't carry the token in a header from every client).
    pub fn live_ticket(&self) -> Option<String> {
        self.call("POST", "v1/live/ticket", Some(&json!({}))).ok()?.get("ticket")?.as_str().map(str::to_owned)
    }

    /// A request for the API's address from a URL alone, for what is not JSON (a websocket's handshake): the headers every
    /// call to the API gets, no signature.
    pub fn gate_headers(&self, url: &Url) -> Vec<(&'static str, String)> {
        let mut h = Vec::new();
        if is_api(&self.0.base, url) {
            h.push(("x-orbiterm-lang", orbiterm_base::i18n::lang().to_owned()));
            if let Some(a) = self.0.access.header() {
                h.push(("x-orbiterm-access", a.to_owned()));
            }
        }
        h
    }

    /// A shared note's socket: a ticket (one use, 30 s) and the address to open it at. `Gone` when this account isn't in the
    /// note any more.
    pub fn notes_ticket(&self, id: &str) -> NotesTicket {
        let id = id.to_lowercase();
        if uuid::Uuid::parse_str(&id).is_err() {
            return NotesTicket::Error("bad_id".into());
        }
        match self.call("POST", &format!("v1/notes/{id}/ticket"), Some(&json!({}))) {
            Ok(v) => match v.get("ticket").and_then(Value::as_str) {
                Some(t) if !t.is_empty() => {
                    let mut u = self.0.base.join(&format!("v1/notes/{id}/sync")).unwrap_or_else(|_| self.0.base.clone());
                    let _ = u.set_scheme(if self.0.base.scheme() == "https" { "wss" } else { "ws" });
                    u.query_pairs_mut().append_pair("ticket", t);
                    // The page opens this socket and can't add a header: the staging API's gate takes this proof instead.
                    if let Some(proof) = self.0.access.proof(t) {
                        u.query_pairs_mut().append_pair("ak", &proof);
                    }
                    NotesTicket::Url(u)
                }
                _ => NotesTicket::Error("offline".into()),
            },
            Err(e) if e.code == "not_found" => NotesTicket::Gone,
            Err(e) => NotesTicket::Error(e.code),
        }
    }
}

/// `Client::notes_ticket`'s answer.
#[derive(Debug, Clone, PartialEq)]
pub enum NotesTicket {
    Url(Url),
    Gone,
    Error(String),
}

struct Raw {
    status: u16,
    response: ureq::Response,
}

/// What a transport failure was, without the address or any header in it.
fn transport_note(e: &ureq::Error) -> &'static str {
    match e.kind() {
        ureq::ErrorKind::Dns => "dns",
        ureq::ErrorKind::ConnectionFailed => "connect",
        ureq::ErrorKind::Io => "io",
        ureq::ErrorKind::InvalidUrl | ureq::ErrorKind::UnknownScheme => "url",
        _ => "other",
    }
}

/// An answer read as the type wants it: unknown fields ignored, missing ones defaulted. A field or a row the type can't
/// read (a kind of value the API began to send later) is left out by itself, so it never costs the rest of the answer.
pub fn decode<T: DeserializeOwned>(v: Value) -> ApiResult<T> {
    let odd = match T::deserialize(&v) {
        Ok(t) => return Ok(t),
        Err(e) => e,
    };
    tracing::debug!("api: a part of an answer didn't read: {odd}");
    prune(v, &|x| T::deserialize(x).is_ok()).and_then(|v| T::deserialize(&v).ok()).ok_or_else(|| ApiError::new("bad_answer"))
}

/// `v` without the parts that `ok` can't take: each field and each row tried on its own, down to the one that is odd.
fn prune(v: Value, ok: &dyn Fn(&Value) -> bool) -> Option<Value> {
    if ok(&v) {
        return Some(v);
    }
    let kept = match v {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .filter_map(|(k, x)| {
                    let one = |x: &Value| ok(&Value::Object(Map::from_iter([(k.clone(), x.clone())])));
                    prune(x, &one).map(|x| (k.clone(), x))
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().filter_map(|x| prune(x, &|x| ok(&Value::Array(vec![x.clone()])))).collect()),
        _ => return None,
    };
    ok(&kept).then_some(kept)
}

/// A value as a URL path segment, as JavaScript's encodeURIComponent writes it.
pub fn enc(s: &str) -> String {
    orbiterm_base::text::percent_encode(s, b"-_.!~*'()")
}

/// base64 as the API and the other apps write it, or None.
pub fn unb64(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}
