//! One file of a pass: its variables against the server's.
use super::*;

#[derive(Default)]
pub(super) struct FilePass {
    pub(super) held: usize,
    pub(super) skipped: bool,
    pub(super) missing: bool,
    pub(super) wrote: bool,
    /// It is there and can't be written or read here.
    pub(super) locked: bool,
    /// What was to be written doesn't read back as the same variables: nothing was written.
    pub(super) odd: bool,
    /// A new file (or one that came back) the editor has unsaved edits of: left alone, untouched, until the editor is clean.
    pub(super) editing: bool,
    pub(super) pushes: Vec<Push>,
    pub(super) items: Vec<AppliedItem>,
    pub(super) notes: Vec<String>,
    pub(super) who: String,
    /// The file's inode after this pass (0: not known).
    pub(super) ino: u64,
    /// The file's signature as this pass read or wrote it.
    pub(super) sig: Option<String>,
}

/// One file of a link to go through.
pub(super) struct Job<'a> {
    pub(super) share: &'a EnvShare,
    pub(super) root: &'a str,
    pub(super) path: &'a str,
    pub(super) changes: Vec<(String, EnvRemote)>,
    pub(super) is_new: bool,
    pub(super) initial: Option<&'a EnvInitial>,
    pub(super) allow_danger: &'a HashSet<String>,
    pub(super) reappeared: bool,
    pub(super) known_ino: Option<u64>,
    /// The server's copy of the file.
    pub(super) server: BTreeMap<String, EnvRemote>,
}

/// Reads a file once nobody writes to it: a program that empties a file and then fills it leaves half of it for a moment, and
/// the other half would go to the friends as deleted. None: written to all the time.
pub(super) fn read_settled(path: &str, root: &str) -> Result<Option<files::Content>, Failure> {
    const STILL: f64 = 0.5;
    for _ in 0..6 {
        let c = files::read(path, root)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let age = now - c.mtime;
        if c.ours || !(0.0..STILL).contains(&age) {
            return Ok(Some(c));
        }
        std::thread::sleep(Duration::from_secs_f64(STILL - age + 0.01));
    }
    Ok(None)
}

impl EnvSync {
    /// One file: the remote changes first (rules 1 to 4 of the contract), then what changed here. Written once.
    /// A file that is not there is created only when it is new to this link; one this link synced before is paused (never
    /// recreated and never taken for "every name deleted"). A file that came back (`reappeared`) is compared with the server first:
    /// names it lacks come back from the server's copy, and values that differ from the last sync are conflicts, not pushes.
    /// A file replaced while the app was away (another inode, or most of the synced names changed or gone at once: a template
    /// copied over it) is treated the same way.
    /// Reads and writes the file: the state lock is taken only for a moment at a time.
    pub(super) fn process_file(&self, job: &Job, state: &mut BTreeMap<String, EnvVarState>) -> FilePass {
        let Job { share, root, path, is_new, initial, allow_danger, .. } = *job;
        let hasher = self.hasher();
        let original = state.clone();
        let server_file = &job.server;
        let skipped = |state: &mut BTreeMap<String, EnvVarState>| {
            *state = original.clone();
            FilePass { skipped: true, ..Default::default() }
        };
        let is_held = || self.st.lock().is_held(root, path);
        // The editor has unsaved edits of this file and the sync would write the file (a first link, or the file is back): wait for it.
        if (is_new || job.reappeared) && is_held() {
            return FilePass { editing: true, held: job.changes.len().max(1), ..Default::default() };
        }
        let initial_link = initial.is_some_and(|i| i.link);
        // Tried again when another program writes the file at the same moment.
        for _ in 0..3 {
            *state = original.clone();
            let mut reappeared = job.reappeared;
            let mut created = false;
            let read = match read_settled(path, root) {
                Ok(Some(c)) => c,
                // Still being written: the watch comes back to it.
                Ok(None) => return skipped(state),
                Err(Failure::NotAllowed) => {
                    let there = std::fs::symlink_metadata(std::path::Path::new(root).join(path)).is_ok();
                    if there {
                        return skipped(state);
                    }
                    // Not there. A file this link synced before is paused: recreating it would push "every other name deleted".
                    if !is_new {
                        let mut p = skipped(state);
                        p.missing = true;
                        return p;
                    }
                    let wants = initial_link || job.changes.iter().any(|c| !c.1.deleted);
                    let made = wants && files::create(path, root).is_ok();
                    let Some(c) = made.then(|| files::read(path, root).ok()).flatten() else { return skipped(state) };
                    created = true;
                    c
                }
                Err(_) => return FilePass { locked: true, ..skipped(state) },
            };
            let mut pass = FilePass { ino: read.ino, sig: Some(read.sig.clone()), ..Default::default() };
            let lines = files::parse(&read.text);
            // Another file under the same name (rm and made again, a copy, but also an editor's or an AI tool's safe save, which
            // writes a new file and renames it over): on its own that is an ordinary save, so it only makes the check below stricter.
            let ino_changed = !is_new && !created && job.known_ino.is_some_and(|k| read.ino != 0 && read.ino != k) && !read.ours;
            let crlf = lines.first().is_some_and(|l| l.eol == "\r\n");
            let final_newline = read.text.is_empty() || read.text.ends_with('\n');
            let memo = Memo::new(hasher);
            let mut merge = Merge { path, initial, allow_danger, memo: &memo, state: &mut *state, eff: Eff::default(), lines, removed: HashSet::new(), edited: false, unwritable: false };
            merge.look();
            // Most of the synced names changed or gone at once (`cp .env.example .env` while the app was closed): the file was replaced.
            // With another inode a third is enough.
            if !reappeared && !is_new && !created && !initial_link {
                reappeared = replaced(&original, &merge.eff, ino_changed, &memo);
            }
            let mut remote_changes: &[(String, EnvRemote)] = &job.changes;
            if !remote_changes.is_empty() && !initial_link && is_held() {
                pass.held = remote_changes.len();
                remote_changes = &[];
            }
            if reappeared {
                merge.bring_back(&original, server_file);
            }
            for (name, c) in remote_changes.iter().filter(|c| files::valid_key(&c.0)) {
                pass.who = self.st.lock().member_name(Some(share), c.by.as_deref());
                merge.remote(name, c, &mut pass.items);
            }
            // A first link: names only this computer has stay here.
            if initial_link {
                for name in merge.eff.keys() {
                    if !merge.state.contains_key(name) {
                        merge.state.insert(name.clone(), EnvVarState::new(0, String::new(), true, true));
                    }
                }
            }
            outgoing(path, server_file, &merge.eff, merge.state, reappeared, created || initial_link, &memo, &mut pass);
            if !merge.edited {
                return pass;
            }
            merge.flush_removed();
            let lines = merge.lines;
            let out = files::text_of(&lines, crlf, final_newline);
            if !reads_back(&lines, &out) {
                return FilePass { odd: true, ..skipped(state) };
            }
            // Typed in since this pass began: the editor's text comes first.
            if !initial_link && is_held() {
                continue;
            }
            match files::write(&out, read.bom, path, root, Some(read.mtime)) {
                Ok(w) => {
                    pass.wrote = true;
                    if w.ino != 0 {
                        pass.ino = w.ino;
                    }
                    pass.sig = Some(w.sig);
                    return pass;
                }
                Err(Failure::Conflict) => continue,
                Err(_) => return FilePass { locked: true, ..skipped(state) },
            }
        }
        skipped(state)
    }
}

/// A received value never makes a second entry (or loses one): what is to be written is read again and must hold the very names and values.
fn reads_back(lines: &[Line], out: &str) -> bool {
    let want: Vec<&Line> = lines.iter().filter(|l| l.kind == LineKind::Pair).collect();
    let got_lines = files::parse(out);
    let got: Vec<&Line> = got_lines.iter().filter(|l| l.kind == LineKind::Pair).collect();
    want.len() == got.len() && want.iter().zip(&got).all(|(a, b)| a.key == b.key && a.enabled == b.enabled && files::canonical(a).as_bytes() == files::canonical(b).as_bytes())
}

/// Most of the synced names changed or gone at once: the file was replaced. With another inode a third is enough.
fn replaced(synced_before: &BTreeMap<String, EnvVarState>, eff: &Eff, ino_changed: bool, memo: &Memo) -> bool {
    let synced: Vec<(&String, &EnvVarState)> = synced_before.iter().filter(|(_, v)| v.v > 0 && !v.local && v.conflict.is_none()).collect();
    if synced.len() >= 3 {
        let mut diff = 0;
        for (name, s) in &synced {
            let Some(e) = eff.get(*name) else {
                diff += 1;
                continue;
            };
            if !e.ambiguous && (s.h != memo.h(&e.value) || s.e != e.enabled) {
                diff += 1;
            }
        }
        return diff >= 3 && diff * (if ino_changed { 3 } else { 2 }) > synced.len();
    }
    false
}

/// What changed here, to go out. `fresh`: the file was just made or linked, so a name it lacks was not deleted.
#[allow(clippy::too_many_arguments)]
fn outgoing(path: &str, server_file: &BTreeMap<String, EnvRemote>, eff: &Eff, state: &mut BTreeMap<String, EnvVarState>, reappeared: bool, fresh: bool, memo: &Memo, pass: &mut FilePass) {
    for (name, cur) in eff {
        let s = state.get(name).cloned();
        if s.as_ref().is_some_and(|s| s.local) {
            continue;
        }
        if let Some(c) = s.as_ref().and_then(|s| s.conflict.as_ref()) {
            // Both sides came to the same value (`git stash` and `pop`, or typed by hand): nothing left to decide.
            if let Some(r) = server_file.get(name)
                && !cur.ambiguous && !r.deleted && r.version >= c.v && r.enabled == cur.enabled && same(r.value.as_deref(), Some(&cur.value)) {
                    state.insert(name.clone(), EnvVarState::new(r.version, memo.h(&cur.value), cur.enabled, false));
                }
            continue;
        }
        if cur.ambiguous {
            // Switched off here: the server's own value goes out as switched off, never another commented line's.
            if let Some(s) = &s
                && let Some(t) = server_file.get(name).filter(|t| !t.deleted)
                    && s.v > 0 && s.e && t.version == s.v
                        && let Some(tv) = &t.value
                            && sendable(name, tv) && memo.h(tv) == s.h {
                                pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "set", value: Some(tv.clone()), enabled: false, base: s.v });
                            }
            continue;
        }
        if !sendable(name, &cur.value) {
            // A name or value the API would refuse stays on this computer (one bad variable never blocks the others).
            state.insert(name.clone(), EnvVarState::new(s.as_ref().map_or(0, |s| s.v), s.as_ref().map_or(String::new(), |s| s.h.clone()), s.as_ref().is_none_or(|s| s.e), true));
            pass.notes.push(name.clone());
            continue;
        }
        match &s {
            Some(s) if s.v > 0 => {
                if s.h != memo.h(&cur.value) || s.e != cur.enabled {
                    if reappeared {
                        // Not a decision: the file came back (from a template, say). The user picks, nothing silently overwrites the shared value.
                        let mut v = s.clone();
                        v.conflict = Some(Conflict { v: server_file.get(name).map_or(s.v, |r| r.version) });
                        state.insert(name.clone(), v);
                    } else {
                        pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "set", value: Some(cur.value.clone()), enabled: cur.enabled, base: s.v });
                    }
                }
            }
            _ => {
                // s is nil, or version 0
                if let Some(t) = server_file.get(name).filter(|t| reappeared && t.deleted) {
                    // A name someone deleted, back in a file that came back: the user decides, it is not pushed over the deletion.
                    let mut v = EnvVarState::new(t.version, String::new(), cur.enabled, false);
                    v.conflict = Some(Conflict { v: t.version });
                    state.insert(name.clone(), v);
                } else if reappeared && s.is_none() {
                    // Not part of the last sync (a template's placeholders, say): stays here until the user shares it.
                    state.insert(name.clone(), EnvVarState::new(0, String::new(), true, true));
                } else {
                    pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "set", value: Some(cur.value.clone()), enabled: cur.enabled, base: 0 });
                }
            }
        }
    }
    if !reappeared && !fresh {
        for (name, s) in state.iter() {
            if s.v > 0 && !eff.contains_key(name) && !s.local && s.conflict.is_none() {
                pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "delete", value: None, enabled: true, base: s.v });
            }
        }
    }
}
