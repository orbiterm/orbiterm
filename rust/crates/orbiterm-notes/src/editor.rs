//! What each key does in a note, as operations on its document (notes.js `enter`, `backspace`, `del`, `indentBy`, `divider`,
//! `retype`, `marker`, `pasteInto`). Each one is a step of its own in the history, and says where the cursor goes.

use crate::document::{level, Block, Focus, NoteDoc};
use crate::markdown::from_text;
use fancy_regex::Regex;
use std::sync::LazyLock;

fn at(id: &str, at: usize) -> Option<Focus> {
    Some(Focus { id: id.to_owned(), at })
}

fn index_of(list: &[Block], id: &str) -> Option<usize> {
    list.iter().position(|b| b.id == id)
}

/// Enter with the selection `start..end` in block `id`.
pub fn enter(doc: &mut NoteDoc, id: &str, start: usize, end: usize) -> Option<Focus> {
    let list = doc.sorted();
    let b = list.iter().find(|b| b.id == id)?.clone();
    doc.stop_capturing();
    let list_kind = b.is_list();
    if list_kind && b.text.is_empty() {
        // An empty item ends the list: a level out first, then plain text.
        if b.indent > 0 {
            doc.set_indent(id, b.indent - 1);
        } else {
            doc.set_block(id, Some("p"), Some(false), None);
        }
        return at(id, 0);
    }
    let head = crate::util::slice16(&b.text, 0, start);
    let tail = crate::util::slice16(&b.text, end, crate::util::len16(&b.text));
    let kind = if list_kind { b.kind.as_str() } else { "p" };
    if head.is_empty() && !tail.is_empty() {
        // Enter at a block's start opens an empty one above it.
        let i = index_of(&list, id)?;
        let above = if i > 0 { Some(list[i - 1].id.clone()) } else { None };
        doc.insert(above.as_deref(), &[Block::new(kind, "").with_indent(b.indent)]);
        return at(id, 0);
    }
    let next = Block::new(kind, "").with_indent(b.indent);
    if end > start {
        doc.text_delete(id, start, end - start);
    }
    let made = doc.split(id, start, &next)?;
    at(&made, 0)
}

pub fn backspace(doc: &mut NoteDoc, id: &str) -> Option<Focus> {
    let list = doc.sorted();
    let i = index_of(&list, id)?;
    let b = &list[i];
    let prev = if i > 0 { Some(&list[i - 1]) } else { None };
    if b.kind == "p" && b.indent == 0 && prev.is_none() {
        return None;
    }
    // A block from a newer Orbiterm above isn't ours to join or remove.
    if b.kind == "p" && b.indent == 0 && prev.is_some_and(|p| !crate::document::is_known(&p.kind) && p.kind != "file") {
        return None;
    }
    doc.stop_capturing();
    if b.kind != "p" {
        doc.set_block(id, Some("p"), Some(false), None);
        return at(id, 0);
    }
    if b.indent > 0 {
        doc.set_indent(id, b.indent - 1);
        return at(id, 0);
    }
    let prev = prev?;
    if prev.kind == "divider" || prev.kind == "file" {
        doc.remove(std::slice::from_ref(&prev.id));
        return at(id, 0);
    }
    let pos = crate::util::len16(&prev.text);
    let pid = prev.id.clone();
    doc.merge(&pid, id);
    at(&pid, pos)
}

pub fn delete_forward(doc: &mut NoteDoc, id: &str) -> Option<Focus> {
    let list = doc.sorted();
    let i = index_of(&list, id)?;
    let next = list.get(i + 1)?;
    if !crate::document::is_known(&next.kind) {
        return None;
    }
    doc.stop_capturing();
    let pos = crate::util::len16(&list[i].text);
    if next.kind != "divider" {
        let nid = next.id.clone();
        doc.merge(id, &nid);
    } else {
        doc.remove(std::slice::from_ref(&next.id));
    }
    at(id, pos)
}

pub fn indent_by(doc: &mut NoteDoc, id: &str, d: i32, pos: usize) -> Option<Focus> {
    let b = doc.block(id)?;
    let n = level((b.indent as i32 + d).max(0) as f64);
    if n == b.indent {
        return None;
    }
    doc.stop_capturing();
    doc.set_indent(id, n);
    at(id, pos)
}

/// "/divider" or "---": a line across, and the writing goes on under it. An empty block becomes the line itself.
pub fn divider(doc: &mut NoteDoc, id: &str) -> Option<Focus> {
    let b = doc.block(id)?;
    let mut here = id.to_owned();
    if b.text.trim().is_empty() {
        doc.text_delete(id, 0, crate::util::len16(&b.text));
        doc.set_block(id, Some("divider"), Some(false), Some(0));
    } else {
        here = doc.insert(Some(id), &[Block::new("divider", "")]).into_iter().next()?;
    }
    let list = doc.sorted();
    let i = index_of(&list, &here)?;
    match list.get(i + 1).filter(|n| !n.textless()) {
        Some(n) => at(&n.id, 0),
        None => {
            let made = doc.insert(Some(&here), &[Block::new("p", "")]).into_iter().next()?;
            at(&made, 0)
        }
    }
}

/// The block made another type (a file block is asked of the app, not made here).
pub fn retype(doc: &mut NoteDoc, id: &str, kind: &str, pos: usize) -> Option<Focus> {
    if kind == "divider" {
        return divider(doc, id);
    }
    if kind == "file" {
        return None;
    }
    let b = doc.block(id)?;
    let indent = if kind.starts_with('h') || kind == "code" { Some(0) } else { None };
    doc.set_block(id, Some(kind), Some(kind == "todo" && b.checked), indent);
    at(id, pos)
}

static MARKERS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"^(?:[-*] )?\[ ?\] $", "todo"),
        (r"^[-*] $", "bullet"),
        (r"^1[.)] $", "num"),
        (r"^# $", "h1"),
        (r"^## $", "h2"),
        (r"^### $", "h3"),
        (r"^> $", "quote"),
        (r"^```$", "code"),
        (r"^---$", "divider"),
    ]
    .into_iter()
    .filter_map(|(p, k)| Regex::new(p).ok().map(|r| (r, k)))
    .collect()
});

/// Markdown's markers typed at a plain block's start make it that block. `caret` is where the (collapsed) cursor is.
pub fn marker(doc: &mut NoteDoc, id: &str, caret: usize) -> Option<Focus> {
    let b = doc.block(id)?;
    let before = crate::util::slice16(&b.text, 0, caret);
    let kind = MARKERS.iter().find(|(re, _)| re.is_match(before).unwrap_or(false)).map(|(_, k)| *k)?;
    // A step of its own: undo brings the typed marker back as text.
    doc.stop_capturing();
    doc.text_delete(id, 0, caret);
    retype(doc, id, kind, 0)
}

/// The text from place `a` to place `z` (a block, and where in its text) out of the note: the first block keeps what is before
/// it and takes what the last had after it, the blocks between go.
pub fn take_out(doc: &mut NoteDoc, a: (&str, usize), z: (&str, usize)) {
    if a.0 == z.0 {
        return doc.text_delete(a.0, a.1, z.1 - a.1);
    }
    let list = doc.sorted();
    let (Some(ia), Some(iz)) = (index_of(&list, a.0), index_of(&list, z.0)) else { return };
    doc.text_delete(a.0, a.1, crate::util::len16(&list[ia].text).saturating_sub(a.1));
    doc.text_delete(z.0, 0, z.1);
    let between: Vec<String> = list[(ia + 1).min(iz)..iz].iter().map(|b| b.id.clone()).collect();
    doc.remove(&between);
    doc.merge(a.0, z.0);
}

/// Text pasted at `start` of block `id`: one line goes in there; lines become blocks of their own (Markdown's markers count). The
/// caller begins the step (a selection that made way went in it too).
pub fn paste(doc: &mut NoteDoc, id: &str, start: usize, text: &str) -> Option<Focus> {
    let b = doc.block(id)?;
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let n = crate::util::len16(&b.text);
    let head = crate::util::slice16(&b.text, 0, start).to_owned();
    let tail = crate::util::slice16(&b.text, start, n).to_owned();
    if b.kind == "code" || !text.contains('\n') {
        doc.text_insert(id, start, &text);
        return at(id, start + crate::util::len16(&text));
    }
    let mut made = from_text(&text);
    if made.is_empty() {
        return at(id, start);
    }
    let first = made.remove(0);
    if head.is_empty() && b.kind == "p" && first.kind != "divider" {
        doc.set_block(id, Some(&first.kind), Some(first.checked), Some(first.indent));
    }
    // The tail goes to the end of the last of the new blocks; the first line takes the head's place.
    if !tail.is_empty() {
        doc.text_delete(id, start, crate::util::len16(&tail));
    }
    let own = if first.kind == "divider" { String::new() } else { first.text.clone() };
    if !own.is_empty() {
        doc.text_insert(id, start, &own);
    }
    if first.kind == "divider" {
        made.insert(0, first);
    }
    if made.last().is_some_and(|l| l.kind == "divider") {
        made.push(Block::new("p", ""));
    }
    match made.last_mut() {
        Some(last) => {
            let pos = crate::util::len16(&last.text);
            let fid = last.id.clone();
            last.text.push_str(&tail);
            doc.insert(Some(id), &made);
            at(&fid, pos)
        }
        None => {
            if !tail.is_empty() {
                doc.text_insert(id, start + crate::util::len16(&own), &tail);
            }
            at(id, start + crate::util::len16(&own))
        }
    }
}
