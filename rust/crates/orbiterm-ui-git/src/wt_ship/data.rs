//! What the sheet reads from git for its worktree, before and while it is open.
use super::*;

/// Everything a sheet shows, read when it opened.
pub(super) struct Data {
    pub(super) s: WorktreeStatus,
    pub(super) repo: String,
    pub(super) folder: String,
    pub(super) title: String,
    pub(super) create: Option<CreatePage>,
    pub(super) merge: Option<MergePage>,
    pub(super) prmerge: Option<PrMergePage>,
    pub(super) delete: Option<DeletePage>,
    pub(super) live: Vec<Live>,
    /// Who is working in the base's folder: a merge changes files there.
    pub(super) base_live: Vec<String>,
    pub(super) ai: Option<ShipAi>,
    /// Streamer mode: the made-up name of every real one on the page. The work is done with the real ones.
    pub(super) mask: Option<HashMap<String, String>>,
}

/// What a sheet reads, on a thread.
pub(super) struct Read {
    pub(super) s: WorktreeStatus,
    pub(super) create: Option<CreatePage>,
    pub(super) merge: Option<MergePage>,
    pub(super) prmerge: Option<PrMergePage>,
    pub(super) delete: Option<DeletePage>,
    pub(super) base_top: Option<String>,
}

pub(super) fn read(kind: ShipKind, top: &str) -> Option<Read> {
    let s = model_source::ship().read(top)?;
    let when = |k: ShipKind| (kind == k).then_some(&s);
    Some(Read {
        create: when(ShipKind::Create).map(ship_ops::create_page),
        merge: when(ShipKind::Merge).map(ship_ops::merge_check),
        prmerge: when(ShipKind::PrMerge).map(ship_ops::pr_merge_page),
        delete: when(ShipKind::Delete).map(ship_ops::delete_page),
        base_top: s.base_folder.as_ref().and_then(|b| worktrees::info(b)).map(|i| i.top),
        s,
    })
}

/// The chats and terminals in a folder, as the sheet's own rules take them.
pub(super) fn live_in(top: &str, cx: &mut App) -> Vec<Live> {
    let all = app::host(cx).map(|h| h.live(top, cx)).unwrap_or_default();
    all.into_iter().map(|l| Live { working: matches!(l.status.as_str(), "busy" | "waiting"), kind: if l.chat { "chat" } else { "terminal" }.into(), id: l.id, name: l.name, in_app: l.in_app }).collect()
}

pub(super) fn leaf(p: &str) -> String {
    p.trim_end_matches(['/', '\\']).rsplit(|c| c == '/' || (cfg!(windows) && c == '\\')).next().unwrap_or(p).to_string()
}

impl Data {
    pub(super) fn new(r: Read, top: &str, from: Option<&str>, cx: &mut App) -> Data {
        let base_live = r.base_top.map(|b| live_in(&b, cx).into_iter().filter(|l| l.kind == "chat").map(|l| l.name).collect()).unwrap_or_default();
        let host = app::host(cx);
        let mut d = Data {
            repo: ship::repo_name(&r.s.main),
            folder: leaf(top),
            title: host.as_ref().and_then(|h| h.title(top, cx)).unwrap_or_default(),
            create: r.create,
            merge: r.merge,
            prmerge: r.prmerge,
            delete: r.delete,
            live: live_in(top, cx),
            base_live,
            ai: host.and_then(|h| h.ai(top, from, cx)),
            mask: None,
            s: r.s,
        };
        if streamer::on() {
            d.hide();
        }
        d
    }

    /// Made-up names for everything real on the page; the chat's title and the texts git wrote are left out, so they are typed.
    pub(super) fn hide(&mut self) {
        let mut map = HashMap::new();
        let mut add = |kind: &str, v: &str| {
            if !v.is_empty() {
                map.insert(v.to_string(), streamer::fake(kind, v));
            }
        };
        let s = &self.s;
        for v in [&self.repo, &s.main, &self.folder, &leaf(s.base_folder.as_deref().unwrap_or(""))] {
            add("project", v);
        }
        for v in [&s.branch, &s.base] {
            add("branch", v);
        }
        if let Some(r) = &s.remote {
            for v in [&r.host, &r.owner, &r.repo] {
                add("project", v);
            }
            add("branch", &r.name);
        }
        for f in &s.dirty_files {
            add("file", f);
        }
        if let Some(p) = &s.pr {
            add("title", &p.title);
            add("branch", &p.base);
        }
        if let Some(c) = &mut self.create {
            for v in &c.commits {
                add("title", &v.subject);
            }
            for v in &c.into {
                add("branch", v);
            }
            for v in c.leftovers.iter().flatten() {
                add("file", &v.path);
            }
            c.body.clear();
            c.single_commit.clear();
        }
        if let Some(m) = &self.merge {
            for (_, subject) in &m.commits {
                add("title", subject);
            }
            for f in m.conflicts.iter().chain(&m.blocked) {
                add("file", f);
            }
        }
        for f in self.prmerge.iter().flat_map(|m| &m.conflicts) {
            add("file", f);
        }
        for f in self.delete.iter().flat_map(|d| &d.nested) {
            add("project", f);
        }
        for v in [Some(&s.top), s.base_folder.as_ref()].into_iter().flatten() {
            map.insert(v.clone(), streamer::folder(v));
        }
        self.title.clear();
        self.mask = Some(map);
    }

    /// A name as shown.
    pub(super) fn nm(&self, s: &str) -> String {
        match &self.mask {
            Some(m) => m.get(s).cloned().unwrap_or_else(|| "\u{2026}".into()),
            None => s.to_string(),
        }
    }

    /// A file, by its own name.
    pub(super) fn file(&self, f: &str) -> String {
        if self.mask.is_some() { self.nm(f) } else { leaf(f) }
    }

    /// A sentence with real names in it, as shown.
    pub(super) fn words(&self, s: &str) -> String {
        let Some(m) = &self.mask else { return s.to_string() };
        let mut keys: Vec<&String> = m.keys().collect();
        keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
        keys.into_iter().fold(s.to_string(), |s, k| s.replace(k.as_str(), &m[k]))
    }

    pub(super) fn host_name(&self) -> String {
        self.s.remote.as_ref().map_or_else(|| t("ship.theHost"), |r| if r.kind == RemoteKind::Other { self.nm(&r.host) } else { r.label() })
    }

    pub(super) fn remote_name(&self) -> String {
        self.s.remote.as_ref().map_or("origin".into(), |r| r.name.clone())
    }

    /// The base's folder, by its name.
    pub(super) fn there(&self) -> String {
        self.nm(&self.s.base_folder.as_deref().map_or_else(|| self.repo.clone(), leaf))
    }

    pub(super) fn pr_base(&self) -> String {
        self.s.pr.as_ref().map(|p| p.base.clone()).filter(|b| !b.is_empty()).unwrap_or_else(|| self.s.base.clone())
    }

    pub(super) fn delete_state(&self, also_branch: bool) -> Option<(DeleteState, &DeletePage)> {
        let page = self.delete.as_ref()?;
        Some((ship_sheet::delete_state(page, &self.live, also_branch, self.s.locked), page))
    }
}
