//! The chats list: what the sidebar keeps (starred, archived, whole folders archived, names, folders opened from the list, folded
//! ones, the deleted chats, the picked ones) and how the saved chats, the live sessions and the app's terminals make folders of
//! cards. `snapshot()` is the typed view of it all, the shape the page's `update()` takes.

mod cards;
mod delete;
mod draw;

pub use cards::{FolderCard, Listed, WorktreeGroup};
pub use draw::{FolderView, RowView, ShipItemView, Snapshot, TermView, WtState, WtView};
use cards::*;

use crate::input::{ChatItem, SessionBrief};
use crate::names::ChatNames;
use crate::shortcuts::Shortcuts;
use crate::streamer;
use crate::trash::{self, Roots, TrashedChat};
use crate::util::{exists, folder_key, native, search_hit, search_query};
use orbiterm_base::folders::{distinct_labels, project_label, tildify};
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

/// What the last archiving from the list changed, for its "Undo".
struct LastArchive {
    ids: HashSet<String>,
    folders: HashSet<String>,
    restored: HashSet<String>,
    /// The folders it took off the ones opened from the list, and that list as it was.
    unpinned: Vec<String>,
    pinned: Vec<String>,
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
    last_archive: Option<LastArchive>,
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
            last_archive: None,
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

    pub fn custom_titles(&self) -> &HashMap<String, String> {
        &self.custom_titles
    }
    pub fn pinned(&self) -> &[String] {
        &self.pinned
    }
    pub fn folded(&self) -> &HashSet<String> {
        &self.folded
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
        // Opened by hand since it was archived: its place in the list is no longer that archiving's to undo.
        if let Some(last) = &mut self.last_archive {
            last.unpinned.retain(|p| folder_key(p) != key);
        }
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

    // ---------- archive and stars ----------

    pub fn is_archived(&self, item: &ChatItem) -> bool {
        self.in_archive(&item.id, &item.cwd)
    }

    fn in_archive(&self, id: &str, cwd: &str) -> bool {
        (self.archived.contains(id) || self.archived_folders.contains(&*archive_key(cwd))) && !self.restored.contains(id)
    }

    /// Whether the star over a terminal is on, for the chat of its AI: not while that is archived, though it keeps its star.
    pub fn is_starred(&self, b: &SessionBrief) -> bool {
        let ids = [b.conv_id.as_deref().unwrap_or(&b.id), &b.id];
        ids.iter().any(|id| self.favorites.contains(*id))
            && !match ids.iter().find_map(|id| self.items.iter().find(|i| i.id == *id)) {
                Some(item) => self.is_archived(item),
                None => self.in_archive(ids[0], &b.cwd),
            }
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

    /// The star over a terminal, for the chat of its AI (`conv`: the conversation it goes on with). The Mac takes one the list doesn't
    /// have yet, Windows only one it has: false if there is none.
    pub fn toggle_star(&mut self, id: &str, conv: Option<&str>) -> bool {
        let ids: Vec<&str> = conv.into_iter().chain([id]).collect();
        // Archived with its star kept, the star brings it back instead of going.
        let all = self.everything();
        if ids.iter().any(|id| self.favorites.contains(*id))
            && let Some(item) = ids.iter().find_map(|id| all.iter().find(|i| i.id == *id)).filter(|i| self.is_archived(i))
        {
            self.toggle_archived(item);
            return true;
        }
        let listed = |id: &str| self.items.iter().find(|i| i.id == id).cloned();
        let starred = ids.iter().copied().find(|id| self.favorites.contains(*id));
        if cfg!(windows) {
            let item = starred.map_or_else(|| ids.iter().find_map(|id| listed(id)), listed);
            item.inspect(|item| self.toggle_favorite(item)).is_some()
        } else {
            if starred.is_some() {
                self.favorites.retain(|f| !ids.contains(&f.as_str()));
            } else if let Some(item) = ids.iter().find_map(|id| listed(id)).filter(|item| self.is_archived(item)) {
                self.toggle_archived(&item);
                self.favorites.insert(ids[0].to_owned());
            } else {
                self.favorites.insert(ids[0].to_owned());
            }
            self.keep_favorites();
            true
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
            // The star stays: archived it shows nowhere (`sections_of`), back out it's starred again.
            self.archived.insert(item.id.clone());
            self.restored.remove(&item.id);
        }
        self.keep_archived();
        self.keep_restored();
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
    }

    /// Archives through `change`, and keeps what it changed for `undo_last_archive`. False when that was nothing: the one before can
    /// still be undone then.
    pub fn archiving(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let (ids, folders, restored, pinned) = (self.archived.clone(), self.archived_folders.clone(), self.restored.clone(), self.pinned.clone());
        change(self);
        let last = LastArchive {
            ids: self.archived.difference(&ids).cloned().collect(),
            folders: self.archived_folders.difference(&folders).cloned().collect(),
            restored: restored.difference(&self.restored).cloned().collect(),
            unpinned: pinned.iter().filter(|p| !self.pinned.contains(p)).cloned().collect(),
            pinned,
        };
        let any = !(last.ids.is_empty() && last.folders.is_empty() && last.restored.is_empty() && last.unpinned.is_empty());
        if any {
            self.last_archive = Some(last);
        }
        any
    }

    /// Puts back only what the last archiving changed, whatever else changed meanwhile.
    pub fn undo_last_archive(&mut self) {
        let Some(last) = self.last_archive.take() else { return };
        self.archived.retain(|i| !last.ids.contains(i));
        self.archived_folders.retain(|f| !last.folders.contains(f));
        // A chat taken back by itself is kept only for a folder that is archived. The deleted ones too: they can be put back.
        let deleted = self.trash.values().map(|c| (c.id.clone(), c.cwd.clone()));
        for (id, cwd) in self.everything().into_iter().map(|i| (i.id, i.cwd)).chain(deleted) {
            let folder = archive_key(&cwd);
            if last.folders.contains(&*folder) {
                self.restored.remove(&id);
            } else if last.restored.contains(&id) && self.archived_folders.contains(&*folder) && !self.archived.contains(&id) {
                self.restored.insert(id);
            }
        }
        for cwd in &last.unpinned {
            let place = |cwd: &String| {
                let key = folder_key(cwd);
                self.pinned.iter().position(|p| folder_key(p) == key)
            };
            // Behind the one it stood behind, or before the one it stood before: folders may have been opened or taken off since.
            let (before, after) = last.pinned.split_at(last.pinned.iter().position(|p| p == cwd).unwrap_or(0));
            let at = before.iter().rev().find_map(place).map(|i| i + 1).or_else(|| after.iter().find_map(place)).unwrap_or(self.pinned.len());
            self.pinned.insert(at, cwd.clone());
        }
        self.keep_archived();
        self.keep_archived_folders();
        self.keep_restored();
        self.keep_pinned();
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
}
