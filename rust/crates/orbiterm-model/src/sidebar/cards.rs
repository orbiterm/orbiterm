//! The chats in their folders and worktrees, newest first.
use super::*;

/// The chats and terminals of one linked worktree, shown in its main repo's card under "worktree - branch".
#[derive(Clone, Debug, Default)]
pub struct WorktreeGroup<'a> {
    pub top: String,
    pub branch: String,
    pub items: Vec<Listed<'a>>,
    pub terms: Vec<&'a TermRow>,
}

impl WorktreeGroup<'_> {
    /// Its folder is gone (deleted by hand): the chats are still saved.
    pub fn gone(&self) -> bool {
        !exists(std::path::Path::new(&self.top))
    }
}

/// A folder of the chats list: its chats, the app's terminals in it, and whether it was opened from the list.
#[derive(Clone, Debug, Default)]
pub struct FolderCard<'a> {
    pub cwd: String,
    pub items: Vec<Listed<'a>>,
    pub terms: Vec<&'a TermRow>,
    pub pinned: bool,
    /// Its linked worktrees, each a group inside the card.
    pub worktrees: Vec<WorktreeGroup<'a>>,
    /// Whether the folder is in a git repo: only then a worktree can be made from it.
    pub is_repo: bool,
}

impl<'a> FolderCard<'a> {
    /// What the card shows: its own and its worktrees' chats and terminals.
    pub fn total(&self) -> usize {
        self.items.len() + self.terms.len() + self.worktrees.iter().map(|g| g.items.len() + g.terms.len()).sum::<usize>()
    }

    pub(super) fn add(&mut self, w: &WorktreeInfo, items: Vec<Listed<'a>>, terms: Vec<&'a TermRow>) {
        if let Some(g) = self.worktrees.iter_mut().find(|g| g.top == w.top) {
            g.items.extend(items);
            g.terms.extend(terms);
        } else {
            self.worktrees.push(WorktreeGroup { top: w.top.clone(), branch: w.branch.clone(), items, terms });
        }
    }
}

/// A chat of the list, and what is live of it.
#[derive(Clone, Copy, Debug)]
pub struct Listed<'a> {
    pub item: &'a ChatItem,
    pub brief: Option<&'a SessionBrief>,
    /// From the engine's saved chats, not a live session that has none yet.
    pub saved: bool,
}

/// The chats under these strips of the list: a card's own and its worktrees', or one worktree's. A worktree's chats started in a sub
/// folder are kept with that folder's card, and still are the worktree's: its strip shows them all.
pub(super) fn chats_of<'a>(cards: &[FolderCard<'a>], keys: &HashSet<String>) -> Vec<Listed<'a>> {
    let whole = |c: &FolderCard| keys.contains(&folder_key(&c.cwd));
    let tops: HashSet<&str> = cards.iter().flat_map(|c| c.worktrees.iter().filter(|g| whole(c) || keys.contains(&folder_key(&g.top)))).map(|g| g.top.as_str()).collect();
    let own = cards.iter().filter(|c| whole(c)).flat_map(|c| &c.items);
    own.chain(cards.iter().flat_map(|c| &c.worktrees).filter(|g| tops.contains(g.top.as_str())).flat_map(|g| &g.items)).copied().collect()
}

/// How an archived folder is kept: the Mac's by its path as the chats have it, Windows' by its key (as each app keeps it).
pub(super) fn archive_key(cwd: &str) -> Cow<'_, str> {
    if cfg!(windows) { Cow::Owned(folder_key(cwd)) } else { Cow::Borrowed(cwd) }
}

/// Newest first; the ones that belong together stay as they were.
pub(super) fn newest_first(v: &mut [Listed]) {
    v.sort_by(|a, b| b.item.mtime.total_cmp(&a.item.mtime));
}

impl SidebarModel {
    /// The live brief matching a chat row (by session id for Claude, by conversation id for the others).
    pub fn brief_for(&self, item: &ChatItem) -> Option<&SessionBrief> {
        self.briefs.get(&item.id).or_else(|| self.briefs.values().filter(|b| b.conv_id.as_deref() == Some(item.id.as_str())).min_by_key(|b| (!b.live, &b.id)))
    }

    /// `brief_for` of every chat at once: of two sessions on one conversation, a live one.
    pub(super) fn brief_index(&self) -> HashMap<&str, &SessionBrief> {
        let mut out: HashMap<&str, &SessionBrief> = HashMap::with_capacity(self.briefs.len() * 2);
        for b in self.briefs.values() {
            if let Some(conv) = b.conv_id.as_deref().filter(|c| !self.briefs.contains_key(*c)) {
                let kept = out.entry(conv).or_insert(b);
                if (!b.live, &b.id) < (!kept.live, &kept.id) {
                    *kept = b;
                }
            }
        }
        out.extend(self.briefs.iter().map(|(id, b)| (id.as_str(), b)));
        out
    }

    /// Every chat, newest first; live sessions without a saved title too. The deleted ones aren't among them.
    pub fn everything(&self) -> Vec<ChatItem> {
        let unsaved = OnceCell::new();
        self.all(&unsaved).into_iter().map(|l| l.item.clone()).collect()
    }

    /// `everything`, without a copy of the chats. `unsaved`: where the live sessions that have no saved chat are kept meanwhile.
    pub(super) fn all<'a>(&'a self, unsaved: &'a OnceCell<Vec<ChatItem>>) -> Vec<Listed<'a>> {
        let briefs = self.brief_index();
        let mut known: HashSet<&str> = HashSet::new();
        let mut saved: Vec<Listed> = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let brief = briefs.get(item.id.as_str()).copied();
            if brief.is_some() {
                known.insert(&item.id);
            }
            if !self.trash.contains_key(&item.id) && !self.erasing.contains(&item.id) {
                saved.push(Listed { item, brief, saved: true });
            }
        }
        let live = unsaved.get_or_init(|| self.unsaved(&known));
        let mut all: Vec<Listed> = Vec::with_capacity(live.len() + saved.len());
        all.extend(live.iter().map(|item| Listed { item, brief: briefs.get(item.id.as_str()).copied(), saved: false }));
        all.append(&mut saved);
        newest_first(&mut all);
        all
    }

    /// The live sessions that aren't among the saved chats (`known`: the ids that are). In a set order: the same list makes the
    /// same snapshot.
    pub(super) fn unsaved(&self, known: &HashSet<&str>) -> Vec<ChatItem> {
        let now = now_ms();
        let mut live: Vec<&SessionBrief> = self.briefs.values().filter(|b| b.live && !b.cwd.is_empty()).collect();
        live.sort_by(|a, b| a.id.cmp(&b.id));
        let mut out: Vec<ChatItem> = Vec::new();
        for b in live {
            // By its conversation once known (the id its saved chat will have, and its tab's and HUD's stars use): a star, a name
            // or an archive given now stays with the chat when it is saved. One row for two processes on it.
            let id = b.conv_id.as_deref().unwrap_or(&b.id);
            if known.contains(b.id.as_str()) || known.contains(id) || out.iter().any(|o| o.id == b.id || o.id == id) {
                continue;
            }
            let tool = match b.name.as_str() {
                "Antigravity" => "antigravity",
                "Codex" => "codex",
                "Cursor" => "cursor",
                _ => "claude",
            };
            out.push(ChatItem {
                id: id.to_owned(),
                path: String::new(),
                cwd: b.cwd.clone(),
                mtime: now,
                size: 0,
                title: if b.title.is_empty() { tp("dialog.newChat", &[("name", &b.name)]) } else { b.title.clone() },
                orig_title: String::new(),
                last_prompt: String::new(),
                tool: tool.into(),
            });
        }
        out
    }

    /// The list as it shows, from `all`: the starred chats, then the rest by project, the project with the newest chat first. The
    /// archived ones are in Settings.
    #[allow(clippy::type_complexity)]
    pub(super) fn sections_of<'a>(&'a self, all: Vec<Listed<'a>>, query: &str) -> (Vec<Listed<'a>>, Vec<(&'a str, Vec<Listed<'a>>)>) {
        let mut buf = String::new();
        let mut favs: Vec<Listed> = Vec::new();
        // Each folder, whether it is archived whole, and its chats.
        let mut groups: Vec<(&str, bool, Vec<Listed>)> = Vec::new();
        let mut at: HashMap<&str, usize> = HashMap::new();
        for l in all {
            let i = l.item;
            if !query.is_empty() && !search_hit(&[self.custom_titles.get(&i.id).map_or("", String::as_str), &i.title, &i.orig_title, &i.last_prompt, &i.cwd], query, &mut buf) {
                continue;
            }
            let g = *at.entry(i.cwd.as_str()).or_insert_with(|| {
                groups.push((i.cwd.as_str(), !self.archived_folders.is_empty() && self.archived_folders.contains(&*archive_key(&i.cwd)), Vec::new()));
                groups.len() - 1
            });
            if (groups[g].1 || self.archived.contains(&i.id)) && !self.restored.contains(&i.id) {
                continue;
            }
            if self.favorites.contains(&i.id) { favs.push(l) } else { groups[g].2.push(l) }
        }
        // The starred ones by project too: the project with the newest chat first.
        favs.sort_by_key(|l| at[l.item.cwd.as_str()]);
        (favs, groups.into_iter().filter(|g| !g.2.is_empty()).map(|g| (g.0, g.2)).collect())
    }

    /// The list's folders, each a card: the ones opened from the list first (as they were opened), then the rest by their newest
    /// chat, then those only a terminal of the app is in; each with its terminals over its chats. Searching, only the folders with
    /// something that matches.
    pub(super) fn cards<'a>(&'a self, unsaved: &'a OnceCell<Vec<ChatItem>>) -> Vec<FolderCard<'a>> {
        let query = search_query(&self.query);
        self.cards_of(&*worktree::source(), self.sections_of(self.all(unsaved), &query).1, &query)
    }

    pub(super) fn cards_of<'a>(&'a self, source: &dyn WorktreeSource, groups: Vec<(&'a str, Vec<Listed<'a>>)>, query: &str) -> Vec<FolderCard<'a>> {
        /// The cards as they are made, and where each folder's is.
        struct Cards<'a> {
            list: Vec<FolderCard<'a>>,
            at: HashMap<String, usize>,
        }
        impl Cards<'_> {
            fn card(&mut self, key: String, cwd: &str, is_repo: bool) -> usize {
                *self.at.entry(key).or_insert_with(|| {
                    self.list.push(FolderCard { cwd: cwd.to_owned(), is_repo, ..Default::default() });
                    self.list.len() - 1
                })
            }

            /// A linked worktree's chats and terminals sit in its main repo's card (in the same sub folder of it), in a group of
            /// their own. Anything else is its own folder's card.
            fn home(&mut self, source: &dyn WorktreeSource, cwd: &str) -> (usize, Option<WorktreeInfo>) {
                match place(source, cwd) {
                    (_, Some(w)) if w.linked => {
                        let main = if w.sub.is_empty() { w.main.clone() } else { format!("{}/{}", w.main, w.sub) };
                        let main = native(&main);
                        let (key, info) = place(source, &main);
                        (self.card(key, &main, info.is_some()), Some(w))
                    }
                    (key, info) => (self.card(key, cwd, info.is_some()), None),
                }
            }
        }
        let mut cards = Cards { list: Vec::with_capacity(groups.len()), at: HashMap::with_capacity(groups.len()) };
        for p in self.pinned.iter().filter(|p| !self.archived_folders.contains(&*archive_key(p))) {
            let (key, info) = place(source, p);
            let i = cards.card(key, p, info.is_some());
            cards.list[i].pinned = true;
        }
        for (cwd, items) in groups {
            // Two spellings of one folder (a link, /tmp and /private/tmp) are one card: the chats of both, not the last one's.
            match cards.home(source, cwd) {
                (i, Some(w)) => cards.list[i].add(&w, items, Vec::new()),
                (i, None) if cards.list[i].items.is_empty() => cards.list[i].items = items,
                (i, None) => {
                    cards.list[i].items.extend(items);
                    newest_first(&mut cards.list[i].items);
                }
            }
        }
        let mut buf = String::new();
        for t in self.terminals.iter().filter(|t| query.is_empty() || search_hit(&[&t.title, &t.job, &t.cwd], query, &mut buf)) {
            match cards.home(source, &t.cwd) {
                (i, Some(w)) => cards.list[i].add(&w, Vec::new(), vec![t]),
                (i, None) => cards.list[i].terms.push(t),
            }
        }
        // The worktree with the newest chat first; those with only a terminal after them.
        for g in cards.list.iter_mut().flat_map(|c| &mut c.worktrees) {
            newest_first(&mut g.items);
        }
        let newest = |g: &WorktreeGroup| g.items.first().map_or(0.0, |l| l.item.mtime);
        for c in &mut cards.list {
            c.worktrees.sort_by(|a, b| newest(b).total_cmp(&newest(a)));
        }
        cards.list.retain(|c| query.is_empty() || c.total() > 0);
        cards.list
    }
}
