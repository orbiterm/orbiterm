//! The AIs' side: reading, writing, pinning and undoing, each checked and each with its mark.
use super::*;

/// What an AI last did to a note (the strip's Undo).
#[derive(Debug, Clone, Default)]
pub struct AiRecord {
    pub id: String,
    pub by: String,
    pub at: f64,
    /// "" for a change of the text, "create" or "pin".
    pub kind: String,
    pub before: Vec<Value>,
    pub after: String,
    pub steps: i64,
    pub ids: Vec<String>,
    pub fresh: Vec<String>,
    pub sum: String,
    pub prev: Option<String>,
}

/// An error the AI's tools answer with: a code the page gave, and the words.
#[derive(Debug, Clone)]
pub struct AgentError {
    pub code: String,
    pub message: String,
    pub version: Option<String>,
}

impl AgentError {
    pub(super) fn new(code: &str, message: &str) -> Self {
        Self { code: code.into(), message: message.into(), version: None }
    }

    /// A shared note nobody has open that couldn't be reached.
    pub(super) fn shared_busy() -> Self {
        Self::new("busy", "This is a shared note and could not be reached right now (no connection?). Try again in a moment.")
    }

    pub(super) fn with_version(mut self, v: &str) -> Self {
        self.version = Some(v.to_owned());
        self
    }
}

pub type AgentResult<T> = std::result::Result<T, AgentError>;

pub(super) fn gone_error() -> AgentError {
    AgentError::new("not_found", "No note has this id. List the notes again.")
}

/// A note, where it is (what the AI's list says before the app adds windows and sessions).
#[derive(Debug, Clone)]
pub struct AgentRow {
    pub id: String,
    pub title: String,
    pub created: f64,
    pub changed: f64,
    pub version: String,
    pub chars: usize,
    pub preview: String,
    pub pinned_to_dashboard: bool,
    pub shared: Option<Vec<String>>,
    pub in_window: bool,
    pub session: Option<String>,
    pub session_label: Option<String>,
    pub project: Option<(String, String)>,
    pub order: usize,
}

pub struct AgentNote {
    pub id: String,
    pub title: String,
    pub version: String,
    pub changed: f64,
    pub chars: usize,
    pub markdown: String,
}

pub struct Applied {
    pub op: String,
    pub version: String,
    pub title: String,
    pub saved: bool,
}

/// What an AI's change touched: the blocks that are new, or whose text, kind or tick differ (their ids), and how many.
pub(super) fn changed_ids(before: &[Value], after: &[Value]) -> (Vec<String>, Vec<String>, usize, usize, usize) {
    let sig = |b: &Value| {
        format!(
            "{}|{}|{}|{}",
            b.get("type").and_then(Value::as_str).unwrap_or(""),
            b.get("text").and_then(Value::as_str).unwrap_or(""),
            u8::from(b.get("checked").and_then(Value::as_bool).unwrap_or(false)),
            b.get("indent").and_then(Value::as_u64).unwrap_or(0)
        )
    };
    let was: HashMap<&str, String> = before.iter().filter_map(|b| Some((b.get("id")?.as_str()?, sig(b)))).collect();
    let (mut ids, mut fresh, mut added, mut changed, mut todos) = (vec![], vec![], 0, 0, 0);
    for b in after {
        let text = b.get("text").and_then(Value::as_str).unwrap_or("");
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("");
        if text.is_empty() && kind == "p" {
            continue;
        }
        let Some(id) = b.get("id").and_then(Value::as_str) else { continue };
        match was.get(id) {
            None => {
                added += 1;
                ids.push(id.to_owned());
                fresh.push(id.to_owned());
                if kind == "todo" {
                    todos += 1;
                }
            }
            Some(s) if *s != sig(b) => {
                changed += 1;
                ids.push(id.to_owned());
            }
            _ => {}
        }
    }
    (ids, fresh, added, changed, todos)
}

/// What the strip says an AI did, in the user's words (the same catalog keys as the page).
pub(super) fn change_text(op: &str, added: usize, changed: usize, todos: usize) -> String {
    use orbiterm_base::tp;
    if op == "write" {
        return orbiterm_base::t("notes.ai.sum.rewrote");
    }
    let (a, c) = (added.to_string(), changed.to_string());
    if added > 0 && changed == 0 {
        return if todos == added { tp("notes.ai.sum.addedTodo", &[("count", &a)]) } else { tp("notes.ai.sum.addedLine", &[("count", &a)]) };
    }
    if changed > 0 && added == 0 {
        return tp("notes.ai.sum.changed", &[("count", &c)]);
    }
    if added > 0 {
        return tp("notes.ai.sum.both", &[("added", &a), ("count", &c)]);
    }
    orbiterm_base::t("notes.ai.sum.none")
}

impl From<StoreError> for AgentError {
    fn from(e: StoreError) -> Self {
        AgentError::new("save_failed", &e.to_string())
    }
}

impl Library {
    /// The AI change the user can still be told of ("Claude Code edited …"): the newest one whose note is still there.
    pub fn last_ai_note(&self) -> Option<AiRecord> {
        let st = self.st.lock();
        st.ai_log.iter().rev().find(|a| Self::index(&st, &a.id).is_some()).cloned()
    }

    pub(super) fn ai_text(blocks: &[Value]) -> (String, String, String) {
        // (the Markdown, with a stand-in for each masked letter, as an AI reads it)
        let specs: Vec<Block> = blocks.iter().filter_map(|b| crate::document::spec_of(b, "")).collect();
        let plain = to_text(&specs, 0);
        let holed: Vec<Block> = specs
            .iter()
            .map(|b| {
                let mut b = b.clone();
                if b.has_text() {
                    b.text = crate::secrets::holes(&b.text, &b.hide, &b.show);
                }
                b
            })
            .collect();
        let holed_md = to_text(&holed, 0);
        let for_ai = crate::secrets::for_ai(&holed_md);
        (plain, holed_md, for_ai)
    }

    /// Every note, where it is, never its text (`agent_read` has that). A hidden note isn't here at all.
    pub fn agent_list(&self) -> Vec<AgentRow> {
        let st = self.st.lock();
        st.notes
            .iter()
            .enumerate()
            .filter(|(_, n)| !ai_off(n))
            .map(|(i, n)| {
                let blocks = Self::blocks_of_in(&st, n);
                let (md, _, shown) = Self::ai_text(&blocks);
                let preview = if len16(&shown) > 160 {
                    let cut = crate::util::slice16(&shown, 0, 160);
                    cut.trim_end_matches(|c: char| !c.is_whitespace()).to_owned()
                } else {
                    shown
                };
                let id = id_of(n).to_owned();
                AgentRow {
                    title: note::name_of(n, &blocks),
                    order: i + 1,
                    created: note::created_of(n),
                    changed: note::at_of(n),
                    version: hash_of(&md),
                    chars: len16(&md),
                    preview,
                    pinned_to_dashboard: id == st.pinned,
                    shared: n.get("shared").map(|s| s.get("members").and_then(Value::as_array).map(|m| m.iter().filter_map(|x| x.get("name").and_then(Value::as_str).map(str::to_owned)).collect()).unwrap_or_default()),
                    in_window: st.out.contains(&id),
                    session: n.get("session").and_then(Value::as_str).map(str::to_owned),
                    session_label: n.get("sessionLabel").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned),
                    project: note::project_of(n.get("project")).map(|p| (p["dir"].as_str().unwrap_or("").to_owned(), p["name"].as_str().unwrap_or("").to_owned())),
                    id,
                }
            })
            .collect()
    }

    pub fn agent_read(&self, id: &str) -> AgentResult<AgentNote> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id).filter(|n| !ai_off(n)).ok_or_else(|| AgentError::new("not_found", ""))?;
        let blocks = Self::blocks_of_in(&st, n);
        let (md, _, shown) = Self::ai_text(&blocks);
        Ok(AgentNote { id: id.to_owned(), title: note::name_of(n, &blocks), version: hash_of(&md), changed: note::at_of(n), chars: len16(&md), markdown: shown })
    }

    /// The Markdown of a note with each masked letter a stand-in, and the plain one (the tools check what they write against it).
    pub fn agent_texts(&self, id: &str) -> Option<(String, String)> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id).filter(|n| !ai_off(n))?;
        let (md, holed, _) = Self::ai_text(&Self::blocks_of_in(&st, n));
        Some((md, holed))
    }

    /// A pause in the user's typing, waited for up to 10 s: false while they still type.
    pub fn pause(&self) -> bool {
        let mut waited = 0;
        while Self::typing(&self.st.lock()) {
            if waited >= 10_000 {
                return false;
            }
            std::thread::sleep(Duration::from_millis(200));
            waited += 200;
        }
        true
    }

    /// An AI's change: `req` is { id, op: append | edit | write, text, old, new, version, by }.
    #[allow(clippy::too_many_arguments)]
    pub fn agent_apply(&self, id: &str, op: &str, text: &str, old: &str, new: &str, version: &str, by: &str) -> AgentResult<Applied> {
        let bad = |m: &str| AgentError::new("bad_request", m);
        if !["append", "edit", "write"].contains(&op) {
            return Err(bad("Unknown operation."));
        }
        let shared = {
            let st = self.st.lock();
            st.notes.iter().find(|n| id_of(n) == id && !ai_off(n)).ok_or_else(gone_error)?.contains_key("shared")
        };
        // A shared note is written through its live document, so the others get the change; one nobody has open here is opened for
        // the moment.
        if shared && !self.on_screen(id) {
            return self.visited(id, || self.apply_checked(id, op, text, old, new, version, by));
        }
        // An addition goes in at once. Anything that rewrites waits for a pause in typing.
        if op != "append" && Self::typing(&self.st.lock()) {
            // The note shows an AI at work first, then what it waits to change.
            self.announce(Event::AiHere { id: id.to_owned(), by: by.to_owned(), state: "writing".into(), key: String::new(), label: String::new(), ttl: 30, blocks: Vec::new() });
            let blocks = Self::targets(&self.st.lock(), id, op, old);
            self.announce(Event::AiHere { id: id.to_owned(), by: by.to_owned(), state: "waiting".into(), key: String::new(), label: String::new(), ttl: 10, blocks });
        }
        if op != "append" && !self.pause() {
            return Err(AgentError::new("busy", "The user is typing in this note right now. Try again in a few seconds."));
        }
        self.apply_checked(id, op, text, old, new, version, by)
    }

    /// The blocks an AI's change is about to touch: an edit's are the ones that hold its `old` text, a rewrite's are all.
    fn targets(st: &State, id: &str, op: &str, old: &str) -> Vec<String> {
        let Some(n) = Self::index(st, id).map(|i| &st.notes[i]) else { return Vec::new() };
        Self::blocks_of_in(st, n)
            .iter()
            .filter(|b| b.get("type").is_some_and(Value::is_string))
            .filter(|b| op != "edit" || !old.is_empty() && b.get("text").and_then(Value::as_str).is_some_and(|t| t.contains(old)))
            .filter_map(|b| b.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect()
    }

    /// Runs `f` with the shared note's document open and level with the server's.
    pub(super) fn visited<T>(&self, id: &str, f: impl Fn() -> AgentResult<T>) -> AgentResult<T> {
        let live = self.live.lock().as_ref().and_then(Weak::upgrade).ok_or_else(AgentError::shared_busy)?;
        let mut r = Err(AgentError::shared_busy());
        live.visit(id, &mut || r = f());
        r
    }

    /// The change itself, on the note's blocks as they are now.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_checked(&self, id: &str, op: &str, text: &str, old: &str, new: &str, version: &str, by: &str) -> AgentResult<Applied> {
        let bad = |m: &str| AgentError::new("bad_request", m);
        let mut st = self.st.lock();
        // The user may have hidden (or deleted) it while this waited.
        let Some(i) = Self::index(&st, id).filter(|i| !ai_off(&st.notes[*i])) else { return Err(gone_error()) };
        if st.docs.get(id).is_some_and(|o| o.doc.waiting()) {
            return Err(AgentError::shared_busy());
        }
        let have = Self::blocks_of_in(&st, &st.notes[i]);
        let (md, holed, _) = Self::ai_text(&have);
        let ver = hash_of(&md);
        let base: Vec<Block> = crate::document::live_of(&have);
        let next: Vec<Block> = match op {
            "append" => {
                if text.trim().is_empty() {
                    return Err(bad("Nothing to add."));
                }
                let add = from_text(text);
                let empty = base.len() == 1 && base[0].kind == "p" && base[0].text.is_empty();
                let mut v = if empty { vec![] } else { base };
                v.extend(add);
                v
            }
            "edit" => {
                if old.is_empty() {
                    return Err(bad("old_text is empty."));
                }
                let count = md.matches(old).count();
                if count == 0 {
                    return Err(AgentError::new("text_not_found", "That text is not in the note (it may have changed). Read the note again.").with_version(&ver));
                }
                if count > 1 {
                    return Err(AgentError::new("ambiguous", &format!("That text is in the note {count} times. Give a longer piece that is there once.")).with_version(&ver));
                }
                if crate::secrets::edit_hits_mask(&md, &holed, old) {
                    return Err(AgentError::new("masked", "That part of the note is on a line with a masked secret (‹•••›): it can't be edited from here. The user can change it in Orbiterm.").with_version(&ver));
                }
                // In one block's own text: that block alone changes. Else the Markdown is changed and read back into blocks.
                let hit: Vec<usize> = base.iter().enumerate().filter(|(_, b)| b.has_text() && b.text.contains(old)).map(|(i, _)| i).collect();
                if hit.len() == 1 && base[hit[0]].text.matches(old).count() == 1 && (!new.contains('\n') || matches!(base[hit[0]].kind.as_str(), "code" | "p")) {
                    let mut v = base;
                    v[hit[0]].text = v[hit[0]].text.replacen(old, new, 1);
                    v
                } else {
                    from_text(&md.replacen(old, new, 1))
                }
            }
            _ => {
                // A whole rewrite would drop what the AI only saw as masked (a found secret, or text hidden by hand).
                if holed != md {
                    return Err(bad("This note holds masked secrets: rewriting it whole would destroy them. Use note_edit or note_append."));
                }
                if !md.trim().is_empty() && version.is_empty() {
                    return Err(bad("version is required to rewrite a note: read it first and pass its version."));
                }
                if !version.is_empty() && version != ver {
                    return Err(AgentError::new("changed", "The note changed since you read it. Read it again.").with_version(&ver));
                }
                from_text(text)
            }
        };
        if len16(&to_text(&next, 0)) > 400_000 {
            return Err(bad("The note would be too long."));
        }
        Ok(self.commit_ai(&mut st, i, next, by, have, op))
    }

    /// The blocks of a note made `next` as one step of AI, by the fewest changes to its document (one nobody has open is made a
    /// document for the moment, so the ids of the blocks that stay are the same).
    pub(super) fn set_blocks(st: &mut State, i: usize, next: &[Block], by: &str) {
        let id = id_of(&st.notes[i]).to_owned();
        let write = |doc: &mut NoteDoc| {
            doc.stop_capturing();
            doc.as_origin(origin::AI, by, |d| d.replace_all(next));
            doc.stop_capturing();
            doc.to_plain()
        };
        let plain = match st.docs.get_mut(&id) {
            Some(o) => {
                o.bound = write(&mut o.doc);
                o.taken = o.doc.changes();
                o.files.extend(files_of(&o.bound));
                o.bound.clone()
            }
            None => write(&mut NoteDoc::new(crate::document::live_of(&note::blocks_in(&st.notes[i])))),
        };
        st.notes[i].insert("blocks".into(), Value::Array(plain));
        st.notes[i].insert("at".into(), (orbiterm_base::now_ms() as i64).into());
    }

    pub(super) fn log_ai(st: &mut State, rec: AiRecord) {
        st.last_ai = Some(rec.clone());
        st.ai_log.push(rec);
        if st.ai_log.len() > 10 {
            st.ai_log.remove(0);
        }
    }

    pub(super) fn commit_ai(&self, st: &mut State, i: usize, next: Vec<Block>, by: &str, before: Vec<Value>, op: &str) -> Applied {
        let id = id_of(&st.notes[i]).to_owned();
        let keep = before;
        let steps_of = |st: &State| st.docs.get(&id).map_or(0, |o| o.doc.ai_undo_steps());
        let steps0 = steps_of(st);
        Self::set_blocks(st, i, &next, by);
        let now = Self::blocks_of_in(st, &st.notes[i]);
        let after = hash_of(&note::markdown_of(&now));
        let (c_ids, c_fresh, added, changed, todos) = changed_ids(&keep, &now);
        let steps = if steps_of(st) > steps0 { steps_of(st) as i64 } else { -1 };
        let by = crate::util::cut16(if by.is_empty() { "AI" } else { by }, 24);
        let rec = AiRecord { id: id.clone(), by, at: orbiterm_base::now_ms(), kind: String::new(), before: keep, after: after.clone(), steps, ids: c_ids, fresh: c_fresh, sum: change_text(op, added, changed, todos), prev: None };
        Self::log_ai(st, rec);
        self.touch(st);
        let title = note::name_of(&st.notes[i], &now);
        let saved = st.unsaved.is_empty();
        self.tell(Event::Changed { id });
        self.tell(Event::Board);
        Applied { op: op.to_owned(), version: after, title, saved }
    }

    /// The last AI change in a note while it is still as the AI left it (the strip's "Undo" and its words).
    pub fn ai_tag(&self, id: &str) -> Option<AiRecord> {
        let st = self.st.lock();
        let rec = st.last_ai.clone().filter(|a| a.id == id && orbiterm_base::now_ms() - a.at < 600_000.0)?;
        let blocks = Self::blocks_of(&st, id)?;
        (hash_of(&note::markdown_of(&blocks)) == rec.after).then_some(rec)
    }

    /// The last change an AI made to any note, whether or not the note still reads that way.
    pub fn last_ai(&self) -> Option<AiRecord> {
        self.st.lock().last_ai.clone()
    }

    /// The strip's Undo: takes back what the AI did, and nothing else.
    pub fn agent_undo(&self, id: &str) -> AgentResult<()> {
        let nothing = || AgentError::new("nothing_to_undo", "");
        let a = self.ai_tag(id).ok_or_else(nothing)?;
        let done = |st: &mut State| {
            st.last_ai = None;
            st.ai_log.retain(|x| !(x.id == a.id && x.at == a.at));
        };
        let mut st = self.st.lock();
        let i = Self::index(&st, id).ok_or_else(nothing)?;
        match a.kind.as_str() {
            "create" => {
                done(&mut st);
                drop(st);
                self.remove_note(id, false);
                return Ok(());
            }
            "pin" => {
                done(&mut st);
                if let Some(p) = a.prev.as_ref().filter(|p| Self::index(&st, p).is_some()) {
                    st.pinned = p.clone();
                    st.current = p.clone();
                }
                drop(st);
                self.board();
                return Ok(());
            }
            _ => {}
        }
        let shared = st.notes[i].contains_key("shared");
        let open = st.docs.get(id).is_some_and(|o| o.screen);
        drop(st);
        let undo = || {
            let mut st = self.st.lock();
            // Only while the note still reads as the AI left it: what others wrote since isn't taken away.
            let i = Self::index(&st, id).filter(|i| hash_of(&note::markdown_of(&Self::blocks_of_in(&st, &st.notes[*i]))) == a.after).ok_or_else(nothing)?;
            match st.docs.get_mut(id).filter(|o| a.steps > 0 && o.doc.ai_undo_steps() as i64 == a.steps) {
                Some(o) => {
                    o.doc.stop_capturing();
                    o.doc.ai_undo();
                    o.doc.stop_capturing();
                    Self::pull(&mut st);
                }
                None => Self::set_blocks(&mut st, i, &crate::document::live_of(&a.before), &a.by),
            }
            done(&mut st);
            self.touch(&mut st);
            Ok(())
        };
        if shared && !open { self.visited(id, undo)? } else { undo()? }
        self.tell(Event::Changed { id: id.to_owned() });
        self.tell(Event::Board);
        Ok(())
    }

    /// A note pinned to a terminal (its detached session's name) or let go (`session` ""). Another note held by this terminal
    /// lets go: a terminal has one note.
    pub fn agent_session(&self, id: &str, session: &str, label: &str) -> AgentResult<()> {
        let mut st = self.st.lock();
        let Some(i) = Self::index(&st, id).filter(|i| !ai_off(&st.notes[*i])) else { return Err(AgentError::new("not_found", "")) };
        if !session.is_empty() {
            for (j, o) in st.notes.iter_mut().enumerate() {
                if j != i && !ai_off(o) && o.get("session").and_then(Value::as_str) == Some(session) {
                    o.remove("session");
                    o.remove("sessionLabel");
                }
            }
            st.notes[i].insert("session".into(), session.into());
            st.notes[i].insert("sessionLabel".into(), crate::util::cut16(label, 60).into());
        } else {
            st.notes[i].remove("session");
            st.notes[i].remove("sessionLabel");
        }
        drop(st);
        self.board();
        Ok(())
    }

    /// A new note an AI made (title + Markdown), first on the board; it isn't opened or pinned.
    pub fn agent_create(&self, title: &str, text: &str, by: &str, project: Option<(&str, &str)>) -> AgentResult<(String, String, String, bool)> {
        let squeezed: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let title = squeezed.trim_start_matches('#').trim_start().trim();
        let title = crate::util::cut16(title, 80);
        if title.is_empty() {
            return Err(AgentError::new("bad_request", "Give a title: one line with words in it."));
        }
        if len16(text) > AI_MAX {
            return Err(AgentError::new("bad_request", &format!("The text is longer than {AI_MAX} characters.")));
        }
        let md = format!("# {title}\n\n{text}");
        let md = md.trim_end();
        let mut st = self.st.lock();
        let mut n = blank(&next_name(&st.notes));
        let blocks: Vec<Value> = from_text(md).iter().map(Block::plain).collect();
        n.insert("blocks".into(), Value::Array(blocks.clone()));
        n.insert("at".into(), (orbiterm_base::now_ms() as i64).into());
        if let Some((dir, name)) = project
            && let Some(p) = note::project_of(Some(&json!({ "dir": dir, "name": name }))) {
                n.insert("project".into(), p);
            }
        let id = id_of(&n).to_owned();
        let after = hash_of(&note::markdown_of(&blocks));
        let name = note::name_of(&n, &blocks);
        st.notes.insert(0, n);
        let rec = AiRecord { id: id.clone(), by: crate::util::cut16(by, 24), at: orbiterm_base::now_ms(), kind: "create".into(), after: after.clone(), ..Default::default() };
        Self::log_ai(&mut st, rec);
        st.dirty = true;
        drop(st);
        let saved = self.save_now();
        self.tell(Event::Board);
        Ok((id, name, after, saved))
    }

    /// Which note the dashboard's panel shows. `unpin` goes back to the board's first note (the panel always shows one).
    /// Returns (id, title, unchanged).
    pub fn agent_pin(&self, id: Option<&str>, unpin: bool, by: &str) -> AgentResult<(String, String, bool)> {
        if !self.pause() {
            return Err(AgentError::new("busy", ""));
        }
        let mut st = self.st.lock();
        let prev = Self::index(&st, &st.pinned).unwrap_or(0);
        let target = if unpin {
            st.notes.iter().position(|n| !ai_off(n))
        } else {
            match st.notes.iter().position(|n| Some(id_of(n)) == id) {
                Some(i) if !ai_off(&st.notes[i]) => Some(i),
                _ => return Err(gone_error()),
            }
        };
        // A note the user hid from AI stays pinned: pinning another one, as unpinning, would take it off the panel.
        if ai_off(&st.notes[prev]) {
            return Err(AgentError::new("locked", ""));
        }
        let title_of = |st: &State, i: usize| note::name_of(&st.notes[i], &Self::blocks_of_in(st, &st.notes[i]));
        let Some(t) = target.filter(|t| *t != prev) else { return Ok((id_of(&st.notes[prev]).to_owned(), title_of(&st, prev), true)) };
        let (nid, prev_id) = (id_of(&st.notes[t]).to_owned(), id_of(&st.notes[prev]).to_owned());
        st.pinned = nid.clone();
        st.current = nid.clone();
        let after = hash_of(&note::markdown_of(&Self::blocks_of_in(&st, &st.notes[t])));
        let rec = AiRecord { id: nid.clone(), by: crate::util::cut16(if by.is_empty() { "AI" } else { by }, 24), at: orbiterm_base::now_ms(), kind: "pin".into(), after, prev: Some(prev_id), ..Default::default() };
        Self::log_ai(&mut st, rec);
        let title = title_of(&st, t);
        drop(st);
        self.board();
        Ok((nid, title, false))
    }

    /// The note's title for a window call (a hidden note is not found).
    pub fn agent_window(&self, id: &str) -> AgentResult<String> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id).filter(|n| !ai_off(n)).ok_or_else(|| AgentError::new("not_found", ""))?;
        Ok(note::name_of(n, &Self::blocks_of_in(&st, n)))
    }

    /// Whether a hidden-from-AI flag is on in the notes held now (the store's own copy is asked by the tools as well).
    pub fn is_ai_hidden(&self, id: &str) -> bool {
        self.st.lock().notes.iter().any(|n| id_of(n) == id && ai_off(n))
    }
}
