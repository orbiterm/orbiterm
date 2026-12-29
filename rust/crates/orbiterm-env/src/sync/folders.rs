//! Which folder on this computer is which shared project.
use super::*;
use orbiterm_base::git;

/// A folder's own name.
pub(crate) fn name_of(root: &str) -> String {
    std::path::Path::new(root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A folder too broad to be a project: `/`, the home folder or a folder above it, and a folder straight in the home folder.
fn broad(folder: &str) -> bool {
    let dir = files::real(folder);
    let dir = dir.trim_end_matches(std::path::MAIN_SEPARATOR).to_owned();
    if dir.is_empty() || std::path::Path::new(&dir).parent().is_none() {
        return true;
    }
    let home = files::real(&orbiterm_base::paths::home().to_string_lossy());
    let home = home.trim_end_matches(std::path::MAIN_SEPARATOR);
    let sep = std::path::MAIN_SEPARATOR;
    home == dir || home.starts_with(&format!("{dir}{sep}")) || std::path::Path::new(&dir).parent().is_some_and(|p| p.to_string_lossy() == home)
}

/// The share root of a folder: the git top level, or the folder itself when it is no repo.
pub fn root_of(folder: &str) -> String {
    let key = files::real(folder);
    if let Some(top) = git::read(&key, &["rev-parse", "--show-toplevel"]).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
        return files::real(&top);
    }
    key
}

/// The remote keys of the repo at `root` (at most 10 remotes, origin first): `host/owner/repo`, lower case.
pub fn remote_keys(root: &str) -> Vec<String> {
    let Some(list) = git::read(root, &["remote"]) else { return Vec::new() };
    let mut names: Vec<String> = list.lines().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
    if let Some(i) = names.iter().position(|n| n == "origin") {
        let o = names.remove(i);
        names.insert(0, o);
    }
    let mut out: Vec<String> = Vec::new();
    for n in names.iter().take(10) {
        let Some(url) = git::read(root, &["remote", "get-url", n]).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) else { continue };
        let r = orbiterm_base::remote::address(&url);
        if r.host.is_empty() {
            continue;
        }
        let key = format!("{}/{}/{}", r.host, r.owner, r.repo).to_lowercase();
        // The API's own rule for a remote (it drops others without a word): the same here, so both sides compare the same keys.
        if key.chars().count() > 300 || !remote_rule(&key) {
            continue;
        }
        if !out.contains(&key) {
            out.push(key);
        }
        if out.len() == 5 {
            break;
        }
    }
    out
}

/// `^[a-z0-9][a-z0-9.-]*(/[^\s/\\]+)+$`
pub(super) fn remote_rule(key: &str) -> bool {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"^[a-z0-9][a-z0-9.\-]*(/[^\s/\\]+)+$").expect("a fixed pattern")).is_match(key)
}

impl EnvSync {
    /// The share root of a folder: the git top level, or the folder itself when it is no repo. Cached; the first ask works it
    /// out on another thread and the screens redraw when it is known.
    pub fn share_root(self: &Arc<Self>, folder: &str) -> Option<String> {
        let have = self.st.lock().root_of(folder);
        if have.is_none() {
            self.prepare(folder);
        }
        have
    }

    /// Works the folder's root out on another thread, once.
    pub fn prepare(self: &Arc<Self>, folder: &str) {
        {
            let mut st = self.st.lock();
            if st.places.contains_key(folder) || !st.resolving.insert(folder.to_owned()) {
                return;
            }
        }
        let k = folder.to_owned();
        let started = self.work("env-root", move |s| {
            let place = Place::of(&k);
            let opened = s.with_bump(|st| {
                st.resolving.remove(&k);
                st.places.insert(k.clone(), place);
                st.opened_waiting.remove(&k)
            });
            if opened {
                s.view_opened(&k);
            }
        });
        if !started {
            self.st.lock().resolving.remove(folder);
        }
    }

    /// The share root of a folder, worked out here and now (runs git: never on a thread that draws).
    pub fn share_root_blocking(&self, folder: &str) -> String {
        if let Some(r) = self.st.lock().root_of(folder) {
            return r;
        }
        let place = Place::of(folder);
        let root = place.root.clone();
        self.st.lock().places.insert(folder.to_owned(), place);
        root
    }

    pub fn link_for(self: &Arc<Self>, folder: &str) -> Option<LinkFor> {
        let have = self.st.lock().link_for(folder);
        if have.is_none() {
            // Not known yet: the root is worked out and the screens ask again.
            let _ = self.share_root(folder);
        }
        have
    }

    /// Every open terminal's folder, the recent ones and the linked roots, each as its share root, with its remote keys. Cached
    /// for a minute; runs git, so never on a thread that draws.
    pub fn known_roots(&self) -> Vec<Known> {
        let linked: Vec<String> = {
            let st = self.st.lock();
            if let Some((at, roots)) = &st.known
                && at.elapsed() < Duration::from_secs(60) {
                    return roots.clone();
                }
            st.store.shares.values().flat_map(|s| s.links.iter().map(|l| l.root.clone())).collect()
        };
        let mut folders = self.client.open_folders();
        folders.extend(linked);
        folders.extend(self.client.recent_folders(200));
        let mut asked = HashSet::new();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for f in folders {
            if !asked.insert(f.clone()) || !std::path::Path::new(&f).is_dir() {
                continue;
            }
            let root = root_of(&f);
            if broad(&root) || !seen.insert(root.clone()) {
                continue;
            }
            out.push(Known { keys: remote_keys(&root).into_iter().collect(), name: name_of(&root), root });
        }
        self.st.lock().known = Some((Instant::now(), out.clone()));
        out
    }

    /// Roots that match a share: the same repo (a remote in common), and ones that only share its name. Folders of another share
    /// and those the installed app syncs are left out.
    pub fn matches(&self, s: &EnvShare, among: &[Known]) -> (Vec<Known>, Vec<Known>) {
        let keys: HashSet<&String> = s.remotes.iter().flatten().collect();
        let free: Vec<&Known> = {
            let st = self.st.lock();
            let linked = st.linked_roots();
            among.iter().filter(|k| linked.get(&k.root).is_none_or(|l| *l == s.id) && !st.is_taken(&k.root)).collect()
        };
        let (same, other): (Vec<&Known>, Vec<&Known>) = free.into_iter().partition(|k| k.keys.iter().any(|x| keys.contains(x)));
        let title = s.title.to_lowercase();
        (same.into_iter().cloned().collect(), other.into_iter().filter(|k| k.name.to_lowercase() == title).cloned().collect())
    }

    /// A new computer or a sign-in: a share accepted on ANOTHER computer (this one has no state for it at all: a share accepted
    /// here, and one answered "Later", always has some) with exactly one matching known root is linked without asking.
    pub fn auto_link_all(self: &Arc<Self>) {
        let open: Vec<EnvShare> = {
            let st = self.st.lock();
            st.accepted().into_iter().filter(|s| !st.store.shares.contains_key(&s.id)).collect()
        };
        if open.is_empty() {
            return;
        }
        let roots = self.known_roots();
        for s in open {
            // The installed app's folders count too: with one of two matches taken, the other is still no clear choice (`link` then
            // refuses a taken one).
            let keys: HashSet<&String> = s.remotes.iter().flatten().collect();
            let linked = {
                let st = self.st.lock();
                if st.store.shares.contains_key(&s.id) {
                    continue;
                }
                st.linked_roots()
            };
            let m: Vec<&Known> = roots.iter().filter(|k| linked.get(&k.root).is_none_or(|l| *l == s.id) && k.keys.iter().any(|x| keys.contains(x))).collect();
            if let [only] = m.as_slice() {
                let _ = self.link(&s.id, &only.root, EnvInitial::default(), true);
            }
        }
    }

    /// An accepted share that matches the folder's root (same repo), has no link here, and was not turned down for this root.
    pub fn offer_for(self: &Arc<Self>, folder: &str) -> Option<EnvShare> {
        let root = self.share_root(folder)?;
        let load = {
            let mut st = self.st.lock();
            if st.is_taken(&root) || st.linked_roots().contains_key(&root) {
                return None;
            }
            let have = st.offer_keys.contains_key(&root);
            if !have {
                st.offer_keys.insert(root.clone(), Vec::new());
            }
            !have
        };
        if load {
            let r = root.clone();
            let started = self.work("env-remotes", move |s| {
                let k = remote_keys(&r);
                if !k.is_empty() {
                    s.with_bump(|st| st.offer_keys.insert(r, k));
                }
            });
            if !started {
                self.st.lock().offer_keys.remove(&root);
            }
        }
        let st = self.st.lock();
        let keys: HashSet<&String> = st.offer_keys.get(&root).into_iter().flatten().collect();
        if keys.is_empty() {
            return None;
        }
        st.accepted().into_iter().find(|s| {
            s.remotes.iter().flatten().any(|k| keys.contains(k)) && !st.store.shares.get(&s.id).is_some_and(|x| x.not_here.contains(&root))
        })
    }

    pub fn dismiss_offer(self: &Arc<Self>, id: &str, root: &str) {
        self.with_bump(|st| {
            let s = st.store.shares.entry(id.to_owned()).or_default();
            if !s.not_here.iter().any(|r| r == root) {
                s.not_here.push(root.to_owned());
            }
            self.persist(st);
        });
    }

    /// Whether a root can't be tied to share `id` (None: a new share): it belongs to another one, or the installed app syncs it.
    pub(crate) fn not_free(&self, root: &str, id: Option<&str>) -> bool {
        let st = self.st.lock();
        st.is_taken(root) || st.linked_roots().get(root).is_some_and(|l| Some(l.as_str()) != id)
    }

    /// Ties a root to a share and starts syncing it. A share's first state on this computer comes from one pull from 0. False,
    /// and nothing done, when the root belongs to another share or to the installed app, or the share is gone. Reads the
    /// installed app's state: never on a thread that draws.
    #[must_use]
    pub fn link(self: &Arc<Self>, id: &str, root: &str, initial: EnvInitial, announce: bool) -> bool {
        self.look_around();
        {
            let mut st = self.st.lock();
            let linked = st.linked_roots();
            if st.is_taken(root) || linked.get(root).is_some_and(|l| l != id) || st.share(id).is_none_or(EnvShare::is_pending) || st.account_id.is_none() {
                return false;
            }
            let s = st.store.shares.entry(id.to_owned()).or_default();
            if !s.links.iter().any(|l| l.root == root) {
                s.links.push(EnvLink::new(root, BTreeMap::new()));
            }
            s.not_here.retain(|x| x != root);
            s.later = None;
            self.persist(&st);
            st.pending_initial.insert(key2(id, root), initial);
            if announce {
                st.linked_note = Some((root.to_owned(), name_of(root)));
            }
            st.full_next.insert(id.to_owned());
        }
        self.sync(id);
        self.bump();
        true
    }
}
