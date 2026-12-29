//! A note as a Yjs document (the `yrs` crate: the same CRDT the JavaScript model used, so shared notes sync with the
//! other apps), and the operations an editor changes it with. Port of mac/notesync/model.js.
//!
//!   doc.getMap("blocks")  Map<blockId, Map { o, t, c, i, x, e? }>
//!     o  the place: a fractional index (strings sort the blocks; a tie is broken by the id)
//!     t  the type: p h1 h2 h3 todo bullet num quote code divider (any other string is a type from a newer Orbiterm, or a
//!        file block: kept, never touched)
//!     c  the to-do's tick     i  the indent, 0 to 4
//!     x  the text, a Text; its letters may carry one format, h: true hidden by hand (dots for everyone who has the
//!        note), false shown by hand (a password the notes would show as dots, shown for everyone)
//!     e  fields this version doesn't know of, as they came: written back as they were
//!   doc.getMap("edits")   the last changes an AI made, shown to the note's other writers
//!
//! Every change is a transaction with an origin: "local" (an operation of the editor), "input" (typing), "ai" (an AI's
//! change, with its own undo), "init" (the note being read in), "remote" (the live line).
//! All offsets are UTF-16 units, as the text's marks always were.

use crate::fractional::n_keys_between;
use crate::util::{len16, new_id, slice16, valid_id};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use yrs::types::text::YChange;
use yrs::types::{Attrs, DeepObservable as _, Event, PathSegment};
use yrs::undo::{Options as UndoOptions, UndoManager};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Any, Doc, GetString as _, In, IndexedSequence as _, Map as _, MapPrelim, MapRef, OffsetKind, Options, Origin, Out, ReadTxn, StateVector, Text as _, TextPrelim, TextRef, Transact, TransactionMut, Update};

pub const KNOWN_TYPES: [&str; 10] = ["p", "h1", "h2", "h3", "todo", "bullet", "num", "quote", "code", "divider"];
const LISTED: [&str; 7] = ["id", "type", "text", "checked", "indent", "hide", "show"];
const MAX_INDENT: u8 = 4;
const MAX_MARKS: usize = 1000;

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
fn extras(e: Option<&Map<String, Value>>, kind: &str) -> Option<Map<String, Value>> {
    let e = e?;
    let out: Map<String, Value> = e
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "id" | "type" | "o" | "e") && (!is_known(kind) || !LISTED.contains(&k.as_str())))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    (!out.is_empty()).then_some(out)
}

/// Runs read from a file or a friend's block: whole numbers inside the text, in order, not too many.
fn runs_of(v: Option<&Value>, len: usize) -> Runs {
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

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn text_of(v: Option<&Value>) -> String {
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

/// The text between two places is `diff_text(a, b)`'s change: what to delete at `at` and what to put there. With `caret` a
/// typed letter next to the same letter lands where the cursor is.
pub fn diff_text(a: &str, b: &str, caret: Option<usize>) -> (usize, usize, String) {
    let (a16, b16): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    let mut max = a16.len().min(b16.len());
    if let Some(c) = caret.filter(|c| *c <= b16.len()) {
        max = max.min(c);
    }
    let mut p = 0;
    while p < max && a16[p] == b16[p] {
        p += 1;
    }
    // Not in the middle of a surrogate pair.
    if p > 0 && p < a16.len() && (0xd800..=0xdbff).contains(&a16[p - 1]) {
        p -= 1;
    }
    let room = a16.len().min(b16.len()) - p;
    let mut s = 0;
    while s < room && a16[a16.len() - 1 - s] == b16[b16.len() - 1 - s] {
        s += 1;
    }
    if s > 0 && (0xdc00..=0xdfff).contains(&a16[a16.len() - s]) {
        s -= 1;
    }
    let ins = String::from_utf16_lossy(&b16[p..b16.len() - s]);
    (p, a16.len() - p - s, ins)
}

/// Where the cursor goes after an operation.
#[derive(Debug, Clone, PartialEq)]
pub struct Focus {
    pub id: String,
    pub at: usize,
}

/// What an AI changed, told to the note's other writers.
#[derive(Debug, Clone, PartialEq)]
pub struct AiEdit {
    pub by: String,
    pub for_account: String,
    pub at: f64,
    pub blocks: Vec<String>,
}

fn any_str(o: Option<Out>) -> Option<String> {
    match o? {
        Out::Any(Any::String(s)) => Some(s.to_string()),
        _ => None,
    }
}

fn any_num(o: Option<Out>) -> Option<f64> {
    match o? {
        Out::Any(Any::Number(n)) => Some(n),
        Out::Any(Any::BigInt(n)) => Some(n as f64),
        _ => None,
    }
}

fn any_bool(o: Option<Out>) -> bool {
    match o {
        Some(Out::Any(Any::Bool(b))) => b,
        Some(Out::Any(Any::Number(n))) => n != 0.0,
        _ => false,
    }
}

fn any_to_value(a: &Any) -> Value {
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
fn value_to_any(v: &Value) -> Any {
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
fn marks_of<T: ReadTxn>(txn: &T, x: &TextRef) -> (Runs, Runs) {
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

fn mark_at(m: &(Runs, Runs), i: usize) -> Option<bool> {
    if m.0.iter().any(|(s, e)| i >= *s && i < *e) {
        Some(true)
    } else if m.1.iter().any(|(s, e)| i >= *s && i < *e) {
        Some(false)
    } else {
        None
    }
}

fn attrs(h: Option<bool>) -> Attrs {
    let mut a = Attrs::new();
    if let Some(v) = h {
        a.insert("h".into(), Any::Bool(v));
    }
    a
}

/// Letters put in a text: hidden (or shown) only when they land inside such a run; at its start or end they are plain, so
/// what's typed after a hidden word isn't hidden too.
fn put(txn: &mut TransactionMut, x: &TextRef, at: usize, s: &str) {
    if s.is_empty() {
        return;
    }
    let m = marks_of(txn, x);
    let v = if at > 0 { mark_at(&m, at - 1) } else { None };
    let h = if v.is_some() && mark_at(&m, at) == v { v } else { None };
    x.insert_with_attributes(txn, at as u32, s, attrs(h));
}

/// Runs put on a text, `base` letters in (shown first: a letter in both is hidden).
fn mark(txn: &mut TransactionMut, x: &TextRef, hide: &Runs, show: &Runs, base: usize) {
    for (s, e) in show {
        x.format(txn, (base + s) as u32, (e - s) as u32, attrs(Some(false)));
    }
    for (s, e) in hide {
        x.format(txn, (base + s) as u32, (e - s) as u32, attrs(Some(true)));
    }
}

/// The runs of `m` from `a` to `z`, counted from `a`.
fn cut(m: &(Runs, Runs), a: usize, z: usize) -> (Runs, Runs) {
    let one = |l: &Runs| -> Runs { l.iter().filter(|(s, e)| *e > a && *s < z).map(|(s, e)| ((*s).max(a) - a, (*e).min(z) - a)).collect() };
    (one(&m.0), one(&m.1))
}

fn derive<T: ReadTxn>(txn: &T, id: &str, m: &MapRef) -> Block {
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

/// The origins of the changes in a document.
pub mod origin {
    pub const LOCAL: &str = "local";
    pub const INPUT: &str = "input";
    pub const AI: &str = "ai";
    pub const INIT: &str = "init";
    pub const REMOTE: &str = "remote";
}

type FocusMeta = Option<Focus>;

/// The blocks in order as they were read last, and the ids of those that changed since.
#[derive(Default)]
struct Kept {
    list: Option<Arc<Vec<Block>>>,
    changed: HashSet<String>,
}

fn in_order(a: &Block, b: &Block) -> std::cmp::Ordering {
    a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id))
}

/// One thread at a time works on it, the live line's too (yrs' undo and its observers panic or race otherwise): the library's
/// lock sees to that.
pub struct NoteDoc {
    // Before the undo managers they belong to: dropped first.
    _subs: Vec<yrs::Subscription>,
    doc: Doc,
    map: MapRef,
    edits: MapRef,
    origin: &'static str,
    /// Who an AI's change was made by.
    ai_by: String,
    /// Who is writing here (an AI's change says whose it was).
    pub account: String,
    pub shared: bool,
    /// Goes up with every change, whoever made it.
    changes: Arc<AtomicU64>,
    um: UndoManager<FocusMeta>,
    ai_um: UndoManager<FocusMeta>,
    /// Where the cursor was just before the change being made: undo brings it back there.
    pending_focus: Arc<parking_lot::Mutex<FocusMeta>>,
    popped: Arc<parking_lot::Mutex<Option<FocusMeta>>>,
    kept: Arc<parking_lot::Mutex<Kept>>,
}

impl NoteDoc {
    /// A document of `blocks` (as the editor holds them).
    pub fn new(blocks: Vec<Block>) -> Self {
        // Today's yjs (`new Y.Doc()`) clears deleted letters away; here they stay, on purpose: when yrs (0.25 to 0.27.4) clears
        // them, a block two people changed at once comes back in the kept state, and an undo after that panics.
        let doc = Doc::with_options(Options { offset_kind: OffsetKind::Utf16, skip_gc: true, ..Options::default() });
        let map = doc.get_or_insert_map("blocks");
        let edits = doc.get_or_insert_map("edits");
        let pending_focus = Arc::new(parking_lot::Mutex::new(None));
        let popped = Arc::new(parking_lot::Mutex::new(None));
        let um = Self::manager(&doc, &map, &[origin::LOCAL, origin::INPUT, origin::AI], 1200);
        let ai_um = Self::manager(&doc, &map, &[origin::AI], 0);
        let (pf, pp) = (pending_focus.clone(), popped.clone());
        let mut subs = vec![um.observe_item_added(move |_, e| *e.meta_mut() = pf.lock().clone()), um.observe_item_popped(move |_, e| *pp.lock() = Some(e.meta().clone()))];
        let changes = Arc::new(AtomicU64::new(0));
        let counted = changes.clone();
        // (Can't fail on a document nothing else has yet.)
        subs.extend(doc.observe_transaction_cleanup(move |_, e| {
            if e.before_state != e.after_state || !e.delete_set.is_empty() {
                counted.fetch_add(1, Ordering::Relaxed);
            }
        }));
        let kept = Arc::new(parking_lot::Mutex::new(Kept::default()));
        let told = kept.clone();
        // (Whoever changed it: an undo, a friend. A block that is new, moved or gone is a key of the map itself.)
        subs.push(map.observe_deep(move |txn, events| {
            let mut kept = told.lock();
            for e in events.iter() {
                match (e.path().front(), e) {
                    (Some(PathSegment::Key(id)), _) => {
                        kept.changed.insert(id.to_string());
                    }
                    (None, Event::Map(m)) => kept.changed.extend(m.keys(txn).keys().map(|id| id.to_string())),
                    _ => kept.list = None,
                }
            }
        }));
        let mut me = Self { _subs: subs, doc, map, edits, origin: origin::LOCAL, ai_by: String::new(), account: String::new(), shared: false, changes, um, ai_um, pending_focus, popped, kept };
        if !blocks.is_empty() {
            me.load(blocks);
        }
        me
    }

    /// A shared note's document from its kept state (None: nothing kept yet). Never from the note's blocks: a document made
    /// from those would join the server's as a second copy of the text.
    pub fn shared(state: Option<&[u8]>, account: &str) -> anyhow::Result<Self> {
        let mut d = Self::new(vec![]);
        d.shared = true;
        d.account = account.to_owned();
        if let Some(s) = state {
            d.apply_state(s, origin::INIT)?;
        }
        Ok(d)
    }

    fn manager(doc: &Doc, map: &MapRef, origins: &[&str], timeout: u64) -> UndoManager<FocusMeta> {
        let o = UndoOptions::<FocusMeta> { capture_timeout_millis: timeout, tracked_origins: origins.iter().map(|s| Origin::from(*s)).collect(), ..Default::default() };
        let mut um = UndoManager::with_options(doc, o);
        um.expand_scope(map);
        um
    }

    fn load(&mut self, blocks: Vec<Block>) {
        let keys = n_keys_between(None, None, blocks.len()).unwrap_or_default();
        let doc = self.doc.clone();
        let mut txn = doc.transact_mut_with(origin::INIT);
        let mut seen = HashSet::new();
        for (i, b) in blocks.iter().enumerate() {
            let id = if valid_id(&b.id) && !seen.contains(&b.id) { b.id.clone() } else { new_id() };
            seen.insert(id.clone());
            self.make(&mut txn, &id, &keys[i], b);
        }
    }

    fn make(&self, txn: &mut TransactionMut, id: &str, o: &str, b: &Block) {
        let kind = if b.kind.is_empty() { "p" } else { b.kind.as_str() };
        let known = is_known(kind);
        let text = if known { b.text.as_str() } else { "" };
        let mut entries: Vec<(&str, In)> = vec![
            ("o", In::Any(Any::from(o))),
            ("t", In::Any(Any::from(kind))),
            ("c", In::Any(Any::Bool(b.checked && known))),
            ("i", In::Any(Any::Number(if known { level(b.indent as f64) as f64 } else { 0.0 }))),
            ("x", TextPrelim::new(text).into()),
        ];
        if let Some(e) = b.extra.as_ref().filter(|e| !e.is_empty()) {
            entries.push(("e", In::Any(value_to_any(&Value::Object(e.clone())))));
        }
        self.map.insert(txn, id, MapPrelim::from_iter(entries));
        if known
            && let Some(Out::YMap(m)) = self.map.get(txn, id)
                && let Some(Out::YText(x)) = m.get(txn, "x") {
                    let n = len16(text);
                    let hide: Runs = b.hide.iter().filter(|(s, e)| s < e && *e <= n).take(MAX_MARKS).cloned().collect();
                    let show: Runs = b.show.iter().filter(|(s, e)| s < e && *e <= n).take(MAX_MARKS).cloned().collect();
                    mark(txn, &x, &hide, &show, 0);
                }
    }

    // ---------- reading ----------

    /// The blocks in order. Only those that changed since the last time are read again: a note may have thousands.
    pub fn sorted(&self) -> Arc<Vec<Block>> {
        let txn = self.doc.transact();
        let mut kept = self.kept.lock();
        let changed = std::mem::take(&mut kept.changed);
        let Some(list) = kept.list.as_mut().filter(|_| changed.len() < 500) else {
            let mut all: Vec<Block> = self.map.iter(&txn).filter_map(|(id, v)| if let Out::YMap(m) = v { Some(derive(&txn, id, &m)) } else { None }).collect();
            all.sort_by(in_order);
            return kept.list.insert(Arc::new(all)).clone();
        };
        if !changed.is_empty() {
            let list = Arc::make_mut(list);
            list.retain(|b| !changed.contains(&b.id));
            for id in &changed {
                if let Some(m) = self.block_map(&txn, id) {
                    let b = derive(&txn, id, &m);
                    list.insert(list.partition_point(|x| in_order(x, &b).is_lt()), b);
                }
            }
        }
        list.clone()
    }

    pub fn list(&self) -> Vec<Block> {
        self.sorted().to_vec()
    }

    /// One block as it is now.
    pub fn block(&self, id: &str) -> Option<Block> {
        let txn = self.doc.transact();
        Some(derive(&txn, id, &self.block_map(&txn, id)?))
    }

    /// The blocks kept as JSON, the way notes are written to disk.
    pub fn to_plain(&self) -> Vec<Value> {
        self.sorted().iter().map(Block::plain).collect()
    }

    /// How often it changed: the same number, the same document.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    /// A shared note whose text hasn't come yet (nothing kept here, the server not heard): the kept copy is on show, and
    /// nothing is written or saved.
    pub fn waiting(&self) -> bool {
        self.shared && self.doc.transact().state_vector().is_empty()
    }

    /// A note always has a block to write in: one somebody emptied gets it.
    pub fn never_empty(&mut self) {
        if self.is_empty() && !self.waiting() {
            self.load(vec![Block::new("p", "")]);
        }
    }

    pub fn has(&self, id: &str) -> bool {
        self.map.contains_key(&self.doc.transact(), id)
    }

    pub fn is_empty(&self) -> bool {
        self.map.len(&self.doc.transact()) == 0
    }

    fn text_ref<T: ReadTxn>(&self, txn: &T, id: &str) -> Option<TextRef> {
        match self.map.get(txn, id)? {
            Out::YMap(m) => match m.get(txn, "x") {
                Some(Out::YText(x)) => Some(x),
                _ => None,
            },
            _ => None,
        }
    }

    fn block_map<T: ReadTxn>(&self, txn: &T, id: &str) -> Option<MapRef> {
        match self.map.get(txn, id)? {
            Out::YMap(m) => Some(m),
            _ => None,
        }
    }

    /// Runs `f` as one change with this origin (`origin::AI` with `by`, `origin::LOCAL`…).
    pub fn as_origin<R>(&mut self, o: &'static str, by: &str, f: impl FnOnce(&mut Self) -> R) -> R {
        let (was, was_by) = (self.origin, std::mem::replace(&mut self.ai_by, by.to_owned()));
        self.origin = o;
        let r = f(self);
        self.origin = was;
        self.ai_by = was_by;
        r
    }

    pub fn set_origin(&mut self, o: &'static str) {
        self.origin = o;
    }

    fn tx(&self) -> TransactionMut<'_> {
        self.doc.transact_mut_with(self.origin)
    }

    // ---------- a block's own fields ----------

    pub fn set_type(&mut self, id: &str, kind: &str) {
        let mut txn = self.tx();
        let Some(m) = self.block_map(&txn, id) else { return };
        if !is_known(kind) {
            return;
        }
        m.insert(&mut txn, "t", kind);
        if kind != "todo" && any_bool(m.get(&txn, "c")) {
            m.insert(&mut txn, "c", false);
        }
    }

    pub fn set_checked(&mut self, id: &str, on: bool) {
        let mut txn = self.tx();
        if let Some(m) = self.block_map(&txn, id)
            && is_known(&any_str(m.get(&txn, "t")).unwrap_or_default()) && any_bool(m.get(&txn, "c")) != on {
                m.insert(&mut txn, "c", on);
            }
    }

    pub fn set_indent(&mut self, id: &str, n: u8) {
        let mut txn = self.tx();
        self.set_indent_in(&mut txn, id, n);
    }

    fn set_indent_in(&self, txn: &mut TransactionMut, id: &str, n: u8) {
        if let Some(m) = self.block_map(txn, id)
            && is_known(&any_str(m.get(txn, "t")).unwrap_or_default()) && level(any_num(m.get(txn, "i")).unwrap_or(0.0)) != n.min(MAX_INDENT) {
                m.insert(txn, "i", Any::Number(n.min(MAX_INDENT) as f64));
            }
    }

    /// type, checked and indent together.
    pub fn set_block(&mut self, id: &str, kind: Option<&str>, checked: Option<bool>, indent: Option<u8>) {
        let mut txn = self.tx();
        self.set_block_in(&mut txn, id, kind, checked, indent);
    }

    fn set_block_in(&self, txn: &mut TransactionMut, id: &str, kind: Option<&str>, checked: Option<bool>, indent: Option<u8>) {
        let Some(m) = self.block_map(txn, id) else { return };
        if !is_known(&any_str(m.get(txn, "t")).unwrap_or_default()) {
            return;
        }
        if let Some(k) = kind.filter(|k| is_known(k))
            && any_str(m.get(txn, "t")).as_deref() != Some(k) {
                m.insert(txn, "t", k);
            }
        if let Some(c) = checked
            && any_bool(m.get(txn, "c")) != c {
                m.insert(txn, "c", c);
            }
        if let Some(i) = indent {
            self.set_indent_in(txn, id, i);
        }
    }

    /// Fields of a block this version doesn't know of (a file block's `f`), changed: `patch` is merged over what `e` has, a key
    /// set to null goes. The whole `e` is one value, so two writers at once: the last wins.
    pub fn set_extra(&mut self, id: &str, patch: &Map<String, Value>) {
        let mut txn = self.tx();
        let Some(m) = self.block_map(&txn, id) else { return };
        let mut next = match m.get(&txn, "e") {
            Some(Out::Any(a)) => any_to_value(&a).as_object().cloned().unwrap_or_default(),
            _ => Map::new(),
        };
        for (k, v) in patch {
            next.insert(k.clone(), v.clone());
        }
        next.retain(|_, v| !v.is_null());
        m.insert(&mut txn, "e", value_to_any(&Value::Object(next)));
    }

    // ---------- a block's text ----------

    pub fn text_insert(&mut self, id: &str, at: usize, s: &str) {
        let mut txn = self.tx();
        self.text_insert_in(&mut txn, id, at, s);
    }

    fn text_insert_in(&self, txn: &mut TransactionMut, id: &str, at: usize, s: &str) {
        if let Some(x) = self.text_ref(txn, id)
            && !s.is_empty() {
                let n = x.len(txn) as usize;
                put(txn, &x, at.min(n), s);
            }
    }

    pub fn text_delete(&mut self, id: &str, at: usize, n: usize) {
        let mut txn = self.tx();
        self.text_delete_in(&mut txn, id, at, n);
    }

    fn text_delete_in(&self, txn: &mut TransactionMut, id: &str, at: usize, n: usize) {
        if let Some(x) = self.text_ref(txn, id) {
            if n == 0 {
                return;
            }
            let len = x.len(txn) as usize;
            let at = at.min(len);
            x.remove_range(txn, at as u32, n.min(len - at) as u32);
        }
    }

    /// What's from `from` to `to` becomes `s`.
    pub fn text_replace(&mut self, id: &str, from: usize, to: usize, s: &str) {
        let mut txn = self.tx();
        let Some(x) = self.text_ref(&txn, id) else { return };
        let len = x.len(&txn) as usize;
        let from = from.min(len);
        let to = to.max(from).min(len);
        if to > from {
            x.remove_range(&mut txn, from as u32, (to - from) as u32);
        }
        put(&mut txn, &x, from, s);
    }

    /// The text made `text`, by the smallest change (typing: `caret` is where the cursor is now).
    pub fn text_set(&mut self, id: &str, text: &str, caret: Option<usize>) {
        let mut txn = self.tx();
        let Some(x) = self.text_ref(&txn, id) else { return };
        let (at, del, ins) = diff_text(&x.get_string(&txn), text, caret);
        if del > 0 {
            x.remove_range(&mut txn, at as u32, del as u32);
        }
        put(&mut txn, &x, at, &ins);
    }

    /// From `from` to `to`: hidden for everyone (Some(true)), shown for everyone though the notes would hide it
    /// (Some(false)), or as the notes show it (None).
    pub fn set_hidden(&mut self, id: &str, from: usize, to: usize, v: Option<bool>) {
        let mut txn = self.tx();
        let Some(x) = self.text_ref(&txn, id) else { return };
        let len = x.len(&txn) as usize;
        let from = from.min(len);
        let to = to.max(from).min(len);
        if to > from {
            let mut a = Attrs::new();
            a.insert("h".into(), v.map_or(Any::Null, Any::Bool));
            x.format(&mut txn, from as u32, (to - from) as u32, a);
        }
    }

    // ---------- the blocks ----------

    /// `n` places after block `after` (None: first), or None when there is no such block (it went meanwhile).
    fn keys<T: ReadTxn>(&self, txn: &T, after: Option<&str>, n: usize, skip: Option<&HashSet<String>>) -> Option<Vec<String>> {
        let left = |id: &str| skip.is_none_or(|s| !s.contains(id));
        let place = |m: &MapRef| if let Some(Out::Any(Any::String(o))) = m.get(txn, "o") { o } else { "".into() };
        let a = match after {
            None => None,
            Some(id) => Some(place(&self.block_map(txn, id).filter(|_| left(id))?)),
        };
        // The next place that is really after: two blocks with one place (made at once) don't leave no room.
        let others = self.map.iter(txn).filter_map(|(id, v)| if let Out::YMap(m) = v { left(id).then(|| place(&m)) } else { None });
        let z = others.filter(|o| a.as_ref().is_none_or(|a| o > a)).min();
        n_keys_between(a.as_deref(), z.as_deref(), n).ok()
    }

    /// Blocks after `after` (None: first). Returns the new ids.
    pub fn insert(&mut self, after: Option<&str>, specs: &[Block]) -> Vec<String> {
        let mut txn = self.tx();
        self.insert_in(&mut txn, after, specs)
    }

    fn insert_in(&self, txn: &mut TransactionMut, after: Option<&str>, specs: &[Block]) -> Vec<String> {
        if self.shared && txn.state_vector().is_empty() {
            return vec![];
        }
        let Some(keys) = self.keys(txn, after, specs.len(), None) else { return vec![] };
        let mut ids = Vec::new();
        for (k, b) in specs.iter().enumerate() {
            let id = if valid_id(&b.id) && !self.map.contains_key(txn, &b.id) { b.id.clone() } else { new_id() };
            ids.push(id.clone());
            self.make(txn, &id, &keys[k], b);
        }
        ids
    }

    pub fn remove(&mut self, ids: &[String]) {
        let mut txn = self.tx();
        for id in ids {
            self.map.remove(&mut txn, id);
        }
    }

    /// Enter: the text from `at` on goes to a new block after this one (`spec` gives its type, indent…).
    pub fn split(&mut self, id: &str, at: usize, spec: &Block) -> Option<String> {
        let mut txn = self.tx();
        self.split_in(&mut txn, id, at, spec)
    }

    fn split_in(&self, txn: &mut TransactionMut, id: &str, at: usize, spec: &Block) -> Option<String> {
        let x = self.text_ref(txn, id)?;
        let len = x.len(txn) as usize;
        let at = at.min(len);
        let whole = x.get_string(txn);
        let tail = slice16(&whole, at, len).to_owned();
        let m = cut(&marks_of(txn, &x), at, at + len16(&tail));
        if !tail.is_empty() {
            x.remove_range(txn, at as u32, len16(&tail) as u32);
        }
        let mut made = spec.clone();
        made.text = tail;
        made.hide = m.0;
        made.show = m.1;
        self.insert_in(txn, Some(id), &[made]).into_iter().next()
    }

    /// Backspace at a block's start: `from`'s text joins the end of `into`'s, and it goes.
    pub fn merge(&mut self, into: &str, from: &str) {
        let mut txn = self.tx();
        self.merge_in(&mut txn, into, from);
    }

    fn merge_in(&self, txn: &mut TransactionMut, into: &str, from: &str) {
        let (Some(a), Some(b)) = (self.text_ref(txn, into), self.text_ref(txn, from)) else { return };
        let s = b.get_string(txn);
        let base = a.len(txn) as usize;
        let m = marks_of(txn, &b);
        put(txn, &a, base, &s);
        mark(txn, &a, &m.0, &m.1, base);
        self.map.remove(txn, from);
    }

    /// Blocks `ids` (they keep the order they have) go after `after` (None: first). Moves a place, writes no text.
    pub fn move_blocks(&mut self, ids: &[String], after: Option<&str>) -> bool {
        let set: HashSet<String> = ids.iter().cloned().collect();
        let moving: Vec<Block> = self.list().into_iter().filter(|b| set.contains(&b.id)).collect();
        if moving.is_empty() || after.is_some_and(|a| set.contains(a)) {
            return false;
        }
        let mut txn = self.tx();
        let Some(keys) = self.keys(&txn, after, moving.len(), Some(&set)) else { return false };
        for (k, b) in moving.iter().enumerate() {
            if let Some(m) = self.block_map(&txn, &b.id) {
                m.insert(&mut txn, "o", keys[k].as_str());
            }
        }
        true
    }

    // ---------- all the blocks at once (an AI's write) ----------

    /// The note made `next` (plain blocks) by the fewest changes: blocks that are the same stay as they are, one that differs
    /// is changed where it is, only what's left over comes and goes. Blocks of a type this version doesn't know stay.
    pub fn replace_all(&mut self, next: &[Block]) {
        let was: std::collections::HashMap<String, String> = self.list().iter().map(|b| (b.id.clone(), b.sig())).collect();
        let old: Vec<Block> = self.list().into_iter().filter(|b| is_known(&b.kind)).collect();
        let key = |b: &Block| format!("{}\u{1}{}\u{1}{}\u{1}{}", b.kind, b.indent, b.checked as u8, b.text);
        let now: Vec<Block> = next.iter().filter(|b| is_known(&b.kind)).cloned().collect();
        let ok: Vec<String> = old.iter().map(key).collect();
        let nk: Vec<String> = now.iter().map(key).collect();
        // The matching ends cut off, then the longest common run of what's between.
        let mut lo = 0;
        while lo < ok.len() && lo < nk.len() && ok[lo] == nk[lo] {
            lo += 1;
        }
        let mut hi = 0;
        while hi < ok.len() - lo && hi < nk.len() - lo && ok[ok.len() - 1 - hi] == nk[nk.len() - 1 - hi] {
            hi += 1;
        }
        let a = &ok[lo..ok.len() - hi];
        let b = &nk[lo..nk.len() - hi];
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        if !a.is_empty() && !b.is_empty() {
            let w = b.len() + 1;
            let mut t = vec![0u32; (a.len() + 1) * w];
            for i in (0..a.len()).rev() {
                for j in (0..b.len()).rev() {
                    t[i * w + j] = if a[i] == b[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
                }
            }
            let (mut i, mut j) = (0, 0);
            while i < a.len() && j < b.len() {
                if a[i] == b[j] {
                    pairs.push((i, j));
                    i += 1;
                    j += 1;
                } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                    i += 1;
                } else {
                    j += 1;
                }
            }
        }
        pairs.push((a.len(), b.len()));
        let doc = self.doc.clone();
        let mut txn = doc.transact_mut_with(self.origin);
        let mut prev: Option<String> = if lo > 0 { Some(old[lo - 1].id.clone()) } else { None };
        let (mut i0, mut j0) = (0, 0);
        for (pi, pj) in pairs {
            let run_a = &old[lo + i0..(lo + pi).max(lo + i0)];
            let run_b = &now[lo + j0..(lo + pj).max(lo + j0)];
            let both = run_a.len().min(run_b.len());
            for k in 0..both {
                self.rewrite(&mut txn, &run_a[k].id, &run_b[k]);
                prev = Some(run_a[k].id.clone());
            }
            for x in &run_a[both..] {
                self.map.remove(&mut txn, &x.id);
            }
            if run_b.len() > both {
                let ids = self.insert_in(&mut txn, prev.as_deref(), &run_b[both..]);
                prev = ids.last().cloned().or(prev);
            }
            if pi < a.len() {
                prev = Some(old[lo + pi].id.clone());
            }
            i0 = pi + 1;
            j0 = pj + 1;
        }
        self.note_edit(&mut txn, &was);
    }

    /// Made `next`, block by block by their ids: the same note as it was written somewhere else meanwhile (while it was being
    /// shared, or by another app on the same folder).
    pub fn follow(&mut self, next: &[Block]) {
        let now: std::collections::HashMap<String, Block> = self.list().into_iter().map(|b| (b.id.clone(), b)).collect();
        let want: HashSet<&str> = next.iter().map(|b| b.id.as_str()).collect();
        let mut prev: Option<String> = None;
        for b in next {
            let Some(had) = now.get(&b.id) else {
                prev = self.insert(prev.as_deref(), std::slice::from_ref(b)).pop().or(prev);
                continue;
            };
            prev = Some(b.id.clone());
            if had.plain() == b.plain() {
                continue;
            }
            if let Some(e) = &b.extra {
                self.set_extra(&b.id, e);
            }
            if is_known(&b.kind) && is_known(&had.kind) {
                let mut txn = self.tx();
                self.rewrite(&mut txn, &b.id, b);
                if let Some(x) = self.text_ref(&txn, &b.id).filter(|_| (&b.hide, &b.show) != (&had.hide, &had.show)) {
                    let mut plain = Attrs::new();
                    plain.insert("h".into(), Any::Null);
                    let n = x.len(&txn);
                    x.format(&mut txn, 0, n, plain);
                    mark(&mut txn, &x, &b.hide, &b.show, 0);
                }
            }
        }
        let gone: Vec<String> = now.into_keys().filter(|id| !want.contains(id.as_str())).collect();
        if !gone.is_empty() {
            self.remove(&gone);
        }
        let order: Vec<String> = self.list().into_iter().map(|b| b.id).collect();
        if order.iter().map(String::as_str).ne(next.iter().map(|b| b.id.as_str())) {
            let mut after: Option<String> = None;
            for b in next.iter().filter(|b| order.contains(&b.id)) {
                self.move_blocks(std::slice::from_ref(&b.id), after.as_deref());
                after = Some(b.id.clone());
            }
        }
    }

    /// An AI's change is told to the note's other writers: who, for whom, when and which blocks, in the document itself (so a
    /// friend who is offline now sees it later). At most five are kept.
    fn note_edit(&self, txn: &mut TransactionMut, was: &std::collections::HashMap<String, String>) {
        if self.origin != origin::AI || !self.shared {
            return;
        }
        let hit: Vec<String> = self.map.iter(txn).filter_map(|(id, v)| if let Out::YMap(m) = v { Some(derive(txn, id, &m)) } else { None }).filter(|b| was.get(&b.id) != Some(&b.sig())).map(|b| b.id).take(50).collect();
        if hit.is_empty() {
            return;
        }
        let mut e = Map::new();
        e.insert("by".into(), crate::util::cut16(if self.ai_by.is_empty() { "AI" } else { &self.ai_by }, 24).into());
        e.insert("for".into(), self.account.clone().into());
        e.insert("at".into(), serde_json::json!(orbiterm_base::now_ms().floor()));
        e.insert("blocks".into(), Value::Array(hit.into_iter().map(Value::String).collect()));
        self.edits.insert(txn, new_id(), value_to_any(&Value::Object(e)));
        let mut all: Vec<(String, f64)> = self.edits.iter(txn).map(|(k, v)| (k.to_owned(), if let Out::Any(a) = v { any_to_value(&a).get("at").and_then(Value::as_f64).unwrap_or(0.0) } else { 0.0 })).collect();
        all.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        for (k, _) in all.into_iter().skip(5) {
            self.edits.remove(txn, &k);
        }
    }

    /// The last changes an AI made in this note, newest first.
    pub fn ai_edits(&self) -> Vec<AiEdit> {
        let txn = self.doc.transact();
        let mut out: Vec<AiEdit> = self
            .edits
            .iter(&txn)
            .filter_map(|(_, v)| {
                let Out::Any(a) = v else { return None };
                let v = any_to_value(&a);
                Some(AiEdit {
                    by: v.get("by")?.as_str()?.to_owned(),
                    for_account: v.get("for").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    at: v.get("at").and_then(Value::as_f64).unwrap_or(0.0),
                    blocks: v.get("blocks").and_then(Value::as_array).map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
                })
            })
            .collect();
        out.sort_by(|a, b| b.at.partial_cmp(&a.at).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    fn rewrite(&self, txn: &mut TransactionMut, id: &str, b: &Block) {
        let Some(m) = self.block_map(txn, id) else { return };
        if any_str(m.get(txn, "t")).as_deref() != Some(b.kind.as_str()) {
            m.insert(txn, "t", b.kind.as_str());
        }
        if any_bool(m.get(txn, "c")) != b.checked {
            m.insert(txn, "c", b.checked);
        }
        self.set_indent_in(txn, id, level(b.indent as f64));
        let Some(x) = self.text_ref(txn, id) else { return };
        let (at, del, ins) = diff_text(&x.get_string(txn), &b.text, None);
        if del > 0 {
            x.remove_range(txn, at as u32, del as u32);
        }
        put(txn, &x, at, &ins);
    }

    // ---------- history ----------

    /// Where the cursor is now: a step taken later brings it back there.
    pub fn remember_focus(&mut self, f: Option<Focus>) {
        *self.pending_focus.lock() = f;
    }

    /// A step of its own from here on (the next change isn't joined to the last).
    pub fn stop_capturing(&mut self) {
        self.um.reset();
    }

    pub fn can_undo(&self) -> bool {
        self.um.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.um.can_redo()
    }

    /// One step back; the cursor it had, when it is known. A step that changes nothing (an AI change the strip's Undo already
    /// took back) is passed over to the next. Returns whether anything was undone.
    pub fn undo(&mut self) -> Option<Option<Focus>> {
        self.step(true)
    }

    pub fn redo(&mut self) -> Option<Option<Focus>> {
        self.step(false)
    }

    fn step(&mut self, back: bool) -> Option<Option<Focus>> {
        let was: Vec<Value> = self.to_plain();
        let mut last = None;
        for _ in 0..20 {
            let can = if back { self.um.can_undo() } else { self.um.can_redo() };
            if !can {
                break;
            }
            *self.popped.lock() = None;
            let done = if back { self.um.undo_blocking() } else { self.um.redo_blocking() };
            let popped = self.popped.lock().take();
            if !done {
                break;
            }
            last = Some(popped.unwrap_or(None));
            if self.to_plain() != was {
                break;
            }
        }
        last
    }

    /// The strip's "Undo": takes back what AI did, one change at a time, and nothing else.
    pub fn ai_undo(&mut self) -> bool {
        self.ai_um.undo_blocking()
    }

    pub fn ai_undo_steps(&self) -> usize {
        self.ai_um.undo_stack().len()
    }

    // ---------- the document as a whole, and places in it ----------

    pub fn encode_state(&self) -> Vec<u8> {
        self.doc.transact().encode_state_as_update_v1(&StateVector::default())
    }

    pub fn state_vector(&self) -> Vec<u8> {
        self.doc.transact().state_vector().encode_v1()
    }

    /// What the other side lacks, given its state vector.
    pub fn encode_diff(&self, sv: &[u8]) -> anyhow::Result<Vec<u8>> {
        let sv = StateVector::decode_v1(sv).map_err(|e| anyhow::anyhow!("bad state vector: {e}"))?;
        Ok(self.doc.transact().encode_state_as_update_v1(&sv))
    }

    /// What the file or the server has: put into the document (nothing of it counts as a change of the user's).
    pub fn apply_state(&mut self, update: &[u8], origin: &'static str) -> anyhow::Result<()> {
        let u = Update::decode_v1(update).map_err(|e| anyhow::anyhow!("bad document: {e}"))?;
        self.doc.transact_mut_with(origin).apply_update(u).map_err(|e| anyhow::anyhow!("document not applied: {e}"))?;
        Ok(())
    }

    /// Calls `f` with every update made here (not what came from the live line), while the subscription is kept.
    pub fn observe_updates(&self, f: impl Fn(Vec<u8>) + Send + Sync + 'static) -> anyhow::Result<yrs::Subscription> {
        let remote = Origin::from(origin::REMOTE);
        self.doc
            .observe_update_v1(move |txn, e| {
                if txn.origin() != Some(&remote) {
                    f(e.update.clone());
                }
            })
            .map_err(|e| anyhow::anyhow!("the document's changes can't be followed: {e}"))
    }

    pub fn client_id(&self) -> u64 {
        self.doc.client_id()
    }

    /// A place in a block's text that stays with the letters (a friend typing before it moves it): JSON.
    pub fn rel_pos(&self, id: &str, offset: usize, assoc_after: bool) -> Option<Value> {
        let txn = self.doc.transact();
        let x = self.text_ref(&txn, id)?;
        let at = offset.min(x.len(&txn) as usize) as u32;
        let assoc = if assoc_after { yrs::Assoc::After } else { yrs::Assoc::Before };
        let p = x.sticky_index(&txn, at, assoc)?;
        serde_json::to_value(p).ok()
    }

    /// (block id, offset) for such a place, or None when its block is gone.
    pub fn abs_pos(&self, rel: &Value) -> Option<(String, usize)> {
        let txn = self.doc.transact();
        let p: yrs::StickyIndex = serde_json::from_value(rel.clone()).ok()?;
        let off = p.get_offset(&txn)?;
        let x = TextRef::from(off.branch);
        let id = self.map.iter(&txn).find_map(|(id, v)| if let Out::YMap(m) = v { (m.get(&txn, "x").and_then(|o| if let Out::YText(t) = o { Some(t) } else { None }) == Some(x.clone())).then(|| id.to_owned()) } else { None })?;
        Some((id, off.index as usize))
    }
}
