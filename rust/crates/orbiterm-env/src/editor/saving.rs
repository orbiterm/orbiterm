//! Saving, and what happens when the file changed meanwhile.
use super::*;

/// Who waits to hear whether a save went through. Always told, also when no thread could be started.
pub(super) struct Answer(pub(super) Option<Box<dyn FnOnce(bool) + Send>>);

impl Answer {
    pub(super) fn new(f: impl FnOnce(bool) + Send + 'static) -> Answer {
        Answer(Some(Box::new(f)))
    }

    pub(super) fn tell(mut self, saved: bool) {
        if let Some(f) = self.0.take() {
            f(saved);
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f(false);
        }
    }
}

/// A line that is written like NAME=value but whose NAME can't be one (`1KEY=x`, `=secret`): the first, with its line number.
pub(super) fn bad_assignment(lines: &[Line]) -> Option<(usize, Msg)> {
    let mut n = 1;
    for l in lines {
        let at = n;
        n += l.raw.matches('\n').count() + 1;
        let t = l.raw.trim_matches([' ', '\t']);
        if l.kind != LineKind::Other || t.starts_with('#') {
            continue;
        }
        let Some(eq) = t.find('=') else { continue };
        let mut name = t[..eq].trim_matches([' ', '\t']);
        if let Some(rest) = name.strip_prefix("export ") {
            name = rest.trim_matches([' ', '\t']);
        }
        if name.contains([' ', '\t']) || files::valid_key(name) {
            continue;
        }
        let why = if name.is_empty() { Msg::new("env.err.noName") } else { Msg::with(&kit::os_key("env.err.badName"), &[("key", name.to_owned())]) };
        return Some((at, Msg::with("env.err.line", &[("line", at.to_string()), ("message", why.render())])));
    }
    None
}

/// The file's text with what is typed in it: a line nobody touched keeps its own end of line, a new or changed one takes the
/// file's (its first line's). Nothing typed: the text as it was read.
pub(super) fn apply_draft(base_text: &str, base_draft: &str, draft: &str) -> String {
    if draft == base_draft {
        return base_text.to_owned();
    }
    let old: Vec<&str> = base_draft.split('\n').collect();
    let now: Vec<&str> = draft.split('\n').collect();
    let ends: Vec<&str> = base_text.split_inclusive('\n').filter(|l| l.ends_with('\n')).map(|l| if l.ends_with("\r\n") { "\r\n" } else { "\n" }).collect();
    let main = ends.first().copied().unwrap_or("\n");
    let pre = old.iter().zip(&now).take_while(|(a, b)| a == b).count();
    let most = old.len().min(now.len()) - pre;
    let suf = old.iter().rev().zip(now.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    let mut out = String::with_capacity(draft.len() + now.len());
    for (i, line) in now.iter().enumerate() {
        out.push_str(line);
        if i + 1 == now.len() {
            break;
        }
        let was = if i < pre { Some(i) } else { (i >= now.len() - suf).then(|| old.len() - (now.len() - i)) };
        out.push_str(was.and_then(|j| ends.get(j).copied()).unwrap_or(main));
    }
    out
}

impl EditorModel {
    /// Saves what is typed. Without `force` a file that changed on disk since it was read is not overwritten (a band asks).
    pub fn save(self: &Arc<Self>, force: bool) {
        self.save_then(force, |_| {});
    }

    /// The same; `then` hears, on another thread, whether it is saved (for "Save before closing?"). It is always told.
    pub fn save_then(self: &Arc<Self>, force: bool, then: impl FnOnce(bool) + Send + 'static) {
        let then = Answer::new(then);
        let job = {
            let mut s = self.st.lock();
            if s.saving {
                // One at a time: what is typed by then goes after it.
                s.save_again = Some(force || s.save_again == Some(true));
                s.waiting.push(then);
                return;
            }
            let job = Self::to_save(&mut s);
            s.saving = job.is_ok();
            job
        };
        let (rel, text, draft, bom, base) = match job {
            Ok(j) => j,
            Err(n) => {
                if let Some(n) = n {
                    self.say(n);
                }
                return then.tell(false);
            }
        };
        self.sync.notify();
        let started = self.work("env-save", move |m| {
            let mut next = (rel, text, draft, bom, base, force);
            loop {
                let (rel, text, draft, bom, base, force) = next;
                let written = files::write(&text, bom, &rel, &m.folder, if force { None } else { Some(base) });
                let mut again = None;
                let done = {
                    let mut s = m.st.lock();
                    let same = s.open.as_ref().is_some_and(|o| o.rel == rel);
                    let written_ok = written.is_ok();
                    let notice = match written {
                        Ok(w) => {
                            if let Some(l) = m.sync.link_for(&m.folder) {
                                m.sync.remember(&l.root, &l.share_path(&rel), w.sig);
                            }
                            if same {
                                s.base = w.mtime;
                                s.base_text = text;
                                s.base_draft = draft;
                                // Typed on while it was written: that is still to be saved.
                                s.dirty = s.draft != s.base_draft;
                                m.tell_tiny(&s);
                            }
                            (same && !s.dirty).then_some(Notice::Saved)
                        }
                        Err(Failure::Conflict) => same.then_some(Notice::ChangedOnDisk),
                        Err(f) => same.then(|| Notice::Error(words(f))),
                    };
                    if let Some(force) = s.save_again.take().filter(|_| same && s.dirty && notice.is_none())
                        && let Ok(j) = Self::to_save(&mut s) {
                            again = Some((j.0, j.1, j.2, j.3, j.4, force));
                        }
                    let waiting = if again.is_none() {
                        s.saving = false;
                        std::mem::take(&mut s.waiting)
                    } else {
                        Vec::new()
                    };
                    (notice, waiting, written_ok && !(same && s.dirty))
                };
                let (notice, waiting, saved) = done;
                match notice {
                    Some(n) => m.say(n),
                    None => m.sync.notify(),
                }
                for a in waiting {
                    a.tell(saved);
                }
                match again {
                    Some(a) => next = a,
                    None => {
                        then.tell(saved);
                        break;
                    }
                }
            }
            m.update_keys();
            // What was saved goes out, and what was held back while editing applies.
            m.sync.editor_settled(&m.folder);
        });
        if !started {
            let waiting = {
                let mut s = self.st.lock();
                s.saving = false;
                std::mem::take(&mut s.waiting)
            };
            drop(waiting);
            self.say(Notice::Error(words(Failure::Failed)));
        }
    }

    /// What a save writes: the path, the text, the draft it is made of, the mark and the date it was read at. The error says why it
    /// can't be saved (None: nothing is open).
    #[allow(clippy::type_complexity)]
    pub(super) fn to_save(s: &mut Inner) -> Result<(String, String, String, Bom, f64), Option<Notice>> {
        let Some(open) = s.open.clone().filter(|_| s.phase == Phase::Editor) else { return Err(None) };
        let no = |key: &str| Err(Some(Notice::Error(Msg::new(key))));
        if open.hard_linked {
            return no("env.err.hardLinked");
        }
        let text = apply_draft(&s.base_text, &s.base_draft, &s.draft);
        if text.len() + 3 > files::MAX_SIZE {
            return no("env.err.tooBig");
        }
        if let Some((line, m)) = bad_assignment(&Self::lines(s)) {
            s.reveal_line = Some(line);
            return Err(Some(Notice::Error(m)));
        }
        s.reveal_line = None;
        Ok((open.rel, text, s.draft.clone(), s.bom, s.base))
    }

    /// Reads the file again. Without `force` unsaved edits are kept and a band asks.
    pub fn reload(self: &Arc<Self>, force: bool) {
        let (rel, draft) = {
            let s = self.st.lock();
            let Some(o) = &s.open else { return };
            (o.rel.clone(), s.draft.clone())
        };
        self.fetch(&rel, move |m, rel, read| match read {
            Ok(c) => {
                // Typed while the file was read: it isn't thrown away, unless it is just what "Load from disk" was pressed on.
                let keep = {
                    let s = m.st.lock();
                    s.saving || (s.dirty && !(force && s.draft == draft))
                };
                if keep {
                    m.say(Notice::ChangedOnDisk);
                } else {
                    m.load(c, &rel, Some(Notice::Reloaded));
                }
            }
            Err(_) => m.say(Notice::Error(Msg::new("env.err.unreadable"))),
        });
    }

    /// The watch heard something: is the open file another one now? A change on disk (an AI tool, an editor) is loaded at once when
    /// nothing is typed here, else a band asks.
    pub(crate) fn look(self: &Arc<Self>) {
        let (rel, base) = {
            let s = self.st.lock();
            let Some(o) = s.open.as_ref().filter(|_| s.phase == Phase::Editor && !s.saving) else { return };
            (o.rel.clone(), s.base)
        };
        let now = files::modified(&rel, &self.folder);
        let (dirty, notice) = {
            let s = self.st.lock();
            // Saved, or another file opened, since.
            if s.saving || s.base != base || s.open.as_ref().is_none_or(|o| o.rel != rel) {
                return;
            }
            (s.dirty, s.notice.clone())
        };
        let gone = Notice::Error(Msg::new("env.err.gone"));
        match now {
            None => {
                if notice.as_ref() != Some(&gone) {
                    self.say(gone);
                }
            }
            Some(t) if (t - base).abs() <= 0.0005 => {
                // Back as it was.
                if notice == Some(gone) {
                    self.st.lock().notice = None;
                    self.sync.notify();
                }
            }
            Some(_) if dirty => {
                if notice != Some(Notice::ChangedOnDisk) {
                    self.say(Notice::ChangedOnDisk);
                }
            }
            Some(_) => self.reload(false),
        }
    }

    /// The sync wrote this file: shown again unless something there isn't saved.
    pub(crate) fn sync_written(self: &Arc<Self>, root: &str, path: &str) {
        let rel = self.st.lock().open.as_ref().map(|o| o.rel.clone());
        let hit = rel.is_some_and(|rel| self.sync.st.lock().link_for(&self.folder).is_some_and(|l| l.root == root && l.share_path(&rel) == path));
        if hit {
            self.look();
        }
    }
}
