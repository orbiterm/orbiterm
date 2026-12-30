//! The other people in a shared note, their carets and selections, and the blocks an AI changed last.

use super::{str_in, NoteEditor, Pos};
use gpui::*;
use orbiterm_notes::util::len16;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A name shows for this long after its caret moved.
pub(crate) const NAME_FOR: Duration = Duration::from_millis(2200);

/// Somebody else in the note.
#[derive(Clone)]
pub struct Remote {
    /// Their page (a person can be in the note twice).
    pub client: u64,
    pub id: String,
    pub name: String,
    pub color: Hsla,
    /// Where they are, as the document keeps it.
    state: String,
    at: Option<(Pos, Pos)>,
    moved: Instant,
}

impl Remote {
    /// The places of their selection, its fixed end first.
    pub(crate) fn at(&self) -> Option<(Pos, Pos)> {
        self.at
    }

    pub(crate) fn just_moved(&self) -> bool {
        self.moved.elapsed() < NAME_FOR
    }
}

/// What an AI changed (or, `soon`, waits to change).
pub struct AiMarks {
    pub ids: Vec<String>,
    /// Those of them that weren't there before.
    pub fresh: Vec<String>,
    pub soon: bool,
    /// Who and when, for the pointer on a mark.
    pub label: String,
    pub landed: Instant,
}

impl NoteEditor {
    /// The others in the note, as the line tells: (client, state).
    pub fn set_others(&mut self, list: Vec<(u64, String)>, cx: &mut Context<Self>) {
        if list.len() == self.remote.len() && list.iter().all(|(client, state)| self.remote.iter().any(|r| r.client == *client && r.state == *state)) {
            return;
        }
        let was = std::mem::take(&mut self.remote);
        self.remote = list
            .into_iter()
            .filter_map(|(client, state)| {
                if let Some(r) = was.iter().find(|r| r.client == client && r.state == state) {
                    return Some(r.clone());
                }
                let v: Value = serde_json::from_str(&state).ok()?;
                let u = v.get("u")?;
                Some(Remote {
                    client,
                    id: str_in(u, "id").to_owned(),
                    name: str_in(u, "name").to_owned(),
                    color: color_of(str_in(u, "color")),
                    state,
                    at: None,
                    moved: Instant::now(),
                })
            })
            .collect();
        self.place_others();
        self.names_go(cx);
        cx.notify();
    }

    /// Their places again: the text they are in changed.
    pub(crate) fn place_others(&mut self) {
        if self.remote.is_empty() {
            return;
        }
        let states: Vec<Option<(Value, Value)>> = self
            .remote
            .iter()
            .map(|r| {
                let c = serde_json::from_str::<Value>(&r.state).ok()?.get("c")?.clone();
                let a = c.get("a").filter(|a| !a.is_null())?.clone();
                Some((a.clone(), c.get("h").filter(|h| !h.is_null()).cloned().unwrap_or(a)))
            })
            .collect();
        let found = self
            .lib
            .with_doc(&self.id, |d| states.iter().map(|s| s.as_ref().and_then(|(a, h)| Some((d.abs_pos(a)?, d.abs_pos(h)?)))).collect::<Vec<_>>())
            .unwrap_or_default();
        let place = |(id, at): (String, usize)| self.index.get(&id).map(|b| Pos { b: *b, at: at.min(len16(&self.blocks[*b].text)) });
        let at: Vec<_> = found.into_iter().map(|f| f.and_then(|(a, h)| Some((place(a)?, place(h)?)))).collect();
        for (r, at) in self.remote.iter_mut().zip(at) {
            r.at = at.map(|(a, h)| self.blocks.get(h.b).map_or((a, h), |_| tidy(&self.blocks, a, h)));
        }
    }

    /// Draws once more when the newest name's time is up.
    fn names_go(&mut self, cx: &mut Context<Self>) {
        let Some(left) = self.remote.iter().filter(|r| r.just_moved()).map(|r| NAME_FOR - r.moved.elapsed()).min() else {
            self.names = None;
            return;
        };
        self.names = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left + Duration::from_millis(30)).await;
            let _ = this.update(cx, |ed, cx| {
                cx.notify();
                ed.names_go(cx);
            });
        }));
    }

    /// Goes to where somebody is and says their name.
    pub(crate) fn show_person(&mut self, person: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.remote.iter_mut().filter(|r| r.id == person && r.at.is_some()).max_by_key(|r| r.moved) else { return };
        r.moved = Instant::now();
        let at = r.at.map_or_else(Pos::default, |(_, h)| h);
        self.glide_to(at.b.min(self.blocks.len() - 1), window, cx);
        self.names_go(cx);
        cx.notify();
    }

    /// The start of the line somebody is in; None while that isn't known. What is hidden stays hidden.
    pub(crate) fn words_at(&self, person: &str) -> Option<String> {
        let (_, h) = self.remote.iter().find(|r| r.id == person && r.at.is_some())?.at?;
        let b = self.blocks.get(h.b)?;
        let veiled = orbiterm_notes::markdown::unlink(&orbiterm_notes::secrets::veil_of(&b.text, &b.hide, &b.show));
        let words = veiled.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(if words.chars().count() > 34 { format!("{}…", words.chars().take(34).collect::<String>().trim_end()) } else { words })
    }

    /// The pointer near somebody's caret or bar brings their name back; on an AI's bar, its name.
    pub(crate) fn others_hover(&mut self, over: bool, x: f32, y: f32, cx: &mut Context<Self>) {
        let near = |(rx, top, end, bar): &(f32, f32, f32, bool)| y >= top - 6.0 * self.unit && y <= *end && (if *bar { x <= (14.0 - self.pad.3) * self.unit } else { (x - rx).abs() <= 6.0 * self.unit });
        let tag = self.other_tag.filter(|t| over && t.contains(&self.on_window(x, y))).and(self.other_on);
        let on = if over { self.others_at.iter().find(|(_, r)| near(r)).map(|(c, _)| *c).or(tag) } else { None };
        if on != self.other_on {
            self.other_on = on;
            cx.notify();
        }
    }

    /// Which blocks an AI changed; None when that was kept, undone or is old.
    pub fn set_marks(&mut self, marks: Option<AiMarks>, cx: &mut Context<Self>) {
        let same = match (&self.marks, &marks) {
            (None, None) => true,
            (Some(a), Some(b)) => a.ids == b.ids && a.soon == b.soon && a.label == b.label,
            _ => false,
        };
        if !same {
            self.marks = marks;
            cx.notify();
        }
    }

    /// My own place, for the others: `{ b, a, h }`; None while I'm not in the note.
    pub fn cursor_state(&self, window: &Window) -> Option<Value> {
        if !self.focus.is_focused(window) || self.waiting {
            return None;
        }
        let (a, h) = (self.anchor.unwrap_or(self.caret), self.caret);
        let (ida, idh) = (&self.blocks.get(a.b)?.id, &self.blocks.get(h.b)?.id);
        self.lib.with_doc(&self.id, |d| Some(json!({ "b": ida, "a": d.rel_pos(ida, a.at, false)?, "h": d.rel_pos(idh, h.at, false)? })))?
    }
}

/// A drag that ends at the very start of a block marks nothing in it: the selection ends with the block before.
fn tidy(blocks: &[orbiterm_notes::document::Block], a: Pos, h: Pos) -> (Pos, Pos) {
    let z = a.max(h);
    let s = a.min(h);
    if z.at != 0 || z.b == s.b {
        return (a, h);
    }
    let Some(b) = (s.b..z.b).rev().find(|i| blocks[*i].has_text()) else { return (a, h) };
    let end = Pos { b, at: len16(&blocks[b].text) };
    if z == h { (a, end) } else { (end, h) }
}

pub fn color_of(hex: &str) -> Hsla {
    let n = hex.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok());
    rgb(n.unwrap_or(0xff8a3d)).into()
}
