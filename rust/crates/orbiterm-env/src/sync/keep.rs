//! The sync's own file: read at the start, saved as things change, held by one copy of the app at a time.
use super::*;

impl EnvSync {
    /// Takes the state folder for this process: a second copy of this app beside it (the same data folder) then only reads.
    pub(super) fn take_state(&self) -> bool {
        let mut owns = self.owns.lock();
        if owns.is_some() {
            return true;
        }
        let dir = orbiterm_base::paths::data().join("EnvSync").join(&self.host);
        orbiterm_base::paths::make_private(&dir);
        let file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(dir.join("lock"));
        match file {
            Ok(f) => match f.try_lock() {
                Ok(()) => {
                    *owns = Some(f);
                    true
                }
                Err(std::fs::TryLockError::WouldBlock) => false,
                // A disk that knows no locks: nothing to tell the two apart by.
                Err(std::fs::TryLockError::Error(e)) => {
                    tracing::warn!("the env sync state can't be locked: {e}");
                    *owns = Some(f);
                    true
                }
            },
            Err(e) => {
                tracing::warn!("no lock for the env sync state: {e}");
                false
            }
        }
    }

    /// Looks again at who syncs what on this computer. True when that changed. Reads files: never on a thread that draws.
    pub(crate) fn look_around(&self) -> bool {
        let alone = self.take_state();
        let taken = if self.beside.load(Ordering::Acquire) { self.installed.roots() } else { Some(HashSet::new()) };
        if taken.is_none() {
            tracing::warn!("the installed app's env sync state can't be read: no folder is synced here");
        }
        let changed = {
            let mut st = self.st.lock();
            let c = st.alone != alone || st.taken != taken;
            st.alone = alone;
            st.taken = taken;
            if c {
                st.bump();
            }
            c
        };
        if changed {
            self.notify();
        }
        changed
    }

    /// The folder is synced by the installed Orbiterm (or by another copy of this one): here it is a plain folder, nothing is
    /// shared, linked or written by the sync.
    pub fn other_app(&self, folder: &str) -> bool {
        let st = self.st.lock();
        // The folder itself while its root isn't known yet.
        let root = st.root_of(folder).unwrap_or_else(|| folder.to_owned());
        st.taken.is_some() && st.is_taken(&root)
    }

    pub(super) fn state_path(&self, account: &str) -> PathBuf {
        let safe: String = account.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        orbiterm_base::paths::data().join("EnvSync").join(&self.host).join(format!("{safe}.json"))
    }

    /// None: the file is there and can't be read now (too many open files, a disk that sleeps).
    pub(super) fn read_store(&self, account: &str) -> Option<EnvStore> {
        let path = self.state_path(account);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(EnvStore::default()),
            Err(e) => {
                tracing::warn!("cannot read the env sync state: {e}");
                return None;
            }
        };
        Some(match serde_json::from_slice::<EnvStore>(&bytes) {
            Ok(s) if s.v == 1 => s,
            // Kept aside: it says which names are "Only me".
            other => {
                tracing::warn!("the env sync state doesn't read{}", other.err().map(|e| format!(" (line {}, column {})", e.line(), e.column())).unwrap_or_default());
                if self.st.lock().alone {
                    let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                }
                EnvStore::default()
            }
        })
    }

    /// The state is to be saved: written whole and atomically by the env thread at once, so no caller waits for the disk.
    pub(crate) fn persist(self: &Arc<Self>, st: &State) {
        let Some(account) = st.account_id.as_deref().filter(|_| st.alone) else { return };
        match serde_json::to_vec(&st.store) {
            Ok(data) => {
                self.unsaved.lock().insert(self.state_path(account), data);
                self.save_in(Duration::ZERO);
            }
            Err(e) => tracing::error!("cannot write down the env sync state: {e}"),
        }
    }

    pub(super) fn save_in(self: &Arc<Self>, wait: Duration) {
        let me = Arc::downgrade(self);
        self.clock.set((self.me, "save"), wait, move || {
            if let Some(s) = me.upgrade()
                && !s.save_now() {
                    // "Only me" lives nowhere else: tried until it is on the disk.
                    s.save_in(Duration::from_secs(5));
                }
        });
        // After `stop` no timer runs.
        if self.stopped() {
            self.save_now();
        }
    }

    /// Writes the state files that wait. False when one could not be written: it waits on.
    pub(super) fn save_now(&self) -> bool {
        // Held through the writing: two writers would put an older text over a newer one.
        let mut saved = self.saved.lock();
        let mut fine = true;
        loop {
            let Some((path, data)) = self.unsaved.lock().pop_first() else { return fine };
            let digest: [u8; 32] = sha2::Sha256::digest(&data).into();
            if saved.get(&path) == Some(&digest) {
                continue;
            }
            if let Some(dir) = path.parent() {
                orbiterm_base::paths::make_private(dir);
            }
            let mut result = orbiterm_base::paths::write_private(&path, &data);
            // Another program (an antivirus, the indexer) holding the file a moment: tried again.
            for _ in 0..4 {
                if result.is_ok() || !cfg!(windows) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
                result = orbiterm_base::paths::write_private(&path, &data);
            }
            match result {
                Ok(()) => {
                    saved.insert(path, digest);
                }
                Err(e) => {
                    tracing::warn!("cannot save the env sync state: {e}");
                    self.unsaved.lock().entry(path).or_insert(data);
                    fine = false;
                    return fine;
                }
            }
        }
    }
}
