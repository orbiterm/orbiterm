//! Looking at the linked files for changes made outside.
use super::*;

impl EnvSync {
    /// Looks at the linked files after `wait`, unless a look comes sooner.
    pub(crate) fn look_in(self: &Arc<Self>, wait: Duration) {
        if !self.started.load(Ordering::Acquire) || self.stopped() {
            return;
        }
        let me = Arc::downgrade(self);
        let look = move || {
            if let Some(s) = me.upgrade() {
                s.look();
            }
        };
        self.clock.set_sooner((self.me, "look"), wait, look);
    }

    /// Runs on the env thread when a watched file or folder changed (`clock.rs`), never on a beat: a linked file that changed and
    /// then stayed the same for a while is reconciled. A file that vanished, or one that was missing and is back, is reconciled at
    /// once. Open editors look at their file too.
    pub(super) fn look(self: &Arc<Self>) {
        let others_changed = self.look_around();
        // (share, root, path, missing)
        let (items, editors, active, linked) = {
            let mut st = self.st.lock();
            st.editors.retain(|w| w.strong_count() > 0);
            let mut v: Vec<(String, String, String, bool)> = Vec::new();
            if st.account_id.is_some() {
                for (id, ss) in &st.store.shares {
                    if st.share(id).is_some_and(EnvShare::is_pending) {
                        continue;
                    }
                    for l in ss.links.iter().filter(|l| !st.is_taken(&l.root)) {
                        v.extend(l.files.keys().map(|p| (id.clone(), l.root.clone(), p.clone(), l.missing.iter().flatten().any(|m| m == p))));
                    }
                }
            }
            let linked: Vec<String> = st.store.shares.iter().filter(|(_, s)| !s.links.is_empty()).map(|(id, _)| id.clone()).collect();
            (v, st.editors.iter().filter_map(Weak::upgrade).collect::<Vec<_>>(), st.active, linked)
        };
        let open: Vec<(String, String)> = editors.iter().filter_map(|m| m.shown_file()).collect();
        // Watched first, then looked at: a change in between is heard.
        let (mut watch_files, mut dirs) = (BTreeSet::new(), BTreeSet::new());
        for (root, path) in items.iter().map(|i| (&i.1, &i.2)).chain(open.iter().map(|o| (&o.0, &o.1))) {
            let (file, near) = files::watch_paths(path, root);
            watch_files.extend(file);
            dirs.extend(near);
        }
        if !linked.is_empty() && self.beside.load(Ordering::Acquire) {
            dirs.extend(self.installed.watched());
        }
        let nothing = watch_files.is_empty() && dirs.is_empty();
        let all = self.clock.watch(&watch_files.into_iter().collect::<Vec<_>>(), &dirs.into_iter().collect::<Vec<_>>());
        let found: Vec<Option<String>> = items.iter().map(|(_, root, path, _)| files::signature(path, root)).collect();
        let mut unsettled = false;
        let mut due: BTreeSet<String> = {
            let mut st = self.st.lock();
            let now = Instant::now();
            let mut due = BTreeSet::new();
            for ((id, root, path, missing), sig) in items.into_iter().zip(found) {
                let key = key2(&root, &path);
                if st.link(&id, &root).is_none() {
                    continue;
                }
                let Some(sig) = sig else {
                    if st.sigs.remove(&key).is_some() {
                        due.insert(id);
                    }
                    continue;
                };
                match st.sigs.get_mut(&key) {
                    None => {
                        st.sigs.insert(key, Seen { sig, at: now, changed: false });
                        if missing {
                            due.insert(id);
                        }
                    }
                    Some(old) if old.sig != sig => {
                        *old = Seen { sig, at: now, changed: true };
                        unsettled = true;
                    }
                    Some(old) if old.changed => {
                        if now.duration_since(old.at) + Duration::from_millis(50) >= QUIET {
                            old.changed = false;
                            due.insert(id);
                        } else {
                            unsettled = true;
                        }
                    }
                    Some(_) => {}
                }
            }
            due
        };
        // A folder the installed app let go of is synced here again.
        due.extend(linked.into_iter().filter(|_| others_changed));
        for id in due {
            self.sync(&id);
        }
        for m in editors {
            m.look();
        }
        if unsettled {
            self.look_in(QUIET);
        } else if !all && !nothing {
            // Something can't be watched (too many folders, a disk that tells of nothing): asked, seldom while nobody looks.
            self.look_in(Duration::from_secs(if active { 2 } else { 15 }));
        }
    }

    pub(crate) fn register_editor(&self, m: &Arc<EditorModel>) {
        let mut st = self.st.lock();
        st.editors.retain(|w| w.strong_count() > 0);
        st.editors.push(Arc::downgrade(m));
    }

    /// What a sync wrote into this file: every editor showing it shows it again (unless something there isn't saved).
    pub(crate) fn sync_written(self: &Arc<Self>, root: &str, path: &str) {
        let editors: Vec<Arc<EditorModel>> = self.st.lock().editors.iter().filter_map(Weak::upgrade).collect();
        for m in editors {
            m.sync_written(root, path);
        }
    }

    /// The file's signature after this app wrote it outside a pass (an editor's save), so the watch doesn't take that for a change
    /// made elsewhere.
    pub(crate) fn remember(&self, root: &str, path: &str, sig: String) {
        self.st.lock().sigs.insert(key2(root, path), Seen { sig, at: Instant::now(), changed: false });
    }
}
