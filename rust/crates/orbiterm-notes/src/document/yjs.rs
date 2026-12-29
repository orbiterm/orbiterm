//! Between a line and its Yjs map: values, text and the hidden and shown marks.
use super::*;

pub(super) fn any_str(o: Option<Out>) -> Option<String> {
    match o? {
        Out::Any(Any::String(s)) => Some(s.to_string()),
        _ => None,
    }
}

pub(super) fn any_num(o: Option<Out>) -> Option<f64> {
    match o? {
        Out::Any(Any::Number(n)) => Some(n),
        Out::Any(Any::BigInt(n)) => Some(n as f64),
        _ => None,
    }
}

pub(super) fn any_bool(o: Option<Out>) -> bool {
    match o {
        Some(Out::Any(Any::Bool(b))) => b,
        Some(Out::Any(Any::Number(n))) => n != 0.0,
        _ => false,
    }
}

pub(super) fn any_to_value(a: &Any) -> Value {
    match a {
        Any::Null | Any::Undefined | Any::Buffer(_) => Value::Null,
        Any::Bool(b) => (*b).into(),
        Any::Number(n) if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 => (*n as i64).into(),
        Any::Number(n) => serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number),
        Any::BigInt(n) => (*n).into(),
        Any::String(s) => s.to_string().into(),
        Any::Array(l) => Value::Array(l.iter().map(any_to_value).collect()),
        Any::Map(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), any_to_value(v))).collect()),
    }
}

/// Every number goes as JavaScript's: the other apps can't write a note whose fields hold a BigInt.
pub(super) fn value_to_any(v: &Value) -> Any {
    match v {
        Value::Null => Any::Null,
        Value::Bool(b) => Any::Bool(*b),
        Value::Number(n) => Any::Number(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => Any::String(s.as_str().into()),
        Value::Array(l) => Any::Array(l.iter().map(value_to_any).collect::<Vec<_>>().into()),
        Value::Object(o) => Any::Map(Arc::new(o.iter().map(|(k, v)| (k.clone(), value_to_any(v))).collect())),
    }
}

/// A text's hidden (h: true) and shown (h: false) runs.
pub(super) fn marks_of<T: ReadTxn>(txn: &T, x: &TextRef) -> (Runs, Runs) {
    let (mut hide, mut show): (Runs, Runs) = (vec![], vec![]);
    let mut at = 0;
    for d in x.diff(txn, |_: YChange| ()) {
        let n = match &d.insert {
            Out::Any(Any::String(s)) => len16(s),
            _ => 1,
        };
        let h = d.attributes.as_ref().and_then(|a| a.get("h")).and_then(|v| if let Any::Bool(b) = v { Some(*b) } else { None });
        let to = match h {
            Some(true) => Some(&mut hide),
            Some(false) => Some(&mut show),
            None => None,
        };
        if let Some(to) = to {
            match to.last_mut() {
                Some(last) if last.1 == at => last.1 = at + n,
                _ => to.push((at, at + n)),
            }
        }
        at += n;
    }
    (hide, show)
}

pub(super) fn mark_at(m: &(Runs, Runs), i: usize) -> Option<bool> {
    if m.0.iter().any(|(s, e)| i >= *s && i < *e) {
        Some(true)
    } else if m.1.iter().any(|(s, e)| i >= *s && i < *e) {
        Some(false)
    } else {
        None
    }
}

pub(super) fn attrs(h: Option<bool>) -> Attrs {
    let mut a = Attrs::new();
    if let Some(v) = h {
        a.insert("h".into(), Any::Bool(v));
    }
    a
}

/// Letters put in a text: hidden (or shown) only when they land inside such a run; at its start or end they are plain, so
/// what's typed after a hidden word isn't hidden too.
pub(super) fn put(txn: &mut TransactionMut, x: &TextRef, at: usize, s: &str) {
    if s.is_empty() {
        return;
    }
    let m = marks_of(txn, x);
    let v = if at > 0 { mark_at(&m, at - 1) } else { None };
    let h = if v.is_some() && mark_at(&m, at) == v { v } else { None };
    x.insert_with_attributes(txn, at as u32, s, attrs(h));
}

/// Runs put on a text, `base` letters in (shown first: a letter in both is hidden).
pub(super) fn mark(txn: &mut TransactionMut, x: &TextRef, hide: &Runs, show: &Runs, base: usize) {
    for (s, e) in show {
        x.format(txn, (base + s) as u32, (e - s) as u32, attrs(Some(false)));
    }
    for (s, e) in hide {
        x.format(txn, (base + s) as u32, (e - s) as u32, attrs(Some(true)));
    }
}

/// The runs of `m` from `a` to `z`, counted from `a`.
pub(super) fn cut(m: &(Runs, Runs), a: usize, z: usize) -> (Runs, Runs) {
    let one = |l: &Runs| -> Runs { l.iter().filter(|(s, e)| *e > a && *s < z).map(|(s, e)| ((*s).max(a) - a, (*e).min(z) - a)).collect() };
    (one(&m.0), one(&m.1))
}

pub(super) fn derive<T: ReadTxn>(txn: &T, id: &str, m: &MapRef) -> Block {
    let kind = any_str(m.get(txn, "t")).unwrap_or_else(|| "p".into());
    let (text, hide, show) = match m.get(txn, "x") {
        Some(Out::YText(x)) => {
            let (h, s) = marks_of(txn, &x);
            (x.get_string(txn), h, s)
        }
        _ => (String::new(), vec![], vec![]),
    };
    let e = match m.get(txn, "e") {
        Some(Out::Any(a)) => match any_to_value(&a) {
            Value::Object(o) => extras(Some(&o), &kind),
            _ => None,
        },
        _ => None,
    };
    Block {
        id: id.to_owned(),
        kind,
        text,
        hide,
        show,
        checked: any_bool(m.get(txn, "c")),
        indent: level(any_num(m.get(txn, "i")).unwrap_or(0.0)),
        extra: e,
        order: any_str(m.get(txn, "o")).unwrap_or_default(),
    }
}
