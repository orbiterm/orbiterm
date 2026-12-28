//! The chats list: what the sidebar keeps (starred, archived, whole folders archived, names, folders opened from the list, folded
//! ones, the deleted chats, the picked ones) and how the saved chats, the live sessions and the app's terminals make folders of
//! cards. `snapshot()` is the typed view of it all, the shape the page's `update()` takes.

use crate::input::{ChatItem, SessionBrief};
use crate::names::ChatNames;
use crate::shortcuts::Shortcuts;
use crate::streamer;
use crate::trash::{self, Roots, TrashedChat};
use crate::util::{distinct_labels, exists, folder_key, project_label, tildify};
use crate::worktree::{self, WorktreeInfo};
use orbiterm_base::{now_ms, prefs, t, tp};
use serde::Serialize;
use serde_json::{Value, json};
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
pub struct WorktreeGroup {
    pub top: String,
    pub branch: String,
    pub items: Vec<ChatItem>,
    pub terms: Vec<TermRow>,
}

impl WorktreeGroup {
    /// Its folder is gone (deleted by hand): the chats are still saved.
    pub fn gone(&self) -> bool {
        !exists(std::path::Path::new(&self.top))
    }
}

/// A folder of the chats list: its chats, the app's terminals in it, and whether it was opened from the list.
#[derive(Clone, Debug, Default)]
pub struct FolderCard {
    pub cwd: String,
    pub items: Vec<ChatItem>,
    pub terms: Vec<TermRow>,
    pub pinned: bool,
    /// Its linked worktrees, each a group inside the card.
    pub worktrees: Vec<WorktreeGroup>,
    /// Whether the folder is in a git repo: only then a worktree can be made from it.
    pub is_repo: bool,
}

impl FolderCard {
    /// What the card shows: its own and its worktrees' chats and terminals.
    pub fn total(&self) -> usize {
        self.items.len() + self.terms.len() + self.worktrees.iter().map(|g| g.items.len() + g.terms.len()).sum::<usize>()
    }

    fn add(&mut self, w: &WorktreeInfo, items: Vec<ChatItem>, terms: Vec<TermRow>) {
        if let Some(g) = self.worktrees.iter_mut().find(|g| g.top == w.top) {
            g.items.extend(items);
            g.terms.extend(terms);
        } else {
            self.worktrees.push(WorktreeGroup { top: w.top.clone(), branch: w.branch.clone(), items, terms });
        }
    }
}

/// Chats the list is made of at the most per folder before "+N more", and per worktree.
pub const FIRST_CHATS: usize = 5;
pub const FIRST_WORKTREE_CHATS: usize = 3;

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
    custom_titles: HashMap<String, String>,
    pub terminals: Vec<TermRow>,
    pinned: Vec<String>,
    folded: HashSet<String>,
    trash: BTreeMap<String, TrashedChat>,
    erasing: HashSet<String>,
    pub selected_chats: HashSet<String>,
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
            archived_folders: load_set("chatArchivedFolders"),
            restored: load_set("chatRestored"),
            custom_titles: titles,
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
    fn keep_titles(&self) {
        prefs::set("chatTitles", json!(self.custom_titles));
        ChatNames::set(&self.custom_titles);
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
        self.revive_running();
        self.star_conversations();
    }

    // ---------- folders opened from the list ----------

    pub fn pin(&mut self, cwd: &str) {
        let key = folder_key(cwd);
        if self.archived_folders.contains(cwd) {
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
        let real = self.custom_titles.get(&item.id).cloned().unwrap_or_else(|| if item.title.is_empty() { item.last_prompt.clone() } else { item.title.clone() });
        if streamer::on() { streamer::fake("title", &real) } else { real }
    }

    /// A folder's path as the list shows it (in a tooltip).
    pub fn shown_path(&self, cwd: &str) -> String {
        if streamer::on() { streamer::folder(cwd) } else { tildify(cwd) }
    }

    /// A new name for a chat; empty gives it back its own. At most 120 characters.
    pub fn rename(&mut self, id: &str, name: &str) {
        let clean: String = name.trim().chars().take(120).collect();
        if clean.is_empty() {
            self.custom_titles.remove(id);
        } else {
            self.custom_titles.insert(id.to_owned(), clean);
        }
        self.keep_titles();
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
        if !self.selected_folders.remove(cwd) {
            self.selected_folders.insert(cwd.to_owned());
        }
    }

    pub fn set_selected_folders(&mut self, archived: bool) {
        for cwd in std::mem::take(&mut self.selected_folders) {
            self.set_folder(&cwd, archived);
        }
    }

    /// The chats as the list shows them now, top to bottom (a folded folder's and those behind "+N more" aren't shown).
    fn shown_chats(&self) -> Vec<ChatItem> {
        let mut out = self.sections().0;
        for card in self.cards() {
            if self.folded.contains(&folder_key(&card.cwd)) && self.query.is_empty() {
                continue;
            }
            let all = self.expanded.contains(&card.cwd) || !self.query.is_empty();
            let take = |v: &[ChatItem], n: usize| if all { v.to_vec() } else { v.iter().take(n).cloned().collect() };
            out.extend(take(&card.items, FIRST_CHATS));
            for g in &card.worktrees {
                out.extend(take(&g.items, FIRST_WORKTREE_CHATS));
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

    /// Shift-click: every chat shown from the one picked last to this one.
    pub fn pick_up_to(&mut self, id: &str) {
        let shown: Vec<String> = self.shown_chats().into_iter().map(|c| c.id).collect();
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

    /// The chats a folder's card shows (not its archived or starred ones), for deleting a whole folder's.
    pub fn chats_in_folders(&self, cwds: &HashSet<String>) -> Vec<String> {
        let keys: HashSet<String> = cwds.iter().map(|c| folder_key(c)).collect();
        self.cards()
            .into_iter()
            .filter(|c| keys.contains(&folder_key(&c.cwd)))
            .flat_map(|c| c.items.into_iter().map(|i| i.id).chain(c.worktrees.into_iter().flat_map(|g| g.items.into_iter().map(|i| i.id))).collect::<Vec<_>>())
            .collect()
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
        let ok: Vec<&ChatItem> = chats.iter().filter(|i| self.can_delete(i, roots)).collect();
        for item in ok {
            let chat = TrashedChat { id: item.id.clone(), title: self.title_of(item), cwd: item.cwd.clone(), tool: item.tool.clone(), path: item.path.clone(), at: now };
            self.trash.insert(item.id.clone(), chat);
        }
        for c in chats {
            self.favorites.remove(&c.id);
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
            self.custom_titles.remove(*d);
        }
        self.keep_trash();
        self.keep_favorites();
        self.keep_archived();
        self.keep_restored();
        self.keep_titles();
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

    /// The chats whose 30 days are over, and what is due of them (read from disk: call off the main thread). One written to since
    /// it was deleted (continued while the app was closed) comes back instead: `apply_due`.
    pub fn read_due(&self, roots: &Roots) -> Option<trash::Due> {
        let now = now_ms();
        self.trash.values().any(|c| trash::expired(c, now)).then(|| trash::due(&self.trash, now, roots))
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
                    let chats: Vec<Value> = map[cwd.as_str()].iter().map(|c| json!({"id": c.id, "title": c.title, "tool": c.tool, "days": trash::days_left(c.at, now)})).collect();
                    json!({"cwd": cwd, "label": names.get(cwd).cloned().unwrap_or_else(|| project_label(cwd)), "chats": chats})
                })
                .collect(),
        )
    }

    // ---------- archive and stars ----------

    pub fn is_archived(&self, item: &ChatItem) -> bool {
        (self.archived.contains(&item.id) || self.archived_folders.contains(&item.cwd)) && !self.restored.contains(&item.id)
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
            if self.archived_folders.contains(&item.cwd) {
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

    /// A whole folder in or out of the archive. Out, everything in it comes back, chats archived one by one too.
    pub fn set_folder(&mut self, cwd: &str, on: bool) {
        let mut ids: HashSet<String> = self.groups().into_iter().find(|g| g.0 == cwd).map(|g| g.1.into_iter().map(|i| i.id).collect()).unwrap_or_default();
        // A card's worktrees go with it: what the card shows is what's archived.
        let mut cwds: HashSet<String> = HashSet::from([cwd.to_owned()]);
        if let Some(card) = self.cards().into_iter().find(|c| folder_key(&c.cwd) == folder_key(cwd)) {
            for g in &card.worktrees {
                for i in &g.items {
                    ids.insert(i.id.clone());
                    cwds.insert(i.cwd.clone());
                }
            }
        }
        if on {
            self.archived_folders.extend(cwds);
            for i in &ids {
                self.restored.remove(i);
                self.favorites.remove(i);
            }
            // Archived, a folder opened from the list leaves it too.
            self.unpin(cwd);
        } else {
            for c in &cwds {
                self.archived_folders.remove(c);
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
                    let chats: Vec<Value> = map[cwd].iter().map(|i| json!({"id": i.id, "title": if i.title.is_empty() { &i.last_prompt } else { &i.title }, "at": i.mtime})).collect();
                    json!({"cwd": cwd, "label": names.get(cwd).cloned().unwrap_or_else(|| project_label(cwd)), "whole": self.archived_folders.contains(cwd), "chats": chats})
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
        self.briefs.get(&item.id).or_else(|| self.briefs.values().find(|b| b.conv_id.as_deref() == Some(item.id.as_str())))
    }

    /// Every chat, newest first; live sessions without a saved title too. The deleted ones aren't among them.
    pub fn everything(&self) -> Vec<ChatItem> {
        let mut all: Vec<ChatItem> = self.items.iter().filter(|i| !self.trash.contains_key(&i.id) && !self.erasing.contains(&i.id)).cloned().collect();
        let mut known: HashSet<String> = self.items.iter().map(|i| i.id.clone()).collect();
        let now = now_ms();
        // Stable order for the unsaved ones: the same list makes the same snapshot.
        let mut live: Vec<&SessionBrief> = self.briefs.values().filter(|b| b.live).collect();
        live.sort_by(|a, b| a.id.cmp(&b.id));
        for b in live {
            if known.contains(&b.id) || b.conv_id.as_ref().is_some_and(|c| known.contains(c)) || b.cwd.is_empty() {
                continue;
            }
            let tool = match b.name.as_str() {
                "Antigravity" => "antigravity",
                "Codex" => "codex",
                "Cursor" => "cursor",
                _ => "claude",
            };
            // By its conversation once known (the id its saved chat will have, and its tab's and HUD's stars use): a star, a name
            // or an archive given now stays with the chat when it is saved. One row for two processes on it.
            let id = b.conv_id.clone().unwrap_or_else(|| b.id.clone());
            known.insert(id.clone());
            all.push(ChatItem {
                id,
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
        all.sort_by(|a, b| b.mtime.total_cmp(&a.mtime));
        all
    }

    /// Projects ordered by their most recent chat; live sessions without a saved title still show up.
    pub fn groups(&self) -> Vec<(String, Vec<ChatItem>)> {
        let mut all = self.everything();
        let q = self.query.trim().to_lowercase();
        if !q.is_empty() {
            all.retain(|i| format!("{} {} {} {} {}", self.custom_titles.get(&i.id).map_or("", String::as_str), i.title, i.orig_title, i.last_prompt, i.cwd).to_lowercase().contains(&q));
        }
        let mut order: Vec<String> = Vec::new();
        let mut map: HashMap<String, Vec<ChatItem>> = HashMap::new();
        for it in all {
            if !map.contains_key(&it.cwd) {
                order.push(it.cwd.clone());
            }
            map.entry(it.cwd.clone()).or_default().push(it);
        }
        order.into_iter().map(|c| (c.clone(), map.remove(&c).unwrap_or_default())).collect()
    }

    /// The list as it shows: the starred chats, then the rest by project. The archived ones are in Settings.
    pub fn sections(&self) -> (Vec<ChatItem>, Vec<(String, Vec<ChatItem>)>) {
        let groups = self.groups();
        let favs = groups.iter().flat_map(|g| g.1.iter()).filter(|i| self.favorites.contains(&i.id) && !self.is_archived(i)).cloned().collect();
        let rest = groups
            .into_iter()
            .filter_map(|(cwd, items)| {
                let items: Vec<ChatItem> = items.into_iter().filter(|i| !self.favorites.contains(&i.id) && !self.is_archived(i)).collect();
                (!items.is_empty()).then_some((cwd, items))
            })
            .collect();
        (favs, rest)
    }

    /// The list's folders, each a card: the ones opened from the list first (as they were opened), then the rest by their newest
    /// chat, then those only a terminal of the app is in; each with its terminals over its chats. Searching, only the folders with
    /// something that matches.
    pub fn cards(&self) -> Vec<FolderCard> {
        let q = self.query.trim().to_lowercase();
        let source = worktree::source();
        let mut order: Vec<String> = Vec::new();
        let mut map: HashMap<String, FolderCard> = HashMap::new();
        type Map = HashMap<String, FolderCard>;
        fn card(source: &dyn worktree::WorktreeSource, map: &mut Map, order: &mut Vec<String>, cwd: &str) -> String {
            let key = folder_key(&source.real(cwd));
            if !map.contains_key(&key) {
                order.push(key.clone());
                map.insert(key.clone(), FolderCard { cwd: cwd.to_owned(), is_repo: source.info(cwd).is_some(), ..Default::default() });
            }
            key
        }
        // A linked worktree's chats and terminals sit in its main repo's card (in the same sub folder of it), in a group of their own.
        // Anything else is its own folder's card.
        fn home(source: &dyn worktree::WorktreeSource, map: &mut Map, order: &mut Vec<String>, cwd: &str) -> (String, Option<WorktreeInfo>) {
            match source.info(cwd).filter(|w| w.linked) {
                None => (card(source, map, order, cwd), None),
                Some(w) => {
                    let main = if w.sub.is_empty() { w.main.clone() } else { format!("{}/{}", w.main, w.sub) };
                    (card(source, map, order, &main), Some(w))
                }
            }
        }
        for p in self.pinned.iter().filter(|p| !self.archived_folders.contains(*p)) {
            let key = card(&*source, &mut map, &mut order, p);
            if let Some(c) = map.get_mut(&key) {
                c.pinned = true;
            }
        }
        for (cwd, items) in self.sections().1 {
            let (key, wt) = home(&*source, &mut map, &mut order, &cwd);
            // Two spellings of one folder (a link, /tmp and /private/tmp) are one card: the chats of both, not the last one's.
            if let Some(c) = map.get_mut(&key) {
                match wt {
                    Some(w) => c.add(&w, items, Vec::new()),
                    None => c.items.extend(items),
                }
            }
        }
        for t in self.terminals.iter().filter(|t| q.is_empty() || format!("{} {} {}", t.title, t.job, t.cwd).to_lowercase().contains(&q)) {
            let (key, wt) = home(&*source, &mut map, &mut order, &t.cwd);
            if let Some(c) = map.get_mut(&key) {
                match wt {
                    Some(w) => c.add(&w, Vec::new(), vec![t.clone()]),
                    None => c.terms.push(t.clone()),
                }
            }
        }
        // The worktree with the newest chat first; those with only a terminal after them.
        for key in &order {
            if let Some(c) = map.get_mut(key) {
                c.worktrees.sort_by(|a, b| b.items.first().map_or(0.0, |i| i.mtime).total_cmp(&a.items.first().map_or(0.0, |i| i.mtime)));
                if c.items.len() > 1 {
                    c.items.sort_by(|a, b| b.mtime.total_cmp(&a.mtime));
                }
            }
        }
        order.into_iter().filter_map(|k| map.remove(&k)).filter(|c| q.is_empty() || !c.items.is_empty() || !c.terms.is_empty() || !c.worktrees.is_empty()).collect()
    }

    // ---------- the page's snapshot ----------

    /// The list as the page draws it (windows/src/chatlist.js snapshot()): `rows` (every chat shown, the favorites too), `terms`,
    /// `pinned`, `saved`, `live`, `folders` (key to label, path, cwd, repo, and `wt` for a linked worktree, which the page puts in
    /// its main folder), and `order`, the folders as they are listed. The titles are `title_of`'s, so streamer mode's made-up names
    /// are in them already.
    pub fn snapshot(&mut self) -> Snapshot {
        let source = worktree::source();
        let streamer_on = streamer::on();
        let (favs, _) = self.sections();
        let cards = self.cards();
        let names = self.labels(&cards.iter().map(|c| c.cwd.clone()).collect::<Vec<_>>());
        let saved: HashSet<&String> = self.items.iter().map(|i| &i.id).collect();
        let mut rows = Vec::new();
        let mut terms = Vec::new();
        let mut folders: BTreeMap<String, FolderView> = BTreeMap::new();
        let mut order = Vec::new();
        let mut pins = Vec::new();
        let mut tops: HashSet<String> = HashSet::new();
        let row = |item: &ChatItem, key: &str, fav: bool| -> RowView {
            let b = self.brief_for(item);
            let live = b.is_some_and(|b| b.live);
            let in_window = self.open_in_tabs.contains(&item.id) || b.is_some_and(|b| self.open_in_tabs.contains(&b.id));
            RowView {
                id: item.id.clone(),
                cwd: item.cwd.clone(),
                key: key.to_owned(),
                // A live chat with nothing saved yet has no time of its own (`everything` gives it "now", a new one at every
                // look): it goes without one, so the same list makes the same snapshot and isn't pushed to the page again.
                mtime: saved.contains(&item.id).then_some(item.mtime),
                size: item.size,
                title: self.title_of(item),
                last_prompt: if streamer_on { String::new() } else { item.last_prompt.clone() },
                fav,
                tool: item.tool.clone(),
                status: live.then(|| b.map_or("busy", |b| b.status.as_str()).to_owned()),
                host: live.then(|| b.and_then(|b| b.host.clone()).unwrap_or_default()),
                open: in_window,
                // A renamed chat is still found by the title its AI gave it.
                orig_title: if !streamer_on { self.custom_titles.get(&item.id).filter(|n| !item.title.is_empty() && **n != item.title).map(|_| item.title.clone()) } else { None },
                sid: b.filter(|b| b.id != item.id).map(|b| b.id.clone()),
            }
        };
        let term = |t: &TermRow, key: &str| -> TermView {
            let title = if t.title.is_empty() { "terminal".to_owned() } else if streamer_on { streamer::project(&t.title) } else { t.title.clone() };
            let job = if t.job.is_empty() { String::new() } else if streamer_on { streamer::fake("cmd", &t.job) } else { t.job.clone() };
            TermView { id: t.id.clone(), cwd: t.cwd.clone(), key: key.to_owned(), tip: if streamer_on { title.clone() } else { format!("{} \u{b7} {}", t.title, tildify(&t.cwd)) }, title, job, shown: t.shown }
        };
        for item in &favs {
            rows.push(row(item, &folder_key(&item.cwd), true));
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
            rows.extend(card.items.iter().map(|i| row(i, &key, false)));
            terms.extend(card.terms.iter().map(|t| term(t, &key)));
            for g in &card.worktrees {
                let wkey = folder_key(&g.top);
                let ship = source.ship(&g.top, streamer_on);
                tops.insert(g.top.clone());
                let mut text = ship.text.clone();
                if text.is_empty() && g.gone() && !ship.deleted {
                    text = t("window.wt.gone");
                }
                let items: Vec<ShipItemView> = ship.items.iter().filter(|i| i.id != "changes" && i.id != "reveal").map(|i| ShipItemView { id: i.id.clone(), title: i.title.clone(), enabled: i.enabled }).collect();
                folders.insert(
                    wkey.clone(),
                    FolderView {
                        label: g.branch.clone(),
                        path: if streamer_on { "worktree".into() } else { tildify(&g.top) },
                        cwd: g.top.clone(),
                        repo: true,
                        wt: Some(WtView { top: g.top.clone(), main: key.clone(), branch: if streamer_on { streamer::fake("branch", &g.branch) } else { g.branch.clone() }, state: WtState { text, deleted: ship.deleted }, items }),
                    },
                );
                rows.extend(g.items.iter().map(|i| row(i, &wkey, false)));
                terms.extend(g.terms.iter().map(|t| term(t, &wkey)));
            }
        }
        // The worktrees on the list are the ones whose state is kept fresh, while it can be seen.
        for t in tops.difference(&self.watching) {
            source.watch(t, true);
        }
        for t in self.watching.difference(&tops) {
            source.watch(t, false);
        }
        self.watching = tops;
        let mut folded: Vec<String> = self.folded.iter().cloned().collect();
        folded.sort();
        Snapshot {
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
            chats_key: Shortcuts::default().label(&Shortcuts::default().combo("chatsList")),
        }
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
