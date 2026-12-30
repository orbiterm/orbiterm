//! One line of a note, as it is saved.
use super::*;

pub const KNOWN_TYPES: [&str; 10] = ["p", "h1", "h2", "h3", "todo", "bullet", "num", "quote", "code", "divider"];

pub(super) const LISTED: [&str; 7] = ["id", "type", "text", "checked", "indent", "hide", "show"];

pub(super) const MAX_INDENT: u8 = 4;

pub(super) const MAX_MARKS: usize = 1000;

pub type Runs = Vec<(usize, usize)>;

pub fn is_known(kind: &str) -> bool {
    KNOWN_TYPES.contains(&kind)
}

pub fn level(n: f64) -> u8 {
    n.round().clamp(0.0, MAX_INDENT as f64) as u8
}

/// A block as the editor holds it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub checked: bool,
    pub indent: u8,
    /// Runs hidden by hand and runs shown by hand, in UTF-16 units.
    pub hide: Runs,
    pub show: Runs,
    /// Fields this version doesn't know of (a file block's `f`), as they came.
    pub extra: Option<Map<String, Value>>,
    /// The place (a fractional index); empty for a block not in a document yet.
    pub order: String,
}

impl Block {
    /// A block to put in a document: its id is its own for good (a UUID).
    pub fn new(kind: &str, text: &str) -> Self {
        Self { id: new_id(), kind: kind.to_owned(), text: text.to_owned(), ..Default::default() }
    }

    pub fn with_indent(mut self, indent: u8) -> Self {
        self.indent = indent;
        self
    }

    /// A block of a type this version knows: it has text to write in (a divider has none).
    pub fn has_text(&self) -> bool {
        is_known(&self.kind) && self.kind != "divider"
    }

    /// Like a divider or a block from a newer Orbiterm: no text to write in.
    pub fn textless(&self) -> bool {
        self.kind == "divider" || !is_known(&self.kind)
    }

    pub fn is_list(&self) -> bool {
        matches!(self.kind.as_str(), "todo" | "bullet" | "num")
    }

    /// A file block's `f` (`f` or the one an unknown block keeps in `extra`).
    pub fn file(&self) -> Option<&Value> {
        self.extra.as_ref().and_then(|e| e.get("f"))
    }

    /// The block as JSON, the way a note's file keeps it (`plainOf`): what the block holds of its own comes after the unknown
    /// fields, so those can't overwrite it.
    pub fn plain(&self) -> Value {
        let mut o = Map::new();
        for (k, v) in extras(self.extra.as_ref(), &self.kind).unwrap_or_default() {
            o.insert(k, v);
        }
        o.insert("id".into(), self.id.clone().into());
        o.insert("type".into(), self.kind.clone().into());
        if !is_known(&self.kind) {
            return Value::Object(o);
        }
        o.insert("text".into(), self.text.clone().into());
        for (k, runs) in [("hide", &self.hide), ("show", &self.show)] {
            if !runs.is_empty() {
                o.insert(k.into(), Value::Array(runs.iter().map(|(a, z)| serde_json::json!([a, z])).collect()));
            }
        }
        if self.checked {
            o.insert("checked".into(), true.into());
        }
        if self.indent > 0 {
            o.insert("indent".into(), self.indent.into());
        }
        Value::Object(o)
    }

    /// The signature changes are told by.
    pub fn sig(&self) -> String {
        format!("{}|{}|{}|{}", self.kind, self.indent, self.checked, self.text)
    }
}

/// The fields of a block this version doesn't know of: not the ones it does, not id and type.
pub(super) fn extras(e: Option<&Map<String, Value>>, kind: &str) -> Option<Map<String, Value>> {
    let e = e?;
    let out: Map<String, Value> = e
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "id" | "type" | "o" | "e") && (!is_known(kind) || !LISTED.contains(&k.as_str())))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    (!out.is_empty()).then_some(out)
}

/// Runs read from a file or a friend's block: whole numbers inside the text, in order, not too many.
pub(super) fn runs_of(v: Option<&Value>, len: usize) -> Runs {
    let Some(Value::Array(list)) = v else { return vec![] };
    list.iter()
        .filter_map(|r| {
            let r = r.as_array()?;
            let (a, z) = (r.first()?.as_u64()? as usize, r.get(1)?.as_u64()? as usize);
            (a < z && z <= len).then_some((a, z))
        })
        .take(MAX_MARKS)
        .collect()
}

/// A block as a note's file keeps it (`{ id?, type, text, checked?, indent?, …more }`) read into what the model takes. For a
/// type it doesn't know that is everything but its id and type. None when it isn't a block.
pub fn spec_of(b: &Value, id: &str) -> Option<Block> {
    let o = b.as_object()?;
    let kind = o.get("type")?.as_str().filter(|k| !k.is_empty())?;
    let id = if valid_id(id) {
        id.to_owned()
    } else {
        o.get("id").and_then(Value::as_str).filter(|s| valid_id(s)).map_or_else(new_id, str::to_owned)
    };
    let mut spec = Block { id, kind: kind.to_owned(), ..Default::default() };
    let mut e = Map::new();
    if is_known(kind) {
        spec.text = text_of(o.get("text"));
        spec.checked = truthy(o.get("checked"));
        spec.indent = level(o.get("indent").and_then(Value::as_f64).unwrap_or(0.0));
        let n = len16(&spec.text);
        spec.hide = runs_of(o.get("hide"), n);
        spec.show = runs_of(o.get("show"), n);
        for (k, v) in o {
            if !LISTED.contains(&k.as_str()) {
                e.insert(k.clone(), v.clone());
            }
        }
    } else {
        for (k, v) in o {
            if k != "id" && k != "type" {
                e.insert(k.clone(), v.clone());
            }
        }
    }
    if !e.is_empty() {
        spec.extra = Some(e);
    }
    Some(spec)
}

pub(super) fn text_of(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// A note's blocks (as its file keeps them) as the blocks to put in the document, each with its id (made for a block with
/// none, or whose id another block has). A block of a type this version doesn't know is kept whole. An empty note has one.
pub fn live_of(list: &[Value]) -> Vec<Block> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for b in list {
        let want = b.get("id").and_then(Value::as_str).filter(|s| valid_id(s) && !seen.contains(*s)).map_or_else(new_id, str::to_owned);
        let Some(spec) = spec_of(b, &want) else { continue };
        seen.insert(spec.id.clone());
        out.push(spec);
    }
    if out.is_empty() { vec![Block::new("p", "")] } else { out }
}
