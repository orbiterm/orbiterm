//! What the sync knows: the shares, this computer's links, and what waits to be sent.
use super::*;

/// A linked file as it was last seen.
pub(super) struct Seen {
    pub(super) sig: String,
    pub(super) at: Instant,
    /// It changed and wasn't read since.
    pub(super) changed: bool,
}

pub(crate) struct State {
    pub rev: u64,
    /// Goes up when the account changes: a pass begun for the one before puts nothing back.
    pub(super) epoch: u64,
    pub shares: Vec<EnvShare>,
    /// Goes up when an event or an action changes the list: a list asked for before is then old.
    pub(super) list_rev: u64,
    pub online: bool,
    pub syncing: bool,
    pub applied: Option<EnvApplied>,
    /// A message for the env view of a share that ended (removed, stopped), shown once.
    pub ended: Option<Msg>,
    /// A folder that was linked without asking (a new computer): its env view says so once.
    pub linked_note: Option<(String, String)>,
    /// The last error a sync met (a limit, a bad name) for the share it concerns.
    pub error_text: HashMap<String, Msg>,
    pub(super) error_at: HashMap<String, Instant>,
    pub signed_in: Option<bool>,
    pub account_id: Option<String>,
    pub friends: Vec<EnvPerson>,
    pub my_avatar: Option<String>,
    pub(super) my_avatar_for: Option<String>,
    pub store: EnvStore,
    /// The server's variables, by share, path, name. Only in memory; complete once a pull from 0 came.
    pub remote: HashMap<String, Snapshot>,
    pub complete: HashSet<String>,
    pub(super) busy: HashSet<String>,
    pub(super) again: HashSet<String>,
    pub full_next: HashSet<String>,
    pub last_full: HashMap<String, Instant>,
    pub(super) actions: HashMap<String, VecDeque<Action>>,
    pub(super) waiting: HashSet<String>,
    pub held: HashMap<String, usize>,
    pub locked_files: HashSet<String>,
    /// New files (or ones that came back) held back because the editor has unsaved edits of them.
    pub(super) editing_new: HashSet<String>,
    /// Shares this account is ending itself (leave, stop sharing): the live event that comes before the HTTP answer ends them silently.
    pub ending_by_me: HashSet<String>,
    pub(super) pending_initial: HashMap<String, EnvInitial>,
    /// Where each folder asked about stands, worked out on another thread. By the folder as it was asked for.
    pub(super) places: HashMap<String, Place>,
    pub(super) resolving: HashSet<String>,
    pub(super) known: Option<(Instant, Vec<Known>)>,
    pub(super) sigs: HashMap<String, Seen>,
    pub(super) loading: bool,
    pub(super) offer_keys: HashMap<String, Vec<String>>,
    pub opened_waiting: HashSet<String>,
    pub(super) editors: Vec<Weak<EditorModel>>,
    pub(super) real_cache: HashMap<String, String>,
    /// The folders the installed app syncs (`installed.rs`); None: not known (yet), so none is free.
    pub(super) taken: Option<HashSet<String>>,
    /// This process holds the state folder: no second copy of this app writes the same files.
    pub(super) alone: bool,
    /// The app is in front.
    pub(super) active: bool,
}

impl State {
    pub(super) fn new() -> State {
        State {
            rev: 0,
            epoch: 0,
            shares: Vec::new(),
            list_rev: 0,
            online: true,
            syncing: false,
            applied: None,
            ended: None,
            linked_note: None,
            error_text: HashMap::new(),
            error_at: HashMap::new(),
            signed_in: None,
            account_id: None,
            friends: Vec::new(),
            my_avatar: None,
            my_avatar_for: None,
            store: EnvStore::default(),
            remote: HashMap::new(),
            complete: HashSet::new(),
            busy: HashSet::new(),
            again: HashSet::new(),
            full_next: HashSet::new(),
            last_full: HashMap::new(),
            actions: HashMap::new(),
            waiting: HashSet::new(),
            held: HashMap::new(),
            locked_files: HashSet::new(),
            editing_new: HashSet::new(),
            ending_by_me: HashSet::new(),
            pending_initial: HashMap::new(),
            places: HashMap::new(),
            resolving: HashSet::new(),
            known: None,
            sigs: HashMap::new(),
            loading: false,
            offer_keys: HashMap::new(),
            opened_waiting: HashSet::new(),
            editors: Vec::new(),
            real_cache: HashMap::new(),
            taken: None,
            alone: false,
            active: true,
        }
    }

    pub fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// A path with its links resolved, remembered. The first ask reads the disk: never on a thread that draws.
    pub(super) fn real(&mut self, p: &str) -> String {
        if let Some(r) = self.real_cache.get(p) {
            return r.clone();
        }
        if self.real_cache.len() > 400 {
            self.real_cache.clear();
        }
        let r = files::real(p);
        self.real_cache.insert(p.to_owned(), r.clone());
        r
    }

    /// The share root of a folder, when it was worked out already.
    pub fn root_of(&self, folder: &str) -> Option<String> {
        self.places.get(folder).map(|p| p.root.clone())
    }

    pub fn share(&self, id: &str) -> Option<&EnvShare> {
        self.shares.iter().find(|s| s.id == id)
    }

    pub fn accepted(&self) -> Vec<EnvShare> {
        self.shares.iter().filter(|s| !s.is_pending()).cloned().collect()
    }

    pub fn upsert(&mut self, s: EnvShare) {
        match self.shares.iter().position(|x| x.id == s.id) {
            Some(i) => self.shares[i] = s,
            None => self.shares.insert(0, s),
        }
        self.bump();
    }

    /// The list changed by an event or an action: one asked for before that is thrown away.
    pub fn list_changed(&mut self) {
        self.list_rev += 1;
        self.bump();
    }

    pub fn linked_roots(&self) -> HashMap<String, String> {
        let mut m = HashMap::new();
        for (id, st) in &self.store.shares {
            for l in &st.links {
                m.insert(l.root.clone(), id.clone());
            }
        }
        m
    }

    /// The installed app syncs this folder, or a second copy of this app holds the state: nothing here syncs it.
    pub fn is_taken(&self, root: &str) -> bool {
        !self.alone || self.taken.as_ref().is_none_or(|t| installed::takes(t, root))
    }

    pub fn is_owner(&self, s: &EnvShare) -> bool {
        self.account_id.as_deref() == Some(s.owner.id.as_str())
    }

    pub fn is_admin(&self, s: &EnvShare, id: &str) -> bool {
        s.owner.id == id || s.members.iter().any(|m| m.id == id && m.admin == Some(true) && m.invited != Some(true))
    }

    /// Owner or admin: may invite and remove people.
    pub fn can_manage(&self, s: &EnvShare) -> bool {
        self.account_id.as_deref().is_some_and(|a| self.is_admin(s, a))
    }

    pub fn member_name(&self, share: Option<&EnvShare>, id: Option<&str>) -> String {
        let Some(id) = id else { return "?".into() };
        if let Some(s) = share {
            if s.owner.id == id {
                return s.owner.name.clone();
            }
            if let Some(m) = s.members.iter().find(|m| m.id == id) {
                return m.name.clone();
            }
        }
        self.friends.iter().find(|f| f.id == id).map_or_else(|| "?".into(), |f| f.name.clone())
    }

    pub(super) fn set_error(&mut self, id: &str, m: Msg) {
        self.error_text.insert(id.to_owned(), m);
        self.error_at.insert(id.to_owned(), Instant::now());
    }

    pub(super) fn clear_error(&mut self, id: &str) {
        self.error_text.remove(id);
        self.error_at.remove(id);
    }

    /// The editor of this root and path has unsaved edits (a sync would write over them).
    pub fn is_held(&mut self, root: &str, path: &str) -> bool {
        let r = self.real(root);
        let editors: Vec<Arc<EditorModel>> = self.editors.iter().filter_map(Weak::upgrade).collect();
        editors.iter().any(|m| {
            let Some((folder, rel)) = m.dirty_file() else { return false };
            let f = self.real(&folder);
            files::below(&f, &r).is_some_and(|p| (if p.is_empty() { rel } else { format!("{p}/{rel}") }) == path)
        })
    }

    /// The link a folder is in: share, root and the folder's place below the root. None in a folder the installed app syncs:
    /// here it is a plain folder.
    /// Asked for on every draw: it looks only at what is known, never at the disk.
    pub fn link_for(&self, folder: &str) -> Option<LinkFor> {
        let (id, p) = self.linked(folder)?;
        Some(LinkFor { share: self.share(id)?.clone(), prefix: p.prefix.clone(), root: p.root.clone() })
    }

    /// The share a folder is linked to, and where the folder stands in it.
    pub(super) fn linked(&self, folder: &str) -> Option<(&String, &Place)> {
        let p = self.places.get(folder)?;
        if self.is_taken(&p.root) {
            return None;
        }
        self.store.shares.iter().find(|(_, st)| st.links.iter().any(|l| l.root == p.root)).map(|(id, _)| (id, p))
    }

    /// A friend changed something in the folder's share since its env view was last open. Asked for by every terminal's head on
    /// every draw. None: the folder's root isn't known yet.
    pub fn unseen(&self, folder: &str) -> Option<bool> {
        if !self.store.shares.values().any(|s| s.cursor > s.seen && !s.links.is_empty()) {
            return Some(false);
        }
        self.places.get(folder)?;
        Some(self.linked(folder).is_some_and(|(id, _)| self.share(id).is_some() && self.store.shares.get(id).is_some_and(|s| s.cursor > s.seen)))
    }

    pub fn link(&self, id: &str, root: &str) -> Option<&EnvLink> {
        self.store.shares.get(id)?.links.iter().find(|l| l.root == root)
    }

    pub fn link_mut(&mut self, id: &str, root: &str) -> Option<&mut EnvLink> {
        self.store.shares.get_mut(id)?.links.iter_mut().find(|l| l.root == root)
    }

    /// Files of the share a link has no state for yet: new on this computer (created, or merged by the safe rules).
    pub(super) fn fresh_paths(&self, id: &str, link: &EnvLink, paths: &[String]) -> HashSet<String> {
        paths
            .iter()
            .filter(|f| !link.files.contains_key(*f) && !link.ignores(f) && !self.waiting.contains(&key3(id, &link.root, f)))
            .cloned()
            .collect()
    }

    /// Everything kept about one file of a link goes.
    pub fn forget_file(&mut self, id: &str, root: &str, path: &str) {
        let key = key3(id, root, path);
        self.held.remove(&key);
        self.waiting.remove(&key);
        self.editing_new.remove(&key);
        self.locked_files.remove(&key);
        self.sigs.remove(&key2(root, path));
    }
}

/// Where a folder stands: its share root (the git top level, or the folder itself) and its path below it.
#[derive(Clone)]
pub(super) struct Place {
    pub(super) root: String,
    pub(super) prefix: String,
}

impl Place {
    /// Reads the disk and runs git.
    pub(super) fn of(folder: &str) -> Place {
        let real = files::real(folder);
        let root = root_of(&real);
        Place { prefix: files::below(&real, &root).unwrap_or_default(), root }
    }
}

/// A folder's place in a share: the share, its root on this computer, and the folder's path below the root.
#[derive(Clone, Debug)]
pub struct LinkFor {
    pub share: EnvShare,
    pub root: String,
    pub prefix: String,
}

impl LinkFor {
    /// A file's path in the share, from its path below the folder.
    pub fn share_path(&self, rel: &str) -> String {
        if self.prefix.is_empty() { rel.to_owned() } else { format!("{}/{rel}", self.prefix) }
    }
}
