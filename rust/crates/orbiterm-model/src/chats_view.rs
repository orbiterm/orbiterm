//! The chats list as the page draws it (`mac/Resources/web/chats.js`), as typed data: the favourites section, the folders with
//! their rows, "+N more", what is hidden because a live card shows it, the age texts, the bulk bar, and the menus a chat, a
//! terminal or a folder gets. The drawing is not here; everything it says is.

use crate::sidebar::{FIRST_CHATS, RowView, Snapshot, TermView, WtView};
use crate::util::{last_part, search_hit, search_query};
use orbiterm_base::{now_ms, t, tp};
use std::collections::{HashMap, HashSet};

/// What the page keeps of its own (its search, the folders opened past their first five, the folded ones, the picked ones) and the
/// dashboard's live cards.
#[derive(Clone, Debug, Default)]
pub struct PageState {
    pub query: String,
    pub expanded: HashSet<String>,
    pub folded: HashSet<String>,
    pub picked_folders: HashSet<String>,
    pub picked_chats: HashSet<String>,
    /// Ids that have a card on the dashboard (a card's session id and its conversation id): those chats are not listed again.
    pub card_ids: HashSet<String>,
    pub active_id: Option<String>,
    pub active_alt: Option<String>,
    /// A saved row's id, being renamed.
    pub renaming: Option<String>,
    /// The page's platform: the Mac's (Finder, Cmd) or Windows' (Explorer, Ctrl).
    pub mac: bool,
}

/// [unit, n]: the age in its biggest whole unit ("now" when under a minute).
pub fn age_parts(ms: Option<f64>, now: f64) -> (&'static str, i64) {
    let Some(ms) = ms else { return ("now", 0) };
    let s = ((now - ms) / 1000.0).max(0.0);
    if s < 60.0 {
        ("now", 0)
    } else if s < 3600.0 {
        ("m", (s / 60.0) as i64)
    } else if s < 86_400.0 {
        ("h", (s / 3600.0) as i64)
    } else if s < 86_400.0 * 7.0 {
        ("d", (s / 86_400.0) as i64)
    } else if s < 86_400.0 * 30.0 {
        ("w", (s / (86_400.0 * 7.0)) as i64)
    } else {
        ("mo", (s / (86_400.0 * 30.0)) as i64)
    }
}

/// The short age ("5m", "2d").
pub fn age(ms: Option<f64>, now: f64) -> String {
    match age_parts(ms, now) {
        ("now", _) => t("chats.age.now"),
        (u, n) => tp(&format!("chats.age.{u}"), &[("n", &n.to_string())]),
    }
}

/// The age in words, for a row's spoken label.
pub fn age_words(ms: Option<f64>, now: f64) -> String {
    let (u, n) = age_parts(ms, now);
    let unit = match u {
        "m" => "minute",
        "h" => "hour",
        "d" => "day",
        "w" => "week",
        "mo" => "month",
        _ => return t("chats.ago.now"),
    };
    tp(&format!("chats.ago.{unit}"), &[("count", &n.to_string())])
}

/// The tool's short tag on a row ("" for Claude).
pub fn ai_name(tool: &str) -> &str {
    match tool {
        "antigravity" => "agy",
        "claude" | "" => "",
        o => o,
    }
}

pub fn ai_full(tool: &str) -> &'static str {
    match tool {
        "antigravity" => "Antigravity",
        "codex" => "Codex",
        "cursor" => "Cursor",
        _ => "Claude Code",
    }
}

/// A row's state word, for the status the page shows: working, idle, waiting. None for an ended one.
pub fn status_word(status: &str) -> Option<String> {
    match status {
        "busy" => Some(t("chats.st.working")),
        "idle" => Some(t("chats.st.idle")),
        "waiting" => Some(t("chats.st.waiting")),
        _ => None,
    }
}

/// One chat row.
#[derive(Clone, Debug, PartialEq)]
pub struct RowItem {
    pub row: RowView,
    pub title: String,
    /// "busy", "idle", "waiting", or "ended".
    pub state: String,
    pub state_word: Option<String>,
    pub ai: String,
    pub age: String,
    /// The tooltip: its last prompt, else its title.
    pub tip: String,
    /// The spoken label: title, tool, state, age.
    pub label: String,
    pub front: bool,
    pub selected: bool,
    /// Its window is open but not in front.
    pub in_window: bool,
    pub renaming: bool,
}

/// One of the app's terminals.
#[derive(Clone, Debug, PartialEq)]
pub struct TermItem {
    pub term: TermView,
    /// What the row says: its job, else its title, else "terminal".
    pub text: String,
    pub label: String,
}

/// One folder of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderSection {
    pub key: String,
    pub cwd: String,
    /// Its last path part; two folders with the same one fall back to the app's distinct label.
    pub name: String,
    /// What the strip's count says: its chats, those with a live card too.
    pub total: usize,
    pub shut: bool,
    pub pinned: bool,
    pub selected: bool,
    pub tip: String,
    /// Terminals in it, counted on the strip.
    pub term_count: usize,
    /// A linked worktree listed on its own: its branch mark, its state, and whether it is deleted.
    pub worktree: Option<WtView>,
    pub gone: bool,
    pub terms: Vec<TermItem>,
    pub items: Vec<RowItem>,
    /// "+N more" under the first five (0: none).
    pub more: usize,
    /// "Nothing here yet. New chat": a folder without anything.
    pub empty: bool,
}

/// What the whole list says when it has no folder or chat to draw.
#[derive(Clone, Debug, PartialEq)]
pub enum Empty {
    None,
    /// A search found nothing.
    NoMatch { query: String, text: String },
    /// Nothing at all: the first-run blank state.
    Blank,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListView {
    pub favorites: Vec<RowItem>,
    pub folders: Vec<FolderSection>,
    pub empty: Empty,
    /// The saved chats the list shows (those with a live card not counted).
    pub saved: usize,
    /// The chats in the archive, for the row under the list.
    pub archived: usize,
    /// The bulk bar: how many are picked now (0: hidden), and its text.
    pub picked: usize,
    pub picked_text: String,
    /// The fold bar's state: hidden when nothing is listed.
    pub fold_hidden: bool,
}

impl ListView {
    /// The chats on screen, top to bottom, for a shift-click (`SidebarModel::pick_among`).
    pub fn shown_ids(&self) -> Vec<String> {
        self.favorites.iter().chain(self.folders.iter().flat_map(|f| &f.items)).map(|i| i.row.id.clone()).collect()
    }
}

fn is_hidden(r: &RowView, state: &PageState) -> bool {
    state.card_ids.contains(&r.id) || r.sid.as_ref().is_some_and(|s| state.card_ids.contains(s))
}

fn is_active(r: &RowView, state: &PageState) -> bool {
    state.active_id.as_ref().is_some_and(|a| r.id == *a || r.sid.as_ref() == Some(a)) || state.active_alt.as_ref().is_some_and(|a| r.id == *a)
}

/// The words many rows share, looked up once per drawing: an age's (short, spoken) and a state's.
struct Words {
    now: f64,
    ages: HashMap<(&'static str, i64), (String, String)>,
    states: Vec<(&'static str, String)>,
}

impl Words {
    fn new(now: f64) -> Self {
        Self { now, ages: HashMap::new(), states: ["busy", "idle", "waiting"].into_iter().filter_map(|s| Some((s, status_word(s)?))).collect() }
    }
}

fn row_item(r: &RowView, state: &PageState, words: &mut Words) -> RowItem {
    let on = is_active(r, state);
    let title = if r.title.is_empty() { &r.last_prompt } else { &r.title };
    let (age, spoken) = words.ages.entry(age_parts(r.mtime, words.now)).or_insert_with(|| (age(r.mtime, words.now), age_words(r.mtime, words.now)));
    let st = r.status.as_deref().and_then(|s| words.states.iter().find(|(k, _)| *k == s));
    let mut label = String::with_capacity(title.len() + 48);
    for part in [title.as_str(), ai_full(&r.tool), st.map_or("", |(_, w)| w), spoken].into_iter().filter(|p| !p.is_empty()) {
        if !label.is_empty() {
            label.push_str(", ");
        }
        label.push_str(part);
    }
    RowItem {
        title: title.clone(),
        state: st.map_or("ended", |(s, _)| s).to_owned(),
        state_word: st.map(|(_, w)| w.clone()),
        ai: ai_name(&r.tool).to_owned(),
        age: age.clone(),
        tip: if r.last_prompt.is_empty() { r.title.clone() } else { r.last_prompt.clone() },
        label,
        front: on,
        selected: state.picked_chats.contains(&r.id),
        in_window: r.open && !on,
        renaming: state.renaming.as_deref() == Some(r.id.as_str()),
        row: r.clone(),
    }
}

fn term_item(tm: &TermView) -> TermItem {
    let text = if !tm.job.is_empty() {
        tm.job.clone()
    } else if !tm.title.is_empty() {
        tm.title.clone()
    } else {
        t("chats.term.label")
    };
    let job = if tm.job.is_empty() { t("chats.term.idle") } else { tm.job.clone() };
    TermItem { term: tm.clone(), text, label: tp("chats.term.aria", &[("job", &job)]) }
}

struct G<'a> {
    key: &'a str,
    cwd: &'a str,
    items: Vec<&'a RowView>,
    terms: Vec<&'a TermView>,
    pinned: bool,
    total: usize,
}
struct Groups<'a> {
    snap: &'a Snapshot,
    list: Vec<G<'a>>,
    at: HashMap<&'a str, usize>,
    last: usize,
}
impl<'a> Groups<'a> {
    fn of(&mut self, key: &'a str, cwd: &'a str) -> &mut G<'a> {
        // A folder's rows come one after the other.
        if self.list.get(self.last).is_none_or(|g| g.key != key) {
            self.last = *self.at.entry(key).or_insert_with(|| {
                let cwd = self.snap.folders.get(key).map_or(cwd, |f| f.cwd.as_str());
                self.list.push(G { key, cwd, items: Vec::new(), terms: Vec::new(), pinned: false, total: 0 });
                self.list.len() - 1
            });
        }
        &mut self.list[self.last]
    }
}

/// The folders: the app's order, then the pinned ones, then any a row or a terminal names. A linked worktree is a folder of its own
/// (the branch mark and its state on its strip), not a tree under its main folder.
fn groups<'a>(snap: &'a Snapshot, state: &PageState, rows: &[&'a RowView], terms: &[&'a TermView]) -> Vec<G<'a>> {
    let mut groups = Groups { snap, list: Vec::with_capacity(snap.folders.len()), at: HashMap::with_capacity(snap.folders.len()), last: 0 };
    for k in &snap.order {
        groups.of(k, "");
    }
    for k in &snap.pinned {
        groups.of(k, "").pinned = true;
    }
    for r in rows.iter().filter(|r| !r.fav) {
        let g = groups.of(&r.key, &r.cwd);
        // A live chat has its card on the dashboard: no row, but it counts.
        g.total += 1;
        if !is_hidden(r, state) {
            g.items.push(r);
        }
    }
    for tm in terms {
        groups.of(&tm.key, &tm.cwd).terms.push(tm);
    }
    groups.list
}

/// The list as it is drawn from the app's snapshot and the page's own state. `now`: ms.
pub fn build(snap: &Snapshot, state: &PageState, now: f64) -> ListView {
    let q = search_query(&state.query);
    let mut buf = String::new();
    let mut words = Words::new(now);
    // A renamed chat by its own name or the title its AI gave it.
    let rows: Vec<&RowView> = snap.rows.iter().filter(|r| q.is_empty() || search_hit(&[&r.title, r.orig_title.as_deref().unwrap_or(""), &r.last_prompt, &r.cwd], &q, &mut buf)).collect();
    let terms: Vec<&TermView> = snap.terms.iter().filter(|t| q.is_empty() || search_hit(&[&t.title, &t.job, &t.cwd], &q, &mut buf)).collect();
    // A starred chat is listed here live or not (its card on the dashboard too); the folders keep it out.
    let favs: Vec<RowItem> = rows.iter().filter(|r| r.fav).map(|r| row_item(r, state, &mut words)).collect();

    let groups = groups(snap, state, &rows, &terms);

    // The folder's name: its last path part; two folders with the same one fall back to the app's distinct label.
    let label_of = |g: &G| snap.folders.get(g.key).map_or(g.cwd, |f| f.label.as_str()).to_owned();
    let last: Vec<String> = groups.iter().map(|g| last_part(&label_of(g))).collect();
    let mut dup: HashMap<&str, usize> = HashMap::new();
    for n in &last {
        *dup.entry(n.as_str()).or_default() += 1;
    }

    let mut folders = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        if !q.is_empty() && g.items.is_empty() && g.terms.is_empty() {
            continue;
        }
        let f = snap.folders.get(g.key);
        let name = if dup[last[gi].as_str()] > 1 { label_of(g) } else { last[gi].clone() };
        let shut = state.folded.contains(g.key) && q.is_empty();
        let all = state.expanded.contains(g.key) || !q.is_empty();
        let shown = if all { g.items.as_slice() } else { &g.items[..g.items.len().min(FIRST_CHATS)] };
        let more = g.items.len() - shown.len();
        let selected = state.picked_folders.contains(g.key);
        let path = f.map_or(g.cwd, |f| f.path.as_str());
        let tip = if selected {
            t("chats.fold.tip.selected")
        } else {
            tp(if shut { "chats.fold.tip.open" } else { "chats.fold.tip.shut" }, &[("path", path), ("mod", if state.mac { "\u{2318}" } else { "Ctrl+" })])
        };
        let worktree = f.and_then(|f| f.wt.clone());
        let gone = worktree.as_ref().is_some_and(|w| w.state.deleted);
        folders.push(FolderSection {
            key: g.key.to_owned(),
            cwd: g.cwd.to_owned(),
            name,
            total: g.total,
            shut,
            pinned: g.pinned,
            selected,
            tip,
            term_count: g.terms.len(),
            worktree,
            gone,
            terms: if shut { Vec::new() } else { g.terms.iter().map(|t| term_item(t)).collect() },
            items: if shut { Vec::new() } else { shown.iter().map(|r| row_item(r, state, &mut words)).collect() },
            more: if shut { 0 } else { more },
            empty: !shut && g.items.is_empty() && g.terms.is_empty() && g.total == 0,
        });
    }
    let saved = snap.rows.iter().filter(|r| !is_hidden(r, state)).count();
    let empty = if !folders.is_empty() || !favs.is_empty() {
        Empty::None
    } else if !q.is_empty() {
        Empty::NoMatch { query: state.query.trim().to_owned(), text: tp("chats.none", &[("q", state.query.trim())]) }
    } else {
        Empty::Blank
    };
    let n = state.picked_folders.len().max(state.picked_chats.len());
    ListView {
        fold_hidden: saved == 0 && folders.is_empty() && favs.is_empty(),
        favorites: favs,
        folders,
        empty,
        saved,
        archived: snap.archived,
        picked: n,
        picked_text: tp("chats.bulk.picked", &[("n", &n.to_string())]),
    }
}

/// The section's heading: "Favorites" and its count.
pub fn favorites_heading(n: usize) -> (String, usize) {
    (t("chats.favorites"), n)
}

/// The "+N more" button's text.
pub fn more_text(n: usize) -> String {
    tp("chats.more", &[("n", &n.to_string())])
}

// ---------- the menus ----------

/// An entry of a native menu: its id, its title, and whether it can be chosen. A separator has no id.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub id: String,
    pub title: String,
    pub enabled: bool,
    pub separator: bool,
}

fn item(id: &str, title: String) -> MenuItem {
    MenuItem { id: id.into(), title, enabled: true, separator: false }
}

fn item_if(id: &str, title: String, enabled: bool) -> MenuItem {
    MenuItem { id: id.into(), title, enabled, separator: false }
}

fn sep() -> MenuItem {
    MenuItem { id: String::new(), title: String::new(), enabled: true, separator: true }
}

/// Finder on the Mac, Explorer on Windows.
pub fn file_manager(mac: bool) -> &'static str {
    if mac { "Finder" } else { "Explorer" }
}

fn worktree_items(wt: &WtView) -> Vec<MenuItem> {
    wt.items.iter().map(|x| item_if(&format!("wt:{}", x.id), x.title.clone(), x.enabled)).collect()
}

/// A chat row's menu. `many`: the number of picked chats when this one is among several picked (delete says so). `card`: the menu of
/// a live card on the dashboard (no pick entry; a worktree's own entries follow).
pub fn chat_menu(r: &RowView, many: Option<usize>, selected: bool, card: bool, snap: &Snapshot, mac: bool) -> Vec<MenuItem> {
    let f = snap.folders.get(&r.key);
    let mut items = vec![
        item("rename", t("chats.menu.rename")),
        item("favorite", t(if r.fav { "chats.menu.fav.remove" } else { "chats.menu.fav.add" })),
        item("archive", t("chats.menu.archive")),
    ];
    if !card {
        items.push(item("select", t(if selected { "chats.menu.deselect" } else { "chats.menu.select" })));
    }
    items.push(sep());
    items.push(item("open", t("chats.menu.open")));
    // Only a Claude conversation can be copied (forked).
    if r.tool == "claude" {
        items.push(item("fork", t("chats.menu.fork")));
    }
    items.push(item("new", t("chats.menu.new")));
    if let Some(f) = f {
        items.push(item_if("worktree", t("chats.menu.newWt"), f.repo));
    }
    items.push(sep());
    items.push(item("reveal", tp("chats.menu.reveal", &[("app", file_manager(mac))])));
    items.push(item("copyId", t("chats.menu.copyId")));
    items.push(sep());
    items.push(item("delete", match many {
        Some(n) => tp("chats.menu.delete.many", &[("n", &n.to_string())]),
        None => t("chats.menu.delete"),
    }));
    // A worktree's own: its pull request, merge and delete.
    if card && let Some(wt) = f.and_then(|f| f.wt.as_ref()).filter(|w| !w.items.is_empty()) {
        items.push(sep());
        items.extend(worktree_items(wt));
    }
    items
}

/// A terminal row's menu.
pub fn term_menu(tm: &TermView, snap: &Snapshot, mac: bool) -> Vec<MenuItem> {
    let f = snap.folders.get(&tm.key);
    let mut items = vec![item("show", t("chats.menu.term.show")), item("new", t("chats.menu.new"))];
    if let Some(f) = f {
        items.push(item_if("worktree", t("chats.menu.newWt"), f.repo));
    }
    items.push(item("reveal", tp("chats.menu.reveal", &[("app", file_manager(mac))])));
    items.push(sep());
    items.push(item("end", t("chats.menu.term.end")));
    items
}

/// A folder strip's menu. `picked`: how many folders are picked, when this one is among several.
pub fn folder_menu(key: &str, snap: &Snapshot, state: &PageState, pinned: bool) -> Vec<MenuItem> {
    let f = snap.folders.get(key);
    let sel = state.picked_folders.contains(key);
    let n = state.picked_folders.len();
    let mut items = Vec::new();
    // A deleted worktree's folder: nothing to open in it.
    let gone = f.and_then(|f| f.wt.as_ref()).is_some_and(|w| w.state.deleted);
    if n > 1 && sel {
        items.push(item("bulkOn", tp("chats.menu.bulkOn", &[("n", &n.to_string())])));
        items.push(item("bulkOff", tp("chats.menu.bulkOff", &[("n", &n.to_string())])));
        items.push(sep());
    }
    items.push(item_if("new", t("chats.menu.new"), !gone));
    if let Some(f) = f {
        items.push(item_if("worktree", t("chats.menu.newWt"), !gone && f.repo));
    }
    items.push(item("fold", t(if state.folded.contains(key) { "chats.menu.unfold" } else { "chats.menu.fold" })));
    items.push(item_if("reveal", tp("chats.menu.reveal", &[("app", file_manager(state.mac))]), !gone));
    items.push(sep());
    items.push(item("select", t(if sel { "chats.menu.deselect" } else { "chats.menu.select" })));
    items.push(item("archive", t("chats.menu.archiveFolder")));
    if pinned {
        items.push(item("unpin", t("chats.menu.unpin")));
    }
    items.push(sep());
    let all = if n > 1 && sel { n } else { 1 };
    items.push(item("delete", if all > 1 { tp("chats.menu.deleteFolders.many", &[("n", &all.to_string())]) } else { t("chats.menu.deleteFolders") }));
    if let Some(wt) = f.and_then(|f| f.wt.as_ref()).filter(|w| !w.items.is_empty()) {
        items.push(sep());
        items.extend(worktree_items(wt));
    }
    items
}

/// The current time in ms, for callers that have no clock of their own.
pub fn now() -> f64 {
    now_ms()
}
