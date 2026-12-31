//! The sidebar as the screens draw it.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RowView {
    pub id: String,
    pub cwd: String,
    pub key: String,
    pub mtime: Option<f64>,
    pub size: u64,
    pub title: String,
    #[serde(rename = "lastPrompt")]
    pub last_prompt: String,
    pub fav: bool,
    pub tool: String,
    pub status: Option<String>,
    pub host: Option<String>,
    pub open: bool,
    #[serde(rename = "origTitle", skip_serializing_if = "Option::is_none")]
    pub orig_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sid: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TermView {
    pub id: String,
    pub cwd: String,
    pub key: String,
    pub title: String,
    pub job: String,
    pub shown: bool,
    pub tip: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShipItemView {
    pub id: String,
    pub title: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WtState {
    pub text: String,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WtView {
    pub top: String,
    pub main: String,
    pub branch: String,
    pub state: WtState,
    pub items: Vec<ShipItemView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FolderView {
    pub label: String,
    pub path: String,
    pub cwd: String,
    pub repo: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wt: Option<WtView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Snapshot {
    pub rows: Vec<RowView>,
    pub terms: Vec<TermView>,
    pub pinned: Vec<String>,
    pub order: Vec<String>,
    pub saved: usize,
    /// The chats in the archive.
    pub archived: usize,
    pub live: usize,
    pub folders: BTreeMap<String, FolderView>,
    pub folded: Vec<String>,
    pub active: Option<String>,
    #[serde(rename = "activeAlt")]
    pub active_alt: Option<String>,
    #[serde(rename = "chatsKey")]
    pub chats_key: String,
}

impl SidebarModel {
    /// The list as the page draws it (windows/src/chatlist.js snapshot()): `rows` (every chat shown, the favorites too), `terms`,
    /// `pinned`, `saved`, `live`, `folders` (key to label, path, cwd, repo, and `wt` for a linked worktree, which the page puts in
    /// its main folder), and `order`, the folders as they are listed. The titles are `title_of`'s, so streamer mode's made-up names
    /// are in them already.
    /// Called after every change of the engine's, on the app's main thread: nothing is copied but what goes into the rows.
    pub fn snapshot(&mut self) -> Snapshot {
        self.read_names();
        let source = worktree::source();
        let (snap, tops) = self.draw(&*source);
        // The worktrees on the list are the ones whose state is kept fresh, while it can be seen.
        for t in tops.difference(&self.watching) {
            source.watch(t, true);
        }
        for t in self.watching.difference(&tops) {
            source.watch(t, false);
        }
        self.watching = tops;
        // A picked chat or folder that left the list isn't picked any more (a search of this model's own hides, it doesn't end them).
        if self.query.trim().is_empty() {
            if !self.selected_chats.is_empty() {
                let ids: HashSet<&str> = snap.rows.iter().map(|r| r.id.as_str()).collect();
                self.selected_chats.retain(|i| ids.contains(i.as_str()));
            }
            self.selected_folders.retain(|k| snap.folders.contains_key(k));
        }
        snap
    }

    /// The snapshot, and the worktrees in it.
    pub(super) fn draw(&self, source: &dyn WorktreeSource) -> (Snapshot, HashSet<String>) {
        let streamer_on = streamer::on();
        let unsaved = OnceCell::new();
        let query = search_query(&self.query);
        let all = self.all(&unsaved);
        let archived = all.iter().filter(|l| self.is_archived(l.item)).count();
        let (favs, groups) = self.sections_of(all, &query);
        let cards = self.cards_of(source, groups, &query);
        let names = self.labels(&cards.iter().map(|c| c.cwd.clone()).collect::<Vec<_>>());
        let mut rows = Vec::with_capacity(favs.len() + cards.iter().map(FolderCard::total).sum::<usize>());
        let mut terms = Vec::new();
        let mut folders: BTreeMap<String, FolderView> = BTreeMap::new();
        let mut order = Vec::with_capacity(cards.len());
        let mut pins = Vec::new();
        let mut tops: HashSet<String> = HashSet::new();
        let row = |l: &Listed, key: &str, fav: bool| -> RowView {
            let (item, b) = (l.item, l.brief);
            let live = b.filter(|b| b.live);
            let given = self.custom_titles.get(&item.id);
            // A renamed chat is still found by the title its AI gave it (the engine's list has the given name in `title`).
            let orig = if item.orig_title.is_empty() { &item.title } else { &item.orig_title };
            RowView {
                id: item.id.clone(),
                cwd: item.cwd.clone(),
                key: key.to_owned(),
                // A live chat with nothing saved yet has no time of its own (`everything` gives it "now", a new one at every
                // look): it goes without one, so the same list makes the same snapshot and isn't pushed to the page again.
                mtime: l.saved.then_some(item.mtime),
                size: item.size,
                title: self.title_of(item),
                last_prompt: if streamer_on { String::new() } else { item.last_prompt.clone() },
                fav,
                tool: item.tool.clone(),
                status: live.map(|b| b.status.clone()),
                host: live.map(|b| b.host.clone().unwrap_or_default()),
                open: !self.open_in_tabs.is_empty() && (self.open_in_tabs.contains(&item.id) || b.is_some_and(|b| self.open_in_tabs.contains(&b.id))),
                orig_title: given.filter(|n| !streamer_on && !orig.is_empty() && *n != orig).map(|_| orig.clone()),
                sid: b.filter(|b| b.id != item.id).map(|b| b.id.clone()),
            }
        };
        let term = |t: &TermRow, key: &str| -> TermView {
            let title = if t.title.is_empty() { orbiterm_base::t("chats.term.label") } else if streamer_on { streamer::project(&t.title) } else { t.title.clone() };
            let job = if t.job.is_empty() { String::new() } else if streamer_on { streamer::fake("cmd", &t.job) } else { t.job.clone() };
            let tip = if streamer_on { title.clone() } else { format!("{title} \u{b7} {}", tildify(&t.cwd)) };
            TermView { id: t.id.clone(), cwd: t.cwd.clone(), key: key.to_owned(), title, job, shown: t.shown, tip }
        };
        for l in &favs {
            rows.push(row(l, &folder_key(&l.item.cwd), true));
        }
        for card in &cards {
            let key = folder_key(&card.cwd);
            order.push(key.clone());
            if card.pinned {
                pins.push(key.clone());
            }
            // A worktree opened from the list is a card of its own too: what its main card says of it (`wt`) stays.
            if folders.get(&key).is_none_or(|f| f.wt.is_none()) {
                folders.insert(key.clone(), FolderView { label: names.get(&card.cwd).cloned().unwrap_or_else(|| project_label(&card.cwd)), path: self.shown_path(&card.cwd), cwd: card.cwd.clone(), repo: card.is_repo, wt: None });
            }
            rows.extend(card.items.iter().map(|l| row(l, &key, false)));
            terms.extend(card.terms.iter().map(|t| term(t, &key)));
            for g in &card.worktrees {
                let wkey = folder_key(&g.top);
                let ship = source.ship(&g.top, streamer_on);
                tops.insert(g.top.clone());
                let mut text = ship.text;
                if text.is_empty() && !ship.deleted && g.gone() {
                    text = t("window.wt.gone");
                }
                let items: Vec<ShipItemView> = ship.items.into_iter().filter(|i| i.id != "changes" && i.id != "reveal").map(|i| ShipItemView { id: i.id, title: i.title, enabled: i.enabled }).collect();
                let branch = if streamer_on { streamer::fake("branch", &g.branch) } else { g.branch.clone() };
                let cwd = native(&g.top);
                rows.extend(g.items.iter().map(|l| row(l, &wkey, false)));
                terms.extend(g.terms.iter().map(|t| term(t, &wkey)));
                folders.insert(
                    wkey,
                    FolderView {
                        label: branch.clone(),
                        path: if streamer_on { "worktree".into() } else { tildify(&cwd) },
                        cwd: cwd.into_owned(),
                        repo: true,
                        wt: Some(WtView { top: g.top.clone(), main: key.clone(), branch, state: WtState { text, deleted: ship.deleted }, items }),
                    },
                );
            }
        }
        let mut folded: Vec<String> = self.folded.iter().cloned().collect();
        folded.sort();
        let shortcuts = Shortcuts::default();
        let snap = Snapshot {
            rows,
            terms,
            pinned: pins,
            order,
            saved: self.saved_count(),
            archived,
            live: self.briefs.values().filter(|b| b.live).count(),
            folders,
            folded,
            active: self.active_session_id.clone(),
            active_alt: None,
            chats_key: shortcuts.label(&shortcuts.combo("chatsList")),
        };
        (snap, tops)
    }
}
