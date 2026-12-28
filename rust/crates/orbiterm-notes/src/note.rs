//! A note as its file keeps it (a JSON object: every field it was read with stays, those this version doesn't know of too) and
//! the rules that read it in: names, ids, version, the fields the user's own links add (notes.js `keepNote`, `migrate`).

use crate::document::Block;
use crate::markdown::{to_text, unlink};
use crate::secrets::veil_of;
use crate::util::{is_uuid, valid_id};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

pub type Note = Map<String, Value>;

/// The version of how a note is kept: 4 gives every block an id of its own.
pub const VERSION: i64 = 4;
pub const AI_MAX: usize = 20_000;

/// A new note's id: `note-` and the time and some letters, in base 36.
pub fn note_id() -> String {
    let mut r = [0u8; 3];
    let _ = getrandom::fill(&mut r);
    let rnd: u64 = r.iter().fold(0, |a, b| a * 256 + *b as u64);
    let mut tail = crate::util::to_base36(rnd);
    tail.truncate(4);
    format!("note-{}{}", crate::util::to_base36(orbiterm_base::now_ms() as u64), tail)
}

/// A new note's name: note1, note2…, one past the highest such name there is.
pub fn next_name(list: &[Note]) -> String {
    let top = list
        .iter()
        .filter_map(|n| n.get("name").and_then(Value::as_str))
        .filter_map(|n| n.strip_prefix("note").filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).and_then(|d| d.parse::<u64>().ok()))
        .max()
        .unwrap_or(0);
    format!("note{}", top + 1)
}

pub fn blank(name: &str) -> Note {
    let mut n = Note::new();
    n.insert("v".into(), VERSION.into());
    n.insert("id".into(), note_id().into());
    n.insert("name".into(), name.into());
    n.insert("created".into(), (orbiterm_base::now_ms() as i64).into());
    n.insert("at".into(), 0.into());
    n.insert("blocks".into(), Value::Array(vec![]));
    n
}

/// How the note is kept (0 when it doesn't say); more than `VERSION` when a newer Orbiterm wrote it.
pub fn version_of(n: &Note) -> i64 {
    n.get("v").and_then(Value::as_i64).unwrap_or(0)
}

pub fn id_of(n: &Note) -> &str {
    n.get("id").and_then(Value::as_str).unwrap_or("")
}

pub fn blocks_in(n: &Note) -> Vec<Value> {
    n.get("blocks").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// A note the user hid from AI (the eye): kept with the note.
pub fn ai_off(n: &Note) -> bool {
    n.get("aiHidden").and_then(Value::as_bool) == Some(true)
}

pub fn at_of(n: &Note) -> f64 {
    n.get("at").and_then(Value::as_f64).unwrap_or(0.0)
}

pub fn created_of(n: &Note) -> f64 {
    n.get("created").and_then(Value::as_f64).unwrap_or(0.0)
}

/// The `{ dir, name }` project of a note, cleaned (`projectOf`).
pub fn project_of(p: Option<&Value>) -> Option<Value> {
    let p = p?.as_object()?;
    let dir = p.get("dir")?.as_str().filter(|d| !d.is_empty() && d.len() <= 1024)?;
    let last = dir.split(['/', '\\']).rfind(|s| !s.is_empty()).unwrap_or(dir);
    let name = p.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(last);
    Some(json!({ "dir": dir, "name": crate::util::cut16(name, 60) }))
}

/// A note an AI pinned to a terminal: that terminal's session name and a label to show.
pub fn session_of(n: &Note) -> Option<(String, String)> {
    let s = n.get("session")?.as_str().filter(|s| !s.is_empty() && s.len() <= 100)?;
    let label = n.get("sessionLabel").and_then(Value::as_str).unwrap_or("");
    Some((s.to_owned(), crate::util::cut16(label, 60)))
}

fn person(p: Option<&Value>) -> Value {
    match p.and_then(Value::as_object) {
        Some(o) => json!({
            "id": o.get("id").map(plain_str).unwrap_or_default(),
            "name": o.get("name").map(plain_str).unwrap_or_default(),
            "tag": num_value(o.get("tag").and_then(Value::as_f64).unwrap_or(0.0)),
        }),
        None => json!({ "id": "", "name": "", "tag": 0 }),
    }
}

fn plain_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

/// A shared note's fields, cleaned: a UUID, who owns it, up to eight members.
pub fn shared_keep(s: Option<&Value>) -> Option<Value> {
    let s = s?.as_object()?;
    if !is_uuid(&s.get("id").map(plain_str).unwrap_or_default()) {
        return None;
    }
    let members: Vec<Value> = s
        .get("members")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .take(8)
                .map(|m| {
                    let mut p = person(Some(m)).as_object().cloned().unwrap_or_default();
                    let av = m.get("avatar").and_then(Value::as_str).filter(|u| u.len() <= 1024 && ["http://", "https://"].iter().any(|p| u.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p))));
                    p.insert("avatar".into(), av.map_or(Value::Null, |a| a.into()));
                    let color = m.get("color").and_then(Value::as_str).filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or("");
                    p.insert("color".into(), color.into());
                    p.insert("owner".into(), m.get("owner").is_some_and(truthy).into());
                    p.insert("invited".into(), m.get("invited").is_some_and(truthy).into());
                    Value::Object(p)
                })
                .collect()
        })
        .unwrap_or_default();
    Some(json!({
        "id": plain_str(&s["id"]),
        "owner": person(s.get("owner")),
        "members": members,
        "ai": s.get("ai") == Some(&Value::Bool(true)),
        "mine": s.get("mine") == Some(&Value::Bool(true)),
        "me": s.get("me").and_then(Value::as_str).unwrap_or(""),
    }))
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// The blocks as the model reads them, and as Markdown.
pub fn blocks_list(blocks: &[Value]) -> Vec<Block> {
    crate::document::live_of(blocks)
}

pub fn markdown_of(blocks: &[Value]) -> String {
    let list: Vec<Block> = blocks.iter().filter_map(|b| crate::document::spec_of(b, "")).collect();
    to_text(&list, 0)
}

/// A note's name: its first line with words in it, whatever kind of block holds it; an empty note is its noteN.
pub fn name_of(n: &Note, blocks: &[Value]) -> String {
    match blocks.iter().filter_map(|b| title_in(&crate::document::spec_of(b, "")?)).next() {
        Some(t) => t,
        None => n.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
    }
}

/// The first line with words in it ("" when there is none).
pub fn title_of(blocks: &[Block]) -> String {
    blocks.iter().find_map(title_in).unwrap_or_default()
}

fn title_in(b: &Block) -> Option<String> {
    if !b.has_text() || b.text.trim().is_empty() {
        return None;
    }
    let veiled = veil_of(&b.text, &b.hide, &b.show);
    let line = unlink(&veiled).trim().split('\n').next().unwrap_or("").trim().to_owned();
    Some(crate::util::cut16(&line, 80))
}

/// A note made v4: ids for the blocks that have none, nothing else touched, only when the text still reads the same.
pub fn migrate(n: &mut Note) -> bool {
    if version_of(n) >= VERSION {
        return false;
    }
    let old = blocks_in(n);
    let mut seen: HashSet<String> = old.iter().filter_map(|b| b.get("id").and_then(Value::as_str).map(str::to_owned)).collect();
    let next: Vec<Value> = old
        .iter()
        .map(|b| match b.as_object() {
            Some(o) if !o.get("id").and_then(Value::as_str).is_some_and(valid_id) => {
                let mut id = crate::util::new_id();
                while seen.contains(&id) {
                    id = crate::util::new_id();
                }
                seen.insert(id.clone());
                let mut o = o.clone();
                o.insert("id".into(), id.into());
                Value::Object(o)
            }
            _ => b.clone(),
        })
        .collect();
    let as_text = |l: &[Value]| markdown_of(&l.iter().filter(|b| b.get("type").is_some_and(Value::is_string)).cloned().collect::<Vec<_>>());
    if as_text(&old) != as_text(&next) {
        tracing::warn!("notes: {} stays v3 (its text didn't read the same after the ids)", id_of(n));
        return false;
    }
    n.insert("blocks".into(), Value::Array(next));
    n.insert("v".into(), VERSION.into());
    true
}

/// A note read in: its fields cleaned as the page does (a name of at most 40 letters, numbers for times), the user's own
/// fields (session, hidden, project, shared) kept in their clean form.
pub fn keep_note(n: &Note) -> Note {
    let mut o = n.clone();
    // A newer version's fields may mean more than what is read of them here: they stay as they came.
    if version_of(n) > VERSION {
        if !n.get("blocks").is_some_and(Value::is_array) {
            o.insert("blocks".into(), Value::Array(vec![]));
        }
        return o;
    }
    let name = n.get("name").and_then(Value::as_str).map(|s| crate::util::cut16(s.trim(), 40)).unwrap_or_default();
    o.insert("name".into(), name.into());
    let at = n.get("at").and_then(Value::as_f64).filter(|f| *f != 0.0).unwrap_or(0.0);
    let created = n.get("created").and_then(Value::as_f64).filter(|f| *f != 0.0).unwrap_or(if at != 0.0 { at } else { orbiterm_base::now_ms().floor() });
    o.insert("created".into(), num_value(created));
    o.insert("at".into(), num_value(at));
    if !n.get("blocks").is_some_and(Value::is_array) {
        o.insert("blocks".into(), Value::Array(vec![]));
    }
    for k in ["session", "sessionLabel", "aiHidden", "project", "shared", "endedShare", "startedShare"] {
        o.remove(k);
    }
    if let Some((s, l)) = session_of(n) {
        o.insert("session".into(), s.into());
        o.insert("sessionLabel".into(), l.into());
    }
    if ai_off(n) {
        o.insert("aiHidden".into(), true.into());
    }
    if let Some(p) = project_of(n.get("project")) {
        o.insert("project".into(), p);
    }
    if let Some(s) = shared_keep(n.get("shared")) {
        o.insert("shared".into(), s);
    }
    o
}

/// A shared note's blocks as a private note's: its files are this computer's own from here on.
pub fn local_files(blocks: &mut [Value]) {
    for f in blocks.iter_mut().filter(|b| b.get("type").and_then(Value::as_str) == Some("file")).filter_map(|b| b.get_mut("f")?.as_object_mut()) {
        f.insert("local".into(), true.into());
        f.remove("id");
        f.remove("fail");
    }
}

fn num_value(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 9e15 { Value::from(f as i64) } else { json!(f) }
}
