//! The Share sheet (mac `ShareSheetModel`): which friends get which env files of a project, and which names stay only on this
//! computer. Values are in memory only, are not in what the screen gets, and go nowhere but the one API call the user asked for
//! (`EnvSync::create`).

use crate::actions::{SendFile, SendVar};
use crate::api::Msg;
use crate::clock;
use crate::files::{self, Kind};
use crate::kit::tile_variant;
use crate::merge::{effective, sendable};
use crate::streamer;
use crate::sync::{EnvSync, name_of, remote_keys, root_of};
use crate::types::EnvPerson;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

/// A variable of a file, by its name only.
#[derive(Clone, Debug, PartialEq)]
pub struct VarRow {
    pub name: String,
    pub enabled: bool,
    /// The share can carry it; one that can't always stays here.
    pub ok: bool,
    /// Ticked: it goes to the friends. Else it stays on this computer.
    pub ticked: bool,
}

impl VarRow {
    pub fn goes(&self) -> bool {
        self.ticked && self.ok
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileRow {
    pub path: String,
    pub ticked: bool,
    /// A production file: not ticked by default.
    pub prod: bool,
    /// Its names are shown.
    pub open: bool,
    pub vars: Vec<VarRow>,
}

impl FileRow {
    /// Names of this file that stay here.
    pub fn mine(&self) -> usize {
        self.vars.iter().filter(|v| !v.goes()).count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Picking,
    Sharing,
    Shared,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Receipt {
    pub files: usize,
    pub vars: usize,
    pub mine: usize,
}

#[derive(Clone, Debug)]
pub struct SheetState {
    /// The project as the screen shows it, and its folder.
    pub title: String,
    pub folder: String,
    /// Its tile's look: always the first on the Mac.
    pub variant: usize,
    /// On the picture of the project; Windows shows only the friends there.
    pub me: Option<EnvPerson>,
    pub files: Vec<FileRow>,
    pub loading: bool,
    /// The friends the search leaves; `friend_count`: all of them.
    pub friends: Vec<EnvPerson>,
    pub friend_count: usize,
    pub query: String,
    pub chosen: HashSet<String>,
    /// The chosen friends, in the friends' order.
    pub picked: Vec<EnvPerson>,
    pub stage: Stage,
    pub error: Option<Msg>,
    /// 0 to 1 while it shares: one call, so the bar creeps toward 90 percent and fills when the answer comes.
    pub progress: f64,
    /// Who it went to, and what went.
    pub sent: Vec<EnvPerson>,
    pub receipt: Receipt,
    pub can_go: bool,
    /// Nothing can be changed any more.
    pub locked: bool,
    /// Variables going and names staying here, over the ticked files.
    pub going: usize,
    pub mine: usize,
}

struct Inner {
    files: Vec<FileRow>,
    /// The values of `files`, in the same places. Dropped once they are sent.
    values: Vec<Vec<String>>,
    loading: bool,
    chosen: HashSet<String>,
    query: String,
    stage: Stage,
    error: Option<Msg>,
    progress: f64,
    sent: Vec<EnvPerson>,
    receipt: Receipt,
    root: String,
    remotes: Vec<String>,
}

impl Inner {
    fn locked(&self) -> bool {
        matches!(self.stage, Stage::Sharing | Stage::Shared)
    }
    fn can_go(&self) -> bool {
        // Windows waits until a name goes; the Mac shares a file of names alone too.
        !self.locked() && !self.loading && !self.chosen.is_empty() && self.files.iter().any(|f| f.ticked && (!cfg!(windows) || f.vars.iter().any(VarRow::goes)))
    }
    fn receipt(&self) -> Receipt {
        let ticked = || self.files.iter().filter(|f| f.ticked);
        Receipt { files: ticked().count(), vars: ticked().flat_map(|f| &f.vars).filter(|v| v.goes()).count(), mine: ticked().map(FileRow::mine).sum() }
    }
}

pub struct ShareSheetModel {
    sync: Arc<EnvSync>,
    me: u64,
    folder: String,
    st: Mutex<Inner>,
}

impl ShareSheetModel {
    /// Reads the project's env files at once, on another thread.
    pub fn new(sync: &Arc<EnvSync>, folder: &str) -> Arc<ShareSheetModel> {
        let m = Arc::new(ShareSheetModel {
            sync: sync.clone(),
            me: clock::owner(),
            folder: folder.to_owned(),
            st: Mutex::new(Inner {
                files: Vec::new(),
                values: Vec::new(),
                loading: true,
                chosen: HashSet::new(),
                query: String::new(),
                stage: Stage::Picking,
                error: None,
                progress: 0.0,
                sent: Vec::new(),
                receipt: Receipt::default(),
                root: String::new(),
                remotes: Vec::new(),
            }),
        });
        let me = m.clone();
        if !sync.work("env-sheet", move |_| me.load()) {
            m.st.lock().loading = false;
        }
        m
    }

    fn change(&self, f: impl FnOnce(&mut Inner)) {
        f(&mut self.st.lock());
        self.sync.notify();
    }

    fn load(&self) {
        let root = root_of(&self.folder);
        let remotes = remote_keys(&root);
        let (mut rows, mut values) = (Vec::new(), Vec::new());
        for f in files::discover(&root).files.into_iter().filter(|f| f.kind == Kind::Env && files::can_share(&f.rel)) {
            // One that can't be read now isn't offered: it would be shared as an empty file.
            let Ok(c) = files::read(&f.rel, &root) else { continue };
            let eff = effective(&files::parse(&c.text), None, None);
            let prod = f.name.to_lowercase().contains("prod");
            let vars = eff.iter().map(|(k, v)| VarRow { name: k.clone(), enabled: v.enabled, ok: sendable(k, &v.value), ticked: true }).collect();
            rows.push(FileRow { path: f.rel, ticked: !prod, prod, open: false, vars });
            values.push(eff.into_values().map(|v| v.value).collect());
        }
        self.change(|s| {
            s.root = root;
            s.remotes = remotes;
            s.files = rows;
            s.values = values;
            s.loading = false;
        });
    }

    pub fn set_query(&self, q: &str) {
        self.change(|s| s.query = q.to_owned());
    }

    fn pick(&self, f: impl FnOnce(&mut Inner)) {
        self.change(|s| {
            if !s.locked() {
                f(s);
            }
        });
    }

    /// Another choice takes the words about the failed try away on Windows.
    fn choose_again(s: &mut Inner) {
        if cfg!(windows) && s.stage == Stage::Failed {
            s.stage = Stage::Picking;
        }
    }

    pub fn toggle_friend(&self, id: &str) {
        self.pick(|s| {
            Self::choose_again(s);
            if !s.chosen.remove(id) {
                s.chosen.insert(id.to_owned());
            }
        });
    }

    fn toggle(&self, path: &str, f: impl FnOnce(&mut FileRow)) {
        self.pick(|s| {
            if let Some(row) = s.files.iter_mut().find(|f| f.path == path) {
                f(row);
            }
        });
    }

    pub fn toggle_file(&self, path: &str) {
        self.pick(Self::choose_again);
        self.toggle(path, |f| f.ticked = !f.ticked);
    }

    /// Shows a file's names, or folds them away.
    pub fn toggle_open(&self, path: &str) {
        self.toggle(path, |f| f.open = !f.open);
    }

    /// A name's tick: ticked goes to the friends, unticked stays on this computer.
    pub fn toggle_var(&self, path: &str, name: &str) {
        self.toggle(path, |f| {
            if let Some(v) = f.vars.iter_mut().find(|v| v.name == name) {
                v.ticked = !v.ticked;
            }
        });
    }

    pub fn state(&self) -> SheetState {
        let all = self.sync.friends();
        let me = self.sync.me_person().filter(|_| !cfg!(windows));
        let s = self.st.lock();
        let q = s.query.trim().to_lowercase();
        let now = s.receipt();
        SheetState {
            title: streamer::shown(&name_of(&s.root)),
            folder: if s.root.is_empty() { String::new() } else { streamer::folder_text(&s.root) },
            variant: if cfg!(windows) { tile_variant(&s.root) } else { 0 },
            me,
            files: s.files.clone(),
            loading: s.loading,
            friend_count: all.len(),
            picked: all.iter().filter(|f| s.chosen.contains(&f.id)).cloned().collect(),
            friends: all.into_iter().filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q)).collect(),
            query: s.query.clone(),
            chosen: s.chosen.clone(),
            stage: s.stage,
            error: s.error.clone(),
            progress: s.progress,
            sent: s.sent.clone(),
            receipt: s.receipt,
            can_go: s.can_go(),
            locked: s.locked(),
            going: now.vars,
            mine: now.mine,
        }
    }

    /// The Share button. One call to the API; on a failure the choices stay and the error says why.
    pub fn go(self: &Arc<Self>) {
        let friends = self.sync.friends();
        let (send, remotes, root, members) = {
            let mut s = self.st.lock();
            if !s.can_go() {
                return;
            }
            let mut out = Vec::new();
            for (f, values) in s.files.iter().zip(&s.values).filter(|(f, _)| f.ticked) {
                let (go, stay): (Vec<_>, Vec<_>) = f.vars.iter().zip(values).partition(|(v, _)| v.goes());
                out.push(SendFile {
                    path: f.path.clone(),
                    vars: go.into_iter().map(|(v, value)| SendVar { name: v.name.clone(), value: value.clone(), enabled: v.enabled }).collect(),
                    only_me: stay.into_iter().map(|(v, _)| v.name.clone()).collect(),
                });
            }
            s.sent = friends.into_iter().filter(|f| s.chosen.contains(&f.id)).collect();
            s.receipt = s.receipt();
            s.stage = Stage::Sharing;
            s.error = None;
            s.progress = 0.06;
            (out, s.remotes.clone(), s.root.clone(), s.chosen.iter().cloned().collect::<Vec<_>>())
        };
        self.sync.notify();
        self.creep();
        let me = self.clone();
        let started = self.sync.work("env-share", move |sync| match sync.create(&name_of(&root), &remotes, &members, &root, &send) {
            Some(e) => me.failed(e),
            None => {
                me.change(|s| s.progress = 1.0);
                let m = Arc::downgrade(&me);
                sync.after((me.me, "shared"), Duration::from_millis(350), move |_| {
                    if let Some(m) = m.upgrade() {
                        m.change(|s| {
                            s.stage = Stage::Shared;
                            s.values.clear();
                        });
                    }
                });
            }
        });
        if !started {
            self.failed(Msg::new("env.share.err.failed"));
        }
    }

    fn failed(&self, e: Msg) {
        self.change(|s| {
            s.error = Some(e);
            s.progress = 0.0;
            s.stage = Stage::Failed;
        });
    }

    fn creep(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        self.sync.after((self.me, "creep"), Duration::from_millis(250), move |_| {
            let Some(m) = me.upgrade() else { return };
            let on = {
                let mut s = m.st.lock();
                let on = s.stage == Stage::Sharing && s.progress < 1.0;
                if on {
                    s.progress += (0.9 - s.progress) * 0.12;
                }
                on
            };
            if on {
                m.sync.notify();
                m.creep();
            }
        });
    }

    /// "See people": the id of the share just made, for the hub to select.
    pub fn show_people(&self) -> Option<String> {
        // By the root this sheet read: the folder's own may not be worked out yet.
        let root = self.st.lock().root.clone();
        self.sync.linked_roots().remove(&root)
    }
}
