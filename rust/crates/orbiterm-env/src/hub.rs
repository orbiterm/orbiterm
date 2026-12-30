//! The hub window's rules (mac `EnvHubModel`, `EnvHubGroups`, `EnvShareFacts`, `EnvInvitePane`, `EnvHubFeed`): which shares are
//! listed in which group, what each row says, which one is open and on which tab, an invite's answer and its folder step, and
//! the counts for the sidebar.

use crate::api::Msg;
use crate::history::HistoryModel;
use crate::kit::{self, Role};
use crate::link::{LinkModel, Outcome};
use crate::people::{Ask, PeopleModel};
use crate::streamer;
use crate::sync::{EnvSync, name_of};
use crate::types::{EnvMember, EnvPerson, EnvShare};
use orbiterm_base::text::natural_cmp;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

#[derive(Clone, Debug, Default)]
pub struct HubGroups {
    pub waiting: Vec<EnvShare>,
    pub mine: Vec<EnvShare>,
    pub with_me: Vec<EnvShare>,
}

impl HubGroups {
    pub fn all(&self) -> impl Iterator<Item = &EnvShare> {
        self.waiting.iter().chain(&self.mine).chain(&self.with_me)
    }
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty() && self.mine.is_empty() && self.with_me.is_empty()
    }
}

/// Waiting invites (newest first), the shares of this account and the shares of friends (each by title).
pub fn groups(sync: &EnvSync) -> HubGroups {
    let (mut waiting, acc): (Vec<EnvShare>, Vec<EnvShare>) = sync.shares().into_iter().partition(EnvShare::is_pending);
    let (mut mine, mut with_me): (Vec<EnvShare>, Vec<EnvShare>) = acc.into_iter().partition(|s| sync.is_owner(s));
    waiting.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    for g in [&mut mine, &mut with_me] {
        g.sort_by(|a, b| natural_cmp(&a.title, &b.title));
    }
    HubGroups { waiting, mine, with_me }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillKind {
    Ok,
    Warn,
    Off,
    Bad,
    Syncing,
}

/// The pill: a kind and its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub kind: PillKind,
    pub msg: Msg,
}

/// What the list and the header say about a share on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct ShareFacts {
    /// The folder on this computer the share is linked to.
    pub root: Option<String>,
    pub role: Role,
    pub conflicts: usize,
    pub failed: Option<Msg>,
    /// The installed Orbiterm syncs this folder, so this copy doesn't.
    pub other_app: bool,
}

pub fn facts(s: &EnvShare, sync: &EnvSync) -> ShareFacts {
    let st = sync.st.lock();
    let link = st.store.shares.get(&s.id).and_then(|x| x.links.first());
    ShareFacts {
        root: link.map(|l| l.root.clone()),
        role: if st.is_owner(s) {
            Role::Owner
        } else if st.account_id.as_ref().is_some_and(|me| st.is_admin(s, me)) {
            Role::Admin
        } else {
            Role::Member
        },
        conflicts: link.map_or(0, |l| l.files.values().flat_map(|f| f.values()).filter(|v| v.conflict.is_some()).count()),
        failed: st.error_text.get(&s.id).cloned(),
        other_app: link.is_some_and(|l| st.is_taken(&l.root)),
    }
}

impl ShareFacts {
    /// The list row's state ("In sync", "1 conflict", "not linked", offline); `long`: the header's wording. None: nothing to say.
    pub fn status(&self, sync: &EnvSync, long: bool) -> Option<Status> {
        let st = |kind, key: &str| Some(Status { kind, msg: Msg::new(key) });
        if self.root.is_none() || self.other_app {
            return if long && !self.other_app { None } else { st(PillKind::Off, "env.hub.status.off") };
        }
        if self.conflicts > 0 {
            return Some(Status { kind: PillKind::Warn, msg: Msg::with("env.hub.status.conflicts", &[("count", self.conflicts.to_string())]) });
        }
        // Windows says "offline" before anything else that is wrong.
        let offline = !sync.online();
        if self.failed.is_some() && !(cfg!(windows) && offline) {
            return st(PillKind::Warn, "env.hub.status.error");
        }
        if offline {
            return st(PillKind::Bad, "env.hub.status.offline");
        }
        if sync.syncing() {
            return st(PillKind::Syncing, "env.share.syncing");
        }
        st(PillKind::Ok, if long && !cfg!(windows) { "env.share.synced" } else { "env.hub.status.ok" })
    }
}

/// Everyone in a share but this account, the owner first (the owner isn't always among the members).
fn others(s: &EnvShare, me: Option<&str>) -> Vec<EnvPerson> {
    std::iter::once(s.owner.clone())
        .chain(s.members.iter().filter(|m| m.invited != Some(true) && m.id != s.owner.id).map(EnvMember::person))
        .filter(|p| Some(p.id.as_str()) != me)
        .collect()
}

fn from(s: &EnvShare) -> EnvPerson {
    s.invited_by.clone().unwrap_or_else(|| s.owner.clone())
}

fn count(key: &str, n: i64) -> Msg {
    Msg::with(key, &[("count", n.to_string())])
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    People,
    History,
}

/// A share in the list.
#[derive(Clone, Debug)]
pub struct HubRow {
    pub id: String,
    /// As the screen shows it (made up in streamer mode), with its tile's letter and look.
    pub title: String,
    pub letter: String,
    pub variant: usize,
    pub selected: bool,
    pub files: Msg,
    pub kind: RowKind,
}

#[derive(Clone, Debug)]
pub enum RowKind {
    /// "Open" and "Decline" (at rest while `answering`).
    Invite { from: EnvPerson, line: Msg, vars: Msg, ago: Option<String>, answering: bool },
    /// The folder, or "Not linked to a folder on this Mac".
    Share { faces: Vec<EnvPerson>, folder: Option<String>, not_linked: Msg, role: Role, status: Option<Status>, failed: Option<Msg> },
}

/// A waiting invite read in full: who wants to share what, its files and the people in it, and the two answers.
#[derive(Clone, Debug)]
pub struct InvitePane {
    pub id: String,
    pub from: EnvPerson,
    pub title: String,
    pub letter: String,
    pub variant: usize,
    /// "{name} wants to share the env files of {title} with you"
    pub heading: Msg,
    pub text: Msg,
    /// The files as chips, and the people in it: their faces and the first three names.
    pub paths: Vec<String>,
    pub people: Vec<EnvPerson>,
    pub names: Vec<String>,
    /// Windows asks before it declines: the question is open.
    pub asking: bool,
    pub declining: bool,
    /// Why "Decline" did not work.
    pub error: Option<Msg>,
}

/// The chosen share: its head, its tabs and what they hold.
#[derive(Clone)]
pub struct SharePane {
    pub share: EnvShare,
    pub title: String,
    pub letter: String,
    pub variant: usize,
    pub facts: ShareFacts,
    /// The folder as the screen shows it; None: `not_linked` with "Choose folder…" (`link_folder`).
    pub folder: Option<String>,
    pub not_linked: Msg,
    pub files: Msg,
    pub vars: Msg,
    /// "You: owner"
    pub you: Msg,
    pub status: Option<Status>,
    /// The orbit's faces; true: invited, not in yet.
    pub seats: Vec<(EnvPerson, bool)>,
    pub tab: Tab,
    /// The count of "People": those who are in, the owner included (on Windows the invited too).
    pub inside: usize,
    /// The menu: "Show in Finder" (only with a folder), "History", and "Stop sharing" (the owner) or "Leave" (`ask_end`).
    pub show_in_finder: Msg,
    pub end: Msg,
    pub people: Arc<PeopleModel>,
    /// While its tab is open.
    pub history: Option<Arc<HistoryModel>>,
    /// Just added from an invite: where its files went, on top of its people.
    pub added: Option<Outcome>,
}

#[derive(Clone)]
#[allow(clippy::large_enum_variant)]
pub enum Detail {
    /// No share and no invite: where sharing starts, with the projects worked in last (their folder and name), newest first.
    Empty { recent: Vec<(String, String)> },
    Invite(InvitePane),
    /// "Where do the files go?"
    Link(Arc<LinkModel>),
    Share(SharePane),
}

#[derive(Clone)]
pub struct HubState {
    pub projects: usize,
    pub invites: usize,
    pub waiting: Vec<HubRow>,
    pub mine: Vec<HubRow>,
    pub with_me: Vec<HubRow>,
    pub detail: Detail,
}

#[derive(Default)]
struct Inner {
    selected: Option<String>,
    tab: Tab,
    /// Invites whose "Decline" is on its way, and why one did not work.
    answering: HashSet<String>,
    answer_error: HashMap<String, Msg>,
    /// The invite whose "Decline?" is open (Windows).
    asking: Option<String>,
    linking: Option<(String, Arc<LinkModel>)>,
    added: Option<(String, Outcome)>,
    people: HashMap<String, Arc<PeopleModel>>,
    history: Option<Arc<HistoryModel>>,
    /// Another page is in front of this one.
    away: bool,
    recent: Option<Vec<String>>,
}

pub struct HubModel {
    sync: Arc<EnvSync>,
    st: Mutex<Inner>,
}

impl HubModel {
    /// `select`: the share to show first (None: the first of the list).
    pub fn new(sync: &Arc<EnvSync>, select: Option<String>) -> Arc<HubModel> {
        Arc::new(HubModel { sync: sync.clone(), st: Mutex::new(Inner { selected: select, ..Default::default() }) })
    }

    fn change<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        let r = f(&mut self.st.lock());
        self.sync.notify();
        r
    }

    /// A row was chosen: an open folder step or an "added" band of another share goes.
    pub fn select(self: &Arc<Self>, id: &str) {
        self.change(|s| Self::choose(s, id));
        self.history_follows();
    }

    fn choose(s: &mut Inner, id: &str) {
        if s.selected.as_deref() != Some(id) {
            s.selected = Some(id.to_owned());
            s.linking = s.linking.take().filter(|l| l.0 == id);
            s.added = s.added.take().filter(|a| a.0 == id);
            s.asking = None;
        }
    }

    pub fn set_tab(self: &Arc<Self>, tab: Tab) {
        self.change(|s| s.tab = tab);
        self.history_follows();
    }

    /// An invite's "Open" (its row's, or a notification's: then it may not be in the list yet): where its files would go on this
    /// computer. Nothing is accepted before "Add to my project" there.
    pub fn open_invite(self: &Arc<Self>, id: &str) {
        if let Some(s) = self.sync.share(id).filter(EnvShare::is_pending) {
            return self.link_step(s, None, true);
        }
        let (me, id) = (self.clone(), id.to_owned());
        self.sync.work("env-invite", move |sync| {
            if let Some(s) = sync.waiting_invite(&id) {
                me.link_step(s, None, true);
            }
        });
    }

    /// "Choose folder…" of a share that isn't linked here: the same step with that folder chosen.
    pub fn link_folder(self: &Arc<Self>, id: &str, folder: &str) {
        if let Some(s) = self.sync.share(id).filter(|s| !s.is_pending()) {
            self.link_step(s, Some(folder.to_owned()), false);
        }
    }

    fn link_step(self: &Arc<Self>, share: EnvShare, folder: Option<String>, invite: bool) {
        let id = share.id.clone();
        let hub: Weak<HubModel> = Arc::downgrade(self);
        let of = id.clone();
        let end = move |how: Option<Outcome>| {
            let Some(hub) = hub.upgrade() else { return };
            hub.change(|s| {
                if s.linking.as_ref().is_some_and(|l| l.0 == of) {
                    s.linking = None;
                }
                if let Some(o) = how {
                    s.added = Some((of.clone(), o));
                    s.tab = Tab::People;
                }
            });
            hub.history_follows();
        };
        let step = LinkModel::in_hub(&self.sync, share, folder, invite, Box::new(end));
        self.change(|s| {
            Self::choose(s, &id);
            s.linking = Some((id, step));
        });
    }

    /// The one above or below in the list.
    pub fn step(self: &Arc<Self>, by: isize) {
        let g = groups(&self.sync);
        let now = self.current(&g).map(|s| s.id.clone());
        let ids: Vec<&String> = g.all().map(|s| &s.id).collect();
        let at = ids.iter().position(|id| Some(*id) == now.as_ref()).unwrap_or(0);
        if let Some(id) = at.checked_add_signed(by).and_then(|i| ids.get(i)) {
            self.select(id);
        }
    }

    /// Opens the question before an invite is declined, or closes it.
    pub fn ask_decline(&self, id: Option<&str>) {
        self.change(|s| {
            if let Some(id) = id {
                Self::choose(s, id);
                s.answer_error.remove(id);
            }
            s.asking = id.map(str::to_owned);
        });
    }

    /// An invite's "Decline".
    pub fn decline(self: &Arc<Self>, id: &str) {
        let first = self.change(|s| {
            Self::choose(s, id);
            s.answer_error.remove(id);
            s.answering.insert(id.to_owned())
        });
        if !first {
            return;
        }
        let (me, of) = (self.clone(), id.to_owned());
        let started = self.sync.work("env-decline", move |sync| {
            let e = sync.decline_invite(&of);
            me.change(|s| {
                s.answering.remove(&of);
                match e {
                    Some(e) => _ = s.answer_error.insert(of, e),
                    None => s.asking = s.asking.take().filter(|a| *a != of),
                }
            });
        });
        if !started {
            self.change(|s| {
                s.answering.remove(id);
                s.answer_error.insert(id.to_owned(), Msg::new("env.share.err.failed"));
            });
        }
    }

    /// "Stop sharing" or "Leave" in the menu: the people tab with its confirm open.
    pub fn ask_end(self: &Arc<Self>, id: &str) {
        let Some(s) = self.sync.share(id) else { return };
        self.set_tab(Tab::People);
        self.people(id).set_ask(Some(if self.sync.is_owner(&s) { Ask::Stop } else { Ask::Leave }));
    }

    /// The people pane's state of a share, kept while the window lives.
    fn people(&self, id: &str) -> Arc<PeopleModel> {
        self.st.lock().people.entry(id.to_owned()).or_insert_with(|| PeopleModel::new(&self.sync, id)).clone()
    }

    /// The history of the chosen share, one at a time, from its tab's first opening on.
    fn history_follows(self: &Arc<Self>) {
        let current = self.current(&groups(&self.sync)).filter(|s| !s.is_pending()).map(|s| s.id.clone());
        let (old, now, open) = {
            let mut s = self.st.lock();
            let mut old = None;
            if s.history.as_ref().map(|h| &h.id) != current.as_ref() {
                let new = current.filter(|_| s.tab == Tab::History).map(|id| HistoryModel::new(&self.sync, &id));
                old = std::mem::replace(&mut s.history, new);
            }
            (old, s.history.clone(), s.tab == Tab::History && !s.away)
        };
        if let Some(h) = old {
            h.set_open(false);
        }
        if let Some(h) = now {
            h.show(open);
        }
    }

    /// The page came to the front, or another one did: the history asks for nothing then, and its shown values hide.
    pub fn set_in_front(&self, front: bool) {
        let (h, open) = {
            let mut s = self.st.lock();
            if s.away != front {
                return;
            }
            s.away = !front;
            (s.history.clone(), front && s.tab == Tab::History)
        };
        if let Some(h) = h {
            h.set_open(open);
        }
    }

    /// The streamer mode was turned on or off: the history's values hide; everything is drawn again with its other names.
    pub fn streamer_changed(&self, on: bool) {
        let h = self.st.lock().history.clone();
        if let Some(h) = h {
            h.streamer_changed(on);
        }
        self.sync.notify();
    }

    /// The window closes: nothing is asked for any more and no value stays.
    pub fn close(&self) {
        let old = std::mem::take(&mut *self.st.lock());
        if let Some(h) = old.history {
            h.set_open(false);
        }
    }

    /// The projects worked in last, one per project, that are still there (four at most).
    fn load_recent(self: &Arc<Self>) {
        {
            let mut s = self.st.lock();
            if s.recent.is_some() {
                return;
            }
            s.recent = Some(Vec::new());
        }
        let me = self.clone();
        self.sync.work("env-recent", move |sync| {
            let home = orbiterm_base::paths::home();
            let mut out: Vec<String> = Vec::new();
            for f in sync.client.recent_folders(24) {
                let p = std::path::Path::new(&f);
                if !p.is_dir() || p == home {
                    continue;
                }
                let root = sync.share_root_blocking(&f);
                if !out.contains(&root) {
                    out.push(root);
                }
                if out.len() == 4 {
                    break;
                }
            }
            me.change(|s| s.recent = Some(out));
        });
    }

    fn current<'a>(&self, g: &'a HubGroups) -> Option<&'a EnvShare> {
        let selected = self.st.lock().selected.clone();
        g.all().find(|s| Some(&s.id) == selected.as_ref()).or_else(|| g.all().next())
    }

    pub fn state(self: &Arc<Self>) -> HubState {
        let g = groups(&self.sync);
        // The chosen one may have changed on its own (a share ended).
        self.history_follows();
        let current = self.current(&g).cloned();
        let row = |s: &EnvShare| self.row(s, current.as_ref().is_some_and(|c| c.id == s.id));
        let detail = match &current {
            None => {
                self.load_recent();
                let recent = self.st.lock().recent.clone().unwrap_or_default();
                Detail::Empty { recent: recent.into_iter().map(|r| (r.clone(), if streamer::is_on() { streamer::project(&r) } else { name_of(&r) })).collect() }
            }
            Some(c) => {
                let step = self.st.lock().linking.clone().filter(|l| l.0 == c.id);
                match step {
                    Some((_, l)) => Detail::Link(l),
                    None if c.is_pending() => Detail::Invite(self.invite_pane(c)),
                    None => Detail::Share(self.share_pane(c)),
                }
            }
        };
        HubState {
            projects: g.mine.len() + g.with_me.len(),
            invites: g.waiting.len(),
            waiting: g.waiting.iter().map(row).collect(),
            mine: g.mine.iter().map(row).collect(),
            with_me: g.with_me.iter().map(row).collect(),
            detail,
        }
    }

    fn row(&self, s: &EnvShare, selected: bool) -> HubRow {
        let title = streamer::shown(&s.title);
        let kind = if s.is_pending() {
            RowKind::Invite {
                line: invite_line(s),
                from: from(s),
                vars: count("env.variables", s.vars),
                ago: s.updated_at.as_deref().and_then(crate::merge::iso_secs).map(|at| kit::ago_text((chrono::Local::now().timestamp() - at as i64).max(0))),
                answering: self.st.lock().answering.contains(&s.id),
            }
        } else {
            let f = facts(s, &self.sync);
            RowKind::Share {
                faces: others(s, self.sync.account_id().as_deref()),
                folder: f.root.as_deref().map(streamer::folder_text),
                not_linked: Msg::new(&kit::os_key("env.hub.row.notLinked")),
                role: f.role,
                status: f.status(&self.sync, false),
                failed: f.failed,
            }
        };
        HubRow { id: s.id.clone(), letter: kit::tile_letter(&title), title, variant: kit::tile_variant(&s.id), selected, files: count("env.share.files", s.files.len() as i64), kind }
    }

    fn invite_pane(&self, s: &EnvShare) -> InvitePane {
        let (title, from) = (streamer::shown(&s.title), from(s));
        let mut people = others(s, self.sync.account_id().as_deref());
        if cfg!(windows) {
            // Who invites stands first there.
            people.sort_by_key(|p| p.id != from.id);
        }
        let text = kit::os_key(if people.len() <= 1 { "env.invite.card.text.two" } else { "env.invite.card.text.many" });
        let st = self.st.lock();
        InvitePane {
            id: s.id.clone(),
            letter: kit::tile_letter(&title),
            variant: kit::tile_variant(&s.id),
            heading: Msg::with("env.invite.card.title", &[("name", from.name.clone()), ("title", title.clone())]),
            text: Msg::with(&text, &[("files", count("env.share.files", s.files.len() as i64).render()), ("vars", count("env.variables", s.vars).render())]),
            paths: s.files.iter().map(|f| streamer::alias_path(&f.path)).collect(),
            names: people.iter().take(if cfg!(windows) { 2 } else { 3 }).map(|p| p.name.clone()).collect(),
            people,
            asking: st.asking.as_ref() == Some(&s.id),
            declining: st.answering.contains(&s.id),
            error: st.answer_error.get(&s.id).cloned(),
            title,
            from,
        }
    }

    fn share_pane(&self, s: &EnvShare) -> SharePane {
        let title = streamer::shown(&s.title);
        let facts = facts(s, &self.sync);
        let people = self.people(&s.id);
        let seat = |invited: bool| s.members.iter().filter(move |m| (m.invited == Some(true)) == invited && m.id != s.owner.id).map(move |m| (m.person(), invited));
        let st = self.st.lock();
        SharePane {
            letter: kit::tile_letter(&title),
            variant: kit::tile_variant(&s.id),
            title,
            folder: facts.root.as_deref().map(streamer::folder_text),
            not_linked: Msg::new(&kit::os_key("env.hub.row.notLinked")),
            files: count("env.share.files", s.files.len() as i64),
            vars: count("env.variables", s.vars),
            you: Msg::with("env.hub.facts.you", &[("role", orbiterm_base::i18n::t(facts.role.key()))]),
            status: facts.status(&self.sync, true),
            seats: std::iter::once((s.owner.clone(), false)).chain(seat(false)).chain(seat(true)).collect(),
            tab: st.tab,
            inside: 1 + seat(false).count() + if cfg!(windows) { seat(true).count() } else { 0 },
            show_in_finder: Msg::new(&kit::os_key("env.hub.menu.finder")),
            end: Msg::new(if facts.role == Role::Owner { "env.share.manage.stop" } else { "env.share.manage.leave" }),
            people,
            history: st.history.clone().filter(|_| st.tab == Tab::History),
            added: st.added.clone().filter(|a| a.0 == s.id).map(|a| a.1),
            facts,
            share: s.clone(),
        }
    }
}

/// What the sidebar shows: the shared projects' count and the first names, the waiting invites and the newest one's project and
/// sender. Names and counts only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub projects: usize,
    pub invites: usize,
    pub names: Vec<String>,
    /// The newest invite: its project, and who it is from.
    pub invite: Option<(String, String)>,
}

/// The sidebar takes it on every `EnvEvent::Changed` (at most four a second) and draws again when it is another one than before.
pub fn feed(sync: &EnvSync) -> Feed {
    let g = groups(sync);
    Feed {
        projects: g.mine.len() + g.with_me.len(),
        invites: g.waiting.len(),
        names: g.mine.iter().chain(&g.with_me).take(4).map(|s| streamer::shown(&s.title)).collect(),
        invite: g.waiting.first().map(|s| (streamer::shown(&s.title), from(s).name)),
    }
}

/// "{name} wants to share with you" for a waiting invite.
pub fn invite_line(s: &EnvShare) -> Msg {
    Msg::with("env.hub.row.wants", &[("name", from(s).name)])
}
