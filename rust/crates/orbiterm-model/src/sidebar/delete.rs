//! Deleting chats: the Trash of 30 days, putting back, and erasing for good.
use super::*;

impl SidebarModel {
    pub(super) fn keep_trash(&self) {
        trash::save(&self.trash);
    }

    pub fn trash(&self) -> &BTreeMap<String, TrashedChat> {
        &self.trash
    }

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
    pub(super) fn revive_running(&mut self) {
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
    pub(super) fn star_conversations(&mut self) {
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
}
