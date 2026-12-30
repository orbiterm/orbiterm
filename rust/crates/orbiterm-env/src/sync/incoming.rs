//! The server's changes into a file's lines, name by name.
use super::*;

/// One file while a pass goes through it.
pub(super) struct Merge<'a, 'h> {
    pub(super) path: &'a str,
    pub(super) initial: Option<&'a EnvInitial>,
    pub(super) allow_danger: &'a HashSet<String>,
    pub(super) memo: &'a Memo<'h>,
    pub(super) state: &'a mut BTreeMap<String, EnvVarState>,
    /// The line that stands for each name now.
    pub(super) eff: Eff,
    pub(super) lines: Vec<Line>,
    /// Names whose lines go when the pass ends (taking them out at once would move the index of every line after them).
    pub(super) removed: HashSet<String>,
    pub(super) edited: bool,
    /// The last value that didn't go in can't be written as a line at all.
    pub(super) unwritable: bool,
}

impl Merge<'_, '_> {
    /// Finds again which line stands for each name.
    pub(super) fn look(&mut self) {
        let synced: HashMap<String, String> = self.state.iter().filter(|(_, v)| !v.h.is_empty()).map(|(k, v)| (k.clone(), v.h.clone())).collect();
        self.eff = effective(&self.lines, Some(&synced), Some(self.memo));
    }

    pub(super) fn flush_removed(&mut self) {
        if self.removed.is_empty() {
            return;
        }
        let removed = std::mem::take(&mut self.removed);
        self.lines.retain(|l| !(l.kind == LineKind::Pair && removed.contains(&l.key)));
        self.look();
    }

    /// Sets a line to the server's value, then looks at the file again: it must be that line that stands for the name now (a
    /// switched-off line with another enabled one before it would hand the name that other value). A line that is commented out is
    /// never rewritten into a live one: the comment stays and a new line follows.
    fn apply(&mut self, idx: usize, value: &str, enabled: bool, name: &str) -> bool {
        self.unwritable = false;
        let mut target = idx;
        let mut added = false;
        let backup = self.lines[idx].clone();
        if enabled && !self.lines[idx].enabled {
            let mut l = Line::pair(name);
            if !files::set_value(&mut l, value, true) {
                self.unwritable = true;
                return false;
            }
            self.lines.push(l);
            target = self.lines.len() - 1;
            added = true;
        } else if !files::set_value(&mut self.lines[idx], value, enabled) {
            self.unwritable = true;
            return false;
        }
        let h = self.memo.h(value);
        if let Some(x) = effective_one(&self.lines, name, Some(&h), self.memo)
            && x.index == target && !x.ambiguous && same(Some(&x.value), Some(value)) && x.enabled == enabled {
                self.eff.insert(name.to_owned(), x);
                self.edited = true;
                return true;
            }
        if added {
            self.lines.pop();
        } else {
            self.lines[idx] = backup;
        }
        false
    }

    fn conflict(&mut self, name: &str, c: &EnvRemote, bad: bool) {
        let mut v = self.state.get(name).cloned().unwrap_or_else(EnvVarState::blank);
        v.conflict = Some(Conflict { v: c.version });
        v.bad = if bad { Some(true) } else { None };
        self.state.insert(name.to_owned(), v);
    }

    pub(super) fn bring_back(&mut self, original: &BTreeMap<String, EnvVarState>, server_file: &BTreeMap<String, EnvRemote>) {
        // The file is back (made again, maybe from a template): names of the last sync it lacks come back as the server has them.
        for (name, s) in original {
            if !(s.v > 0 && !s.local && !self.eff.contains_key(name)) {
                continue;
            }
            match server_file.get(name).filter(|r| !r.deleted).and_then(|r| r.value.as_ref().map(|v| (r, v))) {
                Some((r, value)) => {
                    let mut l = Line::pair(name);
                    if files::set_value(&mut l, value, r.enabled) {
                        self.lines.push(l);
                        self.edited = true;
                        self.state.insert(name.clone(), EnvVarState::new(r.version, self.memo.h(value), r.enabled, false));
                    } else {
                        let mut v = EnvVarState::new(r.version, String::new(), r.enabled, false);
                        v.conflict = Some(Conflict { v: r.version });
                        v.bad = Some(true);
                        self.state.insert(name.clone(), v);
                    }
                }
                None => {
                    self.state.remove(name);
                }
            }
        }
        self.look();
    }

    /// One change of the server's: into the file, or a question for the user.
    pub(super) fn remote(&mut self, name: &str, c: &EnvRemote, items: &mut Vec<AppliedItem>) {
        let key = format!("{}{SEP}{name}", self.path);
        let cur = self.eff.get(name).cloned();
        let s = self.state.get(name).cloned();
        if s.as_ref().is_some_and(|s| s.local) {
            if let Some(x) = self.state.get_mut(name) {
                x.v = c.version;
            }
            return;
        }
        let same_as_cur = cur.as_ref().is_some_and(|cur| same(Some(&cur.value), c.value.as_deref()) && cur.enabled == c.enabled);
        let dangerous = !c.deleted && is_dangerous(name) && !same_as_cur;
        match self.initial.filter(|i| !i.auto) {
            Some(initial) => {
                // The link window: the user's own choices. A name it never showed (it differs only since) is asked about.
                let differs = cur.is_some() && !c.deleted && !same_as_cur;
                if (dangerous || differs) && !initial.seen.contains(&key) {
                    self.conflict(name, c, false);
                    return;
                }
                if dangerous && !initial.danger.contains(&key) {
                    self.state.insert(name.to_owned(), EnvVarState::new(c.version, String::new(), true, true));
                    return;
                }
                if differs && initial.mine.contains(&key) {
                    self.state.insert(name.to_owned(), EnvVarState::new(c.version, String::new(), true, true));
                    return;
                }
            }
            None => {
                if dangerous && !self.allow_danger.contains(&key) {
                    self.conflict(name, c, false);
                    return;
                }
            }
        }
        // Switched off here with no line holding the synced value: nothing of the server's is written over some other commented line.
        if cur.as_ref().is_some_and(|c| c.ambiguous) {
            self.conflict(name, c, false);
            return;
        }
        if c.deleted {
            let Some(cur) = cur else {
                self.state.remove(name);
                return;
            };
            if s.as_ref().is_some_and(|s| s.h == self.memo.h(&cur.value) && s.e == cur.enabled) {
                self.removed.insert(name.to_owned());
                self.eff.remove(name);
                self.edited = true;
                self.state.remove(name);
                items.push(AppliedItem { name: name.to_owned(), kind: AppliedKind::Removed, version: c.version });
            } else {
                self.conflict(name, c, false);
            }
            return;
        }
        let Some(value) = c.value.clone() else { return };
        if s.as_ref().is_some_and(|s| s.conflict.is_none() && c.version <= s.v && s.v > 0) && !self.initial.is_some_and(|i| i.link) {
            return;
        }
        let Some(cur) = cur else {
            if self.removed.contains(name) {
                self.flush_removed();
            }
            let mut l = Line::pair(name);
            if !files::set_value(&mut l, &value, c.enabled) {
                self.conflict(name, c, true);
                return;
            }
            let canon = files::canonical(&l);
            self.lines.push(l);
            self.eff.insert(name.to_owned(), EffItem { value: canon, enabled: c.enabled, index: self.lines.len() - 1, ambiguous: false });
            self.edited = true;
            self.state.insert(name.to_owned(), EnvVarState::new(c.version, self.memo.h(&value), c.enabled, false));
            items.push(AppliedItem { name: name.to_owned(), kind: AppliedKind::Added, version: c.version });
            return;
        };
        if same(Some(&cur.value), Some(&value)) && cur.enabled == c.enabled {
            self.state.insert(name.to_owned(), EnvVarState::new(c.version, self.memo.h(&value), c.enabled, false));
        } else if self.initial.is_some_and(|i| !i.auto) {
            // "Use theirs" in the link window.
            if self.apply(cur.index, &value, c.enabled, name) {
                self.state.insert(name.to_owned(), EnvVarState::new(c.version, self.memo.h(&value), c.enabled, false));
            } else {
                self.conflict(name, c, self.unwritable);
            }
        } else if s.as_ref().is_some_and(|s| s.conflict.is_none() && s.h == self.memo.h(&cur.value) && s.e == cur.enabled) {
            if self.apply(cur.index, &value, c.enabled, name) {
                self.state.insert(name.to_owned(), EnvVarState::new(c.version, self.memo.h(&value), c.enabled, false));
                items.push(AppliedItem { name: name.to_owned(), kind: AppliedKind::Changed, version: c.version });
            } else {
                self.conflict(name, c, self.unwritable);
            }
        } else {
            self.conflict(name, c, false);
        }
    }
}
