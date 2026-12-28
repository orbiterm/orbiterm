//! The chats list: what the sidebar keeps (starred, archived, whole folders archived, names, folders opened from the list, folded
//! ones, the deleted chats, the picked ones) and how the saved chats, the live sessions and the app's terminals make folders of
//! cards. `snapshot()` is the typed view of it all, the shape the page's `update()` takes.

use crate::input::{ChatItem, SessionBrief};
use crate::names::ChatNames;
use crate::shortcuts::Shortcuts;
use crate::streamer;
use crate::trash::{self, Roots, TrashedChat};
use crate::util::{distinct_labels, exists, folder_key, native, project_label, search_hit, search_query, tildify};
use crate::worktree::{self, WorktreeInfo, WorktreeSource, place};
use orbiterm_base::{now_ms, prefs, t, tp};
use serde::Serialize;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};

/// One of the app's terminals with no Claude in it, in the chats list: the folder it was opened in, what runs in it, whether its
/// window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TermRow {
    pub id: String,
    pub cwd: String,
    pub title: String,
    pub job: String,
    pub shown: bool,
}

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

    fn add(&mut self, w: &WorktreeInfo, items: Vec<Listed<'a>>, terms: Vec<&'a TermRow>) {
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
fn chats_of<'a>(cards: &[FolderCard<'a>], keys: &HashSet<String>) -> Vec<Listed<'a>> {
    let whole = |c: &FolderCard| keys.contains(&folder_key(&c.cwd));
    let tops: HashSet<&str> = cards.iter().flat_map(|c| c.worktrees.iter().filter(|g| whole(c) || keys.contains(&folder_key(&g.top)))).map(|g| g.top.as_str()).collect();
    let own = cards.iter().filter(|c| whole(c)).flat_map(|c| &c.items);
    own.chain(cards.iter().flat_map(|c| &c.worktrees).filter(|g| tops.contains(g.top.as_str())).flat_map(|g| &g.items)).copied().collect()
}

/// How an archived folder is kept: the Mac's by its path as the chats have it, Windows' by its key (as each app keeps it).
fn archive_key(cwd: &str) -> Cow<'_, str> {
    if cfg!(windows) { Cow::Owned(folder_key(cwd)) } else { Cow::Borrowed(cwd) }
}

/// Newest first; the ones that belong together stay as they were.
fn newest_first(v: &mut [Listed]) {
    v.sort_by(|a, b| b.item.mtime.total_cmp(&a.item.mtime));
}

/// Chats shown at the most per folder (or worktree) before "+N more".
pub const FIRST_CHATS: usize = 5;

fn load_set(key: &str) -> HashSet<String> {
    match prefs::get(key) {
        Some(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        _ => HashSet::new(),
    }
}

fn save_set(key: &str, s: &HashSet<String>) {
    let mut v: Vec<&String> = s.iter().collect();
    v.sort();
    prefs::set(key, json!(v));
}

pub struct SidebarModel {
    pub items: Vec<ChatItem>,
    pub briefs: HashMap<String, SessionBrief>,
    pub open_in_tabs: HashSet<String>,
    pub active_session_id: Option<String>,
    pub query: String,
    pub expanded: HashSet<String>,
    favorites: HashSet<String>,
    archived: HashSet<String>,
    archived_folders: HashSet<String>,
    restored: HashSet<String>,
    /// A copy of the names typed (`ChatNames` has them), and which one it is a copy of.
    custom_titles: HashMap<String, String>,
    names_version: u64,
    pub terminals: Vec<TermRow>,
    pinned: Vec<String>,
    folded: HashSet<String>,
    trash: BTreeMap<String, TrashedChat>,
    erasing: HashSet<String>,
    pub selected_chats: HashSet<String>,
    /// The picked folders' keys (`FolderSection.key`).
    pub selected_folders: HashSet<String>,
    last_picked: Option<String>,
    watching: HashSet<String>,
}

impl Default for SidebarModel {
    fn default() -> Self {
        Self::new()
    }
}

impl SidebarModel {
    /// Reads what was kept across launches.
    pub fn new() -> Self {
        let titles: HashMap<String, String> = match prefs::get("chatTitles") {
            Some(Value::Object(m)) => m.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).collect(),
            _ => HashMap::new(),
        };
        ChatNames::set(&titles);
        let pinned = match prefs::get("chatListPinned") {
            Some(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
            _ => Vec::new(),
        };
        Self {
            items: Vec::new(),
            briefs: HashMap::new(),
            open_in_tabs: HashSet::new(),
            active_session_id: None,
            query: String::new(),
            expanded: HashSet::new(),
            favorites: load_set("chatFavorites"),
            archived: load_set("chatArchived"),
            archived_folders: load_set("chatArchivedFolders").iter().map(|c| archive_key(c).into_owned()).collect(),
            restored: load_set("chatRestored"),
            custom_titles: titles,
            names_version: ChatNames::version(),
            terminals: Vec::new(),
            pinned,
            folded: load_set("chatFolded"),
            trash: trash::load(),
            erasing: HashSet::new(),
            selected_chats: HashSet::new(),
            selected_folders: HashSet::new(),
            last_picked: None,
            watching: HashSet::new(),
        }
    }

    // ---------- what is kept ----------

    fn keep_favorites(&self) {
        save_set("chatFavorites", &self.favorites);
    }
    fn keep_archived(&self) {
        save_set("chatArchived", &self.archived);
    }
    fn keep_archived_folders(&self) {
        save_set("chatArchivedFolders", &self.archived_folders);
    }
    fn keep_restored(&self) {
        save_set("chatRestored", &self.restored);
    }
    fn keep_folded(&self) {
        save_set("chatFolded", &self.folded);
    }
    fn keep_pinned(&self) {
        prefs::set("chatListPinned", json!(self.pinned));
    }
    /// The names as they are now: an AI's own rename can have taken the place of one meanwhile, on the engine's thread.
    fn read_names(&mut self) {
        let now = ChatNames::version();
        if now != self.names_version {
            self.custom_titles = ChatNames::typed();
            self.names_version = now;
        }
    }
    fn keep_trash(&self) {
        trash::save(&self.trash);
    }

    pub fn favorites(&self) -> &HashSet<String> {
        &self.favorites
    }
    pub fn custom_titles(&self) -> &HashMap<String, String> {
        &self.custom_titles
    }
    pub fn pinned(&self) -> &[String] {
        &self.pinned
    }
    pub fn folded(&self) -> &HashSet<String> {
        &self.folded
    }
    pub fn trash(&self) -> &BTreeMap<String, TrashedChat> {
        &self.trash
    }
    pub fn archived_folders(&self) -> &HashSet<String> {
        &self.archived_folders
    }

    /// The engine's list changed, or the live sessions did: the deleted ones that run again come back, and a star given before the
    /// conversation was known moves to it.
    pub fn set_briefs(&mut self, briefs: HashMap<String, SessionBrief>) {
        self.briefs = briefs;
        self.read_names();
        self.revive_running();
        self.star_conversations();
    }

    // ---------- folders opened from the list ----------

    pub fn pin(&mut self, cwd: &str) {
        let key = folder_key(cwd);
        if self.archived_folders.contains(&*archive_key(cwd)) {
            self.set_folder(cwd, false);
        }
        self.pinned.retain(|p| folder_key(p) != key);
        self.pinned.insert(0, cwd.to_owned());
        self.keep_pinned();
    }

    pub fn unpin(&mut self, cwd: &str) {
        let key = folder_key(cwd);
        self.pinned.retain(|p| folder_key(p) != key);
        self.keep_pinned();
    }

    pub fn toggle_fold(&mut self, cwd: &str) {
        let key = folder_key(cwd);
        if !self.folded.remove(&key) {
            self.folded.insert(key);
        }
        self.keep_folded();
    }

    // ---------- names ----------

    pub fn title_of(&self, item: &ChatItem) -> String {
        let real = self.real_title(item);
        if streamer::on() { streamer::fake("title", real) } else { real.to_owned() }
    }

    fn real_title<'a>(&'a self, item: &'a ChatItem) -> &'a str {
        match self.custom_titles.get(&item.id) {
            Some(name) => name,
            None if item.title.is_empty() => &item.last_prompt,
            None => &item.title,
        }
    }

    /// A folder's path as the list shows it (in a tooltip).
    pub fn shown_path(&self, cwd: &str) -> String {
        if streamer::on() { streamer::folder(cwd) } else { tildify(cwd) }
    }

    /// A new name for a chat; empty gives it back its own. At most 120 characters.
    pub fn rename(&mut self, id: &str, name: &str) {
        let clean: String = name.trim().chars().take(120).collect();
        ChatNames::give(id, Some(clean.as_str()).filter(|c| !c.is_empty()));
        self.read_names();
    }

    pub fn labels(&self, cwds: &[String]) -> HashMap<String, String> {
        if !streamer::on() {
            return distinct_labels(cwds, 2);
        }
        cwds.iter().map(|c| (c.clone(), streamer::project(c))).collect()
    }

    // ---------- picking ----------

    /// A click on a folder's header: this folder in or out of the picked ones (for archiving them all at once).
    pub fn select_folder(&mut self, cwd: &str) {
        self.selected_chats.clear();
        self.last_picked = None;
        let key = folder_key(cwd);
        if !self.selected_folders.remove(&key) {
            self.selected_folders.insert(key);
        }
    }

    pub fn set_selected_folders(&mut self, archived: bool) {
        // All found before the first one changes: an archived main folder's card is gone, and its worktrees' strips with it.
        let picked = std::mem::take(&mut self.selected_folders);
        let cwds: HashSet<String> = picked.iter().flat_map(|k| self.folder_cwds(k)).collect();
        self.set_folders(&cwds, archived);
    }

    /// The chats as this model's own `query` and `expanded` would show them, top to bottom (a folded folder's, those behind "+N more"
    /// and those with a live card aren't shown).
    fn shown_chats(&self) -> Vec<String> {
        let unsaved = OnceCell::new();
        let query = search_query(&self.query);
        let (favs, groups) = self.sections_of(self.all(&unsaved), &query);
        let mut out: Vec<String> = favs.iter().map(|l| l.item.id.clone()).collect();
        for card in self.cards_of(&*worktree::source(), groups, &query) {
            let strips = [(folder_key(&card.cwd), &card.items)].into_iter().chain(card.worktrees.iter().map(|g| (folder_key(&g.top), &g.items)));
            for (key, items) in strips {
                if self.folded.contains(&key) && query.is_empty() {
                    continue;
                }
                let all = self.expanded.contains(&key) || !query.is_empty();
                let rows = items.iter().filter(|l| l.brief.is_none_or(|b| !b.live)).map(|l| l.item.id.clone());
                out.extend(rows.take(if all { usize::MAX } else { FIRST_CHATS }));
            }
        }
        out
    }

    /// The picked chats still in the list.
    pub fn picked_chats(&self) -> Vec<ChatItem> {
        self.everything().into_iter().filter(|i| self.selected_chats.contains(&i.id)).collect()
    }

    /// Cmd-click, or a click while some are picked: this chat in or out of the picked ones.
    pub fn pick(&mut self, id: &str) {
        self.selected_folders.clear();
        if !self.selected_chats.remove(id) {
            self.selected_chats.insert(id.to_owned());
        }
        self.last_picked = Some(id.to_owned());
    }

    /// Shift-click: every chat shown from the one picked last to this one, by this model's own search and opened folders.
    pub fn pick_up_to(&mut self, id: &str) {
        let shown = self.shown_chats();
        self.pick_among(id, &shown);
    }

    /// The same among the rows really on screen, top to bottom (`ListView::shown_ids`): a list that keeps its own search and opened
    /// folders must say what it shows, or chats nobody saw would be picked with the rest.
    pub fn pick_among(&mut self, id: &str, shown: &[String]) {
        let from = self.last_picked.as_ref().and_then(|l| shown.iter().position(|s| s == l));
        let to = shown.iter().position(|s| s == id);
        let (Some(from), Some(to)) = (from, to) else {
            if !self.selected_chats.contains(id) {
                self.pick(id);
            }
            return;
        };
        self.selected_folders.clear();
        self.selected_chats.extend(shown[from.min(to)..=from.max(to)].iter().cloned());
    }

    pub fn clear_picked(&mut self) {
        self.selected_chats.clear();
        self.selected_folders.clear();
        self.last_picked = None;
    }

    /// The picked chats into the archive.
    pub fn archive_picked(&mut self) {
        for item in self.picked_chats() {
            if !self.is_archived(&item) {
                self.toggle_archived(&item);
            }
        }
        self.clear_picked();
    }

    /// The chats a folder's card shows (not its archived or starred ones), its worktrees' too, for deleting a whole folder's. A
    /// worktree's own key gives its own.
    pub fn chats_in_folders(&self, cwds: &HashSet<String>) -> Vec<String> {
        let keys: HashSet<String> = cwds.iter().map(|c| folder_key(c)).collect();
        let unsaved = OnceCell::new();
        chats_of(&self.cards(&unsaved), &keys).into_iter().map(|l| l.item.id.clone()).collect()
    }

    // ---------- deleting chats ----------

    /// Whether a chat can be deleted here: a saved conversation of Claude Code's, Codex's, Antigravity's or Cursor's, not running
    /// (a running one is ended first).
    pub fn can_delete(&self, item: &ChatItem, roots: &Roots) -> bool {
        self.brief_for(item).is_none_or(|b| !b.live) && trash::deletable(&item.tool, &item.path, &item.id, roots)
    }

    /// Of the chats named: those that can be deleted, how many can't because they run, and how many others can't.
    pub fn deletable(&self, ids: &[String], roots: &Roots) -> (Vec<ChatItem>, usize, usize) {
        let wanted: HashSet<&String> = ids.iter().collect();
        let (mut chats, mut running, mut others) = (Vec::new(), 0, 0);
        for item in self.everything().into_iter().filter(|i| wanted.contains(&i.id)) {
            if self.can_delete(&item, roots) {
                chats.push(item);
            } else if self.brief_for(&item).is_some_and(|b| b.live) {
                running += 1;
            } else {
                others += 1;
            }
        }
        (chats, running, others)
    }

    /// Into the trash: out of the list (and the favorites), kept 30 days.
    pub fn delete(&mut self, chats: &[ChatItem], roots: &Roots) {
        let now = now_ms();
        for item in chats {
            // One that runs again since it was asked about stays, and keeps its star.
            if !self.can_delete(item, roots) {
                continue;
            }
            // Its real title: streamer mode's made-up one would stay after the stream (`trash_list` makes one up when it shows it).
            let chat = TrashedChat { id: item.id.clone(), title: self.real_title(item).to_owned(), cwd: item.cwd.clone(), tool: item.tool.clone(), path: item.path.clone(), at: now };
            self.trash.insert(item.id.clone(), chat);
            self.favorites.remove(&item.id);
        }
        self.keep_favorites();
        self.keep_trash();
        self.clear_picked();
    }

    /// Out of the trash, back where it was in the list.
    pub fn put_back(&mut self, id: &str) {
        if self.trash.remove(id).is_some() {
            self.keep_trash();
        }
    }

    pub fn put_back_all(&mut self) {
        self.trash.clear();
        self.keep_trash();
    }

    /// A deleted chat that runs again (continued in a terminal: `claude --resume`, `codex resume`, `agy --conversation`,
    /// `cursor-agent --resume`) comes back: it's in use.
    fn revive_running(&mut self) {
        if self.trash.is_empty() {
            return;
        }
        let mut changed = false;
        for b in self.briefs.values().filter(|b| b.live) {
            changed |= self.trash.remove(&b.id).is_some();
            if let Some(conv) = &b.conv_id {
                changed |= self.trash.remove(conv).is_some();
            }
        }
        if changed {
            self.keep_trash();
        }
    }

    /// A chat starred before its conversation was known (Antigravity's, Codex's, Cursor's go by their live id, "ai:<pid>:<start>",
    /// until then): the star moves to the conversation, the id its row and its saved chat have.
    fn star_conversations(&mut self) {
        if self.favorites.is_empty() {
            return;
        }
        let mut next = self.favorites.clone();
        for b in self.briefs.values() {
            if let Some(conv) = b.conv_id.as_ref().filter(|c| **c != b.id)
                && next.remove(&b.id)
            {
                next.insert(conv.clone());
            }
        }
        if next != self.favorites {
            self.favorites = next;
            self.keep_favorites();
        }
    }

    /// First half of deleting for good: these chats leave the trash and count as being deleted (not back in the list). Run
    /// `erase_files` on each (off the main thread), then `finish_erase`.
    pub fn begin_erase(&mut self, ids: &[String]) -> Vec<TrashedChat> {
        let chats: Vec<TrashedChat> = ids.iter().filter_map(|i| self.trash.get(i).cloned()).collect();
        if chats.is_empty() {
            return chats;
        }
        for c in &chats {
            self.erasing.insert(c.id.clone());
            self.trash.remove(&c.id);
        }
        self.keep_trash();
        chats
    }

    /// Second half: one that couldn't be deleted just now (its tool held its list) stays in the trash, to be tried again; the
    /// others' names and marks here go with them. True when the list of saved chats must be read again.
    pub fn finish_erase(&mut self, chats: &[TrashedChat], failed: &[String]) -> bool {
        for c in chats {
            self.erasing.remove(&c.id);
        }
        for c in chats.iter().filter(|c| failed.contains(&c.id)) {
            self.trash.entry(c.id.clone()).or_insert_with(|| c.clone());
        }
        let done: HashSet<&String> = chats.iter().map(|c| &c.id).filter(|i| !failed.contains(i)).collect();
        for d in &done {
            self.favorites.remove(*d);
            self.archived.remove(*d);
            self.restored.remove(*d);
        }
        // Until the engine has read the folders again its list still has them.
        self.items.retain(|i| !done.contains(&i.id));
        ChatNames::forget(done.iter().map(|d| d.as_str()));
        self.read_names();
        self.keep_trash();
        self.keep_favorites();
        self.keep_archived();
        self.keep_restored();
        !done.is_empty()
    }

    /// Deletes the files of these chats; the ids that could not be deleted.
    pub fn erase_files(chats: &[TrashedChat], roots: &Roots) -> Vec<String> {
        chats.iter().filter(|c| !trash::erase(c, roots)).map(|c| c.id.clone()).collect()
    }

    /// Both halves in one, for a caller with a thread of its own: True when the list must be read again.
    pub fn erase(&mut self, ids: &[String], roots: &Roots) -> bool {
        let chats = self.begin_erase(ids);
        let failed = Self::erase_files(&chats, roots);
        self.finish_erase(&chats, &failed)
    }

    /// The deleted chats, once the 30 days of one of them are over: `trash::due` reads from the disk (off the main thread) which
    /// go for good, and which come back because they were written to since (continued while the app was closed). Then `apply_due`.
    pub fn trash_over(&self) -> Option<BTreeMap<String, TrashedChat>> {
        let now = now_ms();
        self.trash.values().any(|c| trash::expired(c, now)).then(|| self.trash.clone())
    }

    /// Only what is still as it was read: one put back meanwhile stays. Returns what to delete from the disk.
    pub fn apply_due(&mut self, due: &trash::Due) -> Vec<String> {
        for c in &due.put_back {
            if self.trash.get(&c.id) == Some(c) {
                self.trash.remove(&c.id);
            }
        }
        self.keep_trash();
        due.erase.iter().filter(|c| self.trash.get(&c.id) == Some(c)).map(|c| c.id.clone()).collect()
    }

    /// For Settings: the deleted chats by folder, the one deleted last first, each with the days it has left.
    pub fn trash_list(&self) -> Value {
        let now = now_ms();
        let title = |c: &TrashedChat| if streamer::on() { streamer::fake("title", &c.title) } else { c.title.clone() };
        let mut order: Vec<String> = Vec::new();
        let mut map: HashMap<&str, Vec<&TrashedChat>> = HashMap::new();
        let mut all: Vec<&TrashedChat> = self.trash.values().collect();
        all.sort_by(|a, b| b.at.total_cmp(&a.at));
        for c in all {
            if !map.contains_key(c.cwd.as_str()) {
                order.push(c.cwd.clone());
            }
            map.entry(c.cwd.as_str()).or_default().push(c);
        }
        let names = self.labels(&order);
        Value::Array(
            order
                .iter()
                .map(|cwd| {
                    let chats: Vec<Value> = map[cwd.as_str()].iter().map(|c| json!({"id": c.id, "title": title(c), "tool": c.tool, "days": trash::days_left(c.at, now)})).collect();
                    json!({"cwd": cwd, "label": names.get(cwd).cloned().unwrap_or_else(|| project_label(cwd)), "chats": chats})
                })
                .collect(),
        )
    }

    // ---------- archive and stars ----------

    pub fn is_archived(&self, item: &ChatItem) -> bool {
        (self.archived.contains(&item.id) || self.archived_folders.contains(&*archive_key(&item.cwd))) && !self.restored.contains(&item.id)
    }

    pub fn toggle_favorite(&mut self, item: &ChatItem) {
        if self.favorites.remove(&item.id) {
            self.keep_favorites();
            return;
        }
        self.favorites.insert(item.id.clone());
        self.keep_favorites();
        if self.is_archived(item) {
            self.toggle_archived(item);
        }
    }

    /// One chat in or out of the archive; out of an archived folder, it alone comes back.
    pub fn toggle_archived(&mut self, item: &ChatItem) {
        if self.is_archived(item) {
            self.archived.remove(&item.id);
            if self.archived_folders.contains(&*archive_key(&item.cwd)) {
                self.restored.insert(item.id.clone());
            }
        } else {
            self.archived.insert(item.id.clone());
            self.restored.remove(&item.id);
            self.favorites.remove(&item.id);
        }
        self.keep_archived();
        self.keep_restored();
        self.keep_favorites();
    }

    /// A whole folder in or out of the archive (by its path or its key). Out, everything in it comes back, chats archived one by one
    /// too.
    pub fn set_folder(&mut self, cwd: &str, on: bool) {
        let cwds = self.folder_cwds(cwd);
        self.set_folders(&cwds, on);
    }

    /// Every folder a strip of the list stands for, as its chats have them: a card's own (two spellings of it, a link and what it
    /// leads to, are one card) and its worktrees', for what the card shows is what's archived; a worktree's strip only its own. One
    /// that isn't on the list (it is archived) stands for itself.
    fn folder_cwds(&self, cwd: &str) -> HashSet<String> {
        let key = folder_key(cwd);
        let unsaved = OnceCell::new();
        let cards = self.cards(&unsaved);
        // Its path as the list has it: a key (Windows' is in small letters) isn't one.
        let listed = cards.iter().map(|c| c.cwd.as_str()).chain(cards.iter().flat_map(|c| &c.worktrees).map(|g| g.top.as_str())).find(|p| folder_key(p) == key);
        let own = listed.map_or(Cow::Borrowed(cwd), native).into_owned();
        chats_of(&cards, &HashSet::from([key])).into_iter().map(|l| l.item.cwd.clone()).chain([own]).collect()
    }

    fn set_folders(&mut self, cwds: &HashSet<String>, on: bool) {
        let keys: HashSet<String> = cwds.iter().map(|c| archive_key(c).into_owned()).collect();
        let ids: Vec<String> = self.everything().into_iter().filter(|i| keys.contains(&*archive_key(&i.cwd))).map(|i| i.id).collect();
        if on {
            for i in &ids {
                self.restored.remove(i);
                self.favorites.remove(i);
            }
            self.archived_folders.extend(keys);
            // Archived, a folder opened from the list leaves it too.
            let gone: HashSet<String> = cwds.iter().map(|c| folder_key(c)).collect();
            self.pinned.retain(|p| !gone.contains(&folder_key(p)));
            self.keep_pinned();
        } else {
            for k in &keys {
                self.archived_folders.remove(k);
            }
            for i in &ids {
                self.archived.remove(i);
                self.restored.remove(i);
            }
        }
        self.keep_archived();
        self.keep_archived_folders();
        self.keep_restored();
        self.keep_favorites();
    }

    pub fn restore(&mut self, id: &str) {
        if let Some(item) = self.everything().into_iter().find(|i| i.id == id)
            && self.is_archived(&item)
        {
            self.toggle_archived(&item);
        }
    }

    pub fn restore_all(&mut self) {
        self.archived.clear();
        self.archived_folders.clear();
        self.restored.clear();
        self.keep_archived();
        self.keep_archived_folders();
        self.keep_restored();
    }

    /// For Settings: the archived chats by folder, each folder's newest first.
    pub fn archived_list(&self) -> Value {
        let mut order: Vec<String> = Vec::new();
        let mut map: HashMap<String, Vec<ChatItem>> = HashMap::new();
        for it in self.everything().into_iter().filter(|i| self.is_archived(i)) {
            if !map.contains_key(&it.cwd) {
                order.push(it.cwd.clone());
            }
            map.entry(it.cwd.clone()).or_default().push(it);
        }
        let names = self.labels(&order);
        Value::Array(
            order
                .iter()
                .map(|cwd| {
                    let chats: Vec<Value> = map[cwd].iter().map(|i| json!({"id": i.id, "title": self.title_of(i), "at": i.mtime})).collect();
                    json!({"cwd": cwd, "label": names.get(cwd).cloned().unwrap_or_else(|| project_label(cwd)), "whole": self.archived_folders.contains(&*archive_key(cwd)), "chats": chats})
                })
                .collect(),
        )
    }

    // ---------- the list ----------

    /// The saved chats in the list or its archive: not the deleted ones (Settings, deleted chats).
    pub fn saved_count(&self) -> usize {
        self.items.iter().filter(|i| !self.trash.contains_key(&i.id) && !self.erasing.contains(&i.id)).count()
    }

    /// The live brief matching a chat row (by session id for Claude, by conversation id for the others).
    pub fn brief_for(&self, item: &ChatItem) -> Option<&SessionBrief> {
        self.briefs.get(&item.id).or_else(|| self.briefs.values().filter(|b| b.conv_id.as_deref() == Some(item.id.as_str())).min_by_key(|b| (!b.live, &b.id)))
    }

    /// `brief_for` of every chat at once: of two sessions on one conversation, a live one.
    fn brief_index(&self) -> HashMap<&str, &SessionBrief> {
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
    fn all<'a>(&'a self, unsaved: &'a OnceCell<Vec<ChatItem>>) -> Vec<Listed<'a>> {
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
    fn unsaved(&self, known: &HashSet<&str>) -> Vec<ChatItem> {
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
    fn sections_of<'a>(&'a self, all: Vec<Listed<'a>>, query: &str) -> (Vec<Listed<'a>>, Vec<(&'a str, Vec<Listed<'a>>)>) {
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
    fn cards<'a>(&'a self, unsaved: &'a OnceCell<Vec<ChatItem>>) -> Vec<FolderCard<'a>> {
        let query = search_query(&self.query);
        self.cards_of(&*worktree::source(), self.sections_of(self.all(unsaved), &query).1, &query)
    }

    fn cards_of<'a>(&'a self, source: &dyn WorktreeSource, groups: Vec<(&'a str, Vec<Listed<'a>>)>, query: &str) -> Vec<FolderCard<'a>> {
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

    // ---------- the page's snapshot ----------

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
    fn draw(&self, source: &dyn WorktreeSource) -> (Snapshot, HashSet<String>) {
        let streamer_on = streamer::on();
        let unsaved = OnceCell::new();
        let query = search_query(&self.query);
        let (favs, groups) = self.sections_of(self.all(&unsaved), &query);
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
            live: self.briefs.values().filter(|b| b.live).count(),
            folders,
            folded,
            active: self.active_session_id.clone(),
            active_alt: None,
            chats_key: shortcuts.label(&shortcuts.combo("chatsList")),
        };
        (snap, tops)
    }

    pub fn snapshot_json(&mut self) -> String {
        serde_json::to_string(&self.snapshot()).unwrap_or_else(|e| {
            tracing::warn!("cannot write the list: {e}");
            "null".into()
        })
    }
}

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
    pub live: usize,
    pub folders: BTreeMap<String, FolderView>,
    pub folded: Vec<String>,
    pub active: Option<String>,
    #[serde(rename = "activeAlt")]
    pub active_alt: Option<String>,
    #[serde(rename = "chatsKey")]
    pub chats_key: String,
}
