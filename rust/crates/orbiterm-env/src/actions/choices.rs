//! What the user decides about one variable: mine or theirs, only here, back to an old value.
use super::*;

impl EnvSync {
    /// Undo of what the status line says: an added name is deleted, a changed or deleted one is brought back.
    pub fn undo_applied(self: &Arc<Self>) {
        let found = self.with_bump(|st| {
            let a = st.applied.take()?;
            let sid = st.linked_roots().get(&a.root).cloned()?;
            Some((a, sid))
        });
        let Some((a, sid)) = found else { return };
        self.enqueue(
            &sid.clone(),
            Box::new(move |s| {
                for i in &a.items {
                    if i.kind != AppliedKind::Added {
                        s.restore_now(&sid, &a.root, &a.path, &i.name, i.version);
                        continue;
                    }
                    if s.st.lock().is_held(&a.root, &a.path) {
                        s.say_error(&sid, Msg::new("env.share.err.saveFirst"));
                        continue;
                    }
                    let r = s.call("POST", &format!("v1/env/shares/{sid}/changes"), Some(json!({"changes": [{"path": a.path, "name": i.name, "op": "delete", "base": i.version}]})));
                    // Only an accepted delete takes the line away: a conflict (the name changed again) or an error leaves everything as it is.
                    let status = r.json.pointer("/results/0/status").and_then(Value::as_str);
                    if r.error.is_some() || !matches!(status, Some("applied" | "same")) {
                        match &r.error {
                            Some(e) if e == "offline" => {}
                            Some(e) => s.fail(&sid, e),
                            None => s.say_error(&sid, Msg::new("env.share.err.undoConflict")),
                        }
                        continue;
                    }
                    s.drop_line(&sid, &a.root, &a.path, &i.name);
                }
            }),
        );
    }

    /// A name that is gone from the server goes from the file and from the state. A line that can't be taken out stays, and stays
    /// only here: it must not go to the friends again as a new name.
    pub(super) fn drop_line(self: &Arc<Self>, id: &str, root: &str, path: &str, name: &str) {
        let gone = self.remove_line(root, path, name);
        self.mutate(id, root, |l| {
            let Some(m) = l.files.get_mut(path) else { return };
            m.remove(name);
            if !gone {
                m.insert(name.to_owned(), EnvVarState::new(0, String::new(), true, true));
            }
        });
    }

    pub(super) fn remove_line(self: &Arc<Self>, root: &str, path: &str, name: &str) -> bool {
        // Tried again when another program writes the file at the same moment.
        for _ in 0..3 {
            let Ok(c) = files::read(path, root) else { return !std::path::Path::new(root).join(path).exists() };
            let mut lines = files::parse(&c.text);
            let all = lines.len();
            lines.retain(|l| !(l.kind == files::LineKind::Pair && l.key == name));
            if lines.len() == all {
                return true;
            }
            let crlf = lines.first().is_some_and(|l| l.eol == "\r\n");
            let text = files::text_of(&lines, crlf, c.text.is_empty() || c.text.ends_with('\n'));
            match files::write(&text, c.bom, path, root, Some(c.mtime)) {
                Ok(w) => {
                    self.remember(root, path, w.sig);
                    self.sync_written(root, path);
                    return true;
                }
                Err(files::Failure::Conflict) => {}
                Err(_) => return false,
            }
        }
        false
    }

    pub(super) fn keep_here(self: &Arc<Self>, id: &str, root: &str, path: &str, name: &str, local: bool) {
        self.mutate(id, root, |l| {
            l.files.entry(path.to_owned()).or_default().entry(name.to_owned()).or_insert_with(EnvVarState::blank).local = local;
        });
        self.bump();
        if !local {
            self.sync(id);
        }
    }

    /// The files of a share on this computer, with the names kept only here and the others the share knows (the people pane).
    pub fn only_me_files(&self, id: &str) -> Vec<OnlyMeFile> {
        let st = self.st.lock();
        let (Some(ss), Some(s)) = (st.store.shares.get(id), st.share(id)) else { return Vec::new() };
        s.paths()
            .into_iter()
            .filter_map(|path| {
                let states = ss.links.iter().find_map(|l| l.files.get(&path))?;
                let mut known: BTreeSet<String> = states.keys().cloned().collect();
                if let Some(m) = st.remote.get(id).and_then(|m| m.get(&path)) {
                    known.extend(m.iter().filter(|(_, r)| !r.deleted).map(|(k, _)| k.clone()));
                }
                let mine: Vec<String> = states.iter().filter(|(_, v)| v.local).map(|(k, _)| k.clone()).collect();
                let others: Vec<String> = known.into_iter().filter(|n| !mine.contains(n)).collect();
                Some(OnlyMeFile { path, mine, others })
            })
            .collect()
    }

    /// "Only me" / "Share again" for a name of a file of the share, from the manage pane.
    pub fn set_local_in_share(self: &Arc<Self>, id: &str, path: &str, name: &str, local: bool) {
        let Some(root) = self.root_with(id, path) else { return };
        self.keep_here(id, &root, path, name, local);
    }

    /// The folder of a share that syncs this file here.
    pub(super) fn root_with(&self, id: &str, path: &str) -> Option<String> {
        let st = self.st.lock();
        st.store.shares.get(id)?.links.iter().find(|l| l.files.contains_key(path) && !st.is_taken(&l.root)).map(|l| l.root.clone())
    }

    /// The version a variable can still be brought back from (the API says so for 14 days), None when it can't.
    pub fn restorable_version(&self, id: &str, path: &str, name: &str) -> Option<i64> {
        self.root_with(id, path)?;
        let st = self.st.lock();
        st.remote.get(id)?.get(path)?.get(name).filter(|r| r.undo).map(|r| r.version)
    }

    /// Brings a variable back (from the history), written like any remote change.
    pub fn restore_in_share(self: &Arc<Self>, id: &str, path: &str, name: &str, base: i64) {
        let Some(root) = self.root_with(id, path) else { return };
        let (id2, path2, name2) = (id.to_owned(), path.to_owned(), name.to_owned());
        self.enqueue(id, Box::new(move |s| s.restore_now(&id2, &root, &path2, &name2, base)));
    }

    /// "Bring back the previous value" on a row, and "Restore" on a deleted one.
    pub fn restore(self: &Arc<Self>, folder: &str, rel: &str, name: &str, base: i64) {
        let Some(c) = self.context(folder, rel) else { return };
        let name = name.to_owned();
        self.enqueue(&c.id.clone(), Box::new(move |s| s.restore_now(&c.id, &c.root, &c.path, &name, base)));
    }

    /// Conflict band: Theirs writes the server's value (or deletes), Mine pushes the local one. `apply` false: "Don't apply" on a
    /// danger band, the name stays on this computer.
    pub fn resolve(self: &Arc<Self>, folder: &str, rel: &str, name: &str, theirs: bool, apply: bool) {
        let Some(c) = self.context(folder, rel) else { return };
        let name = name.to_owned();
        self.enqueue(
            &c.id.clone(),
            Box::new(move |s| {
                if !theirs {
                    s.mutate(&c.id, &c.root, |l| {
                        let Some(st) = l.files.get_mut(&c.path).and_then(|f| f.get_mut(&name)) else { return };
                        if apply {
                            // Mine: the version the server has now is the base; a changed hash makes the push below send it. An
                            // empty hash differs from every value (a name with only commented lines stays unambiguous, and goes out).
                            st.v = st.conflict.map_or(st.v, |c| c.v);
                            st.h = String::new();
                        } else {
                            st.local = true;
                        }
                        st.conflict = None;
                        st.bad = None;
                    });
                    s.bump();
                    return;
                }
                // The editor has unsaved edits of this file: nothing changes (the band stays) until they are saved or dropped.
                if s.st.lock().is_held(&c.root, &c.path) {
                    s.say_error(&c.id, Msg::new("env.share.err.saveFirst"));
                    return;
                }
                let (mut server, complete) = {
                    let st = s.st.lock();
                    (st.remote.get(&c.id).and_then(|m| m.get(&c.path)).and_then(|m| m.get(&name)).cloned(), st.complete.contains(&c.id))
                };
                if server.is_none() || !complete {
                    match s.pull_snapshot(&c.id) {
                        Ok(snap) => server = snap.get(&c.path).and_then(|m| m.get(&name)).cloned(),
                        // Not known what theirs is: the band stays.
                        Err(m) => return s.say_error(&c.id, m),
                    }
                }
                let Some(server) = server else {
                    // The deletion is gone from the server (purged): nothing to bring back, so the state and the line go.
                    s.drop_line(&c.id, &c.root, &c.path, &name);
                    s.bump();
                    return;
                };
                // The server's copy wins: the name is made "unchanged since sync" first, so the ordinary rules write it.
                let cur = files::read(&c.path, &c.root).ok().and_then(|f| effective(&files::parse(&f.text), None, None).remove(&name));
                let hash = cur.as_ref().map(|x| s.hash_of(&x.value));
                let theirs = server.version;
                s.mutate(&c.id, &c.root, |l| {
                    let st = l.files.entry(c.path.clone()).or_default().entry(name.clone()).or_insert_with(EnvVarState::blank);
                    st.conflict = None;
                    st.bad = None;
                    st.local = false;
                    st.v = (server.version - 1).max(0);
                    if let (Some(cur), Some(h)) = (&cur, hash) {
                        st.h = h;
                        st.e = cur.enabled;
                    }
                });
                let key = format!("{}\u{1}{}", c.path, name);
                if let Some(sh) = s.share(&c.id) {
                    let batch = BTreeMap::from([(c.path.clone(), vec![(name.clone(), server)])]);
                    s.reconcile(&c.id, &sh, &c.root, batch, &HashSet::new(), None, &HashSet::from([key]));
                }
                // The file couldn't be written: the choice wasn't carried out, so it is still open.
                s.mutate(&c.id, &c.root, |l| {
                    if let Some(st) = l.files.get_mut(&c.path).and_then(|f| f.get_mut(&name)).filter(|st| st.v < theirs && st.conflict.is_none() && !st.local) {
                        st.conflict = Some(Conflict { v: theirs });
                    }
                });
                s.bump();
            }),
        );
    }

    /// "Don't apply" on a danger band.
    pub fn skip_danger(self: &Arc<Self>, folder: &str, rel: &str, name: &str) {
        self.resolve(folder, rel, name, false, false);
    }

    pub(crate) fn restore_now(self: &Arc<Self>, id: &str, root: &str, path: &str, name: &str, base: i64) {
        let r = self.call("POST", &format!("v1/env/shares/{id}/restore"), Some(json!({"path": path, "name": name, "base": base})));
        let Some(result) = r.json.get("result").filter(|_| r.error.is_none()).cloned() else {
            if let Some(e) = &r.error
                && e != "offline" {
                    self.fail(id, e);
                }
            return;
        };
        let status = result.get("status").and_then(Value::as_str);
        let (Some("applied"), Some(value), Some(version)) = (status, result.get("value").and_then(Value::as_str), result.get("version").and_then(Value::as_i64)) else {
            if status == Some("gone") {
                self.say_error(id, Msg::new("env.share.undo.gone"));
            }
            if status == Some("conflict") {
                self.say_error(id, Msg::new("env.share.err.undoConflict"));
            }
            return;
        };
        let me = self.st.lock().account_id.clone();
        let c = EnvRemote {
            value: Some(value.to_owned()),
            enabled: result.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            version,
            seq: r.json.get("seq").and_then(Value::as_i64).unwrap_or(0),
            deleted: false,
            by: me,
            at: None,
            undo: true,
        };
        {
            let mut st = self.st.lock();
            if !st.store.shares.contains_key(id) {
                return;
            }
            st.remote.entry(id.to_owned()).or_default().entry(path.to_owned()).or_default().insert(name.to_owned(), c.clone());
        }
        // Written like any remote change; a name this computer changed meanwhile becomes a conflict instead.
        if let Some(sh) = self.share(id) {
            let batch = BTreeMap::from([(path.to_owned(), vec![(name.to_owned(), c)])]);
            self.reconcile(id, &sh, root, batch, &HashSet::new(), None, &HashSet::new());
        }
        self.st.lock().full_next.insert(id.to_owned());
        self.bump();
    }
}
