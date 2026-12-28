//! The Share sheet (mac `ShareSheetModel`): which friends get which env files of a project, and which names stay only on this
//! computer. Values are in memory only and go nowhere but the one API call the user asked for (`EnvSync::create`).

use crate::actions::{SendFile, SendVar};
use crate::api::Msg;
use crate::files::{self, Kind};
use crate::merge::{effective, sendable};
use crate::sync::{EnvSync, root_of, remote_keys};
use crate::types::EnvPerson;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

#[derive(Clone)]
pub struct VarRow {
    pub name: String,
    /// The value: never printed (see the `Debug` below), never logged.
    pub value: String,
    pub enabled: bool,
    /// The share can carry it; one that can't always stays here.
    pub ok: bool,
    pub ticked: bool,
}

impl VarRow {
    pub fn goes(&self) -> bool {
        self.ticked && self.ok
    }
}

impl fmt::Debug for VarRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VarRow").field("name", &self.name).field("value", &"<hidden>").field("enabled", &self.enabled).field("ok", &self.ok).finish()
    }
}

#[derive(Clone, Debug)]
pub struct FileRow {
    pub path: String,
    pub ticked: bool,
    /// A production file: not ticked by default.
    pub prod: bool,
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
    pub files: Vec<FileRow>,
    pub loading: bool,
    pub chosen: HashSet<String>,
    pub friends: Vec<EnvPerson>,
    pub picked: Vec<EnvPerson>,
    pub stage: Stage,
    pub error: Option<Msg>,
    /// 0 to 1 while it shares: one call, so the bar creeps toward 90 percent and fills when the answer comes.
    pub progress: f64,
    pub sent: Vec<EnvPerson>,
    pub receipt: Receipt,
    pub title: String,
    pub can_go: bool,
    pub locked: bool,
    /// Variables going and names staying here, over the ticked files.
    pub going: usize,
    pub mine: usize,
}

struct Inner {
    files: Vec<FileRow>,
    loading: bool,
    chosen: HashSet<String>,
    query: String,
    stage: Stage,
    error: Option<Msg>,
    progress: f64,
    sent: Vec<EnvPerson>,
    receipt: Receipt,
    title: String,
    root: String,
    remotes: Vec<String>,
}

pub struct ShareSheetModel {
    sync: Arc<EnvSync>,
    pub folder: String,
    st: Mutex<Inner>,
}

impl ShareSheetModel {
    pub fn new(sync: &Arc<EnvSync>, folder: &str) -> Arc<ShareSheetModel> {
        Arc::new(ShareSheetModel {
            sync: sync.clone(),
            folder: folder.to_owned(),
            st: Mutex::new(Inner {
                files: Vec::new(),
                loading: true,
                chosen: HashSet::new(),
                query: String::new(),
                stage: Stage::Picking,
                error: None,
                progress: 0.0,
                sent: Vec::new(),
                receipt: Receipt::default(),
                title: String::new(),
                root: String::new(),
                remotes: Vec::new(),
            }),
        })
    }

    /// Reads the project's env files (on another thread; runs git).
    pub fn load(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            let root = root_of(&me.folder);
            let found: Vec<_> = files::discover(&root).files.into_iter().filter(|f| f.kind == Kind::Env && files::can_share(&f.rel)).collect();
            let keys = remote_keys(&root);
            let rows: Vec<FileRow> = found
                .iter()
                .map(|f| {
                    let text = files::read(&f.rel, &root).map(|c| c.text).unwrap_or_default();
                    let eff = effective(&files::parse(&text), None, None);
                    let vars = eff.iter().map(|(k, v)| VarRow { name: k.clone(), value: v.value.clone(), enabled: v.enabled, ok: sendable(k, &v.value), ticked: true }).collect();
                    let prod = f.name.to_lowercase().contains("prod");
                    FileRow { path: f.rel.clone(), ticked: !prod, prod, vars }
                })
                .collect();
            {
                let mut s = me.st.lock();
                s.title = std::path::Path::new(&root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                s.root = root;
                s.remotes = keys;
                s.files = rows;
                s.loading = false;
            }
            me.sync.notify();
        });
    }

    pub fn set_query(&self, q: &str) {
        self.st.lock().query = q.to_owned();
        self.sync.notify();
    }

    pub fn toggle_friend(&self, id: &str) {
        let mut s = self.st.lock();
        if s.stage == Stage::Sharing || s.stage == Stage::Shared {
            return;
        }
        if !s.chosen.remove(id) {
            s.chosen.insert(id.to_owned());
        }
        drop(s);
        self.sync.notify();
    }

    pub fn toggle_file(&self, path: &str) {
        let mut s = self.st.lock();
        if let Some(f) = s.files.iter_mut().find(|f| f.path == path) {
            f.ticked = !f.ticked;
        }
        drop(s);
        self.sync.notify();
    }

    /// A name's tick: ticked goes to the friends, unticked stays on this computer.
    pub fn toggle_var(&self, path: &str, name: &str) {
        let mut s = self.st.lock();
        if let Some(v) = s.files.iter_mut().find(|f| f.path == path).and_then(|f| f.vars.iter_mut().find(|v| v.name == name)) {
            v.ticked = !v.ticked;
        }
        drop(s);
        self.sync.notify();
    }

    pub fn state(&self) -> SheetState {
        let friends_all = self.sync.friends();
        let s = self.st.lock();
        let q = s.query.trim().to_lowercase();
        let friends = friends_all.iter().filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q)).cloned().collect();
        let picked: Vec<EnvPerson> = friends_all.iter().filter(|f| s.chosen.contains(&f.id)).cloned().collect();
        let ticked: Vec<&FileRow> = s.files.iter().filter(|f| f.ticked).collect();
        let locked = s.stage == Stage::Sharing || s.stage == Stage::Shared;
        SheetState {
            can_go: !locked && !s.chosen.is_empty() && !ticked.is_empty(),
            going: ticked.iter().map(|f| f.vars.iter().filter(|v| v.goes()).count()).sum(),
            mine: ticked.iter().map(|f| f.mine()).sum(),
            locked,
            files: s.files.clone(),
            loading: s.loading,
            chosen: s.chosen.clone(),
            friends,
            picked,
            stage: s.stage,
            error: s.error.clone(),
            progress: s.progress,
            sent: s.sent.clone(),
            receipt: s.receipt,
            title: s.title.clone(),
        }
    }

    /// The Share button. One call to the API; on a failure the choices stay and the error says why.
    pub fn go(self: &Arc<Self>) {
        let st = self.state();
        if !st.can_go {
            return;
        }
        let (send, title, remotes, root, members) = {
            let mut s = self.st.lock();
            let mut out = Vec::new();
            for f in s.files.iter().filter(|f| f.ticked) {
                let mut vars = Vec::new();
                let mut only_me = Vec::new();
                for v in &f.vars {
                    if v.goes() {
                        vars.push(SendVar { name: v.name.clone(), value: v.value.clone(), enabled: v.enabled });
                    } else {
                        only_me.push(v.name.clone());
                    }
                }
                out.push(SendFile { path: f.path.clone(), vars, only_me });
            }
            s.sent = st.picked.clone();
            s.receipt = Receipt { files: st.files.iter().filter(|f| f.ticked).count(), vars: st.going, mine: st.mine };
            s.stage = Stage::Sharing;
            s.error = None;
            s.progress = 0.06;
            (out, s.title.clone(), s.remotes.clone(), s.root.clone(), s.chosen.iter().cloned().collect::<Vec<_>>())
        };
        self.sync.notify();
        // The bar creeps toward 90 percent while the one call runs.
        let me = self.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_millis(250));
                let mut s = me.st.lock();
                if s.stage != Stage::Sharing {
                    return;
                }
                s.progress += (0.9 - s.progress) * 0.12;
                drop(s);
                me.sync.notify();
            }
        });
        let me = self.clone();
        std::thread::spawn(move || {
            let e = me.sync.create(&title, &remotes, &members, &root, &send);
            if let Some(e) = e {
                let mut s = me.st.lock();
                s.error = Some(e);
                s.progress = 0.0;
                s.stage = Stage::Failed;
                drop(s);
                me.sync.notify();
                return;
            }
            me.st.lock().progress = 1.0;
            me.sync.notify();
            std::thread::sleep(std::time::Duration::from_millis(350));
            me.st.lock().stage = Stage::Shared;
            me.sync.notify();
        });
    }

    /// "See people": the id of the share just made, for the hub to select.
    pub fn show_people(&self) -> Option<String> {
        self.sync.link_for(&self.folder).map(|l| l.share.id)
    }
}
