//! Reading the notes at the start and when another copy saved them, and saving them.
use super::*;

/// `Open::kept` of a document that isn't in its file at all.
pub(super) const NEVER: u64 = u64::MAX;

/// When the saver has something to do.
#[derive(Default)]
pub(super) struct Due {
    pub(super) at: Option<Instant>,
    /// The first change not saved yet: a note written on without a pause is kept all the same.
    pub(super) since: Option<Instant>,
    pub(super) fails: u32,
    pub(super) stop: bool,
}

#[derive(Default)]
pub(super) struct Wake {
    pub(super) due: Mutex<Due>,
    pub(super) ring: Condvar,
}

impl Wake {
    pub(super) fn save_in(&self, wait: Duration) {
        let mut d = self.due.lock();
        let now = Instant::now();
        let last = *d.since.get_or_insert(now) + SAVE_AT_LAST;
        d.at = Some((now + wait).min(last.max(now)));
        drop(d);
        self.ring.notify_all();
    }
}

pub(super) const SAVE_AFTER: Duration = Duration::from_millis(400);

pub(super) const SAVE_AT_LAST: Duration = Duration::from_secs(5);

/// The saver: sleeps until a save is due (nothing wakes it at rest), then keeps the notes.
pub(super) fn saver(weak: &Weak<Library>, wake: &Wake) {
    let mut d = wake.due.lock();
    loop {
        if d.stop {
            return;
        }
        match d.at {
            None => wake.ring.wait(&mut d),
            Some(at) if at > Instant::now() => {
                wake.ring.wait_until(&mut d, at);
            }
            Some(_) => {
                (d.at, d.since) = (None, None);
                drop(d);
                let Some(lib) = weak.upgrade() else { return };
                lib.save_now();
                drop(lib);
                d = wake.due.lock();
            }
        }
    }
}

impl Library {
    /// The notes read in (`loadAll`): each cleaned, v4 when the folder is backed up, every note with a name, in its order.
    pub(super) fn load_all(&self, pad: Option<Pad>) {
        let mut st = self.st.lock();
        let mut changed = false;
        let mut list: Vec<Note> = vec![];
        let (mut ordered, mut pinned, mut current) = (true, None, None);
        if let Some(p) = &pad {
            ordered = p.ordered;
            pinned = p.pinned.clone();
            current = p.current.clone();
            st.backed_up = p.backed_up;
            list = p.notes.iter().filter(|n| n.get("id").is_some_and(Value::is_string)).map(keep_note).collect();
            for (n, raw) in list.iter().zip(p.notes.iter().filter(|n| n.get("id").is_some_and(Value::is_string))) {
                if n != raw {
                    st.cleaned.insert(id_of(n).to_owned(), n.clone());
                }
            }
        }
        for n in &list {
            let had: HashSet<String> = note::blocks_in(n).iter().filter_map(|b| b.get("id").and_then(Value::as_str).filter(|s| crate::util::valid_id(s)).map(str::to_owned)).collect();
            st.orig_ids.insert(id_of(n).to_owned(), had);
        }
        if st.backed_up {
            for n in &mut list {
                changed = migrate(n) || changed;
            }
        }
        // Every note keeps a noteN name for when it has no heading: one without gets one in the order the notes were made.
        let is_n = |s: &str| s.strip_prefix("note").is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
        let mut unnamed = 0;
        for n in &mut list {
            if note::version_of(n) <= VERSION && !n.get("name").and_then(Value::as_str).is_some_and(is_n) {
                n.insert("name".into(), "".into());
                unnamed += 1;
            }
        }
        let mut by_made: Vec<usize> = (0..list.len()).collect();
        by_made.sort_by(|a, b| note::created_of(&list[*a]).partial_cmp(&note::created_of(&list[*b])).unwrap_or(std::cmp::Ordering::Equal));
        for i in by_made {
            if list[i].get("name").and_then(Value::as_str) == Some("") {
                let name = next_name(&list);
                list[i].insert("name".into(), name.into());
            }
        }
        for n in &list {
            if let Some(c) = st.cleaned.get_mut(id_of(n)) {
                *c = n.clone();
            }
        }
        // Notes from before the order was the user's keep the one they showed in: the last changed first.
        if !ordered {
            list.sort_by(|a, b| {
                let ka = if note::at_of(a) != 0.0 { note::at_of(a) } else { note::created_of(a) };
                let kb = if note::at_of(b) != 0.0 { note::at_of(b) } else { note::created_of(b) };
                kb.partial_cmp(&ka).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        if list.is_empty() {
            list.push(blank("note1"));
        }
        let pick = |want: &Option<String>| want.as_ref().and_then(|w| list.iter().find(|n| id_of(n) == w)).map(|n| id_of(n).to_owned());
        st.pinned = pick(&pinned).or_else(|| pick(&current)).unwrap_or_else(|| id_of(&list[0]).to_owned());
        st.current = st.pinned.clone();
        st.notes = list;
        st.dirty = pad.is_some() && (unnamed > 0 || changed || !ordered) && !self.store.read_only();
        if st.dirty {
            self.wake.save_in(Duration::ZERO);
        }
    }

    /// Something changed: kept after a short pause.
    pub(super) fn touch(&self, st: &mut State) {
        st.dirty = true;
        self.wake.save_in(SAVE_AFTER);
    }

    pub(super) fn pad(st: &State) -> Pad {
        let all4 = st.notes.iter().all(|n| note::version_of(n) >= VERSION);
        let notes = st
            .notes
            .iter()
            .map(|n| {
                let mut n = n.clone();
                let blocks = Self::blocks_of_in(st, &n);
                n.insert("blocks".into(), Value::Array(blocks));
                n
            })
            .collect();
        Pad { v: if all4 { VERSION } else { 3 }, ordered: true, pinned: Some(st.pinned.clone()), current: Some(st.current.clone()), backed_up: st.backed_up, notes }
    }

    /// A note's blocks as they are now: from its live document when it has one. A note that isn't v4 yet is written without
    /// the ids made for the page: only those its file had stay.
    pub(super) fn blocks_of_in(st: &State, n: &Note) -> Vec<Value> {
        let id = id_of(n);
        let list = match st.docs.get(id).filter(|o| !o.doc.waiting()) {
            Some(o) if o.doc.changes() == o.taken => o.bound.clone(),
            Some(o) => o.doc.to_plain(),
            None => note::blocks_in(n),
        };
        if note::version_of(n) >= VERSION {
            return list;
        }
        let had = st.orig_ids.get(id);
        list.into_iter()
            .map(|b| match b {
                Value::Object(mut o) => {
                    if !o.get("id").and_then(Value::as_str).is_some_and(|i| had.is_some_and(|h| h.contains(i))) {
                        o.remove("id");
                    }
                    Value::Object(o)
                }
                other => other,
            })
            .collect()
    }

    /// The live documents' blocks written into their notes, and the time those changed (a note only looked at keeps its own).
    pub(super) fn pull(st: &mut State) {
        let State { docs, notes, dirty, .. } = st;
        for (id, o) in docs.iter_mut().filter(|(_, o)| o.doc.changes() != o.taken && !o.doc.waiting()) {
            o.taken = o.doc.changes();
            let plain = o.doc.to_plain();
            o.files.extend(files_of(&plain));
            if plain == o.bound {
                continue;
            }
            if let Some(n) = notes.iter_mut().find(|n| id_of(n) == id) {
                n.insert("blocks".into(), Value::Array(plain.clone()));
                n.insert("at".into(), (orbiterm_base::now_ms() as i64).into());
                *dirty = true;
            }
            o.bound = plain;
        }
    }

    /// Everything kept now. False when it could not be (the reason is in `unsaved()`; it is tried again by itself).
    pub fn save_now(&self) -> bool {
        let _one = self.saving.lock();
        if self.store.read_only() {
            return self.not_kept();
        }
        let mut st = self.st.lock();
        Self::pull(&mut st);
        let told = self.take_outside(&mut st);
        let mut docs: Vec<(String, Vec<u8>, u64)> = st.docs.iter().filter(|(_, o)| o.unkept()).map(|(id, o)| (id.clone(), o.doc.encode_state(), o.doc.changes())).collect();
        // (They stay in `closed` until they are written: opened meanwhile, a note is read from there.)
        docs.extend(st.closed.iter().map(|(id, state)| (id.clone(), state.clone(), 0)));
        if !st.dirty && docs.is_empty() {
            drop(st);
            self.tell_all(told);
            return true;
        }
        st.dirty = false;
        let pad = Self::pad(&st);
        let mut held: HashSet<String> = st.docs.values().flat_map(|o| o.files.iter().cloned()).collect();
        if let Some(g) = st.gone.as_ref().filter(|g| g.at.elapsed() <= UNDO) {
            held.extend(files_of(&note::blocks_in(&g.note)));
        }
        drop(st);
        {
            let mut d = self.wake.due.lock();
            (d.at, d.since) = (None, None);
        }
        self.tell_all(told);
        // The documents first: a shared note is read from its document, so its blocks are never newer than that.
        let mut failed = None;
        for (id, state, n) in docs {
            match self.store.save_y(&id, Some(&state)) {
                Ok(()) => {
                    let mut st = self.st.lock();
                    if n == 0 {
                        if st.closed.get(&id) == Some(&state) {
                            st.closed.remove(&id);
                        }
                    } else if let Some(o) = st.docs.get_mut(&id) {
                        o.kept = n;
                    }
                }
                Err(e) => failed = Some(e),
            }
        }
        let theirs = match self.store.save(&pad, &held) {
            Ok(t) => t,
            Err(e) => {
                failed = Some(e);
                vec![]
            }
        };
        let ok = failed.is_none();
        let mut st = self.st.lock();
        st.unsaved = failed.map_or_else(String::new, |e| e.to_string());
        if ok {
            st.cleaned.clear();
        } else {
            st.dirty = true;
        }
        // What another app had written in the place of one of these: a note of its own, right after it.
        let more = !theirs.is_empty();
        for n in theirs {
            Self::adopt(&mut st, n, 1);
        }
        drop(st);
        {
            let mut d = self.wake.due.lock();
            d.fails = if ok { 0 } else { d.fails + 1 };
            if !ok {
                let again = Instant::now() + Duration::from_secs(5 << (d.fails - 1).min(4));
                d.at = Some(d.at.map_or(again, |a| a.max(again)));
            }
        }
        self.wake.ring.notify_all();
        if more {
            self.tell(Event::Board);
        }
        self.tell(Event::Saved(ok));
        ok
    }

    /// A store opened to read only: nothing is written and nothing is tried again.
    pub(super) fn not_kept(&self) -> bool {
        let mut st = self.st.lock();
        Self::pull(&mut st);
        if !std::mem::take(&mut st.dirty) {
            return true;
        }
        st.unsaved = StoreError::ReadOnly.to_string();
        drop(st);
        let mut d = self.wake.due.lock();
        (d.at, d.since) = (None, None);
        drop(d);
        self.tell(Event::Saved(false));
        false
    }

    /// A note put in, never under the id of one that is here (each has one file): it gets an id of its own then.
    pub(super) fn adopt(st: &mut State, mut n: Note, at: usize) {
        if Self::index(st, id_of(&n)).is_some() {
            n.insert("id".into(), crate::util::new_id().into());
        }
        let had = note::blocks_in(&n).iter().filter_map(|b| b.get("id").and_then(Value::as_str).map(str::to_owned)).collect();
        st.orig_ids.insert(id_of(&n).to_owned(), had);
        let at = at.min(st.notes.len());
        st.notes.insert(at, n);
    }

    /// Whether the note has something of this app's its file doesn't.
    pub(super) fn changed_here(&self, st: &State, i: usize) -> bool {
        let mut n = st.notes[i].clone();
        let blocks = Self::blocks_of_in(st, &n);
        n.insert("blocks".into(), Value::Array(blocks));
        !self.store.is_kept(id_of(&n), &n) && st.cleaned.get(id_of(&n)) != Some(&n)
    }

    /// Another app on the same folder (the installed one beside this): the notes it changed, made and deleted since are taken in. One
    /// changed on both sides stays as it is here; the save keeps the other's as a note of its own.
    pub(super) fn take_outside(&self, st: &mut State) -> Vec<Event> {
        let mut told = vec![];
        let out = match self.store.look() {
            Ok(o) => o,
            Err(e) => {
                tracing::warn!("notes: the folder can't be looked at: {e}");
                return told;
            }
        };
        for t in out.notes {
            let mut n = keep_note(&t.note);
            if st.backed_up {
                migrate(&mut n);
            }
            let id = id_of(&n).to_owned();
            match Self::index(st, &id) {
                Some(i) if self.changed_here(st, i) => continue,
                Some(i) => {
                    if let Some(o) = st.docs.get_mut(&id).filter(|o| !o.doc.shared) {
                        let next = crate::document::live_of(&note::blocks_in(&n));
                        o.doc.as_origin(origin::REMOTE, "", |d| d.follow(&next));
                        o.bound = o.doc.to_plain();
                        o.taken = o.doc.changes();
                    }
                    st.notes[i] = n;
                    told.push(Event::Changed { id });
                }
                None => {
                    Self::adopt(st, n, 0);
                    told.push(Event::Board);
                }
            }
            self.store.taken(t);
        }
        for id in out.gone {
            if let Some(i) = Self::index(st, &id).filter(|i| !self.changed_here(st, *i)) {
                Self::take_out(st, i);
                self.store.let_go(&id);
                told.push(Event::Board);
            }
        }
        if told.iter().any(|e| matches!(e, Event::Board | Event::Changed { .. })) {
            told.retain(|e| !matches!(e, Event::Board));
            told.push(Event::Board);
        }
        told
    }
}
