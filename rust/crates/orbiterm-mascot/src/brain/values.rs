//! The app's JSON as numbers, texts and ids, read the way the page's JavaScript read them; and her dice.
use super::*;
pub(super) use orbiterm_base::json::{number as field, truthy};

pub(super) fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    lo.max(hi.min(v))
}

pub(super) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// `Math.round`: halves go up.
pub(super) fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `Math.sign`: 0 stays 0.
pub(super) fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `Number(v)` of a JSON value.
pub(super) fn number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                0.0
            } else {
                s.parse().unwrap_or(f64::NAN)
            }
        }
        Some(_) => f64::NAN,
    }
}

/// `Number(v) || 0`.
pub(super) fn number_or_zero(v: Option<&Value>) -> f64 {
    let n = number(v);
    if n.is_nan() {
        0.0
    } else {
        n
    }
}

/// A number the way JS prints it in a template string.
pub(super) fn fmt_num(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

pub(super) fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), fmt_num),
        other => other.to_string(),
    }
}

/// A non-empty id or sid of an event.
pub(super) fn id_of(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(id @ Value::Number(n)) if n.as_f64().is_some_and(|x| x != 0.0) => Some(value_text(id)),
        _ => None,
    }
}

pub(super) struct Rng(pub(super) u64);

impl Rng {
    pub(super) fn new() -> Rng {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9E37_79B9, |d| d.as_nanos() as u64);
        Rng(nanos ^ 0x2545_F491_4F6C_DD1D | 1)
    }

    pub(super) fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}
