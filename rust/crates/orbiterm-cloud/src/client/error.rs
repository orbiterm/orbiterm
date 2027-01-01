//! What can go wrong with a request, in the words the screens show.
use super::*;

/// Why a call to the API failed, as the pages get it: the API's `error` code, or "offline" when it can't be reached,
/// "signed_out" before there is a token, "bad_path" for an address that isn't allowed, "http_<status>" for a reply without one.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ApiError {
    pub code: String,
    /// The HTTP status; 0 when there was no reply.
    pub status: u16,
    /// A timed ban (403 feedback_banned) says until when.
    pub until: Option<String>,
    /// A wait in seconds (429 too_frequent on a profile comment).
    pub retry_after: Option<f64>,
    /// A file too big for its kind (413 too_big) says which kind and its limit.
    pub kind: Option<String>,
    pub limit: Option<i64>,
    /// The whole reply, for the few answers that carry more (an update offer on a suspension, `needHours`…).
    pub body: Value,
}

impl ApiError {
    pub fn new(code: &str) -> Self {
        Self { code: code.to_owned(), ..Self::default() }
    }

    pub fn offline() -> Self {
        Self::new("offline")
    }

    pub fn is_offline(&self) -> bool {
        self.code == "offline"
    }

    /// The error's words in the app's language: errors.<code>, else the generic one (cloud.js errMsg).
    pub fn message(&self) -> String {
        let key = format!("errors.{}", self.code);
        let text = t(&key);
        if !self.code.is_empty() && text != key { text } else { t("common.error.generic") }
    }

    /// A reply's answer as the pages see a failure: `{ error, until?, retryAfter?, kind?, limit? }`.
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("error".into(), json!(self.code));
        if let Some(u) = &self.until {
            m.insert("until".into(), json!(u));
        }
        if let Some(r) = self.retry_after {
            m.insert("retryAfter".into(), json!(r));
        }
        if let Some(k) = &self.kind {
            m.insert("kind".into(), json!(k));
        }
        if let Some(l) = self.limit {
            m.insert("limit".into(), json!(l));
        }
        Value::Object(m)
    }

    pub(super) fn from_reply(status: u16, body: Value) -> Self {
        let code = body.get("error").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| format!("http_{status}"));
        Self {
            code,
            status,
            until: body.get("until").and_then(Value::as_str).map(str::to_owned),
            retry_after: body.get("retryAfter").and_then(Value::as_f64).filter(|n| n.is_finite()),
            kind: body.get("kind").and_then(Value::as_str).map(str::to_owned),
            limit: body.get("limit").and_then(Value::as_i64),
            body,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.code)
    }
}

impl std::error::Error for ApiError {}

pub type ApiResult<T> = Result<T, ApiError>;
