//! Reading JSON somebody else wrote (the server, an AI's log): a field that is missing or of another kind reads as empty.

use serde_json::Value;

/// A field's text, "" when it isn't one.
pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub fn string(v: &Value, key: &str) -> String {
    text(v, key).to_owned()
}

/// A field that is a non-empty text.
pub fn opt(v: &Value, key: &str) -> Option<String> {
    Some(text(v, key)).filter(|s| !s.is_empty()).map(str::to_owned)
}

pub fn number(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// A field's whole number; what is behind the point is cut off.
pub fn int(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(|n| n.as_i64().or_else(|| n.as_f64().map(|f| f as i64))).unwrap_or(0)
}

/// The field is `true` itself.
pub fn is_true(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// The field is what JavaScript takes for true.
pub fn flag(v: &Value, key: &str) -> bool {
    truthy(v.get(key))
}

/// What JavaScript's `if` makes of a value.
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

pub fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// A time (an ISO text, or milliseconds) in milliseconds since 1970, 0 when it is none.
pub fn millis(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::String(s)) => chrono::DateTime::parse_from_rfc3339(s).map_or(0, |d| d.timestamp_millis()),
        Some(v) => v.as_f64().map_or(0, |n| n as i64),
        None => 0,
    }
}
